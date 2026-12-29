use crate::cleaner::{CleanCategory, DeleteMode, SafetyLevel};
use crate::cleanup::{AppSizeReport, Kind};
use crate::inventory::{App, UninstallResult, Uninstaller};
use crate::repair::{
    DllLookupResult, FolderScanResult, PeScanResult, RepairCategory, RepairStatus, SfcVerifyReport,
    SfcVerifyStatus,
};
use crate::win::process::BlockingApp;

pub const TITLE: &str = "Super Windows";
pub const SIDEBAR_OVERVIEW: &str = "OVERVIEW";
pub const SIDEBAR_TOOLS: &str = "TOOLS";
pub const MODE_APPS: &str = "Apps";
pub const MODE_CLEAN: &str = "Smart Clean";
pub const MODE_ANALYZER: &str = "Disk Analyzer";
pub const MODE_REPAIR: &str = "System Repair";

pub const EYEBROW_APPS: &str = "APPLICATIONS";
pub const EYEBROW_CLEAN: &str = "SMART CLEAN";
pub const EYEBROW_ANALYZER: &str = "SPACE LENS";
pub const EYEBROW_REPAIR: &str = "SYSTEM REPAIR";

pub const HERO_TITLE_CLEAN: &str = "Everything your PC needs, in one scan";
pub const HERO_SUB_CLEAN: &str = "System junk, GPU and browser caches, dev build artifacts, and duplicate archives — checked safely.";
pub const HERO_TITLE_DISK: &str = "See what's taking up your disk";
pub const HERO_SUB_DISK: &str =
    "Fast parallel storage breakdown without following junctions or reparse points.";
pub const HERO_TITLE_REPAIR: &str = "Keep Windows runtimes & DLLs healthy";
pub const HERO_SUB_REPAIR: &str =
    "Verify VC++, DirectX, .NET, WebView2, and core system DLLs with official Microsoft repairs.";

pub const CLEAN_PILLS: [&str; 3] = ["One-click scan", "Recycle Bin default", "Safe rules"];
pub const DISK_PILLS: [&str; 3] = ["Storage map", "Drill down", "Reveal in Explorer"];
pub const REPAIR_PILLS: [&str; 3] = ["Official signatures", "EXE & folder scan", "SFC check"];

pub const HERO_BTN_SCAN: &str = "Scan";
pub const HERO_BTN_MAP: &str = "Map";
pub const RESCAN: &str = "Rescan";
pub const CANCEL_SCAN: &str = "Cancel scan";
pub const TELEMETRY_DISK: &str = "Disk";
pub const TELEMETRY_MEMORY: &str = "Memory";
pub const TELEMETRY_CPU: &str = "CPU";
pub const ADMIN_BADGE: &str = "Admin";
pub const SIDEBAR_SETTINGS: &str = "Settings";
pub const SIDEBAR_PORTFOLIO: &str = "Portfolio";
pub const SIDEBAR_GITHUB: &str = "GitHub";
pub const URL_PORTFOLIO: &str = "https://mostafa-hashem-portfolio.pages.dev/";
pub const URL_GITHUB: &str = "https://github.com/mostafa-hashem/super-windows";
pub const REVIEW_TITLE: &str = "Review leftovers";
pub const PREVIEW_TITLE: &str = "App locations";
pub const NO_LEFTOVERS_TITLE: &str = "No leftovers found";
pub const INFO_ONLY_BADGE: &str = "Info only";
pub const LOCAL_DISK_LABEL: &str = "Local Disk";

