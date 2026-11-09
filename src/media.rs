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
