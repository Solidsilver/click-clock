//! What rings: Click Clock's own sounds, or a file.
use std::{f32::consts::TAU, fs::File, path::Path};
use symphonia::core::{
    audio::SampleBuffer, codecs::DecoderOptions, errors::Error, formats::FormatOptions, io::MediaSourceStream,
    meta::MetadataOptions, probe::Hint,
};

pub const RATE: u32 = 48000;
/// Of a file. Then it starts over.
const LONGEST: usize = 180;

/// One channel, played over and over.
pub struct Sound {
    pub rate: u32,
    pub samples: Vec<f32>,
}

/// Adds a tone at `at` seconds: frequency, strength and seconds until it is almost gone, of each partial.
fn strike(samples: &mut [f32], at: f32, partials: &[(f32, f32, f32)], attack: f32) {
    let first = (at * RATE as f32) as usize;
    for (frequency, strength, fade) in partials {
        let step = TAU * frequency / RATE as f32;
        // 60 dB
        let (length, slope) = ((fade * RATE as f32) as usize, -6.9 / (fade * RATE as f32));
        for n in 0..length {
            let rise = (n as f32 / (attack * RATE as f32)).min(1.);
            // What lasts longer than the loop goes on at its start.
            let place = (first + n) % samples.len();
            samples[place] += strength * rise * (slope * n as f32).exp() * (step * n as f32).sin()
        }
    }
}

fn own(name: &str) -> Vec<f32> {
    let seconds = match name {
        "bell" => 7.,
        "marimba" => 4.,
        "rise" => 8.,
        _ => 2.,
    };
    let mut samples = vec![0.; (seconds * RATE as f32) as usize];
    // The speaker of a phone does little below 500 Hz.
    match name {
        "bell" => {
            for (at, base) in [(0., 587.33), (3.5, 659.26)] {
                let partials = [(1., 1., 5.), (1.003, 0.6, 5.), (2.0, 0.35, 3.2), (2.76, 0.5, 2.4), (5.4, 0.22, 1.2)];
                strike(&mut samples, at, &partials.map(|(f, s, fade)| (f * base, s, fade)), 0.004)
            }
        }
        "marimba" => {
            let notes = [(0., 659.26), (0.25, 783.99), (0.5, 987.77), (1., 880.), (1.25, 783.99), (1.75, 659.26)];
            let more = [(2., 587.33), (2.25, 783.99), (2.5, 987.77), (3., 1174.66)];
            for (at, base) in notes.into_iter().chain(more) {
                strike(&mut samples, at, &[(base, 1., 0.7), (base * 3.93, 0.3, 0.18), (base * 9.2, 0.1, 0.06)], 0.002)
            }
        }
        "rise" => {
            for (at, base) in [(0., 523.25), (0.8, 659.26), (1.6, 783.99), (2.4, 987.77), (3.2, 1174.66), (4.8, 783.99)]
            {
                strike(&mut samples, at, &[(base, 1., 4.5), (base * 1.004, 0.7, 4.5), (base * 2., 0.25, 2.5)], 0.25)
            }
        }
        _ => {
            for beep in 0..4 {
                let first = (beep as f32 * 0.2 * RATE as f32) as usize;
                let length = RATE as usize / 10;
                for n in 0..length {
                    let edge = (n.min(length - n) as f32 / 240.).min(1.);
                    let phase = TAU * 1980. * n as f32 / RATE as f32;
                    samples[first + n] = edge * (phase.sin() + 0.3 * (3. * phase).sin())
                }
            }
        }
    }
    let peak = samples.iter().fold(0_f32, |peak, sample| peak.max(sample.abs()));
    samples.iter_mut().for_each(|sample| *sample *= 0.95 / peak);
    samples
}