pub const SEARCH: &str = "Search installed apps…";
pub const ALL: &str = "All";
pub const DESKTOP: &str = "Desktop";
pub const STORE: &str = "Store";
pub const NO_APPS: &str = "No matching apps";
pub const NO_APPS_HELP: &str = "Try clearing the search query or switching filter tabs.";
pub const REFRESH: &str = "Refresh";
pub const SORT_NAME: &str = "Sort: A–Z";
pub const SORT_SIZE: &str = "Sort: Size";
const SIZE_UNAVAILABLE: &str = "Total size unavailable";
pub const UNINSTALL: &str = "Uninstall";
pub const UNINSTALL_SETTINGS: &str = "Open Settings";
pub const PREVIEW_TOGGLE: &str = "Inspect files";
pub const BACK_TO_APPS: &str = "Back to apps";
const CLEAN: &str = "Remove selected";
pub const DONE: &str = "Finish";
pub const CANCEL: &str = "Cancel";
pub const CONFIRM: &str = "Confirm";
pub const NO_LEFTOVERS: &str = "No eligible leftovers were found in checked locations.";
pub const PREVIEW_NONE_HELP: &str = "No standalone app folders or user settings detected.";
pub const PREVIEW_LOADING: &str = "Scanning install folders, caches, and shortcuts…";
pub const LOADING: &str = "Reading installed apps…";
pub const UNINSTALLING: &str = "Waiting for the app's uninstaller…";
pub const CLEANING: &str = "Removing selected leftovers…";
pub const SELECT_ITEMS: &str = "Check items you want to remove first.";
pub const ERROR: &str = "Action could not be completed";
pub const CONFIRM_UNINSTALL: &str = "Uninstall this app?";
pub const CONFIRM_CLEANUP: &str = "Remove selected leftovers?";
pub const CONFIRM_CLOSE_TITLE: &str = "Close Super Windows?";
pub const CONFIRM_CLOSE_BUSY: &str =
    "A scan or operation is currently running. Are you sure you want to close Super Windows?";
pub const BACKUPS: &str = "Registry backups";
pub const WORKER_STOPPED: &str = "The background task ended early. Rescan to refresh.";
pub const STARTUP_FAILED: &str = "Windows could not open the application window.";
pub const INVENTORY_PARTIAL: &str = "Some installed apps could not be listed.";

pub const CLEAN_ALL_SHORT: &str = "All";
pub const SCAN_CANCELED: &str = "Scan canceled.";
pub const SCANNING_PC: &str = "Scanning system, caches, developer folders, and projects…";
pub const CLEANING_ITEMS: &str = "Cleaning selected items…";
const CLEAN_SELECTED: &str = "Clean";
pub const SELECT_SAFE: &str = "Select safe";
pub const CLEAR_SELECTION: &str = "Clear";
pub const DISK_CLEANUP: &str = "Disk Cleanup";
pub const SHOW_IN_EXPLORER: &str = "Show in Explorer";
pub const CLEAN_NONE_TITLE: &str = "Nothing found in this category";
pub const CLEAN_NONE_HELP: &str = "Everything here looks clean or below the threshold.";
pub const CONFIRM_SMART_CLEAN: &str = "Clean selected items?";
pub const CLOSE_APPS_TITLE: &str = "Close running apps before cleaning?";
pub const CLOSING_AND_CLEANING: &str = "Closing apps and cleaning selected items…";
pub const LOCKED_RETRY_TITLE: &str = "Some files are in use";
pub const ADMIN_NEEDED_HINT: &str =
    "Some items require administrator privileges. Click Restart as Admin to remove them.";
pub const CLEAN_NO_ITEMS: &str = "Check one or more items before cleaning.";
pub const DISK_CLEANUP_LAUNCHED: &str = "Windows Disk Cleanup opened for protected items.";

pub const SCANNING_DISK: &str = "Scanning disk usage…";
pub const RECYCLING_ITEM: &str = "Moving selected item to Recycle Bin…";
pub const UP_FOLDER: &str = "Up";
pub const OPEN_FOLDER: &str = "Open";
pub const VIEW_FOLDERS: &str = "Folders";
pub const VIEW_FILES: &str = "Large files";
pub const RECYCLE_ITEM: &str = "Recycle";
pub const CONFIRM_RECYCLE_PATH: &str = "Move to Recycle Bin?";
pub const ANALYZER_NO_SELECTION: &str = "Select a folder or file first.";
pub const ANALYZER_NONE_TITLE: &str = "No items in this view";
pub const ANALYZER_NONE_HELP: &str = "Choose another drive or rescan to inspect storage.";

