//! Plays a sound in a thread of its own, as loud as an alarm has to be, whatever the volume was before.
use crate::sound::{self, Sound};
use libpulse_binding::{
    callbacks::ListResult,
    channelmap::{Map, MapDef},
    context::{Context, FlagSet as ContextFlags, State as ContextState},
    def::{BufferAttr, PortAvailable, Retval},
    mainloop::standard::{IterateResult, Mainloop},
    operation::{Operation, State as OperationState},
    proplist::{Proplist, properties},
    sample::{Format, Spec},
    stream::{FlagSet as StreamFlags, SeekMode, State as StreamState, Stream},
    time::MicroSeconds,
    volume::{ChannelVolumes, Volume},
};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::{
        Mutex, PoisonError,
        mpsc::{Receiver, Sender, TryRecvError, channel},
    },
    thread,
    time::{Duration, Instant},
};

/// Of the speaker. Below the most, so that both volume keys change something.
const LOUD: f64 = 0.9;
/// How loud it starts, if it rises.
const START: f32 = 0.04;
/// During a call.
const LOW: f32 = 0.12;
const TICK: Duration = Duration::from_millis(20);
/// Between two looks at the volume.
const LOOK: Duration = Duration::from_millis(200);
/// The sound server changes volumes by itself after a change of the output.
const SETTLED: Duration = Duration::from_millis(800);
/// A test in the app.
const PREVIEW: Duration = Duration::from_secs(5);

/// Only one at a time changes the speaker. The next one waits until the last one has put it back.
static SPEAKER: Mutex<()> = Mutex::new(());

pub struct Play {
    pub sound: String,
    /// Seconds.
    pub rise: u16,
    pub headphones: bool,
    /// Someone chooses a sound: short, and at the volume that is set.
    pub preview: bool,
}

pub enum Heard {
    /// Someone pressed a volume key.
    VolumeKey,
    /// It can be heard now.
    Playing,
    /// It can't be played, for now.
    Failed(String),
}

enum Order {
    Hush(bool),
    Low(bool),
}

/// Ends when it is dropped.
pub struct Player(Sender<Order>);

impl Player {
    pub fn new(play: Play, low: bool, heard: async_channel::Sender<Heard>) -> Self {
        let (orders, receiver) = channel();
        thread::spawn(move || run(&play, low, &receiver, &heard));
        Self(orders)
    }

    /// No sound for now.
    pub fn hush(&self, hush: bool) {
        let _ = self.0.send(Order::Hush(hush));
    }

    /// Only a little, as someone is on the phone.
    pub fn low(&self, low: bool) {
        let _ = self.0.send(Order::Low(low));
    }
}

struct How {
    since: Instant,
    rise: Duration,
    hush: bool,
    low: bool,
}

impl How {
    fn volume(&self) -> f32 {
        if self.hush {
            return 0.;
        }
        let part = if self.rise.is_zero() { 1. } else { self.since.elapsed().as_secs_f32() / self.rise.as_secs_f32() };
        // The same step in dB every second.
        START.powf(1. - part.min(1.)) * if self.low { LOW } else { 1. }
    }

