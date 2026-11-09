//! NDI output.
//!
//! The NDI SDK is not linked at build time: the free NDI Runtime is loaded
//! when first needed (from `NDI_RUNTIME_DIR_V6` / `NDI_RUNTIME_DIR_V5`, the
//! standard install folders, or the system library path). Without it the app
//! still runs and simply reports that NDI is unavailable.
//!
//! Each NDI screen gets its own sender thread. Frames arrive over a small
//! bounded channel; when the sender falls behind, older frames are dropped so
//! the render loop is never blocked.

use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

#[repr(C)]
struct SendCreate {
    p_ndi_name: *const c_char,
    p_groups: *const c_char,
    clock_video: bool,
    clock_audio: bool,
}

#[repr(C)]
struct VideoFrameV2 {
    xres: c_int,
    yres: c_int,
    fourcc: u32,
    frame_rate_n: c_int,
    frame_rate_d: c_int,
    picture_aspect_ratio: f32,
    frame_format_type: c_int,
    timecode: i64,
    p_data: *const u8,
    line_stride_in_bytes: c_int,
    p_metadata: *const c_char,
    timestamp: i64,
}

const fn fourcc(a: u8, b: u8, c: u8, d: u8) -> u32 {
    a as u32 | (b as u32) << 8 | (c as u32) << 16 | (d as u32) << 24
}

/// Pixel layouts we can hand to NDI directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    Bgra,
    Rgba,
}

impl PixelFormat {
    fn fourcc(self) -> u32 {
        match self {
            PixelFormat::Bgra => fourcc(b'B', b'G', b'R', b'A'),
            PixelFormat::Rgba => fourcc(b'R', b'G', b'B', b'A'),
        }
    }
}

const FRAME_FORMAT_PROGRESSIVE: c_int = 1;
const TIMECODE_SYNTHESIZE: i64 = i64::MAX;

type FnInitialize = unsafe extern "C" fn() -> bool;
type FnVersion = unsafe extern "C" fn() -> *const c_char;
type FnSendCreate = unsafe extern "C" fn(*const SendCreate) -> *mut c_void;
type FnSendDestroy = unsafe extern "C" fn(*mut c_void);
type FnSendVideo = unsafe extern "C" fn(*mut c_void, *const VideoFrameV2);
type FnConnections = unsafe extern "C" fn(*mut c_void, u32) -> c_int;

/// The loaded NDI runtime (kept alive for the whole run).
pub struct NdiLib {
    _lib: Library,
    pub version: String,
    pub path: String,
    send_create: FnSendCreate,
    send_destroy: FnSendDestroy,
    send_video: FnSendVideo,
    connections: FnConnections,
}

// The NDI library is thread-safe; the struct only holds plain fn pointers.
unsafe impl Send for NdiLib {}
unsafe impl Sync for NdiLib {}

fn candidates() -> Vec<String> {
    let mut out = Vec::new();
    if cfg!(windows) {
        for var in ["NDI_RUNTIME_DIR_V6", "NDI_RUNTIME_DIR_V5"] {
            if let Ok(dir) = std::env::var(var) {
                out.push(format!("{dir}\\Processing.NDI.Lib.x64.dll"));
            }
        }
        out.push(r"C:\Program Files\NDI\NDI 6 Runtime\v6\Processing.NDI.Lib.x64.dll".into());
        out.push(r"C:\Program Files\NDI\NDI 6 Tools\Runtime\Processing.NDI.Lib.x64.dll".into());
        out.push(r"C:\Program Files\NDI\NDI 5 Runtime\v5\Processing.NDI.Lib.x64.dll".into());
        out.push(r"C:\Program Files\NDI\NDI 5 Tools\Runtime\Processing.NDI.Lib.x64.dll".into());
        out.push("Processing.NDI.Lib.x64.dll".into());
    } else if cfg!(target_os = "macos") {
        for var in ["NDI_RUNTIME_DIR_V6", "NDI_RUNTIME_DIR_V5"] {
            if let Ok(dir) = std::env::var(var) {
                out.push(format!("{dir}/libndi.dylib"));
            }
        }
        out.push("/usr/local/lib/libndi.dylib".into());
        out.push("/Library/NDI SDK for Apple/lib/macOS/libndi.dylib".into());
        out.push("libndi.dylib".into());
    } else {
        for var in ["NDI_RUNTIME_DIR_V6", "NDI_RUNTIME_DIR_V5"] {
            if let Ok(dir) = std::env::var(var) {
                out.push(format!("{dir}/libndi.so"));
            }
        }
        out.push("libndi.so.6".into());
        out.push("libndi.so.5".into());
        out.push("libndi.so".into());
    }
    out
}

