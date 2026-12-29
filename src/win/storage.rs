use std::io;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

use super::{
    GetDriveTypeW, Handle, ScanProgress, from_wide, scan_worker_budget,
    set_current_thread_below_normal, wide,
};

const DRIVE_FIXED: u32 = 3;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
const FIND_EX_INFO_BASIC: i32 = 1;
const FIND_EX_SEARCH_NAME_MATCH: i32 = 0;
const FIND_FIRST_EX_LARGE_FETCH: u32 = 2;
const INVALID_HANDLE: isize = -1;
const TOKEN_QUERY: u32 = 0x0008;
const TOKEN_ELEVATION_CLASS: u32 = 20;
const SHERB_NOCONFIRMATION: u32 = 0x0000_0001;
const SHERB_NOSOUND: u32 = 0x0000_0004;
const MAX_LARGE_FILES: usize = 100;

#[repr(C)]
struct FileTime {
    low: u32,
    high: u32,
}

#[repr(C)]
struct FindData {
    attributes: u32,
    creation_time: FileTime,
    last_access_time: FileTime,
    last_write_time: FileTime,
    file_size_high: u32,
    file_size_low: u32,
    reserved0: u32,
    reserved1: u32,
    file_name: [u16; 260],
    alternate_file_name: [u16; 14],
}

#[repr(C)]
struct ShQueryRbInfo {
    cb_size: u32,
    size: i64,
    items: i64,
}

#[repr(C)]
struct TokenElevation {
    token_is_elevated: u32,
}

#[repr(C)]
struct MemoryStatusEx {
    dw_length: u32,
    dw_memory_load: u32,
    ull_total_phys: u64,
    ull_avail_phys: u64,
    ull_total_page_file: u64,
    ull_avail_page_file: u64,
    ull_total_virtual: u64,
    ull_avail_virtual: u64,
    ull_avail_extended_virtual: u64,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDiskFreeSpaceExW(
        directory: *const u16,
        free_bytes_available: *mut u64,
        total_bytes: *mut u64,
        total_free_bytes: *mut u64,
    ) -> i32;
    fn GetVolumeInformationW(
        root: *const u16,
        volume_name: *mut u16,
        volume_name_size: u32,
        serial_number: *mut u32,
        max_component_len: *mut u32,
        flags: *mut u32,
        fs_name: *mut u16,
        fs_name_size: u32,
    ) -> i32;
    fn FindFirstFileExW(
        pattern: *const u16,
        info_level: i32,
        find_data: *mut FindData,
        search_op: i32,
        search_filter: Handle,
        flags: u32,
    ) -> Handle;
    fn FindNextFileW(handle: Handle, find_data: *mut FindData) -> i32;
    fn FindClose(handle: Handle) -> i32;
    fn GetCurrentProcess() -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
    fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    fn GetSystemTimes(
        idle_time: *mut FileTime,
        kernel_time: *mut FileTime,
        user_time: *mut FileTime,
    ) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
    fn GetTokenInformation(
        token: Handle,
        class: u32,
        info: *mut TokenElevation,
        length: u32,
        return_length: *mut u32,
    ) -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHQueryRecycleBinW(root: *const u16, info: *mut ShQueryRbInfo) -> i32;
    fn SHEmptyRecycleBinW(owner: Handle, root: *const u16, flags: u32) -> i32;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DriveInfo {
    pub root: PathBuf,
    pub letter: char,
    pub label: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemTelemetry {
    pub disk_used_ratio: f32,
    pub disk_free_bytes: u64,
    pub memory_load_percent: u8,
    pub memory_used_bytes: u64,
    pub memory_total_bytes: u64,
    pub cpu_load_percent: u8,
}

#[derive(Default)]
pub struct TelemetrySampler {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    initialized: bool,
}

impl TelemetrySampler {
    pub fn sample(&mut self, drives: &[DriveInfo]) -> SystemTelemetry {
        let primary_drive = drives
            .iter()
            .find(|d| d.letter.eq_ignore_ascii_case(&'C'))
            .or_else(|| drives.first());
        let (disk_used_ratio, disk_free_bytes) = primary_drive
            .map(|d| (d.used_ratio(), d.free_bytes))
            .unwrap_or((0.0, 0));

        // MemoryStatusEx requires dw_length to match its exact size before calling Win32.
        let mut mem: MemoryStatusEx = unsafe { std::mem::zeroed() };
        mem.dw_length = std::mem::size_of::<MemoryStatusEx>() as u32;
        let (memory_load_percent, memory_used_bytes, memory_total_bytes) =
            if unsafe { GlobalMemoryStatusEx(&mut mem) } != 0 {
                let total = mem.ull_total_phys;
                let used = total.saturating_sub(mem.ull_avail_phys);
                let load = mem.dw_memory_load.min(100) as u8;
                (load, used, total)
            } else {
                (0, 0, 0)
            };

        let mut idle_ft = FileTime { low: 0, high: 0 };
        let mut kernel_ft = FileTime { low: 0, high: 0 };
        let mut user_ft = FileTime { low: 0, high: 0 };
        // All three output pointers reference initialized stack FileTime values.
        let cpu_load_percent =
            if unsafe { GetSystemTimes(&mut idle_ft, &mut kernel_ft, &mut user_ft) } != 0 {
                let idle = filetime_to_u64(&idle_ft);
                let kernel = filetime_to_u64(&kernel_ft);
                let user = filetime_to_u64(&user_ft);
                let pct = if self.initialized {
                    let idle_delta = idle.saturating_sub(self.prev_idle);
                    let kernel_delta = kernel.saturating_sub(self.prev_kernel);
                    let user_delta = user.saturating_sub(self.prev_user);
                    // On Windows, kernel time includes idle time.
                    let total = kernel_delta.saturating_add(user_delta);
                    if total == 0 {
                        0
                    } else {
                        let busy = total.saturating_sub(idle_delta);
                        ((busy as f64 / total as f64) * 100.0)
                            .round()
                            .clamp(0.0, 100.0) as u8
                    }
                } else {
                    0
                };
                self.prev_idle = idle;
                self.prev_kernel = kernel;
                self.prev_user = user;
                self.initialized = true;
                pct
            } else {
                0
            };

        SystemTelemetry {
            disk_used_ratio,
            disk_free_bytes,
            memory_load_percent,
            memory_used_bytes,
            memory_total_bytes,
            cpu_load_percent,
        }
    }
}

fn filetime_to_u64(ft: &FileTime) -> u64 {
    ((ft.high as u64) << 32) | ft.low as u64
}

impl DriveInfo {
    pub fn used_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.free_bytes)
    }