    /// Whether to go on.
    fn follow(&mut self, orders: &Receiver<Order>) -> bool {
        loop {
            match orders.try_recv() {
                Ok(Order::Hush(hush)) => self.hush = hush,
                Ok(Order::Low(low)) => self.low = low,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }
}

fn run(play: &Play, low: bool, orders: &Receiver<Order>, heard: &async_channel::Sender<Heard>) {
    let sound = sound::load(&play.sound);
    let rise = Duration::from_secs(play.rise.into());
    let mut how = How { since: Instant::now(), rise, hush: false, low };
    let mut first = true;
    loop {
        let speaker = SPEAKER.lock().unwrap_or_else(PoisonError::into_inner);
        if !how.follow(orders) {
            break;
        }
        let failed = match Output::open(play, &sound, how.low) {
            Ok(mut output) => {
                let _ = heard.send_blocking(Heard::Playing);
                if std::mem::take(&mut first) {
                    println!("plays after {} ms", how.since.elapsed().as_millis());
                    how.since = Instant::now()
                }
                let end = output.play(&sound, &mut how, orders, heard, play.preview);
                output.restore();
                match end {
                    Ok(true) => break,
                    Ok(false) => continue,
                    Err(e) => e,
                }
            }
            Err(e) => e,
        };
        drop(speaker);
        let _ = heard.send_blocking(Heard::Failed(failed));
        if play.preview {
            return;
        }
        thread::sleep(Duration::from_secs(1))
    }
    put_back()
}

/// Puts the speaker back if that is still to be done, after a crash of this service or of the sound server.
pub fn put_back() {
    for _ in 0..20 {
        let speaker = SPEAKER.lock().unwrap_or_else(PoisonError::into_inner);
        if Before::read().is_none() {
            return;
        }
        if let Ok(mut output) = Output::connect() {
            output.before = Before::read();
            output.restore()
        }
        drop(speaker);
        if Before::read().is_none() {
            return;
        }
        thread::sleep(Duration::from_secs(3))
    }
}

/// How the speaker was before. In a file, as nobody else would know after a crash.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Before {
    sink: String,
    volume: Vec<u32>,
    mute: bool,
    /// If it has to be changed back.
    port: Option<String>,
}

impl Before {
    fn path() -> PathBuf {
        glib::user_state_dir().join("click-clock/speaker.json")
    }

    fn read() -> Option<Self> {
        let before = serde_json::from_slice(&fs::read(Self::path()).ok()?);
        before
            .inspect_err(|e| {
                eprintln!("{}: {e}", Self::path().display());
                let _ = fs::remove_file(Self::path());
            })
            .ok()
    }

    fn write(&self) {
        let path = Self::path();
        let _ = path.parent().map(fs::create_dir_all);
        if let Err(e) = fs::write(&path, serde_json::to_vec(self).unwrap()) {
            eprintln!("{}: {e}", path.display())
        }
    }
}

#[derive(Clone, Debug)]
struct Sink {
    name: String,
    volume: ChannelVolumes,
    mute: bool,
    /// Headphones, a car, a USB sound card.
    outside: bool,
    /// Something is plugged in, or nobody can tell.
    there: bool,
    port: Option<String>,
    /// To the speaker, if there is a choice.
    speaker: Option<String>,
}

impl Sink {
    /// Some phones have one output that changes its way, others have one for the speaker and one for the plug.
    /// The second one is always there, and only its port tells what it is.
    fn sort(&mut self, ports: &[(String, PortAvailable)]) {
        let is = |port: &str, words: &[&str]| words.iter().any(|word| port.to_lowercase().contains(word));
        let mut open = ports.iter().filter(|(_, available)| *available != PortAvailable::No);
        self.there = ports.is_empty() || open.clone().next().is_some();
        self.speaker = open.find(|(name, _)| is(name, &["speaker"])).map(|(name, _)| name.clone());
        self.outside |= !ports.is_empty() && ports.iter().all(|(name, _)| is(name, &["headphone", "headset"]))
    }
}

/// The speaker, and what else rings.
fn choose(sinks: Vec<Sink>, headphones: bool) -> (Option<Sink>, Vec<Sink>) {
    let (outside, inside): (Vec<_>, Vec<_>) =
        sinks.into_iter().filter(|sink| sink.there).partition(|sink| sink.outside);
    let speaker = inside.iter().find(|sink| sink.speaker.is_some()).or(inside.first()).cloned();
    let both = headphones || speaker.is_none();
    (speaker, if both { outside } else { vec![] })
}

struct Output {
    main: Mainloop,
    context: Context,
    /// With the place in the sound.
    streams: Vec<(Stream, usize)>,
    /// How the speaker was before.
    before: Option<Before>,
    /// What it was set to.
    set: Option<ChannelVolumes>,
}

type Res<T = ()> = Result<T, String>;

fn turn(main: &mut Mainloop) -> Res {
    match main.iterate(false) {
        IterateResult::Success(0) => thread::sleep(Duration::from_millis(5)),
        IterateResult::Success(_) => {}
        IterateResult::Quit(Retval(code)) => return Err(format!("the sound server is gone: {code}")),
        IterateResult::Err(e) => return Err(e.to_string().unwrap_or_default()),
    }
    Ok(())
}

impl Output {
    fn wait<F: ?Sized>(&mut self, operation: Operation<F>) -> Res {
        let end = Instant::now() + Duration::from_secs(3);
        while operation.get_state() == OperationState::Running {
            turn(&mut self.main)?;
            if Instant::now() > end {
                return Err("the sound server doesn't answer".into());
            }
        }
        Ok(())
    }

