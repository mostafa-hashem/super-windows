use std::collections::HashSet;
use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

use crate::inventory::is_local_path;
use crate::win::process::{self, BlockingApp};
use crate::win::storage::{
    self, dir_size_fast, empty_recycle_bin, fixed_drives, recycle_bin_stats,
};
use crate::win::{
    GetDriveTypeW, Handle, ScanProgress, scan_worker_budget, set_current_thread_below_normal,
    shell, wide,
};

const REPARSE_POINT: u32 = 0x0400;
const FILE_ATTRIBUTE_HIDDEN: u32 = 0x0002;
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x0004;
const DRIVE_FIXED: u32 = 3;
const ERROR_ACCESS_DENIED: i32 = 5;
const ERROR_SHARING_VIOLATION: i32 = 32;
const ERROR_LOCK_VIOLATION: i32 = 33;
const ERROR_DIR_NOT_EMPTY: i32 = 145;
const MAX_LOCK_SAMPLE: usize = 32;
const MAX_SILENT_RECURSE_DEPTH: usize = 4;
const MIN_ITEM_BYTES: u64 = 10 * 1024 * 1024;
const MIN_PROJECT_ARTIFACT_BYTES: u64 = 50 * 1024 * 1024;
const MIN_DUPLICATE_ARCHIVE_BYTES: u64 = 500 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum CleanCategory {
    System,
    AppCache,
    DevCache,
    ProjectBuild,
    Duplicates,
}

impl CleanCategory {
    pub const ALL: [Self; 5] = [
        Self::System,
        Self::AppCache,
        Self::DevCache,
        Self::ProjectBuild,
        Self::Duplicates,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::System => 0,
            Self::AppCache => 1,
            Self::DevCache => 2,
            Self::ProjectBuild => 3,
            Self::Duplicates => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SafetyLevel {
    Safe,
    Review,
    SystemTool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DeleteMode {
    #[default]
    RecycleBin,
    Permanent,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CleanAction {
    DeleteDirectory(PathBuf),
    ClearDirectoryContents(PathBuf),
    DeleteFile(PathBuf),
    EmptyRecycleBin,
    WindowsDiskCleanup(char),
}

impl CleanAction {
    pub fn target_path(&self) -> Option<&Path> {
        match self {
            Self::DeleteDirectory(path)
            | Self::ClearDirectoryContents(path)
            | Self::DeleteFile(path) => Some(path.as_path()),
            Self::EmptyRecycleBin | Self::WindowsDiskCleanup(_) => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CleanItem {
    pub id: String,
    pub category: CleanCategory,
    pub safety: SafetyLevel,
    pub title: String,
    pub detail: String,
    pub path_display: String,
    pub bytes: u64,
    pub requires_admin: bool,
    pub action: CleanAction,
}

#[derive(Clone, Debug, Default)]
pub struct CleanOutcome {
    pub removed_ids: HashSet<String>,
    pub removed_count: usize,
    pub freed_bytes: u64,
    pub skipped_locked_files: usize,
    pub skipped_locked_bytes: u64,
    pub locking_apps: Vec<BlockingApp>,
    pub retry_items: Vec<CleanItem>,
    pub failures: Vec<(String, String)>,
    pub needs_admin: bool,
    pub launched_disk_cleanup: bool,
}

pub fn running_apps_for_items(items: &[CleanItem]) -> Vec<BlockingApp> {
    let rules: &[(&str, &str, &[&str])] = &[
        ("app:browser-edge-", "Microsoft Edge", &["msedge.exe"]),
        ("app:browser-chrome-", "Google Chrome", &["chrome.exe"]),
        ("app:browser-brave-", "Brave", &["brave.exe"]),
        ("app:clipchamp-webview", "Clipchamp", &["clipchamp.exe"]),
        (
            "app:stremio-server",
            "Stremio",
            &["stremio.exe", "stremio-runtime.exe"],
        ),
        (
            "app:lghub-cache",
            "Logitech G HUB",
            &["lghub.exe", "lghub_agent.exe"],
        ),
        ("app:drivefs-", "Google Drive", &["googledrivefs.exe"]),
        ("dev:vscode-cpptools", "Visual Studio Code", &["code.exe"]),
        ("dev:cursor-db-backup", "Cursor", &["cursor.exe"]),
    ];
    let procs = process::running_processes();
    let mut found = Vec::new();
    let mut seen_exes = HashSet::new();
    for item in items {
        for &(prefix, label, exes) in rules {
            if !item.id.starts_with(prefix) {
                continue;
            }
            for &exe in exes {
                if let Some(pids) = procs.get(exe)
                    && !pids.is_empty()
                    && process::is_safe_to_close_exe(exe)
                    && seen_exes.insert(exe)
                {
                    found.push(BlockingApp {
                        name: label.to_owned(),
                        exe: exe.to_owned(),
                        pids: pids.clone(),
                    });
                }
            }
        }
    }
    found
}

struct Discovery {
    id: String,
    category: CleanCategory,
    safety: SafetyLevel,
    title: String,
    detail: String,
    requires_admin: bool,
    action: CleanAction,
    min_bytes: u64,
}

pub fn scan_all(cancel: &AtomicBool) -> Vec<CleanItem> {
    scan_all_with_progress(cancel, None)
}

pub fn scan_all_with_progress(
    cancel: &AtomicBool,
    progress: Option<&ScanProgress>,
) -> Vec<CleanItem> {
    set_current_thread_below_normal();
    let mut discoveries = Vec::new();
    let local = shell::known_folder(&shell::LOCAL_DATA);
    let roaming = shell::known_folder(&shell::ROAMING_DATA);
    let program_data = shell::known_folder(&shell::PROGRAM_DATA);
    let windows = shell::known_folder(&shell::WINDOWS);
    let profile = shell::known_folder(&shell::PROFILE);
    let downloads = shell::known_folder(&shell::DOWNLOADS);
    let drives = fixed_drives();

    if let Some(p) = progress {
        p.mark_active(CleanCategory::System.index());
        p.set_detail("Discovering system & temp folders…");
    }
    collect_system_items(&mut discoveries, local.as_deref(), windows.as_deref());

    if let Some(p) = progress {
        p.mark_active(CleanCategory::AppCache.index());
        p.set_detail("Discovering browser & GPU shader caches…");
    }
    collect_app_cache_items(
        &mut discoveries,
        local.as_deref(),
        roaming.as_deref(),
        program_data.as_deref(),
    );

    if let Some(p) = progress {
        p.mark_active(CleanCategory::DevCache.index());
        p.set_detail("Discovering developer caches…");
    }
    collect_dev_cache_items(
        &mut discoveries,
        local.as_deref(),
        roaming.as_deref(),
        profile.as_deref(),
    );

    if let Some(p) = progress {
        p.mark_active(CleanCategory::ProjectBuild.index());
        p.set_detail("Discovering project build artifacts…");
    }
    collect_project_artifacts(&mut discoveries, profile.as_deref(), &drives, cancel);

    if let Some(p) = progress {
        p.mark_active(CleanCategory::Duplicates.index());
        p.set_detail("Checking duplicate archives…");
    }
    collect_duplicate_archives(&mut discoveries, downloads.as_deref(), &drives, cancel);

    let mut items = Vec::new();

    let (rb_bytes, rb_count) = recycle_bin_stats();
    if rb_bytes > 0 {
        if let Some(p) = progress {
            p.record_item(rb_bytes);
        }
        items.push(CleanItem {
            id: "system:recycle-bin".to_owned(),
            category: CleanCategory::System,
            safety: SafetyLevel::Safe,
            title: "Recycle Bin".to_owned(),
            detail: format!("{rb_count} deleted item(s) waiting to be emptied"),
            path_display: "All drives".to_owned(),
            bytes: rb_bytes,
            requires_admin: false,
            action: CleanAction::EmptyRecycleBin,
        });
    }

    // Track remaining measurements per category so stages complete truthfully in real time.
    let remaining: [AtomicUsize; 5] = std::array::from_fn(|_| AtomicUsize::new(0));
    for candidate in &discoveries {
        remaining[candidate.category.index()].fetch_add(1, Ordering::Relaxed);
    }
    if let Some(p) = progress {
        for (idx, count) in remaining.iter().enumerate() {
            if count.load(Ordering::Relaxed) == 0 {
                p.mark_done(idx);
            }
        }
    }

    if !discoveries.is_empty() && !cancel.load(Ordering::Relaxed) {
        let workers = scan_worker_budget(discoveries.len());
        let next_idx = AtomicUsize::new(0);
        let discoveries_ref = &discoveries;
        let remaining_ref = &remaining;
        let next_ref = &next_idx;
        let measured: Vec<CleanItem> = thread::scope(|scope| {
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
                        let Some(candidate) = discoveries_ref.get(idx) else {
                            break;
                        };
                        if let Some(p) = progress {
                            p.set_detail(&candidate.title);
                        }
                        if let Some(item) = measure_discovery(candidate, cancel) {
                            if let Some(p) = progress {
                                p.record_item(item.bytes);
                            }
                            out.push(item);
                        }
                        let cat_idx = candidate.category.index();
                        if remaining_ref[cat_idx].fetch_sub(1, Ordering::AcqRel) == 1
                            && let Some(p) = progress
                        {
                            p.mark_done(cat_idx);
                        }
                    }
                    out
                }));
            }
            let mut all = Vec::new();
            for handle in handles {
                if let Ok(chunk_items) = handle.join() {
                    all.extend(chunk_items);
                }
            }
            all
        });
        items.extend(measured);
    }

    if let Some(p) = progress
        && !cancel.load(Ordering::Relaxed)
    {
        for idx in 0..5 {
            p.mark_done(idx);
        }
    }

    let mut seen_ids = HashSet::new();
    items.retain(|item| seen_ids.insert(item.id.clone()));
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.title.cmp(&b.title)));
    items
}

