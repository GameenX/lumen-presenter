//! Module B (audio half) — low-latency audio playback.
//!
//! A dedicated audio thread owns the `cpal` output stream. Files are decoded
//! with `symphonia` on that thread (never on the UI thread), pre-buffered as
//! interleaved `f32` at the device rate, and played by the real-time callback,
//! which only reads atomics and the shared buffer — it never allocates or locks.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot_free::Status;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("no audio output device found")]
    NoDevice,
    #[error("audio device error: {0}")]
    Device(String),
    #[error("cannot read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("cannot decode file: {0}")]
    Decode(String),
}

pub enum AudioCmd {
    Play { path: PathBuf, title: String },
    Pause,
    Resume,
    Stop,
    Shutdown,
}

/// Lock-free values shared with the real-time callback.
pub struct Shared {
    pub playing: AtomicBool,
    pub pos_frames: AtomicUsize,
    pub total_frames: AtomicUsize,
    pub rate: AtomicU32,
    volume_bits: AtomicU32,
    /// Peak level (left, right) of the last callback block, as f32 bits.
    peak_bits: [AtomicU32; 2],
}

impl Shared {
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }
    pub fn set_volume(&self, v: f32) {
        self.volume_bits
            .store(v.clamp(0.0, 1.5).to_bits(), Ordering::Relaxed);
    }
    /// Peak levels 0..1 of the most recent audio block (for meters).
    pub fn peaks(&self) -> [f32; 2] {
        [
            f32::from_bits(self.peak_bits[0].load(Ordering::Relaxed)),
            f32::from_bits(self.peak_bits[1].load(Ordering::Relaxed)),
        ]
    }
    pub fn position_secs(&self) -> f32 {
        let rate = self.rate.load(Ordering::Relaxed).max(1);
        self.pos_frames.load(Ordering::Relaxed) as f32 / rate as f32
    }
    pub fn duration_secs(&self) -> f32 {
        let rate = self.rate.load(Ordering::Relaxed).max(1);
        self.total_frames.load(Ordering::Relaxed) as f32 / rate as f32
    }
}

/// Small mutex-protected status for non-real-time info (title, errors).
mod parking_lot_free {
    #[derive(Default, Clone)]
    pub struct Status {
        pub title: String,
        pub loading: bool,
        pub error: Option<String>,
    }
}

pub struct AudioEngine {
    tx: Sender<AudioCmd>,
    pub shared: Arc<Shared>,
    status: Arc<std::sync::Mutex<Status>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl AudioEngine {
    pub fn start() -> Self {
        let (tx, rx) = unbounded();
        let shared = Arc::new(Shared {
            playing: AtomicBool::new(false),
            pos_frames: AtomicUsize::new(0),
            total_frames: AtomicUsize::new(0),
            rate: AtomicU32::new(48_000),
            volume_bits: AtomicU32::new(1.0f32.to_bits()),
            peak_bits: [AtomicU32::new(0), AtomicU32::new(0)],
        });
        let status = Arc::new(std::sync::Mutex::new(Status::default()));
        let (s2, st2) = (shared.clone(), status.clone());
        let handle = std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || audio_thread(rx, s2, st2))
            .ok();
        Self {
            tx,
            shared,
            status,
            handle,
        }
    }

    pub fn send(&self, cmd: AudioCmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn title(&self) -> String {
        self.status
            .lock()
            .map(|s| s.title.clone())
            .unwrap_or_default()
    }
    pub fn loading(&self) -> bool {
        self.status.lock().map(|s| s.loading).unwrap_or(false)
    }
    pub fn error(&self) -> Option<String> {
        self.status.lock().ok().and_then(|s| s.error.clone())
    }

    pub fn shutdown(&mut self) {
        let _ = self.tx.send(AudioCmd::Shutdown);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn audio_thread(
    rx: Receiver<AudioCmd>,
    shared: Arc<Shared>,
    status: Arc<std::sync::Mutex<Status>>,
) {
    // The stream lives (and dies) on this thread: cpal streams are not Send everywhere.
    let mut stream: Option<cpal::Stream> = None;
    let set_status = |f: &dyn Fn(&mut Status)| {
        if let Ok(mut s) = status.lock() {
            f(&mut s);
        }
    };
    while let Ok(cmd) = rx.recv() {
        match cmd {
            AudioCmd::Play { path, title } => {
                shared.playing.store(false, Ordering::SeqCst);
                stream = None;
                set_status(&|s| {
                    s.loading = true;
                    s.error = None;
                    s.title = title.clone();
                });
                match open_and_play(&path, &shared) {
                    Ok(st) => {
                        stream = Some(st);
                        set_status(&|s| s.loading = false);
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        set_status(&|s| {
                            s.loading = false;
                            s.error = Some(msg.clone());
                        });
                    }
                }
            }
            AudioCmd::Pause => shared.playing.store(false, Ordering::SeqCst),
            AudioCmd::Resume => {
                if stream.is_some() {
                    shared.playing.store(true, Ordering::SeqCst)
                }
            }
            AudioCmd::Stop => {
                shared.playing.store(false, Ordering::SeqCst);
                shared.pos_frames.store(0, Ordering::SeqCst);
                shared.total_frames.store(0, Ordering::SeqCst);
                stream = None;
                set_status(&|s| s.title.clear());
            }
            AudioCmd::Shutdown => break,
        }
    }
    drop(stream);
}

/// Decode the whole file into interleaved f32 (pre-buffering).
fn decode_file(path: &PathBuf) -> Result<(Vec<f32>, u32, usize), AudioError> {
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::errors::Error;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::{FormatOptions, TrackType};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;

    let file = Box::new(std::fs::File::open(path)?);
    let mss = MediaSourceStream::new(file, Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| AudioError::Decode(e.to_string()))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| AudioError::Decode("no audio track".into()))?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| AudioError::Decode("unsupported codec".into()))?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| AudioError::Decode(e.to_string()))?;
    let track_id = track.id;