pub const REPAIR_SEARCH_DLL: &str = "Find DLL (e.g. d3dx9_43.dll)";
pub const REPAIR_FIND_DLL: &str = "Find";
const REPAIR_SELECTED: &str = "Repair";
pub const SELECT_MISSING: &str = "Select all";
pub const CHECK_EXE_DLLS: &str = "Check EXE";
pub const SCAN_FOLDER: &str = "Scan folder";
pub const REPAIR_HEALTHY_TITLE: &str = "No missing DLLs or runtimes found";
pub const REPAIR_HEALTHY_HELP: &str =
    "Run Verify Windows (SFC) for an official check, or inspect a DLL, EXE, or folder.";
pub const VERIFY_WINDOWS_SFC: &str = "Verify SFC";
pub const SFC_ADMIN_TITLE: &str = "Administrator privileges required";
pub const SFC_ADMIN_PROMPT: &str = "Microsoft's Windows System File Checker (sfc /verifyonly) requires administrator privileges to inspect protected system files.\n\nRestart Super Windows as Administrator now?";
pub const SFC_RUNNING: &str = "Running sfc /verifyonly (read-only)…";
pub const SFC_RESULT_TITLE: &str = "Windows Integrity Check (SFC)";
pub const REPAIR_SCANNING: &str = "Checking VC++, DirectX, .NET, WebView2, and core DLLs…";
pub const SCANNING_FOLDER: &str = "Scanning folder executables for missing DLLs…";
pub const REPAIR_RUNNING: &str = "Downloading and verifying official Microsoft repairs…";
pub const CONFIRM_REPAIR: &str = "Run selected repairs?";
pub const REPAIR_NO_ITEMS: &str = "Check one or more items to repair first.";
pub const PE_SCAN_TITLE: &str = "DLL Dependency Check";
pub const DLL_LOOKUP_TITLE: &str = "DLL Lookup Result";
pub const FOLDER_SCAN_TITLE: &str = "Folder DLL Scan";
pub const BADGE_PROTECTED: &str = "Protected";
pub const BADGE_OPEN_ONLY: &str = "Open inside";
pub const DISK_PROTECTED_STATUS: &str = "Protected Windows item — cannot be deleted.";
pub const DISK_CONTAINER_STATUS: &str =
    "Core folder — double-click to open and inspect items inside.";
const MODE_RECYCLE_SHORT: &str = "Recycle Bin";
const MODE_DIRECT_SHORT: &str = "Direct delete";

pub const CLEAN_SCAN_STAGES: [(&str, &str); 5] = [
    ("System & Temp", "Checking temp folders and Recycle Bin"),
    ("App & GPU Caches", "Inspecting browser and shader caches"),
    (
        "Developer Caches",
        "Scanning Gradle, Pub, npm, pip, and NuGet",
    ),
    ("Project Build Junk", "Locating regenerable build artifacts"),
    (
        "Duplicate Archives",
        "Matching archives to extracted folders",
    ),
];

pub const DISK_SCAN_STAGES: [(&str, &str); 4] = [
    ("Drive Layout", "Reading fixed volume capacity"),
    ("Folder Tree", "Walking top-level directories safely"),
    (
        "Parallel Sizing",
        "Measuring nested folders without reparse loops",
    ),
    ("Largest Files", "Ranking biggest space consumers"),
];

pub const REPAIR_SCAN_STAGES: [(&str, &str); 4] = [
    ("VC++ Runtimes", "Checking 2005–2022 redistributables"),
    (
        "DirectX & Gaming",
        "Verifying D3DX, XInput, and XAudio DLLs",
    ),
    (".NET & WebView2", "Inspecting installed runtime frameworks"),
    (
        "Core System DLLs",
        "Checking Windows system library presence",
    ),
];