fn measure_discovery(candidate: &Discovery, cancel: &AtomicBool) -> Option<CleanItem> {
    let (bytes, path_display) = match &candidate.action {
        CleanAction::DeleteDirectory(path) | CleanAction::ClearDirectoryContents(path) => {
            if !is_non_reparse_dir(path) {
                return None;
            }
            let (sz, _) = dir_size_fast(path, cancel);
            (sz, path.to_string_lossy().into_owned())
        }
        CleanAction::DeleteFile(path) => {
            let meta = fs::symlink_metadata(path).ok()?;
            if meta.file_attributes() & REPARSE_POINT != 0 || !meta.is_file() {
                return None;
            }
            (meta.len(), path.to_string_lossy().into_owned())
        }
        CleanAction::WindowsDiskCleanup(drive) => {
            let hint_path = PathBuf::from(&candidate.detail);
            if hint_path.exists() && is_non_reparse_dir(&hint_path) {
                let (sz, _) = dir_size_fast(&hint_path, cancel);
                (sz, format!("{}:\\ ({})", drive, hint_path.display()))
            } else {
                return None;
            }
        }
        CleanAction::EmptyRecycleBin => return None,
    };

    if bytes < candidate.min_bytes {
        return None;
    }

    let detail = match &candidate.action {
        CleanAction::WindowsDiskCleanup(_) => {
            "Opens Windows Disk Cleanup to remove protected system files safely".to_owned()
        }
        _ => candidate.detail.clone(),
    };

    Some(CleanItem {
        id: candidate.id.clone(),
        category: candidate.category,
        safety: candidate.safety,
        title: candidate.title.clone(),
        detail,
        path_display,
        bytes,
        requires_admin: candidate.requires_admin,
        action: candidate.action.clone(),
    })
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetFileAttributesW(name: *const u16, attributes: u32) -> i32;
}

const FILE_ATTRIBUTE_READONLY: u32 = 0x1;

#[allow(clippy::too_many_arguments)]
fn push_dir(
    out: &mut Vec<Discovery>,
    id: impl Into<String>,
    category: CleanCategory,
    safety: SafetyLevel,
    title: impl Into<String>,
    detail: impl Into<String>,
    requires_admin: bool,
    path: PathBuf,
    clear_contents_only: bool,
) {
    if !is_non_reparse_dir(&path) {
        return;
    }
    let action = if clear_contents_only {
        CleanAction::ClearDirectoryContents(path)
    } else {
        CleanAction::DeleteDirectory(path)
    };
    out.push(Discovery {
        id: id.into(),
        category,
        safety,
        title: title.into(),
        detail: detail.into(),
        requires_admin,
        action,
        min_bytes: MIN_ITEM_BYTES,
    });
}

fn collect_system_items(out: &mut Vec<Discovery>, local: Option<&Path>, windows: Option<&Path>) {
    if let Some(local) = local {
        push_dir(
            out,
            "sys:user-temp",
            CleanCategory::System,
            SafetyLevel::Safe,
            "User Temporary Files",
            "Scratch files left behind by installers and apps",
            false,
            local.join("Temp"),
            true,
        );
        push_dir(
            out,
            "sys:crash-dumps",
            CleanCategory::System,
            SafetyLevel::Safe,
            "Application Crash Dumps",
            "Diagnostic memory dumps from crashed apps",
            false,
            local.join("CrashDumps"),
            true,
        );
    }

    if let Some(windows) = windows {
        push_dir(
            out,
            "sys:windows-temp",
            CleanCategory::System,
            SafetyLevel::Safe,
            "Windows Temporary Files",
            "System-wide temporary files",
            true,
            windows.join("Temp"),
            true,
        );
        push_dir(
            out,
            "sys:minidump",
            CleanCategory::System,
            SafetyLevel::Safe,
            "Kernel Minidumps",
            "Old crash minidump diagnostics",
            true,
            windows.join("Minidump"),
            true,
        );
        push_dir(
            out,
            "sys:update-download",
            CleanCategory::System,
            SafetyLevel::Review,
            "Windows Update Download Cache",
            "Downloaded update packages (safe to remove after updates finish)",
            true,
            windows.join("SoftwareDistribution").join("Download"),
            true,
        );

        let drive_letter = windows
            .to_string_lossy()
            .chars()
            .next()
            .filter(char::is_ascii_alphabetic)
            .map(|ch| ch.to_ascii_uppercase())
            .unwrap_or('C');

        let windows_old = PathBuf::from(format!(r"{drive_letter}:\Windows.old"));
        if is_non_reparse_dir(&windows_old) {
            out.push(Discovery {
                id: "sys:windows-old".to_owned(),
                category: CleanCategory::System,
                safety: SafetyLevel::SystemTool,
                title: "Previous Windows Installation".to_owned(),
                detail: windows_old.to_string_lossy().into_owned(),
                requires_admin: true,
                action: CleanAction::WindowsDiskCleanup(drive_letter),
                min_bytes: MIN_ITEM_BYTES,
            });
        }

        let panther = windows.join("Panther");
        if is_non_reparse_dir(&panther) {
            out.push(Discovery {
                id: "sys:windows-panther".to_owned(),
                category: CleanCategory::System,
                safety: SafetyLevel::SystemTool,
                title: "Windows Upgrade Logs".to_owned(),
                detail: panther.to_string_lossy().into_owned(),
                requires_admin: true,
                action: CleanAction::WindowsDiskCleanup(drive_letter),
                min_bytes: MIN_ITEM_BYTES,
            });
        }
    }
}

