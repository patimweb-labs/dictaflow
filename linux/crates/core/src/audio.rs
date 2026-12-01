//! Recording to a 16 kHz mono WAV file, which is what the recogniser expects.

use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// Recognisers are trained on 16 kHz; resampling is done by the audio host, so the
/// stream is opened at 16 kHz where the device allows it.
pub const TARGET_RATE: u32 = 16_000;

pub struct Capture {
    samples: Arc<Mutex<Vec<f32>>>,
    stream: cpal::Stream,
    pub sample_rate: u32,
}

impl Capture {
    pub fn start(device_name: Option<&str>) -> Result<Self> {
        let host = cpal::default_host();
        let device = match device_name {
            Some(name) => host
                .input_devices()
                .context("listing input devices")?
                .find(|device| device.name().map(|n| n == name).unwrap_or(false))
                .with_context(|| format!("no input device called {name}"))?,
            None => host
                .default_input_device()
                .context("no input device — is PulseAudio/PipeWire running?")?,
        };

        let supported = pick_config(&device)?;
        let sample_rate = supported.sample_rate.0;
        let channels = supported.channels as usize;
        let samples = Arc::new(Mutex::new(Vec::<f32>::new()));
        let sink = Arc::clone(&samples);

        let stream = device
            .build_input_stream(
                &supported,
                move |data: &[f32], _| {
                    if let Ok(mut buffer) = sink.lock() {
                        // Downmix to mono: the recogniser has one channel.
                        for frame in data.chunks(channels) {
                            let sum: f32 = frame.iter().sum();
                            buffer.push(sum / channels as f32);
                        }
                    }
                },
                |error| eprintln!("audio error: {error}"),
                None,
            )
            .context("opening the microphone")?;
        stream.play()?;

        Ok(Self {
            samples,
            stream,
            sample_rate,
        })
    }

    pub fn levels(&self) -> (f32, f32) {
        let Ok(buffer) = self.samples.lock() else {
            return (0.0, 0.0);
        };
        let tail = &buffer[buffer.len().saturating_sub(TARGET_RATE as usize / 8)..];
        if tail.is_empty() {
            return (0.0, 0.0);
        }
        let sum: f32 = tail.iter().map(|s| s * s).sum();
        let rms = (sum / tail.len() as f32).sqrt();
        let peak = tail.iter().fold(0.0f32, |acc, s| acc.max(s.abs()));
        (rms, peak)
    }

    pub fn seconds(&self) -> f32 {
        self.samples
            .lock()
            .map(|buffer| buffer.len() as f32 / self.sample_rate as f32)
            .unwrap_or(0.0)
    }

    /// Everything recorded so far, without stopping.
    pub fn snapshot(&self) -> Vec<f32> {
        self.samples
            .lock()
            .map(|buffer| buffer.clone())
            .unwrap_or_default()
    }

    pub fn stop(mut self) -> Vec<f32> {
        let _ = self.stream.pause();
        let samples = self
            .samples
            .lock()
            .map(|buffer| buffer.clone())
            .unwrap_or_default();
        self.stream = self.stream; // keep the stream alive until here
        samples
    }
}

fn pick_config(device: &cpal::Device) -> Result<cpal::StreamConfig> {
    let supported: Vec<cpal::SupportedStreamConfigRange> = device
        .supported_input_configs()
        .context("asking the device for formats")?
        .collect();

    // Prefer exactly 16 kHz, then anything and let the caller resample.
    if let Some(config) = supported
        .iter()
        .find(|range| range.min_sample_rate().0 <= TARGET_RATE && range.max_sample_rate().0 >= TARGET_RATE)
    {
        return Ok(config.clone().with_sample_rate(cpal::SampleRate(TARGET_RATE)).config());
    }
    if let Some(range) = supported.first() {
        // Nothing offered 16 kHz: take the highest rate and resample on the way in.
        return Ok(range.clone().with_sample_rate(range.max_sample_rate()).config());
    }
    bail!("the input device offers no usable format")
}

/// Writes mono samples as a 16 kHz 16-bit WAV file.
pub fn write_wav(samples: &[f32], sample_rate: u32, path: &Path) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)?;
    for sample in samples {
        let clamped = sample.clamp(-1.0, 1.0);
        writer.write_sample((clamped * i16::MAX as f32) as i16)?;
    }
    writer.finalize()?;
    Ok(())
}

/// Linear resampling to 16 kHz, for devices that refuse the target rate.
pub fn resample(samples: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || samples.is_empty() {
        return samples.to_vec();
    }
    let ratio = to as f64 / from as f64;
    let length = (samples.len() as f64 * ratio).round() as usize;
    let mut out = Vec::with_capacity(length);
    for index in 0..length {
        let position = index as f64 / ratio;
        let left = position.floor() as usize;
        let right = (left + 1).min(samples.len() - 1);
        let fraction = (position - left as f64) as f32;
        out.push(samples[left] * (1.0 - fraction) + samples[right] * fraction);
    }
    out
}