    pub fn used_ratio(&self) -> f32 {
        if self.total_bytes == 0 {
            0.0
        } else {
            (self.used_bytes() as f64 / self.total_bytes as f64).clamp(0.0, 1.0) as f32
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScannedEntry {
    pub name: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub is_dir: bool,
    pub file_count: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TreeScan {
    pub total_bytes: u64,
    pub entries: Vec<ScannedEntry>,
    pub large_files: Vec<ScannedEntry>,
}

struct FindHandle(Handle);

impl Drop for FindHandle {
    fn drop(&mut self) {
        // Only valid non-INVALID_HANDLE_VALUE handles are stored in FindHandle.
        unsafe { FindClose(self.0) };
    }
}

struct RawHandle(Handle);

impl Drop for RawHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // Closes the owned kernel handle returned by OpenProcessToken.
            unsafe { CloseHandle(self.0) };
        }
    }
}

pub fn fixed_drives() -> Vec<DriveInfo> {
    let mut drives = Vec::new();
    // GetLogicalDrives returns a 26-bit mask for A: through Z: with no pointer inputs.
    let mask = unsafe { GetLogicalDrives() };
    for bit in 0..26_u8 {
        if mask & (1_u32 << bit) == 0 {
            continue;
        }
        let letter = (b'A' + bit) as char;
        let root_str = format!(r"{letter}:\");
        let root_wide = wide(&root_str);
        // root_wide is a NUL-terminated volume root string.
        if unsafe { GetDriveTypeW(root_wide.as_ptr()) } != DRIVE_FIXED {
            continue;
        }
        let mut available = 0_u64;
        let mut total = 0_u64;
        let mut total_free = 0_u64;
        // All output pointers point to valid initialized stack integers.
        let space_ok = unsafe {
            GetDiskFreeSpaceExW(
                root_wide.as_ptr(),
                &mut available,
                &mut total,
                &mut total_free,
            )
        } != 0;
        if !space_ok || total == 0 {
            continue;
        }
        let mut label_buf = [0_u16; 261];
        // Passing null for optional outputs leaves only volume_name written within its size.
        let label_ok = unsafe {
            GetVolumeInformationW(
                root_wide.as_ptr(),
                label_buf.as_mut_ptr(),
                label_buf.len() as u32,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                0,
            )
        } != 0;
        let label = if label_ok {
            from_wide(&label_buf).to_string_lossy().into_owned()
        } else {
            String::new()
        };
        drives.push(DriveInfo {
            root: PathBuf::from(root_str),
            letter,
            label,
            total_bytes: total,
            free_bytes: total_free,
        });
    }
    drives
}

pub fn is_elevated() -> bool {
    let mut token = null_mut();
    // GetCurrentProcess returns a pseudo-handle that must not be closed.
    let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } != 0;
    if !opened || token.is_null() {
        return false;
    }
    let token = RawHandle(token);
    let mut elevation = TokenElevation {
        token_is_elevated: 0,
    };
    let mut returned = 0_u32;
    let size = std::mem::size_of::<TokenElevation>() as u32;
    // elevation matches TokenElevation size for TOKEN_ELEVATION_CLASS.
    let ok = unsafe {
        GetTokenInformation(
            token.0,
            TOKEN_ELEVATION_CLASS,
            &mut elevation,
            size,
            &mut returned,
        )
    } != 0;
    ok && elevation.token_is_elevated != 0
}

pub fn recycle_bin_stats() -> (u64, u64) {
    let mut info = ShQueryRbInfo {
        cb_size: std::mem::size_of::<ShQueryRbInfo>() as u32,
        size: 0,
        items: 0,
    };
    // Passing null queries the Recycle Bin across all drives.
    let hr = unsafe { SHQueryRecycleBinW(null(), &mut info) };
    if hr < 0 {
        return (0, 0);
    }
    (info.size.max(0) as u64, info.items.max(0) as u64)
}

pub fn empty_recycle_bin(owner: Handle) -> io::Result<()> {
    // Passing null empties all Recycle Bins without shell confirmation or sound.
    let hr = unsafe { SHEmptyRecycleBinW(owner, null(), SHERB_NOCONFIRMATION | SHERB_NOSOUND) };
    // E_UNEXPECTED (0x8000FFFF) is returned by Windows when the Recycle Bin is already empty.
    if hr >= 0 || hr as u32 == 0x8000_FFFF {
        return Ok(());
    }
    let code = hr as u32;
    let win32 = if code & 0xffff_0000 == 0x8007_0000 {
        code & 0xffff
    } else {
        code
    };
    Err(io::Error::from_raw_os_error(win32 as i32))
}

fn search_pattern(dir: &Path) -> Vec<u16> {
    let raw = dir.to_string_lossy();
    let trimmed = raw.trim_end_matches('\\');
    let extended = if trimmed.starts_with(r"\\?\") {
        format!(r"{trimmed}\*")
    } else {
        format!(r"\\?\{trimmed}\*")
    };
    wide(extended)
}

fn is_dot_entry(name: &str) -> bool {
    name == "." || name == ".."
}

fn walk_dir_stats(
    root: &Path,
    big_file_threshold: Option<u64>,
    cancel: &AtomicBool,
) -> (u64, u64, Vec<ScannedEntry>) {
    let mut total_bytes = 0_u64;
    let mut file_count = 0_u64;
    let mut large_files = Vec::new();
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let pattern = search_pattern(&dir);
        let mut data = std::mem::MaybeUninit::<FindData>::uninit();
        // FindFirstFileExW initializes data on success and returns a handle closed by FindHandle.
        let handle = unsafe {
            FindFirstFileExW(
                pattern.as_ptr(),
                FIND_EX_INFO_BASIC,
                data.as_mut_ptr(),
                FIND_EX_SEARCH_NAME_MATCH,
                null_mut(),
                FIND_FIRST_EX_LARGE_FETCH,
            )
        };
        if handle.is_null() || handle as isize == INVALID_HANDLE {
            continue;
        }
        let handle = FindHandle(handle);
        let mut entry = unsafe { data.assume_init() };
        loop {
            // Skip junctions, symlinks, and other reparse points to prevent cycles and unsafe traversal.
            if entry.attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
                let name = from_wide(&entry.file_name).to_string_lossy().into_owned();
                if !is_dot_entry(&name) {
                    if entry.attributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
                        stack.push(dir.join(&name));
                    } else {
                        let size =
                            ((entry.file_size_high as u64) << 32) | entry.file_size_low as u64;
                        total_bytes = total_bytes.saturating_add(size);
                        file_count = file_count.saturating_add(1);
                        if let Some(threshold) = big_file_threshold
                            && size >= threshold
                        {
                            large_files.push(ScannedEntry {
                                path: dir.join(&name),
                                name,
                                bytes: size,
                                is_dir: false,
                                file_count: 1,
                            });
                        }
                    }
                }
            }
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            // FindNextFileW updates entry in place and returns 0 when exhausted.
            if unsafe { FindNextFileW(handle.0, &mut entry) } == 0 {
                break;
            }
        }
    }

    (total_bytes, file_count, large_files)
}

