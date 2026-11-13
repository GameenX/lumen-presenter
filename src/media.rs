//! Plug-in points for engines that need outside SDKs.
//!
//! This build ships without FFmpeg, NDI, MIDI and DMX/Art-Net backends so it
//! runs on any computer without extra installs. Each one is a small trait with
//! a placeholder implementation that reports itself as unavailable; a real
//! backend only has to implement the trait.

use thiserror::Error;

#[derive(Debug, Error, Clone)]
pub enum MediaError {
    #[error("{0} is not included in this version")]
    BackendUnavailable(&'static str),
}

/// A decoded video frame in RGBA8, ready for GPU upload.
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub pts_secs: f64,
    pub rgba: Vec<u8>,
}

/// Hardware-accelerated decoder (FFmpeg: NVDEC / VideoToolbox / QuickSync).
pub trait VideoDecoder: Send {
    fn duration_secs(&self) -> f64;
    /// Return the frame due at `clock_secs` (audio clock is the master for A/V sync).
    fn frame_at(&mut self, clock_secs: f64) -> Result<Option<&VideoFrame>, MediaError>;
}

pub fn open_video(_path: &str) -> Result<Box<dyn VideoDecoder>, MediaError> {
    Err(MediaError::BackendUnavailable("Video decoding (FFmpeg)"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Integration {
    Ndi,
    Midi,
    ArtNet,
    CaptureCard,
}

impl Integration {
    pub const ALL: [Integration; 4] = [
        Integration::Ndi,
        Integration::Midi,
        Integration::ArtNet,
        Integration::CaptureCard,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Integration::Ndi => "NDI output stream",
            Integration::Midi => "MIDI control",
            Integration::ArtNet => "DMX / Art-Net lighting",
            Integration::CaptureCard => "Capture card input",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Integration::Ndi => "Set a screen's output to NDI in Screens > Configure Screens.",
            Integration::Midi => "Trigger slides and clears from a MIDI controller.",
            Integration::ArtNet => "Fire lighting cues when slides go live.",
            Integration::CaptureCard => "Use a camera or capture card as a background.",
        }
    }
    pub fn status(self) -> Result<(), MediaError> {
        match self {
            Integration::Ndi if crate::ndi::runtime().is_ok() => Ok(()),
            Integration::Ndi => Err(MediaError::BackendUnavailable("NDI Runtime")),
            _ => Err(MediaError::BackendUnavailable(self.label())),
        }
    }
}

// ---------------------------------------------------------------------------
// Video playback (Windows Media Foundation)
// ---------------------------------------------------------------------------

/// True when this build can play video files.
pub fn video_supported() -> bool {
    cfg!(windows)
}

/// What a running video player shares with the painter.
#[derive(Default)]
struct PlayerSlot {
    /// Newest decoded frame not yet taken by the painter.
    frame: Option<VideoFrame>,
    /// Last time something asked for this video; the player stops when nobody does.
    last_seen: Option<std::time::Instant>,
    error: Option<String>,
}

type Slot = std::sync::Arc<std::sync::Mutex<PlayerSlot>>;

fn players() -> &'static std::sync::Mutex<std::collections::HashMap<String, Slot>> {
    static P: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Slot>>> = std::sync::OnceLock::new();
    P.get_or_init(Default::default)
}

/// Video state seen by the painter.
pub enum VideoPoll {
    /// A new frame is ready to upload.
    Frame(VideoFrame),
    /// Playing; the last frame uploaded is still current (or the first is on its way).
    Playing,
    Failed(String),
}

/// Asks for the current frame of a looping, muted video. Starts a decoder thread
/// on first use; the thread stops a few seconds after the video stops being drawn.
/// `wake` is called whenever a new frame is ready.
pub fn poll_video(path: &str, wake: impl Fn() + Send + 'static) -> VideoPoll {
    let slot = {
        let Ok(mut map) = players().lock() else { return VideoPoll::Failed("video player unavailable".into()) };
        match map.get(path) {
            Some(s) => s.clone(),
            None => {
                let s: Slot = Default::default();
                s.lock().map(|mut st| st.last_seen = Some(std::time::Instant::now())).ok();
                map.insert(path.to_owned(), s.clone());
                let (p, s2) = (path.to_owned(), s.clone());
                std::thread::Builder::new()
                    .name("video".into())
                    .spawn(move || {
                        if let Err(e) = play_loop(&p, &s2, &wake) {
                            if let Ok(mut st) = s2.lock() {
                                st.error = Some(e);
                            }
                            wake();
                            // Keep the failed slot a while so it is not retried every frame.
                            std::thread::sleep(std::time::Duration::from_secs(10));
                        }
                        if let Ok(mut map) = players().lock() {
                            if map.get(&p).is_some_and(|x| std::sync::Arc::ptr_eq(x, &s2)) {
                                map.remove(&p);
                            }
                        }
                    })
                    .ok();
                s
            }
        }
    };
    let Ok(mut st) = slot.lock() else { return VideoPoll::Playing };
    st.last_seen = Some(std::time::Instant::now());
    if let Some(e) = &st.error {
        return VideoPoll::Failed(e.clone());
    }
    match st.frame.take() {
        Some(f) => VideoPoll::Frame(f),
        None => VideoPoll::Playing,
    }
}

#[cfg(all(test, windows))]
mod tests {
    /// Decodes a real file when one is given in LUMEN_TEST_VIDEO.
    #[test]
    fn decodes_a_video_frame() {
        let Ok(path) = std::env::var("LUMEN_TEST_VIDEO") else { return };
        let t = std::time::Instant::now();
        loop {
            match super::poll_video(&path, || {}) {
                super::VideoPoll::Frame(f) => {
                    eprintln!("frame {}x{} at {:.2}s, center pixel {:?}", f.width, f.height, f.pts_secs, &f.rgba[((f.height / 2 * f.width + f.width / 2) * 4) as usize..][..4]);
                    assert_eq!(f.rgba.len(), (f.width * f.height * 4) as usize);
                    if let Ok(out) = std::env::var("LUMEN_TEST_PNG") {
                        image::RgbaImage::from_raw(f.width, f.height, f.rgba).unwrap().save(out).unwrap();
                    }
                    return;
                }
                super::VideoPoll::Failed(e) => panic!("{e}"),
                super::VideoPoll::Playing => {}
            }
            assert!(t.elapsed().as_secs() < 15, "no frame decoded");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

#[cfg(not(windows))]
fn play_loop(_path: &str, _slot: &Slot, _wake: &dyn Fn()) -> Result<(), String> {
    Err("Video playback is not included in this version".into())
}

#[cfg(windows)]
fn play_loop(path: &str, slot: &Slot, wake: &dyn Fn()) -> Result<(), String> {
    use std::time::{Duration, Instant};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::core::{GUID, HSTRING};

    let err = |what: &str, e: windows::core::Error| format!("{what}: {}", e.message());
    // Media Foundation would also stream web addresses (http://, rtsp://…);
    // videos here are always files, so never let a stored path become a download.
    if path.contains("://") {
        return Err("cannot open video: web addresses are not supported".into());
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| err("Media Foundation", e))?;
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 2).map_err(|e| err("attributes", e))?;
        let attrs = attrs.ok_or("attributes")?;
        // Let Media Foundation convert any codec output to RGB32 (hardware decoding when available).
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1).ok();
        attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1).ok();
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &attrs).map_err(|e| err("cannot open video", e))?;
        let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).ok();
        reader.SetStreamSelection(video, true).map_err(|e| err("no video stream", e))?;
        let mt = MFCreateMediaType().map_err(|e| err("media type", e))?;
        mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| err("media type", e))?;
        mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(|e| err("media type", e))?;
        reader.SetCurrentMediaType(video, None, &mt).map_err(|e| err("unsupported video format", e))?;
        let cur = reader.GetCurrentMediaType(video).map_err(|e| err("media type", e))?;
        let size = cur.GetUINT64(&MF_MT_FRAME_SIZE).map_err(|e| err("frame size", e))?;
        let (w, h) = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
        if w == 0 || h == 0 {
            return Err("empty video".into());
        }
        // Negative default stride = rows stored bottom-up.
        let default_stride = cur.GetUINT32(&MF_MT_DEFAULT_STRIDE).ok().map(|s| s as i32);
        let flip = default_stride.is_some_and(|s| s < 0);
        let known_stride = default_stride.map(|s| s.unsigned_abs() as usize).filter(|s| *s >= w * 4);

        let mut start = Instant::now();
        let mut first_ts: Option<i64> = None;
        let mut frames_this_pass = 0u32;
        loop {
            if slot.lock().map(|s| s.last_seen.is_some_and(|t| t.elapsed() > Duration::from_secs(3))).unwrap_or(true) {
                return Ok(());
            }
            let mut flags = 0u32;
            let mut ts = 0i64;
            let mut sample: Option<IMFSample> = None;
            reader.ReadSample(video, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample)).map_err(|e| err("decoding", e))?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                if frames_this_pass == 0 {
                    return Err("the video has no frames".into());
                }
                // Loop from the start.
                reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(0i64)).map_err(|e| err("seek", e))?;
                start = Instant::now();
                first_ts = None;
                frames_this_pass = 0;
                continue;
            }
            let Some(sample) = sample else { continue };
            frames_this_pass += 1;
            let base = *first_ts.get_or_insert(ts);
            let due = Duration::from_nanos(((ts - base).max(0) as u64) * 100);
            let now = start.elapsed();
            if due > now {
                std::thread::sleep(due - now);
            } else if now - due > Duration::from_millis(250) {
                // Far behind (e.g. the computer was busy): catch up instead of rushing.
                start = Instant::now() - due;
            }
            let Ok(buf) = sample.ConvertToContiguousBuffer() else { continue };
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut len = 0u32;
            if buf.Lock(&mut ptr, None, Some(&mut len)).is_err() || ptr.is_null() {
                continue;
            }
            let data = std::slice::from_raw_parts(ptr, len as usize);
            let stride = known_stride.unwrap_or((len as usize / h).max(w * 4));
            let mut rgba = vec![0u8; w * h * 4];
            for y in 0..h {
                let sy = if flip { h - 1 - y } else { y };
                let Some(row) = data.get(sy * stride..sy * stride + w * 4) else { break };
                let out = &mut rgba[y * w * 4..(y + 1) * w * 4];
                for (o, i) in out.chunks_exact_mut(4).zip(row.chunks_exact(4)) {
                    // BGRX → RGBA
                    o[0] = i[2];
                    o[1] = i[1];
                    o[2] = i[0];
                    o[3] = 255;
                }
            }
            let _ = buf.Unlock();
            if let Ok(mut st) = slot.lock() {
                st.frame = Some(VideoFrame { width: w as u32, height: h as u32, pts_secs: ts as f64 / 1e7, rgba });
            }
            wake();
        }
    }
}