fn load() -> Result<Arc<NdiLib>, String> {
    let mut last_err = String::from("not found");
    for path in candidates() {
        // SAFETY: loading the vendor's NDI runtime; its initialisers are trusted.
        let lib = match unsafe { Library::new(&path) } {
            Ok(l) => l,
            Err(e) => {
                last_err = e.to_string();
                continue;
            }
        };
        // SAFETY: symbol names and signatures follow the public NDI SDK headers.
        let loaded = unsafe {
            (|| -> Result<NdiLib, libloading::Error> {
                let initialize = *lib.get::<FnInitialize>(b"NDIlib_initialize\0")?;
                let version = *lib.get::<FnVersion>(b"NDIlib_version\0")?;
                let send_create = *lib.get::<FnSendCreate>(b"NDIlib_send_create\0")?;
                let send_destroy = *lib.get::<FnSendDestroy>(b"NDIlib_send_destroy\0")?;
                let send_video = *lib.get::<FnSendVideo>(b"NDIlib_send_send_video_v2\0")?;
                let connections = *lib.get::<FnConnections>(b"NDIlib_send_get_no_connections\0")?;
                if !initialize() {
                    return Err(libloading::Error::DlOpenUnknown);
                }
                let v = version();
                let version = if v.is_null() { String::from("NDI") } else { CStr::from_ptr(v).to_string_lossy().into_owned() };
                Ok(NdiLib { _lib: lib, version, path: path.clone(), send_create, send_destroy, send_video, connections })
            })()
        };
        match loaded {
            Ok(n) => return Ok(Arc::new(n)),
            Err(e) => last_err = format!("{path}: {e}"),
        }
    }
    Err(format!("NDI Runtime not installed ({last_err})"))
}

/// The NDI runtime, loaded once on first use.
pub fn runtime() -> Result<Arc<NdiLib>, String> {
    static LIB: OnceLock<Result<Arc<NdiLib>, String>> = OnceLock::new();
    LIB.get_or_init(load).clone()
}

/// Frame rate as (numerator, denominator) from a mode label like "1080p29.97".
pub fn mode_rate(mode: &str) -> (i32, i32) {
    let rate = mode.rsplit(['p', 'i']).next().unwrap_or("30");
    match rate {
        "23.98" | "23.976" => (24000, 1001),
        "29.97" => (30000, 1001),
        "59.94" => (60000, 1001),
        other => other.parse::<f32>().map(|r| (r.round().max(1.0) as i32, 1)).unwrap_or((30, 1)),
    }
}

/// One captured frame, tightly packed (`width * 4` bytes per row).
pub struct NdiFrame {
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    pub data: Vec<u8>,
    /// Alpha key: encoding + fade opacity, applied on the sender thread.
    pub alpha: Option<(crate::model::AlphaMode, f32)>,
}