fn collect_app_cache_items(
    out: &mut Vec<Discovery>,
    local: Option<&Path>,
    roaming: Option<&Path>,
    program_data: Option<&Path>,
) {
    if let Some(local) = local {
        push_dir(
            out,
            "app:nvidia-dxcache",
            CleanCategory::AppCache,
            SafetyLevel::Safe,
            "NVIDIA DirectX Shader Cache",
            "Rebuilt automatically by the GPU driver as needed",
            false,
            local.join("NVIDIA").join("DXCache"),
            true,
        );
        push_dir(
            out,
            "app:nvidia-glcache",
            CleanCategory::AppCache,
            SafetyLevel::Safe,
            "NVIDIA OpenGL Shader Cache",
            "Rebuilt automatically by the GPU driver as needed",
            false,
            local.join("NVIDIA").join("GLCache"),
            true,
        );
        push_dir(
            out,
            "app:d3d-scache",
            CleanCategory::AppCache,
            SafetyLevel::Safe,
            "Direct3D Shader Cache",
            "Compiled graphics shaders regenerated on demand",
            false,
            local.join("D3DSCache"),
            true,
        );
        push_dir(
            out,
            "app:clipchamp-webview",
            CleanCategory::AppCache,
            SafetyLevel::Review,
            "Clipchamp Video Editor Cache",
            "Cached WebView media blobs; removes local unsaved Clipchamp project cache",
            false,
            local
                .join("Packages")
                .join("Clipchamp.Clipchamp_yxz26nhyzhsrt")
                .join("LocalState")
                .join("EBWebView"),
            false,
        );

        let drivefs = local.join("Google").join("DriveFS");
        if is_non_reparse_dir(&drivefs) {
            push_dir(
                out,
                "app:drivefs-canceled",
                CleanCategory::AppCache,
                SafetyLevel::Safe,
                "Google Drive Canceled Uploads",
                "Abandoned temporary upload files",
                false,
                drivefs.join("canceled_uploads"),
                true,
            );
            if let Ok(entries) = fs::read_dir(&drivefs) {
                for entry in entries.filter_map(Result::ok) {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if !name.is_empty() && name.chars().all(|ch| ch.is_ascii_digit()) {
                        let cache = entry.path().join("content_cache");
                        push_dir(
                            out,
                            format!("app:drivefs-cache-{name}"),
                            CleanCategory::AppCache,
                            SafetyLevel::Review,
                            format!("Google Drive Content Cache ({name})"),
                            "Offline cached files synced from Google Drive",
                            false,
                            cache,
                            true,
                        );
                    }
                }
            }
        }

        collect_browser_caches(out, local);
    }

    if let Some(roaming) = roaming {
        push_dir(
            out,
            "app:stremio-server",
            CleanCategory::AppCache,
            SafetyLevel::Safe,
            "Stremio Streaming Cache",
            "Temporary cached media streams",
            false,
            roaming.join("stremio").join("stremio-server"),
            false,
        );
    }

    if let Some(program_data) = program_data {
        push_dir(
            out,
            "app:nvidia-downloader",
            CleanCategory::AppCache,
            SafetyLevel::Safe,
            "NVIDIA Driver Download Cache",
            "Old driver installer packages",
            true,
            program_data.join("NVIDIA Corporation").join("Downloader"),
            true,
        );
        push_dir(
            out,
            "app:lghub-cache",
            CleanCategory::AppCache,
            SafetyLevel::Safe,
            "Logitech G HUB Cache",
            "Downloaded peripheral update packages",
            true,
            program_data.join("LGHUB").join("cache"),
            false,
        );
    }
}

fn collect_browser_caches(out: &mut Vec<Discovery>, local: &Path) {
    let browsers = [
        (
            "chrome",
            "Google Chrome",
            local.join("Google").join("Chrome").join("User Data"),
        ),
        (
            "edge",
            "Microsoft Edge",
            local.join("Microsoft").join("Edge").join("User Data"),
        ),
        (
            "brave",
            "Brave",
            local
                .join("BraveSoftware")
                .join("Brave-Browser")
                .join("User Data"),
        ),
    ];

    for (slug, label, user_data) in browsers {
        if !is_non_reparse_dir(&user_data) {
            continue;
        }
        let Ok(entries) = fs::read_dir(&user_data) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let profile_name = entry.file_name().to_string_lossy().into_owned();
            if profile_name != "Default" && !profile_name.starts_with("Profile ") {
                continue;
            }
            let profile_dir = entry.path();
            if !is_non_reparse_dir(&profile_dir) {
                continue;
            }
            let cache_dirs = [
                (
                    "cache-data",
                    "Cache",
                    profile_dir.join("Cache").join("Cache_Data"),
                ),
                ("code-cache", "Code Cache", profile_dir.join("Code Cache")),
                ("gpu-cache", "GPU Cache", profile_dir.join("GPUCache")),
            ];
            for (kind_slug, kind_label, cache_path) in cache_dirs {
                push_dir(
                    out,
                    format!("app:browser-{slug}-{profile_name}-{kind_slug}"),
                    CleanCategory::AppCache,
                    SafetyLevel::Safe,
                    format!("{label} {kind_label} ({profile_name})"),
                    "Web cache only; bookmarks, history, and sign-ins are untouched",
                    false,
                    cache_path,
                    true,
                );
            }
        }
    }
}

fn collect_dev_cache_items(
    out: &mut Vec<Discovery>,
    local: Option<&Path>,
    roaming: Option<&Path>,
    profile: Option<&Path>,
) {
    if let Some(local) = local {
        push_dir(
            out,
            "dev:pub-cache",
            CleanCategory::DevCache,
            SafetyLevel::Safe,
            "Flutter / Dart Pub Cache",
            "Downloaded packages restored automatically by pub get",
            false,
            local.join("Pub"),
            false,
        );
        push_dir(
            out,
            "dev:dart-server",
            CleanCategory::DevCache,
            SafetyLevel::Safe,
            "Dart Analyzer Cache",
            "IDE analysis cache regenerated automatically",
            false,
            local.join(".dartServer"),
            false,
        );
        push_dir(
            out,
            "dev:npm-cache",
            CleanCategory::DevCache,
            SafetyLevel::Safe,
            "npm Package Cache",
            "Downloaded Node.js tarballs and cache index",
            false,
            local.join("npm-cache"),
            false,
        );
        push_dir(
            out,
            "dev:pip-cache",
            CleanCategory::DevCache,
            SafetyLevel::Safe,
            "pip Package Cache",
            "Cached Python wheels and HTTP downloads",
            false,
            local.join("pip").join("cache"),
            false,
        );
        push_dir(
            out,
            "dev:vscode-cpptools",
            CleanCategory::DevCache,
            SafetyLevel::Safe,
            "VS Code C/C++ IntelliSense Cache",
            "Precomputed symbol index rebuilt on project open",
            false,
            local.join("Microsoft").join("vscode-cpptools"),
            false,
        );

        let ndk_root = local.join("Android").join("Sdk").join("ndk");
        collect_older_versions(
            out,
            &ndk_root,
            "dev:android-ndk",
            "Older Android NDK",
            "Old NDK side-by-side version; newest installed version is kept",
        );
    }

    if let Some(roaming) = roaming {
        let cursor_backup = roaming
            .join("Cursor")
            .join("User")
            .join("globalStorage")
            .join("state.vscdb.backup");
        if cursor_backup.is_file() {
            out.push(Discovery {
                id: "dev:cursor-db-backup".to_owned(),
                category: CleanCategory::DevCache,
                safety: SafetyLevel::Review,
                title: "Cursor State Database Backup".to_owned(),
                detail: "Old backup snapshot of Cursor workspace/chat history".to_owned(),
                requires_admin: false,
                action: CleanAction::DeleteFile(cursor_backup),
                min_bytes: MIN_ITEM_BYTES,
            });
        }
    }

    if let Some(profile) = profile {
        push_dir(
            out,
            "dev:gradle-caches",
            CleanCategory::DevCache,
            SafetyLevel::Safe,
            "Gradle Dependency Caches",
            "Cached artifacts re-downloaded by Gradle builds when needed",
            false,
            profile.join(".gradle").join("caches"),
            false,
        );
        push_dir(
            out,
            "dev:gradle-wrapper",
            CleanCategory::DevCache,
            SafetyLevel::Review,
            "Gradle Wrapper Distributions",
            "Downloaded Gradle runtime zips used by older projects",
            false,
            profile.join(".gradle").join("wrapper"),
            false,
        );
        push_dir(
            out,
            "dev:pub-cache-home",
            CleanCategory::DevCache,
            SafetyLevel::Safe,
            "Pub Cache (Home Folder)",
            "Legacy Flutter/Dart package cache directory",
            false,
            profile.join(".pub-cache"),
            false,
        );
        push_dir(
            out,
            "dev:nuget-packages",
            CleanCategory::DevCache,
            SafetyLevel::Safe,
            "NuGet Package Cache",
            "Cached .NET packages restored automatically during build",
            false,
            profile.join(".nuget").join("packages"),
            false,
        );

        let fvm_root = profile.join("fvm").join("versions");
        collect_older_versions(
            out,
            &fvm_root,
            "dev:fvm-version",
            "Older FVM Flutter SDK",
            "Older cached Flutter SDK; newest installed version is kept",
        );
    }
}

