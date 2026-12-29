pub mod icons;
pub mod process;
pub mod registry;
pub mod shell;
pub mod storage;

use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

pub type Handle = *mut c_void;

const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;

#[repr(C)]
pub struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

impl Guid {
    pub const fn new(data1: u32, data2: u16, data3: u16, data4: u64) -> Self {
        Self {
            data1,
            data2,
            data3,
            data4: data4.to_be_bytes(),
        }
    }
}

pub fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain([0]).collect()
}

pub fn from_wide(units: &[u16]) -> OsString {
    let end = units
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(units.len());
    OsString::from_wide(&units[..end])
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    fn ExpandEnvironmentStringsW(source: *const u16, target: *mut u16, size: u32) -> u32;
    fn GetCurrentThread() -> Handle;
    fn SetThreadPriority(thread: Handle, priority: i32) -> i32;
    pub fn GetDriveTypeW(root: *const u16) -> u32;
}

/// Lowers the calling background worker's scheduling priority so UI/DWM stay silky-smooth.
pub fn set_current_thread_below_normal() {
    // GetCurrentThread returns a pseudo-handle that must not be closed.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

/// Reserves two logical threads for the UI/DWM compositor while keeping parallel scans fast.
pub fn scan_worker_budget(item_count: usize) -> usize {
    let available = std::thread::available_parallelism()
        .map_or(4, |n| n.get().saturating_sub(2))
        .clamp(2, 6);
    available.min(item_count.max(1))
}

/// Lock-free snapshot of a running background scan, polled by the UI without blocking.
#[derive(Clone, Debug, Default)]
pub struct ScanProgressSnapshot {
    pub done_mask: u32,
    pub active_mask: u32,
    pub items_found: usize,
    pub bytes_found: u64,
    pub detail: Option<String>,
}

/// Shared real-time scan progress tracker updated by background workers.
#[derive(Default)]
pub struct ScanProgress {
    done_mask: AtomicU32,
    active_mask: AtomicU32,
    items_found: AtomicUsize,
    bytes_found: AtomicU64,
    detail: Mutex<String>,
}

impl ScanProgress {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mark_active(&self, stage: usize) {
        if stage < 32 {
            let bit = 1_u32 << stage;
            if self.done_mask.load(Ordering::Acquire) & bit == 0 {
                self.active_mask.fetch_or(bit, Ordering::Release);
            }
        }
    }

    pub fn mark_done(&self, stage: usize) {
        if stage < 32 {
            let bit = 1_u32 << stage;
            self.active_mask.fetch_and(!bit, Ordering::Release);
            self.done_mask.fetch_or(bit, Ordering::Release);
        }
    }

    pub fn record_item(&self, bytes: u64) {
        self.items_found.fetch_add(1, Ordering::Relaxed);
        self.bytes_found.fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn add_bytes(&self, bytes: u64) {
        self.bytes_found.fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn set_detail(&self, text: &str) {
        if let Ok(mut guard) = self.detail.try_lock() {
            guard.clear();
            guard.push_str(text);
        }
    }

    pub fn snapshot(&self) -> ScanProgressSnapshot {
        let detail = self
            .detail
            .try_lock()
            .ok()
            .filter(|s| !s.is_empty())
            .map(|s| s.clone());
        ScanProgressSnapshot {
            done_mask: self.done_mask.load(Ordering::Acquire),
            active_mask: self.active_mask.load(Ordering::Acquire),
            items_found: self.items_found.load(Ordering::Relaxed),
            bytes_found: self.bytes_found.load(Ordering::Relaxed),
            detail,
        }
    }
}

pub fn system_directory() -> io::Result<PathBuf> {
    let mut buffer = vec![0; 32768];
    // The writable buffer includes space for the terminator.
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) };
    if length == 0 || length as usize >= buffer.len() {
        return Err(io::Error::last_os_error());
    }
    Ok(PathBuf::from(from_wide(&buffer)))
}

pub fn expand_environment(value: &OsStr) -> io::Result<OsString> {
    let source = wide(value);
    // A null destination with size zero queries the required UTF-16 length.
    let needed = unsafe { ExpandEnvironmentStringsW(source.as_ptr(), std::ptr::null_mut(), 0) };
    if needed == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0; needed as usize];
    let written =
        unsafe { ExpandEnvironmentStringsW(source.as_ptr(), buffer.as_mut_ptr(), needed) };
    if written == 0 || written > needed {
        return Err(io::Error::last_os_error());
    }
    Ok(from_wide(&buffer))
}

#[cfg(test)]
mod tests {
    use super::{ScanProgress, scan_worker_budget};

    #[test]
    fn scan_progress_tracks_stages_and_bytes_without_blocking() {
        let progress = ScanProgress::new();
        progress.mark_active(0);
        progress.set_detail("Checking System Temp");
        progress.record_item(1024);
        progress.mark_done(0);
        progress.mark_active(2);
        progress.add_bytes(2048);

        let snap = progress.snapshot();
        assert_eq!(snap.done_mask, 1 << 0);
        assert_eq!(snap.active_mask, 1 << 2);
        assert_eq!(snap.items_found, 1);
        assert_eq!(snap.bytes_found, 3072);
        assert_eq!(snap.detail.as_deref(), Some("Checking System Temp"));
        assert!((1..=6).contains(&scan_worker_budget(100)));
        assert_eq!(scan_worker_budget(1), 1);
    }
}
