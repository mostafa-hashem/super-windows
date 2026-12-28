use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::thread;
use std::time::{Duration, Instant};

use super::{Handle, from_wide, wide};

const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
const INVALID_HANDLE: isize = -1;
const PROCESS_TERMINATE: u32 = 0x0001;
const SYNCHRONIZE: u32 = 0x0010_0000;
const WM_CLOSE: u32 = 0x0010;
const ERROR_SUCCESS: u32 = 0;
const ERROR_MORE_DATA: u32 = 234;
const RM_SERVICE: u32 = 3;
const RM_EXPLORER: u32 = 4;
const RM_CRITICAL: u32 = 1000;
const MAX_LOCK_SAMPLE: usize = 32;

const PROTECTED_EXES: &[&str] = &[
    "system",
    "idle",
    "registry",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "svchost.exe",
    "dwm.exe",
    "explorer.exe",
    "sihost.exe",
    "taskhostw.exe",
    "ctfmon.exe",
    "searchindexer.exe",
    "searchhost.exe",
    "msmpeng.exe",
    "securityhealthservice.exe",
    "runtimebroker.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "applicationframehost.exe",
    "audiodg.exe",
    "spoolsv.exe",
    "fontdrvhost.exe",
    "wudfhost.exe",
    "conhost.exe",
    "super-windows.exe",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BlockingApp {
    pub name: String,
    pub exe: String,
    pub pids: Vec<u32>,
}

#[repr(C)]
struct ProcessEntry32W {
    size: u32,
    usage: u32,
    pid: u32,
    default_heap_id: usize,
    module_id: u32,
    threads: u32,
    parent_pid: u32,
    pri_class_base: i32,
    flags: u32,
    exe_file: [u16; 260],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RmUniqueProcess {
    pid: u32,
    start_time: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RmProcessInfo {
    process: RmUniqueProcess,
    app_name: [u16; 256],
    service_short_name: [u16; 64],
    app_type: u32,
    app_status: u32,
    ts_session_id: u32,
    restartable: i32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
    fn Process32FirstW(snapshot: Handle, entry: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(snapshot: Handle, entry: *mut ProcessEntry32W) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn TerminateProcess(process: Handle, exit_code: u32) -> i32;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    fn CloseHandle(handle: Handle) -> i32;
    fn GetCurrentProcessId() -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(callback: unsafe extern "system" fn(Handle, isize) -> i32, param: isize) -> i32;
    fn GetWindowThreadProcessId(window: Handle, pid: *mut u32) -> u32;
    fn PostMessageW(window: Handle, msg: u32, w: usize, l: isize) -> i32;
}

#[link(name = "rstrtmgr")]
unsafe extern "system" {
    fn RmStartSession(session_handle: *mut u32, session_flags: u32, session_key: *mut u16) -> u32;
    fn RmRegisterResources(
        session_handle: u32,
        files_count: u32,
        file_names: *const *const u16,
        applications_count: u32,
        applications: *const RmUniqueProcess,
        services_count: u32,
        service_names: *const *const u16,
    ) -> u32;
    fn RmGetList(
        session_handle: u32,
        proc_info_needed: *mut u32,
        proc_info: *mut u32,
        affected_apps: *mut RmProcessInfo,
        reboot_reasons: *mut u32,
    ) -> u32;
    fn RmEndSession(session_handle: u32) -> u32;
}

struct OwnedHandle(Handle);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 as isize != INVALID_HANDLE {
            // Closes the kernel handle returned by CreateToolhelp32Snapshot or OpenProcess.
            unsafe { CloseHandle(self.0) };
        }
    }
}

struct RmSession(u32);

impl Drop for RmSession {
    fn drop(&mut self) {
        // Ends the active Restart Manager session registered by RmStartSession.
        unsafe { RmEndSession(self.0) };
    }
}

pub fn is_safe_to_close_exe(exe: &str) -> bool {
    let lower = exe.trim().to_ascii_lowercase();
    !lower.is_empty() && !PROTECTED_EXES.contains(&lower.as_str())
}

pub fn running_processes() -> HashMap<String, Vec<u32>> {
    let mut map: HashMap<String, Vec<u32>> = HashMap::new();
    // GetCurrentProcessId requires no arguments and always returns this process's PID.
    let current_pid = unsafe { GetCurrentProcessId() };
    // CreateToolhelp32Snapshot takes a snapshot of running processes for PID/name lookup.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw.is_null() || raw as isize == INVALID_HANDLE {
        return map;
    }
    let snapshot = OwnedHandle(raw);
    let mut entry: ProcessEntry32W = unsafe { std::mem::zeroed() };
    entry.size = std::mem::size_of::<ProcessEntry32W>() as u32;
    // Process32FirstW/NextW write into the sized ProcessEntry32W struct.
    if unsafe { Process32FirstW(snapshot.0, &mut entry) } == 0 {
        return map;
    }
    loop {
        if entry.pid > 4 && entry.pid != current_pid {
            let exe = from_wide(&entry.exe_file)
                .to_string_lossy()
                .to_ascii_lowercase();
            if !exe.is_empty() {
                map.entry(exe).or_default().push(entry.pid);
            }
        }
        if unsafe { Process32NextW(snapshot.0, &mut entry) } == 0 {
            break;
        }
    }
    map
}

fn query_locking_processes_raw(paths: &[PathBuf]) -> Vec<(u32, String, u32)> {
    let wide_paths: Vec<Vec<u16>> = paths
        .iter()
        .filter(|path| path.is_file())
        .take(MAX_LOCK_SAMPLE)
        .map(wide)
        .collect();
    if wide_paths.is_empty() {
        return Vec::new();
    }
    let mut session = 0_u32;
    let mut session_key = [0_u16; 33];
    // RmStartSession writes the session handle and NUL-terminated 32-char GUID key.
    if unsafe { RmStartSession(&mut session, 0, session_key.as_mut_ptr()) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let _session = RmSession(session);
    let pointers: Vec<*const u16> = wide_paths.iter().map(|buf| buf.as_ptr()).collect();
    // All wide_paths remain valid for the duration of RmRegisterResources.
    let reg_status = unsafe {
        RmRegisterResources(
            session,
            pointers.len() as u32,
            pointers.as_ptr(),
            0,
            null(),
            0,
            null(),
        )
    };
    if reg_status != ERROR_SUCCESS {
        return Vec::new();
    }

    let mut needed = 0_u32;
    let mut count = 0_u32;
    let mut reboot_reasons = 0_u32;
    // First call probes required buffer capacity.
    let probe = unsafe {
        RmGetList(
            session,
            &mut needed,
            &mut count,
            null_mut(),
            &mut reboot_reasons,
        )
    };
    if probe != ERROR_MORE_DATA && probe != ERROR_SUCCESS {
        return Vec::new();
    }
    if needed == 0 {
        return Vec::new();
    }
    let mut infos: Vec<RmProcessInfo> = vec![unsafe { std::mem::zeroed() }; needed as usize];
    count = needed;
    // Second call populates infos with up to `count` entries.
    let status = unsafe {
        RmGetList(
            session,
            &mut needed,
            &mut count,
            infos.as_mut_ptr(),
            &mut reboot_reasons,
        )
    };
    if status != ERROR_SUCCESS && status != ERROR_MORE_DATA {
        return Vec::new();
    }
    infos
        .into_iter()
        .take(count as usize)
        .map(|info| {
            let name = from_wide(&info.app_name)
                .to_string_lossy()
                .trim()
                .to_owned();
            (info.process.pid, name, info.app_type)
        })
        .collect()
}

pub fn find_locking_apps(paths: &[PathBuf]) -> Vec<BlockingApp> {
    let raw = query_locking_processes_raw(paths);
    if raw.is_empty() {
        return Vec::new();
    }
    let current_pid = unsafe { GetCurrentProcessId() };
    let procs = running_processes();
    let mut pid_to_exe = HashMap::new();
    for (exe, pids) in &procs {
        for &pid in pids {
            pid_to_exe.insert(pid, exe.clone());
        }
    }

    let mut grouped: HashMap<String, BlockingApp> = HashMap::new();
    for (pid, app_name, app_type) in raw {
        if pid <= 4
            || pid == current_pid
            || matches!(app_type, RM_SERVICE | RM_EXPLORER | RM_CRITICAL)
        {
            continue;
        }
        let exe = pid_to_exe.get(&pid).cloned().unwrap_or_default();
        if !exe.is_empty() && !is_safe_to_close_exe(&exe) {
            continue;
        }
        let key = if !exe.is_empty() {
            exe.clone()
        } else {
            let lower_name = app_name.to_ascii_lowercase();
            if lower_name.is_empty() {
                continue;
            }
            lower_name
        };
        let display_name = if !app_name.is_empty() {
            app_name
        } else {
            exe.strip_suffix(".exe").unwrap_or(&exe).to_owned()
        };
        let entry = grouped.entry(key).or_insert_with(|| BlockingApp {
            name: display_name,
            exe,
            pids: Vec::new(),
        });
        if !entry.pids.contains(&pid) {
            entry.pids.push(pid);
        }
    }

    let mut apps: Vec<BlockingApp> = grouped.into_values().collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

unsafe extern "system" fn close_matching_window(window: Handle, param: isize) -> i32 {
    let target_pids = unsafe { &*(param as *const HashSet<u32>) };
    let mut pid = 0_u32;
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    if target_pids.contains(&pid) {
        unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
    }
    1
}

fn is_pid_alive(pid: u32) -> bool {
    let raw = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
    if raw.is_null() || raw as isize == INVALID_HANDLE {
        return false;
    }
    let handle = OwnedHandle(raw);
    // Wait timeout 0 returns WAIT_OBJECT_0 (0) when the process has exited.
    unsafe { WaitForSingleObject(handle.0, 0) != 0 }
}

pub fn close_apps(apps: &[BlockingApp]) -> usize {
    if apps.is_empty() {
        return 0;
    }
    let current_pid = unsafe { GetCurrentProcessId() };
    let procs = running_processes();
    let mut pid_to_exe = HashMap::new();
    for (exe, pids) in &procs {
        for &pid in pids {
            pid_to_exe.insert(pid, exe.clone());
        }
    }

    let mut targets = HashSet::new();
    for app in apps {
        if !app.exe.is_empty() && !is_safe_to_close_exe(&app.exe) {
            continue;
        }
        for &pid in &app.pids {
            if pid <= 4 || pid == current_pid {
                continue;
            }
            if pid_to_exe
                .get(&pid)
                .is_some_and(|exe| !is_safe_to_close_exe(exe))
            {
                continue;
            }
            targets.insert(pid);
        }
        if !app.exe.is_empty()
            && let Some(pids) = procs.get(&app.exe.to_ascii_lowercase())
        {
            for &pid in pids {
                if pid > 4 && pid != current_pid {
                    targets.insert(pid);
                }
            }
        }
    }
    if targets.is_empty() {
        return 0;
    }

    // Step 1: Gracefully request top-level windows of target apps to close.
    unsafe {
        EnumWindows(
            close_matching_window,
            (&targets as *const HashSet<u32>) as isize,
        );
    }

    // Step 2: Wait up to 2.5s for graceful exit.
    let deadline = Instant::now() + Duration::from_millis(2500);
    while Instant::now() < deadline {
        if !targets.iter().copied().any(is_pid_alive) {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }

    // Step 3: Terminate any remaining background/helper PIDs of those safe user apps.
    let mut closed = 0_usize;
    for &pid in &targets {
        if !is_pid_alive(pid) {
            closed += 1;
            continue;
        }
        let raw = unsafe { OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE, 0, pid) };
        if raw.is_null() || raw as isize == INVALID_HANDLE {
            continue;
        }
        let handle = OwnedHandle(raw);
        if unsafe { TerminateProcess(handle.0, 0) } != 0 {
            let _ = unsafe { WaitForSingleObject(handle.0, 500) };
            closed += 1;
        }
    }

    if closed > 0 {
        thread::sleep(Duration::from_millis(250));
    }
    closed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn protects_system_and_shell_processes() {
        for protected in [
            "explorer.exe",
            "svchost.exe",
            "lsass.exe",
            "csrss.exe",
            "dwm.exe",
            "super-windows.exe",
            "SYSTEM",
            "",
        ] {
            assert!(!is_safe_to_close_exe(protected), "{protected}");
        }
        for app in ["msedge.exe", "chrome.exe", "stremio.exe", "code.exe"] {
            assert!(is_safe_to_close_exe(app), "{app}");
        }
    }

    #[test]
    fn restart_manager_detects_process_holding_open_temp_file() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "super-windows-rm-test-{}-{stamp}.tmp",
            std::process::id()
        ));
        let file = File::create(&path).unwrap();
        let locking = query_locking_processes_raw(std::slice::from_ref(&path));
        drop(file);
        let _ = fs::remove_file(&path);
        let current_pid = unsafe { GetCurrentProcessId() };
        assert!(
            locking.iter().any(|(pid, _, _)| *pid == current_pid),
            "expected current PID {current_pid} in {locking:?}"
        );
    }
}