fn parse_version_key(name: &str) -> Vec<u64> {
    name.split(|ch: char| !ch.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u64>().ok())
        .collect()
}

fn older_version_dirs(root: &Path) -> Vec<(String, PathBuf)> {
    if !is_non_reparse_dir(root) {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut versions: Vec<(Vec<u64>, String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if !is_non_reparse_dir(&path) {
                return None;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            Some((parse_version_key(&name), name, path))
        })
        .collect();
    if versions.len() <= 1 {
        return Vec::new();
    }
    versions.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    versions
        .into_iter()
        .skip(1)
        .map(|(_, name, path)| (name, path))
        .collect()
}

fn collect_older_versions(
    out: &mut Vec<Discovery>,
    root: &Path,
    id_prefix: &str,
    label_prefix: &str,
    detail: &str,
) {
    for (name, path) in older_version_dirs(root) {
        push_dir(
            out,
            format!("{id_prefix}-{name}"),
            CleanCategory::DevCache,
            SafetyLevel::Review,
            format!("{label_prefix} ({name})"),
            detail,
            false,
            path,
            false,
        );
    }
}

fn collect_project_artifacts(
    out: &mut Vec<Discovery>,
    profile: Option<&Path>,
    drives: &[storage::DriveInfo],
    cancel: &AtomicBool,
) {
    let mut roots = Vec::new();
    if let Some(profile) = profile {
        for name in [
            "StudioProjects",
            "Projects",
            "PycharmProjects",
            "CLionProjects",
        ] {
            let path = profile.join(name);
            if is_non_reparse_dir(&path) {
                roots.push(path);
            }
        }
        let repos = profile.join("source").join("repos");
        if is_non_reparse_dir(&repos) {
            roots.push(repos);
        }
    }
    for drive in drives {
        let prog = drive.root.join("Programming");
        if is_non_reparse_dir(&prog) {
            roots.push(prog);
        }
    }

    for root in roots {
        scan_project_root(&root, 4, out, cancel);
    }
}

fn scan_project_root(root: &Path, max_depth: usize, out: &mut Vec<Discovery>, cancel: &AtomicBool) {
    let mut stack = vec![(root.to_path_buf(), 0_usize)];
    while let Some((dir, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) || depth > max_depth {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if !is_non_reparse_dir(&path) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            if lower == ".git" {
                continue;
            }
            if let Some((safety, label, detail)) = classify_artifact_dir(&dir, &path, &lower) {
                let project = dir
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Project".to_owned());
                out.push(Discovery {
                    id: format!("proj:{}", path.to_string_lossy().to_ascii_lowercase()),
                    category: CleanCategory::ProjectBuild,
                    safety,
                    title: format!("{project}: {label}"),
                    detail: detail.to_owned(),
                    requires_admin: false,
                    action: CleanAction::DeleteDirectory(path),
                    min_bytes: MIN_PROJECT_ARTIFACT_BYTES,
                });
                continue;
            }
            if lower == "release" {
                let emulator = path.join("emulator");
                if is_non_reparse_dir(&emulator) && has_avd_subdir(&emulator) {
                    let project = dir
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Project".to_owned());
                    out.push(Discovery {
                        id: format!("proj:{}", emulator.to_string_lossy().to_ascii_lowercase()),
                        category: CleanCategory::ProjectBuild,
                        safety: SafetyLevel::Review,
                        title: format!("{project}: Test Emulator Data"),
                        detail: "Local Android emulator images inside release folder".to_owned(),
                        requires_admin: false,
                        action: CleanAction::DeleteDirectory(emulator),
                        min_bytes: MIN_PROJECT_ARTIFACT_BYTES,
                    });
                    continue;
                }
            }
            if depth < max_depth {
                stack.push((path, depth + 1));
            }
        }
    }
}

fn classify_artifact_dir(
    parent: &Path,
    _path: &Path,
    lower_name: &str,
) -> Option<(SafetyLevel, &'static str, &'static str)> {
    match lower_name {
        "build" => {
            let has_marker = [
                "pubspec.yaml",
                "build.gradle",
                "build.gradle.kts",
                "CMakeLists.txt",
                "package.json",
            ]
            .iter()
            .any(|file| parent.join(file).is_file());
            has_marker.then_some((
                SafetyLevel::Safe,
                "build",
                "Compiled build output regenerated on next build",
            ))
        }
        "target" => parent.join("Cargo.toml").is_file().then_some((
            SafetyLevel::Safe,
            "target (Rust)",
            "Compiled Rust artifacts regenerated by cargo build",
        )),
        ".dart_tool" => parent.join("pubspec.yaml").is_file().then_some((
            SafetyLevel::Safe,
            ".dart_tool",
            "Dart/Flutter tool cache regenerated on pub get",
        )),
        ".next" => parent.join("package.json").is_file().then_some((
            SafetyLevel::Safe,
            ".next",
            "Next.js build cache regenerated on next dev/build",
        )),
        "__pycache__" => Some((
            SafetyLevel::Safe,
            "__pycache__",
            "Compiled Python bytecode cache",
        )),
        "node_modules" => parent.join("package.json").is_file().then_some((
            SafetyLevel::Review,
            "node_modules",
            "Installed npm packages (restore anytime via npm install)",
        )),
        _ => None,
    }
}

fn has_avd_subdir(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|entries| {
        entries.filter_map(Result::ok).any(|entry| {
            let path = entry.path();
            is_non_reparse_dir(&path)
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("avd"))
        })
    })
}

fn collect_duplicate_archives(
    out: &mut Vec<Discovery>,
    downloads: Option<&Path>,
    drives: &[storage::DriveInfo],
    cancel: &AtomicBool,
) {
    let mut roots = Vec::new();
    if let Some(downloads) = downloads
        && is_non_reparse_dir(downloads)
    {
        roots.push(downloads.to_path_buf());
    }
    for drive in drives {
        for name in ["Games", "Roms", "Programs"] {
            let path = drive.root.join(name);
            if is_non_reparse_dir(&path) {
                roots.push(path);
            }
        }
    }
    for root in roots {
        scan_duplicate_archives(&root, 2, MIN_DUPLICATE_ARCHIVE_BYTES, out, cancel);
    }
}