pub const APPS_SCAN_STAGES: [(&str, &str); 3] = [
    ("Desktop Registry", "Reading Win32 uninstall entries"),
    ("Store Packages", "Querying Microsoft Store & MSIX apps"),
    ("Icons & Sizes", "Preparing app list and size estimates"),
];

pub const SCAN_HEADER_CLEAN: &str = "Scanning your PC…";
pub const SCAN_HEADER_DISK: &str = "Mapping disk space…";
pub const SCAN_HEADER_REPAIR: &str = "Scanning Windows health…";
pub const SCAN_HEADER_APPS: &str = "Scanning installed apps…";
pub const SCAN_HEADER_SFC: &str = "Verifying Windows files…";

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let value = bytes as f64;
    if value >= TB {
        format!("{:.2} TB", value / TB)
    } else if value >= GB {
        format!("{:.2} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn telemetry_disk_sub(free_bytes: u64) -> String {
    format!("{} free", format_bytes(free_bytes))
}

pub fn telemetry_memory_sub(used_bytes: u64, total_bytes: u64) -> String {
    if total_bytes > 0 {
        format!(
            "{} / {}",
            format_bytes(used_bytes),
            format_bytes(total_bytes)
        )
    } else {
        format!("{} used", format_bytes(used_bytes))
    }
}

pub fn telemetry_cpu_sub(load_percent: u8) -> String {
    format!("{load_percent}% load")
}

fn app_size_summary(report: &AppSizeReport) -> String {
    if report.total_bytes == 0 {
        return SIZE_UNAVAILABLE.to_owned();
    }
    let prefix = if report.is_estimate { "~" } else { "" };
    format!("Total {prefix}{}", format_bytes(report.total_bytes))
}

pub fn clean_category_short(category: CleanCategory) -> &'static str {
    match category {
        CleanCategory::System => "System",
        CleanCategory::AppCache => "App & GPU",
        CleanCategory::DevCache => "Developer",
        CleanCategory::ProjectBuild => "Build Junk",
        CleanCategory::Duplicates => "Duplicates",
    }
}

pub fn safety_label(safety: SafetyLevel) -> &'static str {
    match safety {
        SafetyLevel::Safe => "Safe",
        SafetyLevel::Review => "Review",
        SafetyLevel::SystemTool => "System Tool",
    }
}

pub fn delete_mode_short(mode: DeleteMode) -> &'static str {
    match mode {
        DeleteMode::RecycleBin => MODE_RECYCLE_SHORT,
        DeleteMode::Permanent => MODE_DIRECT_SHORT,
    }
}

pub fn smart_summary_title(total_bytes: u64) -> String {
    format!("{} of junk found", format_bytes(total_bytes))
}

pub fn smart_summary_details(
    selected_count: usize,
    selected_bytes: u64,
    total_count: usize,
    mode: DeleteMode,
) -> String {
    let mode_hint = match mode {
        DeleteMode::RecycleBin => "Files move to Recycle Bin by default",
        DeleteMode::Permanent => "Direct delete enabled — files skip Recycle Bin",
    };
    if selected_count == 0 {
        format!("{total_count} item(s)  •  {mode_hint}")
    } else {
        format!(
            "{selected_count} selected ({})  •  {mode_hint}",
            format_bytes(selected_bytes)
        )
    }
}

pub fn smart_clean_button(selected_bytes: u64, selected_count: usize) -> String {
    if selected_count == 0 {
        CLEAN_SELECTED.to_owned()
    } else {
        format!("Clean  {}", format_bytes(selected_bytes))
    }
}

pub fn smart_clean_warning(count: usize, bytes: u64, mode: DeleteMode, has_tool: bool) -> String {
    let action = match mode {
        DeleteMode::RecycleBin => "Moves to Recycle Bin when supported.",
        DeleteMode::Permanent => "Permanent direct delete is enabled.",
    };
    let tool = if has_tool {
        " Opens Disk Cleanup for protected items."
    } else {
        ""
    };
    format!("{count} item(s) ({}). {action}{tool}", format_bytes(bytes))
}