fn read(path: &Path) -> Result<Sound, Error> {
    // A pipe would keep it waiting, and nothing would ring.
    if !std::fs::metadata(path)?.is_file() {
        return Err(Error::Unsupported("not a file"));
    }
    let file = MediaSourceStream::new(Box::new(File::open(path)?), Default::default());
    let mut hint = Hint::new();
    if let Some(kind) = path.extension().and_then(|kind| kind.to_str()) {
        hint.with_extension(kind);
    }
    let (format, meta) = (FormatOptions::default(), MetadataOptions::default());
    let mut format = symphonia::default::get_probe().format(&hint, file, &format, &meta)?.format;
    let track = format.default_track().ok_or(Error::Unsupported("no track"))?;
    let (track, codec) = (track.id, track.codec_params.clone());
    let mut decoder = symphonia::default::get_codecs().make(&codec, &DecoderOptions::default())?;
    let mut sound = Sound { rate: RATE, samples: vec![] };
    let mut buffer: Option<SampleBuffer<f32>> = None;
    // Until its end, or something that can't be read.
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else { continue };
        let spec = *decoded.spec();
        let channels = spec.channels.count();
        if channels == 0 || !(4000..=192_000).contains(&spec.rate) {
            return Err(Error::Unsupported("not a usual sound"));
        }
        if !sound.samples.is_empty() && spec.rate != sound.rate {
            break;
        }
        sound.rate = spec.rate;
        let room = decoded.capacity() as u64;
        if buffer.as_ref().is_none_or(|buffer| (buffer.capacity() as u64) < room * channels as u64) {
            buffer = Some(SampleBuffer::new(room, spec))
        }
        let buffer = buffer.as_mut().unwrap();
        buffer.copy_interleaved_ref(decoded);
        sound.samples.extend(buffer.samples().chunks(channels).map(|all| all.iter().sum::<f32>() / channels as f32));
        if sound.samples.len() > LONGEST * spec.rate as usize {
            break;
        }
    }
    if sound.samples.iter().any(|sample| !sample.is_finite()) {
        return Err(Error::Unsupported("broken"));
    }
    // A silent file would be an alarm that never rings.
    let peak = sound.samples.iter().fold(0_f32, |peak, sample| peak.max(sample.abs()));
    if sound.samples.len() < sound.rate as usize / 10 || !(0.01..100.).contains(&peak) {
        return Err(Error::Unsupported("nothing to hear in it"));
    }
    // A quiet recording is made louder.
    sound.samples.iter_mut().for_each(|sample| *sample *= 0.95 / peak);
    Ok(sound)
}

/// Always something that can be heard.
pub fn load(name: &str) -> Sound {
    if name.starts_with('/') {
        match read(Path::new(name)) {
            Ok(sound) => return sound,
            Err(e) => eprintln!("{name}: {e}"),
        }
    }
    let name =
        if click_clock_core::SOUNDS.iter().any(|(own, _)| *own == name) { name } else { click_clock_core::SOUNDS[0].0 };
    Sound { rate: RATE, samples: own(name) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loudness(sound: &Sound) -> f32 {
        (sound.samples.iter().map(|sample| sample * sample).sum::<f32>() / sound.samples.len() as f32).sqrt()
    }

    #[test]
    fn every_sound_can_be_heard() {
        for (name, _) in click_clock_core::SOUNDS {
            let sound = load(name);
            assert!(sound.samples.iter().all(|sample| sample.abs() <= 1.), "{name} is cut off");
            assert!(loudness(&sound) > 0.08, "{name}: {}", loudness(&sound));
            // No click where it starts over.
            let jump = (sound.samples[0] - sound.samples.last().unwrap()).abs();
            assert!(jump < 0.1, "{name} clicks: {jump}")
        }
    }

    #[test]
    fn a_file_is_played_and_a_bad_one_replaced() {
        let folder = std::env::temp_dir().join("click-clock-sound");
        std::fs::create_dir_all(&folder).unwrap();
        let wav = |name: &str, volume: f32| {
            let data: Vec<u8> = (0..16000)
                .map(|n| ((TAU * 440. * n as f32 / 16000.).sin() * volume * 32767.) as i16)
                .flat_map(i16::to_le_bytes)
                .collect();
            let mut file = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data".to_vec();
            file.extend((data.len() as u32).to_le_bytes());
            file.extend(&data);
            let size = (file.len() as u32 - 8).to_le_bytes();
            file[4..8].copy_from_slice(&size);
            let path = folder.join(name);
            std::fs::write(&path, file).unwrap();
            path.to_str().unwrap().to_owned()
        };
        let quiet = load(&wav("quiet.wav", 0.1));
        assert_eq!((quiet.rate, quiet.samples.len()), (16000, 16000));
        assert!(loudness(&quiet) > 0.6);
        for bad in [wav("silent.wav", 0.), "/nowhere.mp3".into(), "/etc/passwd".into(), "unknown".into()] {
            assert_eq!(load(&bad).samples.len(), 7 * RATE as usize, "{bad}")
        }
    }
}
