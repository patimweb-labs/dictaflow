//! Decodes an audio file into 16 kHz mono `f32` — the format the recogniser
//! accepts. Handles WAV, FLAC, MP3 and Ogg/Vorbis (plus anything else the
//! enabled Symphonia codecs understand), so a dropped file transcribes the same
//! way a live take does.

use std::fs::File;
use std::path::Path;

use anyhow::{bail, Context, Result};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::aufnahme::{resample, TARGET_RATE};

/// A decoded file, already downmixed to mono and resampled to 16 kHz.
pub struct DecodedAudio {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

/// Decodes `path` to 16 kHz mono `f32`.
pub fn decode_audio_file(path: &Path) -> Result<DecodedAudio> {
    let file = File::open(path)
        .with_context(|| format!("{} kann nicht geöffnet werden", path.display()))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    hint.with_extension(
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default(),
    );
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .with_context(|| format!("{} ist kein unterstütztes Audioformat", path.display()))?;

    let mut format = probed.format;
    let track = format
        .default_track()
        .context("die Datei enthält keine Audio-Spur")?;
    let track_id = track.id;
    let sample_rate = track.codec_params.sample_rate.unwrap_or(TARGET_RATE);
    let channels = track
        .codec_params
        .channels
        .map(|c| c.count())
        .unwrap_or(1)
        .max(1);

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .context("für diese Datei ist kein Decoder verfügbar")?;

    let mut mono: Vec<f32> = Vec::new();
    let mut buffer: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(symphonia::core::errors::Error::IoError(e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break
            }
            Err(e) => return Err(anyhow::Error::new(e).context("Lesefehler beim Dekodieren")),
        };
        if packet.track_id() != track_id {
            continue;
        }

        match decoder.decode(&packet) {
            Ok(audio_buf) => {
                if buffer.is_none() {
                    let spec = *audio_buf.spec();
                    let duration = audio_buf.capacity() as u64;
                    buffer = Some(SampleBuffer::<f32>::new(duration, spec));
                }
                if let Some(buf) = &mut buffer {
                    buf.copy_interleaved_ref(audio_buf);
                    // Downmix to mono in place: average every channel frame.
                    for frame in buf.samples().chunks(channels) {
                        mono.push(frame.iter().sum::<f32>() / frame.len() as f32);
                    }
                }
            }
            Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
            Err(e) => return Err(anyhow::Error::new(e).context("Decodierfehler")),
        }
    }

    if mono.is_empty() {
        bail!("die Datei enthält keine hörbaren Daten");
    }

    let samples = resample(&mono, sample_rate, TARGET_RATE);
    Ok(DecodedAudio {
        samples,
        sample_rate: TARGET_RATE,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aufnahme::write_wav;

    #[test]
    fn decodes_a_wav_we_wrote() {
        let path =
            std::env::temp_dir().join(format!("dictaflow-dekodieren-{}.wav", std::process::id()));
        let samples: Vec<f32> = (0..16_000).map(|i| (i as f32 / 80.0).sin() * 0.5).collect();
        write_wav(&samples, TARGET_RATE, &path).unwrap();

        let decoded = decode_audio_file(&path).unwrap();
        assert_eq!(decoded.sample_rate, TARGET_RATE);
        assert!(!decoded.samples.is_empty());
        // A round trip through WAV and back must not be silent.
        let energy: f32 = decoded.samples.iter().map(|s| s * s).sum();
        assert!(energy > 0.0);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn rejects_a_non_audio_file() {
        let path =
            std::env::temp_dir().join(format!("dictaflow-kein-audio-{}.txt", std::process::id()));
        std::fs::write(&path, "this is text").unwrap();
        assert!(decode_audio_file(&path).is_err());
        let _ = std::fs::remove_file(&path);
    }
}