pub fn close_apps_before_clean(apps: &[BlockingApp]) -> String {
    let list = apps
        .iter()
        .map(|app| format!("• {}", app.name))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "These apps are currently running and may lock selected cache files:\n\n{list}\n\n\
         • Yes — Close them and clean everything\n\
         • No — Keep them open and skip locked files\n\
         • Cancel — Do nothing"
    )
}

pub fn locked_retry_prompt(
    freed_bytes: u64,
    skipped_files: usize,
    skipped_bytes: u64,
    apps: &[BlockingApp],
) -> String {
    let list = apps
        .iter()
        .map(|app| format!("• {}", app.name))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "Freed {} so far.\n\n{skipped_files} locked file(s) ({}) are still in use by:\n\n\
         {list}\n\nClose these apps and retry cleaning the remaining items?",
        format_bytes(freed_bytes),
        format_bytes(skipped_bytes)
    )
}

pub fn smart_clean_result(
    removed: usize,
    freed_bytes: u64,
    skipped_locked: usize,
    locking_apps: &[BlockingApp],
    failed: usize,
    launched_tool: bool,
    needs_admin: bool,
) -> String {
    let mut parts = vec![format!(
        "Cleaned {removed} item(s), freed {}",
        format_bytes(freed_bytes)
    )];
    if skipped_locked > 0 {
        if locking_apps.is_empty() {
            parts.push(format!("{skipped_locked} in-use skipped"));
        } else {
            let names: Vec<&str> = locking_apps.iter().map(|app| app.name.as_str()).collect();
            parts.push(format!("{skipped_locked} locked ({})", names.join(", ")));
        }
    }
    if failed > 0 {
        parts.push(format!("{failed} failed"));
    }
    if launched_tool {
        parts.push("Disk Cleanup opened".to_owned());
    }
    if needs_admin {
        parts.push("Restart as Admin for protected items".to_owned());
    }
    parts.join("  •  ")
}

pub fn apps_header_title(count: usize) -> String {
    format!("{count} apps installed")
}

pub fn apps_header_sub(selected: Option<&App>, size_report: Option<&AppSizeReport>) -> String {
    let Some(app) = selected else {
        return "Select an app to uninstall, inspect its files, or review leftovers.".to_owned();
    };
    let mut parts = vec![app.name.clone(), app_type(app).to_owned()];
    if !app.version.is_empty() {
        parts.push(app.version.clone());
    }
    if let Some(r) = size_report
        && r.total_bytes > 0
    {
        parts.push(app_size_summary(r));
    }
    parts.join("  •  ")
}

pub fn analyzer_details(
    scanned_bytes: u64,
    free_bytes: Option<u64>,
    entry_count: usize,
    showing_files: bool,
) -> String {
    let label = if showing_files {
        "large file(s)"
    } else {
        "item(s)"
    };
    match free_bytes {
        Some(free) => format!(
            "Scanned {}  •  {} free  •  {entry_count} {label}",
            format_bytes(scanned_bytes),
            format_bytes(free)
        ),
        None => format!(
            "Scanned {}  •  {entry_count} {label}",
            format_bytes(scanned_bytes)
        ),
    }
}

pub fn recycle_path_warning(path: &str, bytes: u64) -> String {
    format!("{path} ({}) will move to Recycle Bin.", format_bytes(bytes))
}

pub fn repair_category_short(category: RepairCategory) -> &'static str {
    match category {
        RepairCategory::Runtimes => "Runtimes",
        RepairCategory::DirectX => "DirectX",
        RepairCategory::SystemDlls => "System DLLs",
        RepairCategory::AppScan => "App Scan",
    }
}

pub fn repair_status_label(status: RepairStatus) -> &'static str {
    match status {
        RepairStatus::Missing => "Missing",
        RepairStatus::Incomplete => "Incomplete",
    }
}

pub fn repair_summary_title(issue_count: usize) -> String {
    if issue_count == 0 {
        "System looks healthy".to_owned()
    } else {
        format!("{issue_count} issue(s) to repair")
    }
}