    fn sinks(&mut self) -> Res<Vec<Sink>> {
        let found = Rc::new(RefCell::new(vec![]));
        let into = found.clone();
        let operation = self.context.introspect().get_sink_info_list(move |item| {
            let ListResult::Item(sink) = item else { return };
            let property = |name: &str| sink.proplist.get_str(name).unwrap_or_default();
            let name = sink.name.as_deref().unwrap_or_default().to_owned();
            let form = property("device.form_factor");
            let outside = matches!(property("device.bus").as_str(), "usb" | "bluetooth")
                || name.starts_with("bluez")
                || ["headset", "headphone", "hands-free", "car", "portable"].contains(&form.as_str());
            let ports = sink.ports.iter();
            let ports: Vec<_> =
                ports.map(|port| (port.name.as_deref().unwrap_or_default().to_owned(), port.available)).collect();
            let mut sink = Sink {
                volume: sink.volume,
                mute: sink.mute,
                outside,
                there: true,
                port: sink.active_port.as_ref().and_then(|port| port.name.as_deref()).map(str::to_owned),
                speaker: None,
                name,
            };
            sink.sort(&ports);
            into.borrow_mut().push(sink)
        });
        self.wait(operation)?;
        Ok(found.take())
    }

    fn connect() -> Res<Self> {
        let mut main = Mainloop::new().ok_or("no main loop")?;
        let mut about = Proplist::new().ok_or("no properties")?;
        let _ = about.set_str(properties::APPLICATION_NAME, "Click Clock");
        let _ = about.set_str(properties::APPLICATION_ID, "io.github.solidsilver.ClickClock");
        let mut context = Context::new_with_proplist(&main, "Click Clock", &about).ok_or("no context")?;
        context.connect(None, ContextFlags::NOFLAGS, None).map_err(|e| e.to_string().unwrap_or_default())?;
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            match context.get_state() {
                ContextState::Ready => break,
                ContextState::Failed | ContextState::Terminated => return Err("no sound server".into()),
                _ if Instant::now() > end => return Err("the sound server doesn't answer".into()),
                _ => turn(&mut main)?,
            }
        }
        Ok(Self { main, context, streams: vec![], before: None, set: None })
    }

    fn open(play: &Play, sound: &Sound, call: bool) -> Res<Self> {
        let mut output = Self::connect()?;
        let done = output.start(play, sound, call);
        if done.is_err() {
            output.restore()
        }
        done.map(|()| output)
    }

    fn start(&mut self, play: &Play, sound: &Sound, call: bool) -> Res {
        // The usual one for a test, and for a call, which must not change its way.
        if play.preview || call {
            return self.stream(None, sound);
        }
        let sinks = self.sinks()?;
        let (speaker, outside) = choose(sinks, play.headphones);
        if let Some(sink) = speaker.clone() {
            self.make_loud(sink)?
        }
        let names: Vec<_> = speaker.into_iter().chain(outside).map(|sink| sink.name).collect();
        for name in &names {
            // Headphones that are just going away must not stop the speaker.
            if let Err(e) = self.stream(Some(name), sound) {
                eprintln!("{name}: {e}")
            }
        }
        if self.streams.is_empty() {
            self.stream(None, sound)?
        }
        Ok(())
    }