pub fn dir_size_fast(root: &Path, cancel: &AtomicBool) -> (u64, u64) {
    let (bytes, files, _) = walk_dir_stats(root, None, cancel);
    (bytes, files)
}

pub fn scan_children_parallel(
    root: &Path,
    big_file_threshold: u64,
    cancel: &AtomicBool,
) -> TreeScan {
    scan_children_parallel_with_progress(root, big_file_threshold, cancel, None)
}

pub fn scan_children_parallel_with_progress(
    root: &Path,
    big_file_threshold: u64,
    cancel: &AtomicBool,
    progress: Option<&ScanProgress>,
) -> TreeScan {
    set_current_thread_below_normal();
    if let Some(p) = progress {
        p.mark_active(0);
        p.set_detail(&format!("Reading {}", root.display()));
    }
    let pattern = search_pattern(root);
    let mut data = std::mem::MaybeUninit::<FindData>::uninit();
    // FindFirstFileExW initializes data on success and returns a handle closed by FindHandle.
    let handle = unsafe {
        FindFirstFileExW(
            pattern.as_ptr(),
            FIND_EX_INFO_BASIC,
            data.as_mut_ptr(),
            FIND_EX_SEARCH_NAME_MATCH,
            null_mut(),
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    if let Some(p) = progress {
        p.mark_done(0);
    }
    if handle.is_null() || handle as isize == INVALID_HANDLE {
        return TreeScan {
            total_bytes: 0,
            entries: Vec::new(),
            large_files: Vec::new(),
        };
    }
    if let Some(p) = progress {
        p.mark_active(1);
    }
    let handle = FindHandle(handle);
    let mut entry = unsafe { data.assume_init() };
    let mut child_dirs = Vec::new();
    let mut entries = Vec::new();
    let mut large_files = Vec::new();
    let mut total_bytes = 0_u64;

    loop {
        if entry.attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
            let name = from_wide(&entry.file_name).to_string_lossy().into_owned();
            if !is_dot_entry(&name) {
                let path = root.join(&name);
                if entry.attributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
                    child_dirs.push((name, path));
                } else {
                    let size = ((entry.file_size_high as u64) << 32) | entry.file_size_low as u64;
                    total_bytes = total_bytes.saturating_add(size);
                    if let Some(p) = progress {
                        p.add_bytes(size);
                    }
                    let item = ScannedEntry {
                        name,
                        path,
                        bytes: size,
                        is_dir: false,
                        file_count: 1,
                    };
                    if size >= big_file_threshold {
                        large_files.push(item.clone());
                    }
                    entries.push(item);
                }
            }
        }
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        // FindNextFileW updates entry in place and returns 0 when exhausted.
        if unsafe { FindNextFileW(handle.0, &mut entry) } == 0 {
            break;
        }
    }

    if let Some(p) = progress {
        p.mark_done(1);
        p.mark_active(2);
    }

    if !child_dirs.is_empty() && !cancel.load(Ordering::Relaxed) {
        let workers = scan_worker_budget(child_dirs.len());
        let next_idx = AtomicUsize::new(0);
        let dirs_ref = &child_dirs;
        let next_ref = &next_idx;
        let results: Vec<(ScannedEntry, Vec<ScannedEntry>)> = thread::scope(|scope| {
            let mut handles = Vec::with_capacity(workers);
            for _ in 0..workers {
                handles.push(scope.spawn(move || {
                    set_current_thread_below_normal();
                    let mut out = Vec::new();
                    loop {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                        let Some((name, path)) = dirs_ref.get(idx) else {
                            break;
                        };
                        if let Some(p) = progress {
                            p.set_detail(name);
                        }
                        let (bytes, file_count, files) =
                            walk_dir_stats(path, Some(big_file_threshold), cancel);
                        if let Some(p) = progress {
                            p.record_item(bytes);
                        }
                        out.push((
                            ScannedEntry {
                                name: name.clone(),
                                path: path.clone(),
                                bytes,
                                is_dir: true,
                                file_count,
                            },
                            files,
                        ));
                    }
                    out
                }));
            }
            let mut merged = Vec::with_capacity(child_dirs.len());
            for handle in handles {
                if let Ok(chunk_out) = handle.join() {
                    merged.extend(chunk_out);
                }
            }
            merged
        });
        for (dir_entry, files) in results {
            total_bytes = total_bytes.saturating_add(dir_entry.bytes);
            entries.push(dir_entry);
            large_files.extend(files);
        }
    }

    if let Some(p) = progress {
        p.mark_done(2);
        p.mark_active(3);
        p.set_detail("Ranking largest files…");
    }

    entries.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    large_files.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    large_files.truncate(MAX_LARGE_FILES);

    if let Some(p) = progress {
        p.mark_done(3);
    }

    TreeScan {
        total_bytes,
        entries,
        large_files,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "super-windows-storage-{}-{}",
                std::process::id(),
                stamp
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn dir_size_fast_and_parallel_scan_count_nested_files() {
        let fixture = Fixture::new();
        let sub_a = fixture.0.join("alpha");
        let sub_b = fixture.0.join("beta").join("nested");
        fs::create_dir_all(&sub_a).unwrap();
        fs::create_dir_all(&sub_b).unwrap();
        fs::write(fixture.0.join("root.bin"), vec![0_u8; 10]).unwrap();
        fs::write(sub_a.join("small.bin"), vec![0_u8; 25]).unwrap();
        fs::write(sub_b.join("big.bin"), vec![0_u8; 100]).unwrap();

        let cancel = AtomicBool::new(false);
        let (bytes, files) = dir_size_fast(&fixture.0, &cancel);
        assert_eq!(bytes, 135);
        assert_eq!(files, 3);

        let scan = scan_children_parallel(&fixture.0, 50, &cancel);
        assert_eq!(scan.total_bytes, 135);
        assert_eq!(scan.entries.len(), 3);
        assert_eq!(scan.entries[0].name, "beta");
        assert_eq!(scan.entries[0].bytes, 100);
        assert!(scan.entries[0].is_dir);
        assert_eq!(scan.large_files.len(), 1);
        assert_eq!(scan.large_files[0].name, "big.bin");
        assert_eq!(scan.large_files[0].bytes, 100);
    }

    #[test]
    fn fixed_drives_returns_at_least_one_volume() {
        let drives = fixed_drives();
        assert!(!drives.is_empty());
        assert!(drives.iter().all(|drive| drive.total_bytes > 0));
    }

    #[test]
    fn telemetry_sampler_reports_bounded_percentages() {
        let drives = fixed_drives();
        let mut sampler = TelemetrySampler::default();
        let first = sampler.sample(&drives);
        assert!(first.memory_load_percent <= 100);
        assert_eq!(first.cpu_load_percent, 0);
        assert!((0.0..=1.0).contains(&first.disk_used_ratio));
        let second = sampler.sample(&drives);
        assert!(second.memory_load_percent <= 100);
        assert!(second.cpu_load_percent <= 100);
    }
}
