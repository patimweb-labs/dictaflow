//! Recording to 16 kHz mono `f32`, which is what the recogniser expects.
//!
//! The device is opened at 16 kHz when it offers that rate; otherwise its own
//! default rate is used and the samples are resampled on the way out. Whatever
//! the device produces — one channel or many, any sample format — ends up as a
//! single mono `f32` stream.

use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};

/// Recognisers are trained on 16 kHz.
pub const TARGET_RATE: u32 = 16_000;

/// Hard ceiling for one take. Twenty minutes is plenty for dictation and keeps
/// a forgotten recording from eating the machine's memory.
pub const MAX_SECONDS: usize = 20 * 60;

/// What happened on the audio thread, surfaced instead of a panic.
#[derive(Clone)]
struct Shared {
    samples: Vec<f32>,
    last_error: Option<String>,
    /// Source samples one take may hold; see [`MAX_SECONDS`].
    limit: usize,
}

pub struct Capture {
    shared: Arc<Mutex<Shared>>,
    stream: cpal::Stream,
    pub sample_rate: u32,
}

/// The input devices this machine offers, by name.
pub fn list_devices() -> Vec<String> {
    let mut names: Vec<String> = cpal::default_host()
        .input_devices()
        .map(|devices| devices.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default();
    names.sort();
    names.dedup();
    names
}

/// A short, human-readable name for the default input device, if there is one.
pub fn default_device_name() -> Option<String> {
    cpal::default_host()
        .default_input_device()
        .and_then(|d| d.name().ok())
}

impl Capture {
    /// Starts recording from `device_name`, or the system default when `None`.
    pub fn start(device_name: Option<&str>) -> Result<Self> {
        let host = cpal::default_host();
        let device = match device_name {
            Some(name) => host
                .input_devices()
                .context("Eingabegeräte können nicht aufgelistet werden")?
                .find(|device| device.name().map(|n| n == name).unwrap_or(false))
                .with_context(|| format!("kein Eingabegerät namens „{name}“ gefunden"))?,
            None => host
                .default_input_device()
                .context("kein Eingabegerät — läuft PulseAudio oder PipeWire?")?,
        };

        let config = pick_config(&device)?;
        let sample_rate = config.sample_rate().0;
        let channels = config.channels() as usize;
        let shared = Arc::new(Mutex::new(Shared {
            samples: Vec::with_capacity(sample_rate as usize * 60),
            last_error: None,
            limit: sample_rate as usize * MAX_SECONDS,
        }));

        let stream = build_stream(&device, &config, Arc::clone(&shared), channels)?;
        stream
            .play()
            .context("Mikrofon kann nicht gestartet werden")?;

        Ok(Self {
            shared,
            stream,
            sample_rate,
        })
    }

    /// RMS and peak over roughly the last eighth of a second.
    pub fn levels(&self) -> (f32, f32) {
        let Ok(shared) = self.shared.lock() else {
            return (0.0, 0.0);
        };
        let window = (self.sample_rate as usize / 8).max(1);
        let start = shared.samples.len().saturating_sub(window);
        let tail = &shared.samples[start..];
        if tail.is_empty() {
            return (0.0, 0.0);
        }
        let sum: f32 = tail.iter().map(|s| s * s).sum();
        let rms = (sum / tail.len() as f32).sqrt();
        let peak = tail.iter().fold(0.0f32, |acc, s| acc.max(s.abs()));
        (rms, peak)
    }

    /// A 0.0–1.0 level suitable for the waveform: RMS mapped onto a −62 … −2 dBFS
    /// scale so ordinary speech sits in the middle of the meter.
    pub fn meter_level(&self) -> f32 {
        let (rms, _) = self.levels();
        meter_from_rms(rms)
    }

    pub fn seconds(&self) -> f32 {
        self.shared
            .lock()
            .map(|shared| shared.samples.len() as f32 / self.sample_rate as f32)
            .unwrap_or(0.0)
    }

    /// How many samples the current take holds.
    pub fn sample_count(&self) -> usize {
        self.shared
            .lock()
            .map(|shared| shared.samples.len())
            .unwrap_or(0)
    }

    /// Everything recorded so far, without stopping, resampled to 16 kHz mono.
    pub fn snapshot_16k(&self) -> Vec<f32> {
        let shared = match self.shared.lock() {
            Ok(shared) => shared,
            Err(_) => return Vec::new(),
        };
        resample(&shared.samples, self.sample_rate, TARGET_RATE)
    }

    /// The part of the take from `index` on, resampled to 16 kHz. `index` is in
    /// source samples — the live loop advances it as segments are committed.
    pub fn slice_16k_from(&self, index: usize) -> Vec<f32> {
        let shared = match self.shared.lock() {
            Ok(shared) => shared,
            Err(_) => return Vec::new(),
        };
        if index >= shared.samples.len() {
            return Vec::new();
        }
        resample(&shared.samples[index..], self.sample_rate, TARGET_RATE)
    }

    /// Stops the stream and returns the whole take, resampled to 16 kHz mono.
    pub fn stop(self) -> Vec<f32> {
        let _ = self.stream.pause();
        drop(self.stream);
        let shared = match self.shared.lock() {
            Ok(shared) => shared,
            Err(_) => return Vec::new(),
        };
        resample(&shared.samples, self.sample_rate, TARGET_RATE)
    }

    /// A fatal error from the audio thread (for example the device being
    /// unplugged), taken out so the UI can show it exactly once.
    pub fn take_error(&self) -> Option<String> {
        self.shared
            .lock()
            .ok()
            .and_then(|mut shared| shared.last_error.take())
    }
}

fn build_stream(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    shared: Arc<Mutex<Shared>>,
    channels: usize,
) -> Result<cpal::Stream> {
    let error_sink = Arc::clone(&shared);
    let err_fn = move |err: cpal::StreamError| {
        if let Ok(mut shared) = error_sink.lock() {
            shared.last_error = Some(describe_stream_error(&err));
        }
    };
    let stream_config: cpal::StreamConfig = config.clone().into();

    macro_rules! capture {
        ($ty:ty) => {{
            let sink = Arc::clone(&shared);
            device
                .build_input_stream(
                    &stream_config,
                    move |data: &[$ty], _| push_samples(data, &sink, channels),
                    err_fn,
                    None,
                )
                .with_context(|| "Eingabestream kann nicht geöffnet werden")
        }};
    }

    match config.sample_format() {
        cpal::SampleFormat::F32 => capture!(f32),
        cpal::SampleFormat::I16 => capture!(i16),
        cpal::SampleFormat::I32 => capture!(i32),
        cpal::SampleFormat::U16 => capture!(u16),
        cpal::SampleFormat::I8 => capture!(i8),
        cpal::SampleFormat::U8 => capture!(u8),
        other => bail!("nicht unterstütztes Sample-Format des Geräts: {other:?}"),
    }
}

fn push_samples<T>(data: &[T], shared: &Arc<Mutex<Shared>>, channels: usize)
where
    T: Sample + SizedSample,
    f32: FromSample<T>,
{
    let Ok(mut shared) = shared.lock() else {
        return;
    };
    for frame in data.chunks(channels.max(1)) {
        if shared.samples.len() >= shared.limit {
            if shared.last_error.is_none() {
                shared.last_error = Some(format!(
                    "Aufnahme nach {} Minuten angehalten — weitere Sprache wird nicht mehr aufgenommen.",
                    MAX_SECONDS / 60
                ));
            }
            return;
        }
        let sum: f32 = frame.iter().map(|&s| f32::from_sample(s)).sum();
        let value = sum / frame.len() as f32;
        // A dead or muted interface can deliver NaN/Inf; the model must never see them.
        shared
            .samples
            .push(if value.is_finite() { value } else { 0.0 });
    }
}

fn describe_stream_error(error: &cpal::StreamError) -> String {
    match error {
        cpal::StreamError::DeviceNotAvailable => {
            "Das Mikrofon ist nicht mehr verfügbar (abgezogen?).".to_string()
        }
        cpal::StreamError::BackendSpecific { err } => format!("Audiofehler: {err}"),
    }
}

/// Maps an RMS level onto the meter's 0.0–1.0 range.
fn meter_from_rms(rms: f32) -> f32 {
    if rms <= 0.0 {
        return 0.0;
    }
    let db = 20.0 * rms.max(1e-7).log10();
    const FLOOR: f32 = -62.0;
    const CEILING: f32 = -2.0;
    ((db - FLOOR) / (CEILING - FLOOR)).clamp(0.0, 1.0)
}

/// Chooses 16 kHz when the device offers it, otherwise the device's own default
/// format so the caller resamples afterwards.
fn pick_config(device: &cpal::Device) -> Result<cpal::SupportedStreamConfig> {
    // Prefer a 16 kHz input — that is what the recogniser wants and avoids a
    // resampling pass entirely.
    if let Ok(supported) = device.supported_input_configs() {
        for range in supported {
            if range.min_sample_rate().0 <= TARGET_RATE && range.max_sample_rate().0 >= TARGET_RATE
            {
                if let Some(config) = range.try_with_sample_rate(cpal::SampleRate(TARGET_RATE)) {
                    return Ok(config);
                }
            }
        }
    }

    device
        .default_input_config()
        .context("das Gerät meldet kein nutzbares Format")
}

/// Writes mono samples as a 16-bit WAV file at the given rate.
pub fn write_wav(samples: &[f32], sample_rate: u32, path: &Path) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)?;
    for &sample in samples {
        let clamped = sample.clamp(-1.0, 1.0);
        writer.write_sample((clamped * i16::MAX as f32) as i16)?;
    }
    writer.finalize()?;
    Ok(())
}