    fn make_loud(&mut self, sink: Sink) -> Res {
        let mut introspect = self.context.introspect();
        let port = sink.speaker.as_ref().filter(|port| sink.port.as_ref() != Some(port));
        // If there still is one, it was never put back, and what is now isn't what someone wants.
        let before = Before::read().filter(|before| before.sink == sink.name).unwrap_or_else(|| Before {
            sink: sink.name.clone(),
            volume: sink.volume.get()[..usize::from(sink.volume.len())].iter().map(|volume| volume.0).collect(),
            mute: sink.mute,
            port: port.and(sink.port.clone()),
        });
        before.write();
        self.before = Some(before);
        if let Some(port) = port {
            let operation = introspect.set_sink_port_by_name(&sink.name, port, None);
            self.wait(operation)?
        }
        if sink.mute {
            let operation = introspect.set_sink_mute_by_name(&sink.name, false, None);
            self.wait(operation)?
        }
        let mut volume = sink.volume;
        volume.set(volume.len(), Volume((f64::from(Volume::NORMAL.0) * LOUD) as u32));
        let operation = introspect.set_sink_volume_by_name(&sink.name, &volume, None);
        self.wait(operation)?;
        self.set = Some(volume);
        Ok(())
    }

    fn stream(&mut self, sink: Option<&str>, sound: &Sound) -> Res {
        let spec = Spec { format: Format::FLOAT32NE, channels: 1, rate: sound.rate };
        let mut map = Map::default();
        map.init_auto(1, MapDef::ALSA);
        let mut about = Proplist::new().ok_or("no properties")?;
        let _ = about.set_str(properties::MEDIA_ROLE, "alarm");
        let mut stream =
            Stream::new_with_proplist(&mut self.context, "Alarm", &spec, Some(&map), &mut about).ok_or("no stream")?;
        let short = spec.usec_to_bytes(MicroSeconds(200_000)) as u32;
        let buffer =
            BufferAttr { maxlength: u32::MAX, tlength: short, prebuf: u32::MAX, minreq: u32::MAX, fragsize: u32::MAX };
        let mut volume = ChannelVolumes::default();
        volume.set(1, Volume::NORMAL);
        let mut flags = StreamFlags::ADJUST_LATENCY | StreamFlags::START_UNMUTED;
        if sink.is_some() {
            flags |= StreamFlags::DONT_MOVE
        }
        let failed = |e: libpulse_binding::error::PAErr| e.to_string().unwrap_or_default();
        stream.connect_playback(sink, Some(&buffer), flags, Some(&volume), None).map_err(failed)?;
        let end = Instant::now() + Duration::from_secs(3);
        loop {
            match stream.get_state() {
                StreamState::Ready => break,
                StreamState::Failed | StreamState::Terminated => return Err("no stream".into()),
                _ if Instant::now() > end => return Err("the sound server doesn't answer".into()),
                _ => turn(&mut self.main)?,
            }
        }
        self.streams.push((stream, 0));
        Ok(())
    }

    /// Until nobody wants it any more. False: once more, with another output.
    fn play(
        &mut self,
        sound: &Sound,
        how: &mut How,
        orders: &Receiver<Order>,
        heard: &async_channel::Sender<Heard>,
        preview: bool,
    ) -> Res<bool> {
        let (since, mut looked, call) = (Instant::now(), Instant::now(), how.low);
        let mut told = false;
        while how.follow(orders) {
            if preview && since.elapsed() > PREVIEW {
                return Ok(true);
            }
            if how.low != call && !preview {
                return Ok(false);
            }
            let volume = how.volume();
            for (stream, at) in &mut self.streams {
                if matches!(stream.get_state(), StreamState::Failed | StreamState::Terminated) {
                    return Err("the output is gone".into());
                }
                let room = stream.writable_size().unwrap_or(0) / 4;
                if room == 0 {
                    continue;
                }
                let data =
                    (0..room).flat_map(|n| (sound.samples[(*at + n) % sound.samples.len()] * volume).to_ne_bytes());
                let data: Vec<u8> = data.collect();
                stream.write_copy(&data, 0, SeekMode::Relative).map_err(|e| e.to_string().unwrap_or_default())?;
                *at = (*at + room) % sound.samples.len()
            }
            let end = Instant::now() + TICK;
            while Instant::now() < end {
                turn(&mut self.main)?
            }
            if self.before.is_some() && since.elapsed() > SETTLED && looked.elapsed() > LOOK {
                looked = Instant::now();
                let name = self.before.as_ref().map(|before| before.sink.clone());
                let now = self.sinks()?.into_iter().find(|sink| Some(&sink.name) == name.as_ref());
                let Some(now) = now else {
                    // Nobody pressed a key: the speaker is gone, and there may be another.
                    return Ok(false);
                };
                if Some(now.volume) != self.set && !told {
                    // Only once: the keys repeat.
                    told = true;
                    let _ = heard.send_blocking(Heard::VolumeKey);
                }
            }
        }
        Ok(true)
    }