fn scan_duplicate_archives(
    root: &Path,
    max_depth: usize,
    min_bytes: u64,
    out: &mut Vec<Discovery>,
    cancel: &AtomicBool,
) {
    let mut stack = vec![(root.to_path_buf(), 0_usize)];
    while let Some((dir, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) || depth > max_depth {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut dir_names = HashSet::new();
        let mut archives = Vec::new();
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_attributes() & REPARSE_POINT != 0 {
                continue;
            }
            if meta.is_dir() {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                dir_names.insert(name);
                if depth < max_depth {
                    stack.push((path, depth + 1));
                }
            } else if meta.is_file() && meta.len() >= min_bytes {
                let is_archive = path.extension().is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("zip")
                        || ext.eq_ignore_ascii_case("rar")
                        || ext.eq_ignore_ascii_case("7z")
                });
                if is_archive {
                    archives.push((path, meta.len()));
                }
            }
        }
        for (archive_path, _) in archives {
            let Some(stem) = archive_path
                .file_stem()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
            else {
                continue;
            };
            if dir_names.contains(&stem) {
                let name = archive_path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Archive".to_owned());
                out.push(Discovery {
                    id: format!(
                        "dup:{}",
                        archive_path.to_string_lossy().to_ascii_lowercase()
                    ),
                    category: CleanCategory::Duplicates,
                    safety: SafetyLevel::Review,
                    title: format!("Duplicate Archive: {name}"),
                    detail: "Extracted folder exists alongside this archive".to_owned(),
                    requires_admin: false,
                    action: CleanAction::DeleteFile(archive_path),
                    min_bytes,
                });
            }
        }
    }
}

fn is_lock_error(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
    )
}

fn record_locked(
    path: &Path,
    size: u64,
    samples: &mut Vec<PathBuf>,
    skipped_files: &mut usize,
    skipped_bytes: &mut u64,
) {
    *skipped_files = skipped_files.saturating_add(1);
    *skipped_bytes = skipped_bytes.saturating_add(size);
    if samples.len() < MAX_LOCK_SAMPLE && path.is_file() {
        samples.push(path.to_path_buf());
    }
}

pub fn execute_clean(items: &[CleanItem], mode: DeleteMode, owner: usize) -> CleanOutcome {
    let mut outcome = CleanOutcome::default();
    let mut disk_cleanup_launched = false;
    let mut locked_samples = Vec::new();
    let cancel = AtomicBool::new(false);

    for item in items {
        match &item.action {
            CleanAction::EmptyRecycleBin => {
                let (before, _) = recycle_bin_stats();
                match empty_recycle_bin(owner as Handle) {
                    Ok(()) => {
                        let (after, _) = recycle_bin_stats();
                        outcome.removed_ids.insert(item.id.clone());
                        outcome.removed_count += 1;
                        outcome.freed_bytes = outcome
                            .freed_bytes
                            .saturating_add(before.saturating_sub(after));
                    }
                    Err(error) => {
                        if error.raw_os_error() == Some(ERROR_ACCESS_DENIED) {
                            outcome.needs_admin = true;
                        }
                        outcome
                            .failures
                            .push((item.title.clone(), error.to_string()));
                    }
                }
            }
            CleanAction::WindowsDiskCleanup(drive) => {
                if !disk_cleanup_launched {
                    match shell::open_disk_cleanup(*drive) {
                        Ok(()) => {
                            disk_cleanup_launched = true;
                            outcome.launched_disk_cleanup = true;
                        }
                        Err(error) => {
                            if error.raw_os_error() == Some(ERROR_ACCESS_DENIED) {
                                outcome.needs_admin = true;
                            }
                            outcome
                                .failures
                                .push((item.title.clone(), error.to_string()));
                        }
                    }
                }
            }
            CleanAction::DeleteFile(path) => {
                if !is_safe_clean_target(path) {
                    outcome.failures.push((
                        path.to_string_lossy().into_owned(),
                        "Blocked by safety policy (protected location or link)".to_owned(),
                    ));
                    continue;
                }
                let before = fs::symlink_metadata(path).map(|m| m.len()).unwrap_or(0);
                let result = match mode {
                    DeleteMode::RecycleBin => shell::recycle(path, owner),
                    DeleteMode::Permanent => remove_file_safe(path),
                };
                let still_exists = fs::symlink_metadata(path).is_ok();
                match result {
                    Ok(()) if !still_exists => {
                        outcome.removed_ids.insert(item.id.clone());
                        outcome.removed_count += 1;
                        outcome.freed_bytes = outcome.freed_bytes.saturating_add(before);
                    }
                    Ok(()) => {
                        record_locked(
                            path,
                            before,
                            &mut locked_samples,
                            &mut outcome.skipped_locked_files,
                            &mut outcome.skipped_locked_bytes,
                        );
                        outcome.retry_items.push(item.clone());
                    }
                    Err(error)
                        if (mode == DeleteMode::RecycleBin
                            && error.kind() == io::ErrorKind::Interrupted)
                            || is_lock_error(&error) =>
                    {
                        record_locked(
                            path,
                            before,
                            &mut locked_samples,
                            &mut outcome.skipped_locked_files,
                            &mut outcome.skipped_locked_bytes,
                        );
                        outcome.retry_items.push(item.clone());
                    }
                    Err(error) => {
                        if error.raw_os_error() == Some(ERROR_ACCESS_DENIED) {
                            outcome.needs_admin = true;
                        }
                        outcome
                            .failures
                            .push((path.to_string_lossy().into_owned(), error.to_string()));
                    }
                }
            }
            CleanAction::DeleteDirectory(path) => {
                if !is_safe_clean_target(path) {
                    outcome.failures.push((
                        path.to_string_lossy().into_owned(),
                        "Blocked by safety policy (protected location or link)".to_owned(),
                    ));
                    continue;
                }
                let (before, _) = dir_size_fast(path, &cancel);
                let skipped_before = outcome.skipped_locked_files;
                let mut access_denied = false;
                let mut hard_error: Option<io::Error> = None;

                match mode {
                    DeleteMode::RecycleBin => {
                        let _ = recycle_dir_checked(path, owner);
                        if path.exists() {
                            clear_dir_children_silent(
                                path,
                                owner,
                                0,
                                &mut locked_samples,
                                &mut outcome.skipped_locked_files,
                                &mut outcome.skipped_locked_bytes,
                                &mut access_denied,
                            );
                            let _ = fs::remove_dir(path);
                        }
                    }
                    DeleteMode::Permanent => {
                        hard_error = remove_dir_permanent_silent(
                            path,
                            &mut locked_samples,
                            &mut outcome.skipped_locked_files,
                            &mut outcome.skipped_locked_bytes,
                            &mut access_denied,
                        );
                    }
                }

                let (after, _) = if path.exists() {
                    dir_size_fast(path, &cancel)
                } else {
                    (0, 0)
                };
                outcome.freed_bytes = outcome
                    .freed_bytes
                    .saturating_add(before.saturating_sub(after));
                if access_denied {
                    outcome.needs_admin = true;
                }
                let item_skipped = outcome.skipped_locked_files.saturating_sub(skipped_before);
                if !path.exists() || after < MIN_ITEM_BYTES {
                    outcome.removed_ids.insert(item.id.clone());
                    outcome.removed_count += 1;
                } else if item_skipped > 0 {
                    outcome.retry_items.push(item.clone());
                }
                if let Some(error) = hard_error
                    && path.exists()
                {
                    outcome
                        .failures
                        .push((path.to_string_lossy().into_owned(), error.to_string()));
                }
            }
            CleanAction::ClearDirectoryContents(path) => {
                if !is_safe_clear_contents_target(path) {
                    outcome.failures.push((
                        path.to_string_lossy().into_owned(),
                        "Blocked by safety policy (protected location or link)".to_owned(),
                    ));
                    continue;
                }
                let (before, _) = dir_size_fast(path, &cancel);
                let skipped_before = outcome.skipped_locked_files;
                let mut access_denied = false;
                let mut child_errors = Vec::new();
                match mode {
                    DeleteMode::RecycleBin => {
                        clear_dir_children_silent(
                            path,
                            owner,
                            0,
                            &mut locked_samples,
                            &mut outcome.skipped_locked_files,
                            &mut outcome.skipped_locked_bytes,
                            &mut access_denied,
                        );
                    }
                    DeleteMode::Permanent => {
                        child_errors = clear_dir_children_permanent(
                            path,
                            &mut locked_samples,
                            &mut outcome.skipped_locked_files,
                            &mut outcome.skipped_locked_bytes,
                            &mut access_denied,
                        );
                    }
                }
                let (after, _) = dir_size_fast(path, &cancel);
                let freed = before.saturating_sub(after);
                outcome.freed_bytes = outcome.freed_bytes.saturating_add(freed);
                if access_denied {
                    outcome.needs_admin = true;
                }
                let item_skipped = outcome.skipped_locked_files.saturating_sub(skipped_before);
                if (child_errors.is_empty() && item_skipped == 0) || after < MIN_ITEM_BYTES {
                    outcome.removed_ids.insert(item.id.clone());
                    outcome.removed_count += 1;
                } else if item_skipped > 0 {
                    outcome.retry_items.push(item.clone());
                }
                if !child_errors.is_empty() {
                    let msg = format!(
                        "{} protected item(s) could not be removed",
                        child_errors.len()
                    );
                    outcome
                        .failures
                        .push((path.to_string_lossy().into_owned(), msg));
                }
            }
        }
    }

    if !locked_samples.is_empty() {
        outcome.locking_apps = process::find_locking_apps(&locked_samples);
    }

    outcome
}