    let mut out = Vec::new();
    let mut tmp: Vec<f32> = Vec::new();
    let mut rate = 0u32;
    let mut channels = 0usize;
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(_) => break,
        };
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                rate = buf.spec().rate();
                channels = buf.spec().channels().count();
                tmp.resize(buf.samples_interleaved(), 0.0);
                buf.copy_to_slice_interleaved(&mut tmp);
                out.extend_from_slice(&tmp);
            }
            Err(Error::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }
    if out.is_empty() || rate == 0 || channels == 0 {
        return Err(AudioError::Decode("file contains no audio".into()));
    }
    Ok((out, rate, channels))
}

/// Linear resample + channel mapping to the device layout.
fn convert(src: &[f32], src_rate: u32, src_ch: usize, dst_rate: u32, dst_ch: usize) -> Vec<f32> {
    let src_frames = src.len() / src_ch;
    let ratio = src_rate as f64 / dst_rate as f64;
    let dst_frames = (src_frames as f64 / ratio).floor() as usize;
    let mut out = Vec::with_capacity(dst_frames * dst_ch);
    for i in 0..dst_frames {
        let pos = i as f64 * ratio;
        let i0 = pos.floor() as usize;
        let i1 = (i0 + 1).min(src_frames - 1);
        let f = (pos - i0 as f64) as f32;
        for c in 0..dst_ch {
            let sc = if src_ch == 1 { 0 } else { c % src_ch };
            let a = src[i0 * src_ch + sc];
            let b = src[i1 * src_ch + sc];
            out.push(a + (b - a) * f);
        }
    }
    out
}

fn open_and_play(path: &PathBuf, shared: &Arc<Shared>) -> Result<cpal::Stream, AudioError> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or(AudioError::NoDevice)?;
    let config = device
        .default_output_config()
        .map_err(|e| AudioError::Device(e.to_string()))?;
    let dst_rate = config.sample_rate() as u32;
    let dst_ch = config.channels() as usize;

    let (pcm, rate, ch) = decode_file(path)?;
    let buffer = Arc::new(convert(&pcm, rate, ch, dst_rate, dst_ch));
    shared.rate.store(dst_rate, Ordering::SeqCst);
    shared
        .total_frames
        .store(buffer.len() / dst_ch.max(1), Ordering::SeqCst);
    shared.pos_frames.store(0, Ordering::SeqCst);

    let fmt = config.sample_format();
    let cfg: cpal::StreamConfig = config.into();
    let stream = match fmt {
        cpal::SampleFormat::F32 => build::<f32>(&device, cfg, buffer, shared.clone(), dst_ch),
        cpal::SampleFormat::I16 => build::<i16>(&device, cfg, buffer, shared.clone(), dst_ch),
        cpal::SampleFormat::U16 => build::<u16>(&device, cfg, buffer, shared.clone(), dst_ch),
        cpal::SampleFormat::I32 => build::<i32>(&device, cfg, buffer, shared.clone(), dst_ch),
        cpal::SampleFormat::F64 => build::<f64>(&device, cfg, buffer, shared.clone(), dst_ch),
        other => {
            return Err(AudioError::Device(format!(
                "unsupported sample format {other}"
            )));
        }
    }?;
    stream
        .play()
        .map_err(|e| AudioError::Device(e.to_string()))?;
    shared.playing.store(true, Ordering::SeqCst);
    Ok(stream)
}

fn build<T>(
    device: &cpal::Device,
    cfg: cpal::StreamConfig,
    buffer: Arc<Vec<f32>>,
    shared: Arc<Shared>,
    ch: usize,
) -> Result<cpal::Stream, AudioError>
where
    T: SizedSample + FromSample<f32>,
{
    let ch = ch.max(1);
    device
        .build_output_stream(
            cfg,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                // Real-time callback: no locks, no allocation.
                let playing = shared.playing.load(Ordering::Relaxed);
                let vol = shared.volume();
                let mut pos = shared.pos_frames.load(Ordering::Relaxed);
                let total = buffer.len() / ch;
                let mut peak = [0.0f32; 2];
                for frame in data.chunks_mut(ch) {
                    if playing && pos < total {
                        for (c, s) in frame.iter_mut().enumerate() {
                            let v = buffer[pos * ch + c] * vol;
                            if c < 2 {
                                peak[c] = peak[c].max(v.abs());
                            }
                            *s = T::from_sample(v);
                        }
                        pos += 1;
                    } else {
                        for s in frame.iter_mut() {
                            *s = T::from_sample(0.0f32);
                        }
                    }
                }
                if pos >= total {
                    shared.playing.store(false, Ordering::Relaxed);
                }
                shared.pos_frames.store(pos, Ordering::Relaxed);
                if ch == 1 {
                    peak[1] = peak[0];
                }
                shared.peak_bits[0].store(peak[0].min(1.0).to_bits(), Ordering::Relaxed);
                shared.peak_bits[1].store(peak[1].min(1.0).to_bits(), Ordering::Relaxed);
            },
            |err| eprintln!("audio stream error: {err}"),
            None,
        )
        .map_err(|e| AudioError::Device(e.to_string()))
}