    /// Stops at once and puts the speaker back. What the volume keys did only counted for the alarm.
    fn restore(&mut self) {
        for (stream, _) in &mut self.streams {
            let _ = stream.disconnect();
        }
        if let Some(before) = self.before.take() {
            let mut volume = ChannelVolumes::default();
            volume.set_len(before.volume.len().min(usize::from(ChannelVolumes::CHANNELS_MAX)) as u8);
            for (to, from) in volume.get_mut().iter_mut().zip(&before.volume) {
                *to = Volume(*from)
            }
            let mut introspect = self.context.introspect();
            let mut operations = vec![introspect.set_sink_volume_by_name(&before.sink, &volume, None)];
            if before.mute {
                operations.push(introspect.set_sink_mute_by_name(&before.sink, true, None))
            }
            if let Some(port) = &before.port {
                operations.push(introspect.set_sink_port_by_name(&before.sink, port, None))
            }
            if operations.into_iter().all(|operation| self.wait(operation).is_ok()) {
                let _ = fs::remove_file(Before::path());
            }
        }
        self.context.disconnect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sink(name: &str, outside: bool, ports: &[(&str, PortAvailable)]) -> Sink {
        let mut sink = Sink {
            name: name.into(),
            volume: ChannelVolumes::default(),
            mute: false,
            outside,
            there: true,
            port: None,
            speaker: None,
        };
        sink.sort(&ports.iter().map(|(name, available)| (name.to_string(), *available)).collect::<Vec<_>>());
        sink
    }

    fn chosen(sinks: &[Sink], headphones: bool) -> Vec<String> {
        let (speaker, outside) = choose(sinks.to_vec(), headphones);
        speaker.into_iter().chain(outside).map(|sink| sink.name).collect()
    }

    /// The OnePlus 6T: the plug has an output of its own. It comes first, whether or not something is plugged in.
    #[test]
    fn plug_is_not_the_speaker() {
        let phone = |plug| {
            [
                sink("plug", false, &[("[Out] Headphones", plug)]),
                sink("speaker", false, &[("[Out] Speaker", PortAvailable::Unknown)]),
            ]
        };
        assert_eq!(chosen(&phone(PortAvailable::No), false), ["speaker"]);
        assert_eq!(chosen(&phone(PortAvailable::No), true), ["speaker"]);
        assert_eq!(chosen(&phone(PortAvailable::Yes), false), ["speaker"]);
        assert_eq!(chosen(&phone(PortAvailable::Yes), true), ["speaker", "plug"]);
    }

    #[test]
    fn one_output_for_both() {
        let ports =
            [("analog-output-headphones", PortAvailable::Yes), ("analog-output-speaker", PortAvailable::Unknown)];
        let phone = sink("phone", false, &ports);
        assert_eq!(phone.speaker.as_deref(), Some("analog-output-speaker"));
        assert_eq!(chosen(&[sink("buds", true, &[]), phone.clone()], false), ["phone"]);
        assert_eq!(chosen(&[sink("buds", true, &[]), phone], true), ["phone", "buds"]);
        assert_eq!(chosen(&[sink("buds", true, &[])], false), ["buds"]);
    }
}