fn clear_dir_children_silent(
    dir: &Path,
    owner: usize,
    depth: usize,
    samples: &mut Vec<PathBuf>,
    skipped_files: &mut usize,
    skipped_bytes: &mut u64,
    access_denied: &mut bool,
) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            if error.raw_os_error() == Some(ERROR_ACCESS_DENIED) {
                *access_denied = true;
            }
            return;
        }
    };
    let mut children = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let child = entry.path();
        let Ok(meta) = fs::symlink_metadata(&child) else {
            continue;
        };
        if meta.file_attributes() & REPARSE_POINT != 0
            || classify_path_protection(&child) != PathProtection::Deletable
        {
            continue;
        }
        children.push(child);
    }
    if children.is_empty() {
        return;
    }
    let _ = shell::recycle_batch_silent(&children, owner);

    for child in children {
        let Ok(meta) = fs::symlink_metadata(&child) else {
            continue;
        };
        if meta.file_attributes() & REPARSE_POINT != 0 {
            continue;
        }
        if meta.is_dir() && depth < MAX_SILENT_RECURSE_DEPTH {
            clear_dir_children_silent(
                &child,
                owner,
                depth + 1,
                samples,
                skipped_files,
                skipped_bytes,
                access_denied,
            );
            let _ = fs::remove_dir(&child);
        } else if meta.is_file() {
            record_locked(&child, meta.len(), samples, skipped_files, skipped_bytes);
        } else {
            let cancel = AtomicBool::new(false);
            let (sz, _) = dir_size_fast(&child, &cancel);
            record_locked(&child, sz, samples, skipped_files, skipped_bytes);
        }
    }
}

fn clear_dir_children_permanent(
    dir: &Path,
    samples: &mut Vec<PathBuf>,
    skipped_files: &mut usize,
    skipped_bytes: &mut u64,
    access_denied: &mut bool,
) -> Vec<String> {
    let mut errors = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            if error.raw_os_error() == Some(ERROR_ACCESS_DENIED) {
                *access_denied = true;
            }
            errors.push(error.to_string());
            return errors;
        }
    };
    for entry in entries.filter_map(Result::ok) {
        let child = entry.path();
        let Ok(meta) = fs::symlink_metadata(&child) else {
            continue;
        };
        if meta.file_attributes() & REPARSE_POINT != 0
            || classify_path_protection(&child) != PathProtection::Deletable
        {
            continue;
        }
        if meta.is_dir() {
            if let Some(error) = remove_dir_permanent_silent(
                &child,
                samples,
                skipped_files,
                skipped_bytes,
                access_denied,
            ) {
                errors.push(format!("{}: {error}", child.display()));
            }
        } else if let Err(error) = remove_file_safe(&child) {
            if is_lock_error(&error) {
                record_locked(&child, meta.len(), samples, skipped_files, skipped_bytes);
            } else {
                if error.raw_os_error() == Some(ERROR_ACCESS_DENIED) {
                    *access_denied = true;
                }
                errors.push(format!("{}: {error}", child.display()));
            }
        }
    }
    errors
}

fn recycle_dir_checked(path: &Path, owner: usize) -> io::Result<()> {
    if !is_non_reparse_dir(path) {
        return Err(io::Error::other("Directory is missing or uses a link"));
    }
    shell::recycle(path, owner)
}

fn clear_readonly_attr(path: &Path, attributes: u32) {
    if attributes & FILE_ATTRIBUTE_READONLY != 0 {
        let updated = attributes & !FILE_ATTRIBUTE_READONLY;
        // Updates only the read-only flag on the verified non-reparse path.
        unsafe {
            SetFileAttributesW(wide(path).as_ptr(), updated);
        }
    }
}

fn remove_file_safe(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    let attrs = meta.file_attributes();
    if attrs & REPARSE_POINT != 0 {
        return Err(io::Error::other(
            "Refusing to delete a link or reparse point",
        ));
    }
    clear_readonly_attr(path, attrs);
    fs::remove_file(path)
}

fn remove_dir_permanent_silent(
    root: &Path,
    samples: &mut Vec<PathBuf>,
    skipped_files: &mut usize,
    skipped_bytes: &mut u64,
    access_denied: &mut bool,
) -> Option<io::Error> {
    let root_meta = match fs::symlink_metadata(root) {
        Ok(meta) => meta,
        Err(error) => return Some(error),
    };
    if root_meta.file_attributes() & REPARSE_POINT != 0 || !root_meta.is_dir() {
        return Some(io::Error::other(
            "Refusing to remove a non-directory or reparse point",
        ));
    }
    let mut visit_stack = vec![root.to_path_buf()];
    let mut dir_order = Vec::new();
    let mut first_error: Option<io::Error> = None;

    while let Some(dir) = visit_stack.pop() {
        dir_order.push(dir.clone());
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) => {
                if error.raw_os_error() == Some(ERROR_ACCESS_DENIED) {
                    *access_denied = true;
                }
                first_error.get_or_insert(error);
                continue;
            }
        };
        for entry in entries.filter_map(Result::ok) {
            let child = entry.path();
            let meta = match fs::symlink_metadata(&child) {
                Ok(meta) => meta,
                Err(error) => {
                    first_error.get_or_insert(error);
                    continue;
                }
            };
            // Never descend into or follow junctions/symlinks.
            if meta.file_attributes() & REPARSE_POINT != 0 {
                continue;
            }
            if meta.is_dir() {
                visit_stack.push(child);
            } else if let Err(error) = remove_file_safe(&child) {
                if is_lock_error(&error) {
                    record_locked(&child, meta.len(), samples, skipped_files, skipped_bytes);
                } else {
                    if error.raw_os_error() == Some(ERROR_ACCESS_DENIED) {
                        *access_denied = true;
                    }
                    first_error.get_or_insert(error);
                }
            }
        }
    }

    for dir in dir_order.into_iter().rev() {
        if let Ok(meta) = fs::symlink_metadata(&dir) {
            clear_readonly_attr(&dir, meta.file_attributes());
        }
        if let Err(error) = fs::remove_dir(&dir)
            && error.raw_os_error() != Some(ERROR_DIR_NOT_EMPTY)
            && !is_lock_error(&error)
        {
            if error.raw_os_error() == Some(ERROR_ACCESS_DENIED) {
                *access_denied = true;
            }
            first_error.get_or_insert(error);
        }
    }

    first_error
}

