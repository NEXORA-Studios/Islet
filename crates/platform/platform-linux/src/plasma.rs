//! KDE Plasma wallpaper bridge: shared-memory frame publisher.
//!
//! A headless Rust renderer writes RGBA frames into a memory-mapped file; the Plasma
//! wallpaper plugin (`packaging/kde-plasma-wallpaper-plugin`) maps the same file and paints
//! the latest frame behind the desktop icons.
//!
//! File layout (little-endian):
//! - 0..4    magic  `ISLT` (0x49534C54)
//! - 4..8    version (1)
//! - 8..12   width in pixels
//! - 12..16  height in pixels
//! - 16..20  stride in bytes (width * 4)
//! - 20..24  pixel format (0 = RGBA8)
//! - 24..32  frame sequence (u64, incremented after each frame is written)
//! - 32..40  timestamp in nanoseconds since Unix epoch (u64)
//! - 40..64  reserved (zero)
//! - 64..    RGBA8 pixels, top-left origin, tightly packed.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use memmap2::{MmapMut, MmapOptions};

pub const FRAME_MAGIC: u32 = 0x4953_4C54; // "ISLT"
pub const FRAME_VERSION: u32 = 1;
pub const FRAME_HEADER_BYTES: usize = 64;
pub const PIXEL_FORMAT_RGBA8: u32 = 0;

/// Default frame file path under the runtime directory.
pub fn default_frame_path() -> PathBuf {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    runtime.join("islet").join("frame.rgba")
}

fn now_ns() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

fn write_u32(buf: &mut [u8], offset: usize, value: u32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_u64(buf: &mut [u8], offset: usize, value: u64) {
    buf[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

pub fn read_header(header: &[u8]) -> Result<FrameHeader, String> {
    if header.len() < FRAME_HEADER_BYTES {
        return Err("header too short".into());
    }
    let u32_at = |off: usize| u32::from_le_bytes(header[off..off + 4].try_into().expect("4 bytes"));
    let u64_at = |off: usize| u64::from_le_bytes(header[off..off + 8].try_into().expect("8 bytes"));
    let magic = u32_at(0);
    if magic != FRAME_MAGIC {
        return Err(format!("bad magic: 0x{magic:08x}"));
    }
    Ok(FrameHeader {
        version: u32_at(4),
        width: u32_at(8),
        height: u32_at(12),
        stride: u32_at(16),
        format: u32_at(20),
        sequence: u64_at(24),
        timestamp_ns: u64_at(32),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameHeader {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub format: u32,
    pub sequence: u64,
    pub timestamp_ns: u64,
}

/// Writer side of the Plasma bridge shared-memory frame file.
pub struct FramePublisher {
    path: PathBuf,
    _file: File,
    mmap: MmapMut,
    width: u32,
    height: u32,
    stride: u32,
    sequence: u64,
}

impl FramePublisher {
    /// Create or overwrite the frame file for `width x height` RGBA8 frames.
    pub fn create(path: &Path, width: u32, height: u32) -> io::Result<Self> {
        let width = width.max(1);
        let height = height.max(1);
        let stride = width * 4;
        let total = FRAME_HEADER_BYTES + stride as usize * height as usize;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;
        file.set_len(total as u64)?;
        let mut mmap = unsafe { MmapOptions::new().map_mut(&file)? };
        let header = &mut mmap[..FRAME_HEADER_BYTES];
        header.fill(0);
        write_u32(header, 0, FRAME_MAGIC);
        write_u32(header, 4, FRAME_VERSION);
        write_u32(header, 8, width);
        write_u32(header, 12, height);
        write_u32(header, 16, stride);
        write_u32(header, 20, PIXEL_FORMAT_RGBA8);
        write_u64(header, 24, 0);
        write_u64(header, 32, now_ns());
        Ok(Self {
            path: path.to_path_buf(),
            _file: file,
            mmap,
            width,
            height,
            stride,
            sequence: 0,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn next_sequence(&self) -> u64 {
        self.sequence + 1
    }

    /// Copy one tightly packed RGBA8 frame and bump the sequence number.
    pub fn publish(&mut self, pixels: &[u8]) -> io::Result<u64> {
        let expected = self.stride as usize * self.height as usize;
        if pixels.len() != expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "frame size mismatch: expected {expected} bytes, got {}",
                    pixels.len()
                ),
            ));
        }
        self.sequence += 1;
        // Write pixel data first, then publish the new sequence number.
        self.mmap[FRAME_HEADER_BYTES..FRAME_HEADER_BYTES + expected].copy_from_slice(pixels);
        let timestamp = now_ns();
        write_u64(&mut self.mmap, 24, self.sequence);
        write_u64(&mut self.mmap, 32, timestamp);
        Ok(self.sequence)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_file() -> PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        std::env::temp_dir().join(format!(
            "islet-frame-test-{}-{}.rgba",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn publisher_writes_header_and_frames() {
        let path = temp_file();
        let mut pub_ = FramePublisher::create(&path, 4, 2).unwrap();
        assert_eq!(pub_.width(), 4);
        assert_eq!(pub_.height(), 2);
        let frame = vec![0xABu8; 4 * 2 * 4];
        assert_eq!(pub_.publish(&frame).unwrap(), 1);
        let bytes = fs::read(&path).unwrap();
        assert_eq!(bytes.len(), FRAME_HEADER_BYTES + frame.len());
        let header = read_header(&bytes[..FRAME_HEADER_BYTES]).unwrap();
        assert_eq!(header.version, FRAME_VERSION);
        assert_eq!(header.width, 4);
        assert_eq!(header.height, 2);
        assert_eq!(header.stride, 16);
        assert_eq!(header.format, PIXEL_FORMAT_RGBA8);
        assert_eq!(header.sequence, 1);
        assert!(header.timestamp_ns > 0);
        assert_eq!(&bytes[FRAME_HEADER_BYTES..], frame.as_slice());
        // Second publish updates sequence and payload.
        let frame2 = vec![0x11u8; 4 * 2 * 4];
        assert_eq!(pub_.publish(&frame2).unwrap(), 2);
        let bytes = fs::read(&path).unwrap();
        assert_eq!(read_header(&bytes).unwrap().sequence, 2);
        assert_eq!(&bytes[FRAME_HEADER_BYTES..], frame2.as_slice());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn publisher_rejects_wrong_size() {
        let path = temp_file();
        let mut pub_ = FramePublisher::create(&path, 8, 8).unwrap();
        assert!(pub_.publish(&[0u8; 10]).is_err());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn header_rejects_bad_magic_and_version_is_readable() {
        let mut header = vec![0u8; FRAME_HEADER_BYTES];
        assert!(read_header(&header).is_err());
        write_u32(&mut header, 0, FRAME_MAGIC);
        write_u32(&mut header, 4, 1);
        write_u32(&mut header, 8, 640);
        write_u32(&mut header, 12, 360);
        write_u32(&mut header, 16, 2560);
        let parsed = read_header(&header).unwrap();
        assert_eq!(parsed.width, 640);
        assert_eq!(parsed.height, 360);
        assert_eq!(parsed.stride, 2560);
    }
}