/// Windowed-sinc resampling to a new sample rate.
///
/// Downsampling applies a low-pass at the destination Nyquist, which is what
/// keeps aliasing out of the 16 kHz result. The kernel is a Hann-windowed sinc
/// and the taps are normalised so the DC gain stays flat.
pub fn resample(samples: &[f32], from: u32, to: u32) -> Vec<f32> {
    if samples.is_empty() || from == 0 || to == 0 || from == to {
        return samples.to_vec();
    }

    let step = from as f64 / to as f64; // source samples per output sample
    let out_len = ((samples.len() as f64) / step).round() as usize;
    if out_len == 0 {
        return Vec::new();
    }

    // The low-pass cutoff, relative to the source Nyquist, when decimating.
    let cutoff = (to as f64 / from as f64).min(1.0);

    const TAPS: usize = 64;
    let half = (TAPS / 2) as isize;

    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let center = i as f64 * step;
        let mut acc = 0.0f64;
        let mut weight = 0.0f64;
        for tap in 0..TAPS {
            let offset = tap as isize - half;
            let index = center as isize + offset;
            if index < 0 || index >= samples.len() as isize {
                continue;
            }
            let x = center - index as f64;
            let w =
                0.5 - 0.5 * ((2.0 * std::f64::consts::PI * tap as f64) / (TAPS - 1) as f64).cos();
            let kernel = sinc(x * cutoff) * cutoff * w;
            acc += samples[index as usize] as f64 * kernel;
            weight += kernel;
        }
        out.push(
            (if weight.abs() > 1e-12 {
                acc / weight
            } else {
                acc
            }) as f32,
        );
    }
    out
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_passthrough_keeps_everything() {
        let input: Vec<f32> = (0..1600).map(|i| (i as f32 / 100.0).sin()).collect();
        let output = resample(&input, TARGET_RATE, TARGET_RATE);
        assert_eq!(input.len(), output.len());
        for (a, b) in input.iter().zip(output.iter()) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    #[test]
    fn resample_empty_is_empty() {
        assert!(resample(&[], 44_100, TARGET_RATE).is_empty());
    }

    #[test]
    fn resample_to_known_length() {
        // 32000 samples at 32 kHz -> 16000 samples at 16 kHz.
        let input = vec![0.5f32; 32_000];
        let output = resample(&input, 32_000, TARGET_RATE);
        assert_eq!(output.len(), 16_000);
    }

    #[test]
    fn resample_preserves_dc_level() {
        // A constant signal must come out at the same level (no gain drift).
        let input = vec![0.25f32; 48_000];
        let output = resample(&input, 48_000, TARGET_RATE);
        assert!(!output.is_empty());
        for sample in output {
            assert!((sample - 0.25).abs() < 0.02, "drift: {sample}");
        }
    }

    #[test]
    fn resample_upsamples_by_two() {
        let input = vec![1.0f32, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0];
        let output = resample(&input, 8_000, 16_000);
        // Doubling the rate roughly doubles the sample count.
        assert!(output.len() >= input.len() * 2 - 4 && output.len() <= input.len() * 2 + 4);
    }

    #[test]
    fn meter_silence_is_zero() {
        assert_eq!(meter_from_rms(0.0), 0.0);
    }

    #[test]
    fn meter_loud_signal_is_positive() {
        assert!(meter_from_rms(0.5) > 0.0);
    }

    #[test]
    fn meter_is_clamped_to_one() {
        assert_eq!(meter_from_rms(1.0), 1.0);
    }

    #[test]
    fn write_and_read_wav_round_trip() {
        let path = std::env::temp_dir().join("dictaflow-audio-test.wav");
        let samples = vec![0.0f32, 0.5, -0.5, 1.0, -1.0];
        write_wav(&samples, TARGET_RATE, &path).unwrap();
        let mut reader = hound::WavReader::open(&path).unwrap();
        let spec = reader.spec();
        assert_eq!(spec.sample_rate, TARGET_RATE);
        assert_eq!(spec.channels, 1);
        let decoded: Vec<i16> = reader.samples::<i16>().map(|s| s.unwrap()).collect();
        assert_eq!(decoded.len(), samples.len());
        let _ = std::fs::remove_file(&path);
    }
}