pub fn is_non_reparse_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|meta| meta.is_dir() && meta.file_attributes() & REPARSE_POINT == 0)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PathProtection {
    Deletable,
    ContainerOnly,
    SystemLocked,
}

fn eq_or_under<'a>(key: &'a str, root: &str) -> Option<&'a str> {
    if key == root {
        Some("")
    } else {
        key.strip_prefix(root)?.strip_prefix('\\')
    }
}

fn is_protected_root_file(lower_name: &str) -> bool {
    matches!(
        lower_name,
        "pagefile.sys"
            | "hiberfil.sys"
            | "swapfile.sys"
            | "bootmgr"
            | "bootnxt"
            | "bootsect.bak"
            | "boot.ini"
            | "ntldr"
            | "io.sys"
            | "msdos.sys"
            | "dumpstack.log"
            | "dumpstack.log.tmp"
            | "autoexec.bat"
            | "config.sys"
    ) || lower_name.ends_with(".sys")
}

fn is_protected_leaf_file(lower_name: &str) -> bool {
    matches!(
        lower_name,
        "ntuser.dat"
            | "ntuser.dat.log1"
            | "ntuser.dat.log2"
            | "ntuser.ini"
            | "usrclass.dat"
            | "usrclass.dat.log1"
            | "usrclass.dat.log2"
            | "desktop.ini"
            | "bootmgr"
            | "pagefile.sys"
            | "hiberfil.sys"
            | "swapfile.sys"
            | "dumpstack.log"
            | "dumpstack.log.tmp"
    )
}

pub fn classify_path_protection(path: &Path) -> PathProtection {
    if !is_local_path(path) || path.components().count() < 3 {
        return PathProtection::SystemLocked;
    }
    let on_fixed = path
        .ancestors()
        .find(|root| root.components().count() == 2)
        .is_some_and(|root| {
            // Checked local DOS prefix and root form a volume root path.
            unsafe { GetDriveTypeW(wide(root).as_ptr()) == DRIVE_FIXED }
        });
    if !on_fixed {
        return PathProtection::SystemLocked;
    }

    let normalized = normalize_key(path);
    let comp_count = path.components().count();

    // Structural rules run before metadata reads because kernel-locked files
    // such as pagefile.sys may reject symlink_metadata with sharing violations.
    if let Some(Component::Normal(top)) = path.components().nth(2) {
        let top_lower = top.to_string_lossy().to_ascii_lowercase();
        if top_lower.starts_with('$')
            || matches!(
                top_lower.as_str(),
                "system volume information"
                    | "recovery"
                    | "boot"
                    | "efi"
                    | "perflogs"
                    | "config.msi"
                    | "msocache"
                    | "onedrivetemp"
                    | "windows.old"
                    | "documents and settings"
            )
        {
            return PathProtection::SystemLocked;
        }
        if comp_count == 3 && is_protected_root_file(&top_lower) {
            return PathProtection::SystemLocked;
        }
    }

    if let Some(leaf) = path
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        && is_protected_leaf_file(&leaf)
    {
        return PathProtection::SystemLocked;
    }

    if let Some(windows) = shell::known_folder(&shell::WINDOWS) {
        let win_key = normalize_key(&windows);
        if let Some(rel) = eq_or_under(&normalized, &win_key) {
            if matches!(
                rel,
                "temp" | "minidump" | "softwaredistribution" | "softwaredistribution\\download"
            ) {
                return PathProtection::ContainerOnly;
            }
            if rel.starts_with("temp\\")
                || rel.starts_with("minidump\\")
                || rel.starts_with("softwaredistribution\\download\\")
            {
                return check_metadata_protection(path, comp_count);
            }
            return PathProtection::SystemLocked;
        }
    }

    for id in [&shell::PROGRAM_FILES, &shell::PROGRAM_FILES_X86] {
        if let Some(pf) = shell::known_folder(id) {
            let pf_key = normalize_key(&pf);
            if let Some(rel) = eq_or_under(&normalized, &pf_key) {
                if rel.is_empty() || rel == "common files" {
                    return PathProtection::ContainerOnly;
                }
                let first = rel.split('\\').next().unwrap_or("");
                if matches!(
                    first,
                    "windowsapps"
                        | "modifiablewindowsapps"
                        | "windows defender"
                        | "windows nt"
                        | "windowspowershell"
                        | "reference assemblies"
                ) {
                    return PathProtection::SystemLocked;
                }
            }
        }
    }

    if let Some(data) = shell::known_folder(&shell::PROGRAM_DATA) {
        let data_key = normalize_key(&data);
        if let Some(rel) = eq_or_under(&normalized, &data_key) {
            if rel.is_empty() {
                return PathProtection::ContainerOnly;
            }
            let first = rel.split('\\').next().unwrap_or("");
            if matches!(first, "microsoft" | "package cache") {
                return PathProtection::SystemLocked;
            }
        }
    }

    if let Some(users) = shell::known_folder(&shell::USER_PROFILES) {
        let users_key = normalize_key(&users);
        if let Some(rel) = eq_or_under(&normalized, &users_key) {
            if rel.is_empty() {
                return PathProtection::ContainerOnly;
            }
            let parts: Vec<&str> = rel.split('\\').collect();
            let user = parts[0];
            if matches!(user, "default" | "default user" | "all users") {
                return if parts.len() == 1 {
                    PathProtection::ContainerOnly
                } else {
                    PathProtection::SystemLocked
                };
            }
            if parts.len() == 1 {
                return PathProtection::ContainerOnly;
            }
            let sub = parts[1..].join("\\");
            if matches!(
                sub.as_str(),
                "desktop"
                    | "documents"
                    | "downloads"
                    | "pictures"
                    | "videos"
                    | "music"
                    | "favorites"
                    | "contacts"
                    | "links"
                    | "saved games"
                    | "searches"
                    | "onedrive"
                    | "appdata"
                    | "appdata\\local"
                    | "appdata\\roaming"
                    | "appdata\\locallow"
                    | "appdata\\local\\temp"
                    | "appdata\\local\\crashdumps"
                    | "appdata\\local\\packages"
                    | "appdata\\local\\programs"
                    | "appdata\\local\\microsoft"
                    | "appdata\\roaming\\microsoft"
                    | "appdata\\locallow\\microsoft"
            ) {
                return PathProtection::ContainerOnly;
            }
            if sub == "appdata\\local\\microsoft\\windows"
                || sub.starts_with("appdata\\local\\microsoft\\windows\\")
                || sub == "appdata\\roaming\\microsoft\\windows"
                || sub.starts_with("appdata\\roaming\\microsoft\\windows\\")
            {
                return PathProtection::SystemLocked;
            }
        }
    }

    check_metadata_protection(path, comp_count)
}

fn check_metadata_protection(path: &Path, comp_count: usize) -> PathProtection {
    for part in path.ancestors().filter(|p| p.has_root()) {
        let Ok(meta) = fs::symlink_metadata(part) else {
            continue;
        };
        let attrs = meta.file_attributes();
        if attrs & REPARSE_POINT != 0 {
            return PathProtection::SystemLocked;
        }
        if part == path {
            if comp_count == 3 && attrs & FILE_ATTRIBUTE_SYSTEM != 0 {
                return PathProtection::SystemLocked;
            }
            if meta.is_file()
                && attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)
                    == (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)
            {
                return PathProtection::SystemLocked;
            }
        }
    }
    PathProtection::Deletable
}

pub fn is_safe_clean_target(path: &Path) -> bool {
    classify_path_protection(path) == PathProtection::Deletable
}

