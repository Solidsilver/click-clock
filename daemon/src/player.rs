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
use std::{
    cell::RefCell,
    rc::Rc,
    sync::mpsc::{Receiver, Sender, TryRecvError, channel},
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
    while how.follow(orders) {
        let failed = match Output::open(play, &sound, how.low) {
            Ok(mut output) => {
                if std::mem::take(&mut first) {
                    println!("plays after {} ms", how.since.elapsed().as_millis());
                    how.since = Instant::now()
                }
                let end = output.play(&sound, &mut how, orders, heard, play.preview);
                output.restore();
                match end {
                    Ok(true) => return,
                    Ok(false) => continue,
                    Err(e) => e,
                }
            }
            Err(e) => e,
        };
        let _ = heard.send_blocking(Heard::Failed(failed));
        if play.preview {
            return;
        }
        thread::sleep(Duration::from_secs(1))
    }
}

#[derive(Clone, Debug)]
struct Sink {
    index: u32,
    name: String,
    volume: ChannelVolumes,
    mute: bool,
    /// Headphones, a car, a USB sound card.
    outside: bool,
    port: Option<String>,
    /// To the speaker, if there is a choice.
    speaker: Option<String>,
}

struct Output {
    main: Mainloop,
    context: Context,
    /// With the place in the sound.
    streams: Vec<(Stream, usize)>,
    /// How the speaker was before.
    before: Option<Sink>,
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
            let speaker = sink.ports.iter().filter(|port| port.available != PortAvailable::No);
            let speaker =
                speaker.filter_map(|port| port.name.as_deref()).find(|n| n.to_lowercase().contains("speaker"));
            into.borrow_mut().push(Sink {
                index: sink.index,
                volume: sink.volume,
                mute: sink.mute,
                outside,
                port: sink.active_port.as_ref().and_then(|port| port.name.as_deref()).map(str::to_owned),
                speaker: speaker.map(str::to_owned),
                name,
            })
        });
        self.wait(operation)?;
        Ok(found.take())
    }

    fn open(play: &Play, sound: &Sound, call: bool) -> Res<Self> {
        let mut main = Mainloop::new().ok_or("no main loop")?;
        let mut about = Proplist::new().ok_or("no properties")?;
        let _ = about.set_str(properties::APPLICATION_NAME, "Epoch");
        let _ = about.set_str(properties::APPLICATION_ID, "mobi.wilson.Epoch");
        let mut context = Context::new_with_proplist(&main, "Epoch", &about).ok_or("no context")?;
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
        let mut output = Self { main, context, streams: vec![], before: None, set: None };
        // The usual one for a test, and for a call, which must not change its way.
        if play.preview || call {
            output.stream(None, sound)?;
            return Ok(output);
        }
        let sinks = output.sinks()?;
        let speaker = sinks.iter().find(|sink| !sink.outside).cloned();
        if let Some(sink) = speaker.clone() {
            output.make_loud(sink)?
        }
        let both = play.headphones || speaker.is_none();
        let outside = sinks.into_iter().filter(|sink| sink.outside && both);
        let names: Vec<_> = speaker.into_iter().chain(outside).map(|sink| sink.name).collect();
        for name in &names {
            // Headphones that are just going away must not stop the speaker.
            if let Err(e) = output.stream(Some(name), sound) {
                eprintln!("{name}: {e}")
            }
        }
        if output.streams.is_empty() {
            output.stream(None, sound)?
        }
        Ok(output)
    }

    fn make_loud(&mut self, sink: Sink) -> Res {
        let mut introspect = self.context.introspect();
        if let Some(port) = sink.speaker.as_ref().filter(|port| sink.port.as_ref() != Some(port)) {
            let operation = introspect.set_sink_port_by_index(sink.index, port, None);
            self.wait(operation)?
        }
        if sink.mute {
            let operation = introspect.set_sink_mute_by_index(sink.index, false, None);
            self.wait(operation)?
        }
        let mut volume = sink.volume;
        volume.set(volume.len(), Volume((f64::from(Volume::NORMAL.0) * LOUD) as u32));
        let operation = introspect.set_sink_volume_by_index(sink.index, &volume, None);
        self.wait(operation)?;
        self.set = Some(volume);
        self.before = Some(sink);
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
                let index = self.before.as_ref().map(|sink| sink.index);
                let now = self.sinks()?.into_iter().find(|sink| Some(sink.index) == index).map(|sink| sink.volume);
                if now != self.set && !told {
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
        if let Some(sink) = self.before.take() {
            let mut introspect = self.context.introspect();
            let mut operations = vec![introspect.set_sink_volume_by_index(sink.index, &sink.volume, None)];
            if sink.mute {
                operations.push(introspect.set_sink_mute_by_index(sink.index, true, None))
            }
            if let Some(port) = sink.port.filter(|port| sink.speaker.as_ref() != Some(port)) {
                operations.push(introspect.set_sink_port_by_index(sink.index, &port, None))
            }
            for operation in operations {
                let _ = self.wait(operation);
            }
        }
        self.context.disconnect()
    }
}