pub fn repair_summary_details(
    selected_count: usize,
    issue_count: usize,
    scanned_count: usize,
) -> String {
    if selected_count > 0 {
        format!("{selected_count} selected  •  Official Microsoft downloads")
    } else if issue_count == 0 {
        format!("Verified {scanned_count} runtimes, DirectX, and core DLLs")
    } else {
        format!("Scanned {scanned_count} components  •  Only missing items are listed")
    }
}

pub fn repair_button(selected_count: usize) -> String {
    if selected_count == 0 {
        REPAIR_SELECTED.to_owned()
    } else {
        format!("Repair  ({selected_count})")
    }
}

pub fn repair_warning(count: usize, needs_admin: bool) -> String {
    let admin = if needs_admin {
        " Admin rights required for some items."
    } else {
        ""
    };
    format!("{count} item(s). Downloads are Authenticode-verified from Microsoft.{admin}")
}

pub fn repair_result(fixed: usize, failed: usize, needs_reboot: bool, needs_admin: bool) -> String {
    let mut parts = vec![format!("Completed {fixed} repair(s)")];
    if failed > 0 {
        parts.push(format!("{failed} failed/skipped"));
    }
    if needs_reboot {
        parts.push("Restart PC to finish".to_owned());
    }
    if needs_admin {
        parts.push("Restart as Admin required".to_owned());
    }
    parts.join("  •  ")
}

pub fn dll_lookup_message(result: &DllLookupResult) -> String {
    if result.query.is_empty() {
        return "Type a DLL filename first (for example: d3dx9_43.dll or vcruntime140.dll)."
            .to_owned();
    }
    if !result.found_paths.is_empty() {
        let paths = result
            .found_paths
            .iter()
            .take(5)
            .map(|p| format!("• {}", p.display()))
            .collect::<Vec<_>>()
            .join("\n");
        format!("{} is present on this PC:\n\n{paths}", result.query)
    } else if let Some(item) = &result.repair_item {
        format!(
            "{} was not found in system folders.\n\nAdded to repair list:\n• {}\n• {}",
            result.query, item.title, item.status_note
        )
    } else {
        format!("{} was not found on this PC.", result.query)
    }
}

pub fn folder_scan_message(report: &FolderScanResult, added: usize) -> String {
    if report.missing_dlls.is_empty() {
        format!(
            "Folder: {}\n\nScanned {} executable(s).\nAll required DLL dependencies were found!",
            report.folder_name, report.files_scanned
        )
    } else {
        let preview = report
            .missing_dlls
            .iter()
            .take(12)
            .map(|d| format!("• {d}"))
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "Folder: {}\n\nScanned {} executable(s).\nFound {} missing DLL(s):\n{preview}\n\n\
             Added {added} item(s) to the repair list.",
            report.folder_name,
            report.files_scanned,
            report.missing_dlls.len()
        )
    }
}

pub fn sfc_verify_status(report: &SfcVerifyReport) -> String {
    match report.status {
        SfcVerifyStatus::Healthy => "SFC passed — no integrity violations".to_owned(),
        SfcVerifyStatus::ViolationsFound => "SFC found violations — repair added".to_owned(),
        SfcVerifyStatus::NeedsAdmin => "SFC requires Administrator privileges".to_owned(),
        SfcVerifyStatus::Failed => format!("SFC finished with exit code {}", report.exit_code),
    }
}

pub fn sfc_verify_message(report: &SfcVerifyReport) -> String {
    let detail = if report.detail.trim().is_empty() {
        String::new()
    } else {
        format!("\n\n{}", report.detail.trim())
    };
    match report.status {
        SfcVerifyStatus::Healthy => format!(
            "Microsoft Windows Resource Protection verified your protected system files with no \
             integrity violations.{detail}"
        ),
        SfcVerifyStatus::ViolationsFound => format!(
            "Microsoft Windows Resource Protection found integrity violations.\n\nDISM + SFC \
             repair has been added and checked in the repair list.{detail}"
        ),
        SfcVerifyStatus::NeedsAdmin => format!(
            "Administrator privileges are required to run sfc /verifyonly. Click Restart as Admin \
             and try again.{detail}"
        ),
        SfcVerifyStatus::Failed => format!(
            "Windows Integrity Check could not confirm status (exit code {}).{detail}",
            report.exit_code
        ),
    }
}