pub fn is_safe_clear_contents_target(path: &Path) -> bool {
    match classify_path_protection(path) {
        PathProtection::Deletable => true,
        PathProtection::SystemLocked => false,
        PathProtection::ContainerOnly => {
            let normalized = normalize_key(path);
            if let Some(windows) = shell::known_folder(&shell::WINDOWS) {
                let win_key = normalize_key(&windows);
                if matches!(
                    eq_or_under(&normalized, &win_key),
                    Some("temp" | "minidump" | "softwaredistribution\\download")
                ) {
                    return true;
                }
            }
            if let Some(users) = shell::known_folder(&shell::USER_PROFILES) {
                let users_key = normalize_key(&users);
                if let Some(rel) = eq_or_under(&normalized, &users_key) {
                    let parts: Vec<&str> = rel.split('\\').collect();
                    if parts.len() == 4
                        && matches!(
                            parts[1..].join("\\").as_str(),
                            "appdata\\local\\temp" | "appdata\\local\\crashdumps"
                        )
                    {
                        return true;
                    }
                }
            }
            false
        }
    }
}

fn normalize_key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "super-windows-smart-{}-{}",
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
    fn protects_windows_and_top_level_system_roots() {
        assert!(!is_safe_clean_target(Path::new(r"C:\")));
        assert!(!is_safe_clean_target(Path::new(r"C:\Windows")));
        assert!(!is_safe_clean_target(Path::new(r"C:\Windows\System32")));
        assert!(!is_safe_clean_target(Path::new(r"C:\Program Files")));
        assert!(!is_safe_clean_target(Path::new(r"C:\ProgramData")));
        assert!(!is_safe_clean_target(Path::new(r"C:\Users")));
        if let Some(profile) = shell::known_folder(&shell::PROFILE) {
            assert!(!is_safe_clean_target(&profile));
        }
        if let Some(windows) = shell::known_folder(&shell::WINDOWS) {
            assert!(!is_safe_clean_target(
                &windows.join("System32").join("drivers")
            ));
        }
    }

    #[test]
    fn detects_project_build_artifacts_and_older_versions() {
        let fixture = Fixture::new();
        let flutter_app = fixture.0.join("sample_flutter");
        fs::create_dir_all(flutter_app.join("build")).unwrap();
        fs::write(flutter_app.join("pubspec.yaml"), b"name: sample").unwrap();
        let rust_app = fixture.0.join("sample_rust");
        fs::create_dir_all(rust_app.join("target")).unwrap();
        fs::write(rust_app.join("Cargo.toml"), b"[package]\nname='x'").unwrap();
        let cancel = AtomicBool::new(false);
        let mut found = Vec::new();
        scan_project_root(&fixture.0, 3, &mut found, &cancel);
        assert_eq!(found.len(), 2);

        let ndk_root = fixture.0.join("ndk");
        fs::create_dir_all(ndk_root.join("26.1.109")).unwrap();
        fs::create_dir_all(ndk_root.join("29.0.142")).unwrap();
        fs::create_dir_all(ndk_root.join("28.2.136")).unwrap();
        let older = older_version_dirs(&ndk_root);
        let names: Vec<_> = older.into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, vec!["28.2.136", "26.1.109"]);
    }

    #[test]
    fn detects_duplicate_archives_next_to_extracted_folder() {
        let fixture = Fixture::new();
        let extracted = fixture.0.join("MyGame");
        fs::create_dir_all(&extracted).unwrap();
        fs::write(fixture.0.join("MyGame.zip"), vec![0_u8; 64]).unwrap();
        fs::write(fixture.0.join("OnlyArchive.zip"), vec![0_u8; 64]).unwrap();
        let cancel = AtomicBool::new(false);
        let mut found = Vec::new();
        scan_duplicate_archives(&fixture.0, 1, 10, &mut found, &cancel);
        assert_eq!(found.len(), 1);
        assert!(found[0].title.contains("MyGame.zip"));
    }

    #[test]
    fn permanent_cleanup_removes_disposable_fixture_tree() {
        let fixture = Fixture::new();
        let target = fixture.0.join("disposable_cache");
        fs::create_dir_all(target.join("nested")).unwrap();
        fs::write(target.join("nested").join("file.tmp"), vec![1_u8; 1024]).unwrap();
        let item = CleanItem {
            id: "test:disposable".to_owned(),
            category: CleanCategory::AppCache,
            safety: SafetyLevel::Safe,
            title: "Disposable".to_owned(),
            detail: String::new(),
            path_display: target.to_string_lossy().into_owned(),
            bytes: 1024,
            requires_admin: false,
            action: CleanAction::DeleteDirectory(target.clone()),
        };
        let outcome = execute_clean(&[item], DeleteMode::Permanent, 0);
        assert_eq!(outcome.removed_count, 1);
        assert_eq!(outcome.freed_bytes, 1024);
        assert!(outcome.failures.is_empty());
        assert!(!target.exists());
    }

    #[test]
    fn silent_cleanup_skips_locked_file_and_cleans_unlocked_siblings() {
        use std::os::windows::fs::OpenOptionsExt;
        let fixture = Fixture::new();
        let target = fixture.0.join("temp_mixed");
        fs::create_dir_all(&target).unwrap();
        let unlocked = target.join("unlocked.tmp");
        let locked = target.join("locked.tmp");
        fs::write(&unlocked, vec![1_u8; 1024]).unwrap();
        fs::write(&locked, vec![2_u8; 512]).unwrap();
        let lock_handle = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&locked)
            .unwrap();
        let item = CleanItem {
            id: "test:mixed-lock".to_owned(),
            category: CleanCategory::System,
            safety: SafetyLevel::Safe,
            title: "Mixed Temp".to_owned(),
            detail: String::new(),
            path_display: target.to_string_lossy().into_owned(),
            bytes: 1536,
            requires_admin: false,
            action: CleanAction::ClearDirectoryContents(target.clone()),
        };
        let outcome = execute_clean(&[item], DeleteMode::Permanent, 0);
        drop(lock_handle);
        assert!(!unlocked.exists());
        assert!(locked.exists());
        assert_eq!(outcome.skipped_locked_files, 1);
        assert_eq!(outcome.skipped_locked_bytes, 512);
        assert!(outcome.failures.is_empty());
    }

    #[test]
    fn classifies_system_files_and_core_containers_accurately() {
        for locked in [
            r"C:\",
            r"C:\Windows",
            r"C:\Windows\System32",
            r"C:\pagefile.sys",
            r"C:\hiberfil.sys",
            r"C:\swapfile.sys",
            r"C:\$Recycle.Bin",
            r"C:\System Volume Information",
            r"C:\Program Files\WindowsApps",
            r"C:\Users\Example\NTUSER.DAT",
        ] {
            assert_eq!(
                classify_path_protection(Path::new(locked)),
                PathProtection::SystemLocked,
                "{locked}"
            );
        }
        for container in [
            r"C:\Users",
            r"C:\Program Files",
            r"C:\Program Files (x86)",
            r"C:\ProgramData",
            r"C:\Windows\Temp",
            r"C:\Users\Example",
            r"C:\Users\Example\Desktop",
            r"C:\Users\Example\Downloads",
            r"C:\Users\Example\AppData",
            r"C:\Users\Example\AppData\Local",
            r"C:\Users\Example\AppData\Local\Temp",
        ] {
            assert_eq!(
                classify_path_protection(Path::new(container)),
                PathProtection::ContainerOnly,
                "{container}"
            );
        }
        let fixture = Fixture::new();
        let file = fixture.0.join("file.bin");
        fs::write(&file, b"ok").unwrap();
        assert_eq!(classify_path_protection(&file), PathProtection::Deletable);
        assert_eq!(
            classify_path_protection(Path::new(r"C:\Users\Example\Downloads\old-archive.zip")),
            PathProtection::Deletable
        );
        assert!(is_safe_clear_contents_target(Path::new(
            r"C:\Users\Example\AppData\Local\Temp"
        )));
        assert!(!is_safe_clear_contents_target(Path::new(
            r"C:\Users\Example\Downloads"
        )));
    }
}