/// The GPU renders premultiplied colour. Scale by `opacity`, then convert to
/// straight alpha if requested. Only the alpha byte (index 3) is special, so
/// this works for BGRA and RGBA alike.
pub fn post_process(data: &mut [u8], mode: crate::model::AlphaMode, opacity: f32) {
    let o = opacity.clamp(0.0, 1.0);
    if o < 1.0 {
        let k = (o * 256.0) as u32;
        for v in data.iter_mut() {
            *v = ((*v as u32 * k) >> 8) as u8;
        }
    }
    if mode == crate::model::AlphaMode::Straight {
        for px in data.chunks_exact_mut(4) {
            let a = px[3] as u32;
            if a == 0 {
                px[0] = 0;
                px[1] = 0;
                px[2] = 0;
            } else if a < 255 {
                for c in &mut px[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
    }
}

/// A running NDI source.
pub struct NdiSender {
    tx: Option<Sender<NdiFrame>>,
    /// Receivers currently connected (updated twice a second).
    pub connections: Arc<AtomicI32>,
    /// Frames handed to NDI so far.
    pub frames_sent: Arc<AtomicU64>,
    pub name: String,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl NdiSender {
    /// Start a source called `name` (shown as "COMPUTER (name)" on receivers).
    pub fn start(name: &str, rate: (i32, i32)) -> Result<Self, String> {
        let lib = runtime()?;
        let (tx, rx) = bounded::<NdiFrame>(2);
        let connections = Arc::new(AtomicI32::new(0));
        let frames_sent = Arc::new(AtomicU64::new(0));
        let c_name = CString::new(name).map_err(|_| "invalid NDI name".to_owned())?;
        let (c2, f2) = (connections.clone(), frames_sent.clone());
        let handle = std::thread::Builder::new()
            .name(format!("ndi:{name}"))
            .spawn(move || sender_thread(lib, c_name, rate, rx, c2, f2))
            .map_err(|e| e.to_string())?;
        Ok(Self { tx: Some(tx), connections, frames_sent, name: name.to_owned(), handle: Some(handle) })
    }

    /// Queue a frame; drops it if the sender is still busy with older ones.
    pub fn push(&self, frame: NdiFrame) {
        if let Some(tx) = &self.tx {
            match tx.try_send(frame) {
                Ok(()) | Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {}
            }
        }
    }
}

impl Drop for NdiSender {
    fn drop(&mut self) {
        self.tx = None; // closes the channel; the thread destroys the source
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn sender_thread(
    lib: Arc<NdiLib>,
    name: CString,
    rate: (i32, i32),
    rx: Receiver<NdiFrame>,
    connections: Arc<AtomicI32>,
    frames_sent: Arc<AtomicU64>,
) {
    let create = SendCreate { p_ndi_name: name.as_ptr(), p_groups: std::ptr::null(), clock_video: true, clock_audio: false };
    // SAFETY: `create` and `name` outlive the call.
    let instance = unsafe { (lib.send_create)(&create) };
    if instance.is_null() {
        return;
    }
    let mut last_poll = Instant::now() - Duration::from_secs(1);
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(mut frame) => {
                if let Some((mode, opacity)) = frame.alpha {
                    post_process(&mut frame.data, mode, opacity);
                }
                let video = VideoFrameV2 {
                    xres: frame.width as c_int,
                    yres: frame.height as c_int,
                    fourcc: frame.format.fourcc(),
                    frame_rate_n: rate.0,
                    frame_rate_d: rate.1,
                    picture_aspect_ratio: frame.width as f32 / frame.height.max(1) as f32,
                    frame_format_type: FRAME_FORMAT_PROGRESSIVE,
                    timecode: TIMECODE_SYNTHESIZE,
                    p_data: frame.data.as_ptr(),
                    line_stride_in_bytes: (frame.width * 4) as c_int,
                    p_metadata: std::ptr::null(),
                    timestamp: 0,
                };
                // SAFETY: the frame buffer stays alive for the duration of this
                // synchronous call (NDI copies or finishes with it before returning).
                unsafe { (lib.send_video)(instance, &video) };
                frames_sent.fetch_add(1, Ordering::Relaxed);
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        }
        if last_poll.elapsed() > Duration::from_millis(500) {
            // SAFETY: valid instance; timeout 0 = do not wait.
            let n = unsafe { (lib.connections)(instance, 0) };
            connections.store(n, Ordering::Relaxed);
            last_poll = Instant::now();
        }
    }
    // SAFETY: instance was created above and is no longer used.
    unsafe { (lib.send_destroy)(instance) };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rates() {
        assert_eq!(mode_rate("1080p29.97"), (30000, 1001));
        assert_eq!(mode_rate("1080p60"), (60, 1));
        assert_eq!(mode_rate("720p59.94"), (60000, 1001));
        assert_eq!(mode_rate("1080p25"), (25, 1));
    }
}