pub fn pe_scan_message(report: &PeScanResult, auto_selected: usize) -> String {
    let arch = if report.is_64bit { "64-bit" } else { "32-bit" };
    if report.missing_dlls.is_empty() {
        format!(
            "{} ({arch})\n\nScanned {} imported DLL(s).\nAll required DLLs were found!",
            report.file_name, report.total_imports
        )
    } else {
        let missing_list = report
            .missing_dlls
            .iter()
            .take(12)
            .map(|d| format!("• {d}"))
            .collect::<Vec<_>>()
            .join("\n");
        let rec_note = if auto_selected > 0 {
            format!("\n\n{auto_selected} matching Microsoft repair(s) were checked automatically.")
        } else {
            "\n\nNo matching Microsoft runtime package was identified automatically.".to_owned()
        };
        format!(
            "{} ({arch})\n\nMissing {} of {} imported DLL(s):\n{missing_list}{rec_note}",
            report.file_name,
            report.missing_dlls.len(),
            report.total_imports
        )
    }
}

pub fn app_type(app: &App) -> &'static str {
    match app.uninstaller {
        Uninstaller::Msi(_) => "Windows Installer",
        Uninstaller::Package => "Microsoft Store",
        Uninstaller::Executable { .. } => "Desktop app",
        Uninstaller::Settings => "Windows Settings",
    }
}

pub fn category(kind: Kind) -> &'static str {
    match kind {
        Kind::Cache => "Cache",
        Kind::InstalledFiles => "Installed files",
        Kind::AndroidData => "BlueStacks data",
        Kind::AppData => "App data",
        Kind::Shortcut => "Shortcut",
        Kind::RegistrySettings => "Registry settings",
    }
}

pub fn cleanup_button(selected: usize) -> String {
    if selected == 0 {
        CLEAN.to_owned()
    } else {
        format!("Remove  ({selected})")
    }
}

pub fn uninstall_warning(app: &App) -> String {
    let details = match app.uninstaller {
        Uninstaller::Package => "Windows removes this app and its managed data.",
        _ => "You can review any leftover files separately afterwards.",
    };
    format!("Uninstall {}? {details}", app.name)
}

pub fn removal_warning(count: usize, has_android: bool, has_settings: bool) -> String {
    let android = if has_android {
        " Includes BlueStacks data."
    } else {
        ""
    };
    let settings = if has_settings {
        " Registry keys backed up first."
    } else {
        ""
    };
    format!("{count} item(s). Moves to Recycle Bin when supported.{android}{settings}")
}

pub fn uninstall_result(result: UninstallResult) -> String {
    match result {
        UninstallResult::Removed => "Windows confirmed that the app was uninstalled.".to_owned(),
        UninstallResult::RestartRequired => {
            "The uninstaller requested a restart. Leftover cleanup was skipped.".to_owned()
        }
        UninstallResult::StillRegistered => {
            "Windows still lists the app. Leftover cleanup was skipped.".to_owned()
        }
        UninstallResult::Changed => {
            "The app registration changed. Refresh and select again.".to_owned()
        }
        UninstallResult::Exit(code) => {
            format!("Uninstaller exited with code {code}. Leftover cleanup was skipped.")
        }
    }
}

pub fn cleanup_result(removed: usize, failed: usize, skipped: usize) -> String {
    format!("{removed} removed, {failed} failed, {skipped} skipped.")
}

#[cfg(test)]
mod tests {
    use super::format_bytes;

    #[test]
    fn formats_byte_units_cleanly() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.00 GB");
    }
}
