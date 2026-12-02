//! Host-side SD card discovery and image writing.

use std::{
    io,
    path::{Path, PathBuf},
};

#[cfg(target_os = "macos")]
mod macos;

/// A whole SD card as reported by the host at the time of discovery.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SdCard {
    pub device_path: PathBuf,
    pub media_name: Option<String>,
    pub size_bytes: u64,
    pub writable: bool,
    #[cfg(target_os = "macos")]
    registry_id: u64,
    #[cfg(target_os = "macos")]
    block_size: u64,
}

impl SdCard {
    /// macOS I/O Registry identity of this media attachment.
    #[cfg(all(target_os = "macos", feature = "tui"))]
    pub(crate) fn registry_id(&self) -> u64 {
        self.registry_id
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteProgress {
    Preparing,
    Decompressing { bytes: u64 },
    Unmounting,
    Writing { bytes: u64, total: u64 },
    Flushing,
    Verifying { bytes: u64, total: u64 },
}

/// Whether this filename has a supported disk image extension.
pub fn is_image_path(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "img") || is_compressed_image(path)
}

fn is_compressed_image(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "zst")
        && Path::new(path.file_stem().unwrap_or_default())
            .extension()
            .is_some_and(|ext| ext == "img")
}

/// Overwrites the selected card with a raw `.img` or compressed `.img.zst`
/// and verifies the written bytes by reading them back from the device.
///
/// The caller must obtain confirmation before calling this destructive operation.
/// The process needs permission to open the raw device for reading and writing.
pub fn write_image(
    image: &Path,
    card: &SdCard,
    progress: impl FnMut(WriteProgress),
) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    return macos::write_image(image, card, progress);

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (image, card, progress);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "SD card writing is currently supported on macOS",
        ))
    }
}

/// Lists attached SD cards without unmounting or modifying them.
///
/// On macOS, USB readers must expose an SD-specific media name to be detected.
/// Returns [`io::ErrorKind::Unsupported`] on hosts without a discovery backend.
pub fn detect_sd_cards() -> io::Result<Vec<SdCard>> {
    #[cfg(target_os = "macos")]
    return macos::detect_sd_cards();

    #[cfg(not(target_os = "macos"))]
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "SD card discovery is currently supported on macOS",
    ))
}
