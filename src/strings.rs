use crate::cleaner::{CleanCategory, DeleteMode, SafetyLevel};
use crate::cleanup::{AppSizeReport, Kind};
use crate::inventory::{App, UninstallResult, Uninstaller};
use crate::repair::{
    DllLookupResult, FolderScanResult, PeScanResult, RepairCategory, RepairStatus, SfcVerifyReport,
    SfcVerifyStatus,
};
use crate::win::process::BlockingApp;

pub const TITLE: &str = "Super Windows";
pub const BRAND_SUBTITLE: &str = "Care for your PC";
pub const MODE_APPS: &str = "Apps";
pub const MODE_CLEAN: &str = "Smart Clean";
pub const MODE_ANALYZER: &str = "Disk Analyzer";
pub const MODE_REPAIR: &str = "System Repair";
pub const EYEBROW_APPS: &str = "APPLICATIONS";
pub const EYEBROW_CLEAN: &str = "SMART CLEAN";
pub const EYEBROW_ANALYZER: &str = "SPACE LENS";
pub const EYEBROW_REPAIR: &str = "SYSTEM REPAIR";
pub const HERO_BTN_SCAN: &str = "Scan";
pub const HERO_BTN_MAP: &str = "Map";
pub const TELEMETRY_DISK: &str = "Disk";
pub const TELEMETRY_MEMORY: &str = "Memory";
pub const TELEMETRY_CPU: &str = "CPU";

pub fn telemetry_disk_sub(free_bytes: u64) -> String {
    format!("{} free", format_bytes(free_bytes))
}

pub fn telemetry_memory_sub(used_bytes: u64) -> String {
    format!("{} used", format_bytes(used_bytes))
}

pub fn telemetry_cpu_sub(load_percent: u8) -> String {
    format!("{load_percent}% load")
}
pub const RESTART_ADMIN: &str = "Restart as Admin";
pub const ADMIN_BADGE: &str = "Admin";

pub const INSTALLED: &str = "Installed apps";
pub const SEARCH: &str = "Search installed apps";
pub const CLEAR_SEARCH: &str = "Clear";
pub const ALL: &str = "All apps";
pub const DESKTOP: &str = "Desktop";
pub const STORE: &str = "Store";
pub const NO_APPS: &str = "No matching apps";
pub const REFRESH: &str = "&Refresh";
pub const SORT_NAME: &str = "Sort: A–Z";
pub const SORT_SIZE: &str = "Sort: Size";
pub const SIZE_LOADING: &str = "Calculating total size…";
pub const SIZE_UNAVAILABLE: &str = "Total size unavailable";
pub const SETTINGS: &str = "Windows &Settings";
pub const APP_PROMPT: &str = "Select an app";
pub const PICK_APP: &str = "Choose an app from the list to see its version and removal options.";
pub const UNINSTALL: &str = "&Uninstall app";
pub const UNINSTALL_SETTINGS: &str = "Open Windows &Settings";
pub const CLEAN: &str = "Remove &selected";
pub const DONE: &str = "&Finish";
pub const CANCEL: &str = "&Cancel";
pub const CONFIRM: &str = "Confirm &removal";
pub const REVIEW: &str = "Review leftovers";
pub const REVIEW_PENDING: &str = "You choose which files and settings to keep.";
pub const REVIEW_WAIT_TITLE: &str = "Select an app to inspect";
pub const REVIEW_WAIT_HELP: &str = "Pick an app from the list to view its detected folders and settings, or uninstall it to clean leftovers.";
pub const PREVIEW_TITLE: &str = "Detected files and leftovers";
pub const PREVIEW_HELP: &str = "Detected locations for this app. After uninstall, anything left behind appears here for optional removal.";
pub const PREVIEW_LOADING_TITLE: &str = "Checking app locations…";
pub const PREVIEW_LOADING_HELP: &str =
    "Scanning known install folders, app data, shortcuts, and user settings.";
pub const PREVIEW_NONE_TITLE: &str = "No tracked locations detected";
pub const PREVIEW_NONE_HELP: &str = "No standalone app folders or user settings were found. Any leftovers will still be checked after uninstall.";
pub const PREVIEW_STORE_TITLE: &str = "Managed by Windows";
pub const PREVIEW_STORE_HELP: &str = "Microsoft Store apps are removed with their data by Windows. Detected install and package data folders are shown above.";
pub const REVIEW_EMPTY_TITLE: &str = "No leftovers found";
pub const REMAINING: &str = "Choose any remaining items you want to remove.";
pub const NO_LEFTOVERS: &str = "No eligible leftovers were found in the checked locations.";
pub const LOADING: &str = "Reading installed apps…";
pub const UNINSTALLING: &str = "Waiting for Windows or the app's uninstaller…";
pub const CLEANING: &str = "Removing selected leftovers…";
pub const SELECT_ITEMS: &str = "Check the items you want to remove first.";
pub const ERROR: &str = "Action could not be completed";
pub const CONFIRM_UNINSTALL: &str = "Uninstall this app?";
pub const CONFIRM_CLEANUP: &str = "Remove selected leftovers?";
pub const CONFIRM_CLOSE_TITLE: &str = "Close Super Windows?";
pub const CONFIRM_CLOSE_BUSY: &str =
    "A scan or operation is currently running. Are you sure you want to close Super Windows?";
pub const BACKUPS: &str = "Registry backups";
pub const WORKER_STOPPED: &str =
    "The background operation ended early. Refresh to review the current state.";
pub const STARTUP_FAILED: &str = "Windows could not open the application window.";
pub const INVENTORY_PARTIAL: &str = "Some installed apps could not be listed.";

// Smart Clean strings
pub const CLEAN_CATEGORIES: &str = "Categories";
pub const CLEAN_ALL_CATEGORIES: &str = "All categories";
pub const SCAN_PC: &str = "Scan PC";
pub const CANCEL_SCAN: &str = "Cancel scan";
pub const SCAN_CANCELED: &str = "Scan canceled.";
pub const SCANNING_PC: &str = "Scanning system, caches, developer folders, and projects…";
pub const CLEANING_ITEMS: &str = "Cleaning selected items…";
pub const CLEAN_SELECTED: &str = "Clean selected";
pub const SELECT_SAFE: &str = "Select safe";
pub const CLEAR_SELECTION: &str = "Clear selection";
pub const DISK_CLEANUP: &str = "Disk Cleanup";
pub const SHOW_IN_EXPLORER: &str = "Show in Explorer";
pub const CLEAN_ITEMS_TITLE: &str = "Reclaimable items";
pub const CLEAN_ITEMS_HELP: &str = "Review items carefully and check the ones you want to remove.";
pub const CLEAN_EMPTY_TITLE: &str = "Ready to scan";
pub const CLEAN_EMPTY_HELP: &str =
    "Click Scan PC to find temp files, app caches, developer artifacts, and duplicate archives.";
pub const CLEAN_NONE_TITLE: &str = "Nothing found in this category";
pub const CLEAN_NONE_HELP: &str = "Everything here looks clean or below the size threshold.";
pub const CONFIRM_SMART_CLEAN: &str = "Clean selected items?";
pub const CLOSE_APPS_TITLE: &str = "Close running apps before cleaning?";
pub const CLOSING_AND_CLEANING: &str = "Closing apps and cleaning selected items…";
pub const LOCKED_RETRY_TITLE: &str = "Some files are in use";
pub const ADMIN_NEEDED_HINT: &str =
    "Some items require administrator privileges. Click Restart as Admin to remove them.";
pub const CLEAN_NO_ITEMS: &str = "Check one or more items before cleaning.";
pub const DISK_CLEANUP_LAUNCHED: &str = "Windows Disk Cleanup opened for protected system files.";

// Disk Analyzer strings
pub const DRIVES_LABEL: &str = "Drives";
pub const SCAN_DRIVE: &str = "Scan drive";
pub const SCANNING_DISK: &str = "Scanning disk usage…";
pub const RECYCLING_ITEM: &str = "Moving selected item to Recycle Bin…";
pub const UP_FOLDER: &str = "Up";
pub const OPEN_FOLDER: &str = "Open folder";
pub const VIEW_FOLDERS: &str = "Largest folders";
pub const VIEW_FILES: &str = "Largest files";
pub const RECYCLE_ITEM: &str = "Recycle item";
pub const ANALYZER_TITLE: &str = "Storage breakdown";
pub const ANALYZER_HELP: &str = "Double-click any folder to drill down into its contents.";
pub const ANALYZER_EMPTY_TITLE: &str = "Select a drive to analyze";
pub const ANALYZER_EMPTY_HELP: &str =
    "Pick a drive on the left and click Scan drive to see where disk space is going.";
pub const CONFIRM_RECYCLE_PATH: &str = "Move this item to the Recycle Bin?";
pub const ANALYZER_NO_SELECTION: &str = "Select a folder or file from the list first.";

// System Repair strings
pub const REPAIR_CATEGORIES: &str = "Issues found";
pub const REPAIR_ALL_CATEGORIES: &str = "All issues";
pub const REPAIR_SEARCH_DLL: &str = "Search DLL (e.g. d3dx9_43.dll)";
pub const REPAIR_FIND_DLL: &str = "Find";
pub const SCAN_SYSTEM: &str = "Full scan";
pub const REPAIR_SELECTED: &str = "Repair selected";
pub const SELECT_MISSING: &str = "Select all";
pub const CHECK_EXE_DLLS: &str = "Check EXE / DLL";
pub const SCAN_FOLDER: &str = "Scan folder";
pub const REPAIR_ITEMS_TITLE: &str = "Missing or broken items";
pub const REPAIR_ITEMS_HELP: &str =
    "Only missing or incomplete items are shown. All downloads use official Microsoft signatures.";
pub const REPAIR_EMPTY_TITLE: &str = "Ready to scan Windows";
pub const REPAIR_HEALTHY_TITLE: &str = "No missing DLLs or runtimes found";
pub const REPAIR_HEALTHY_HELP: &str =
    "Run Verify Windows (SFC) for an official Microsoft check, or search a DLL / EXE / folder.";
pub const VERIFY_WINDOWS_SFC: &str = "Verify Windows (SFC)";
pub const SFC_ADMIN_TITLE: &str = "Administrator privileges required";
pub const SFC_ADMIN_PROMPT: &str = "Microsoft's Windows System File Checker (sfc /verifyonly) requires administrator privileges to inspect protected system files.\n\nRestart Super Windows as Administrator now?";
pub const SFC_RUNNING: &str = "Running Microsoft Windows Integrity Check (sfc /verifyonly)…";
pub const SFC_RESULT_TITLE: &str = "Windows Integrity Check (SFC)";

pub const CLEAN_SCAN_STAGES: [(&str, &str); 5] = [
    ("System & Temp", "Checking temp folders and Recycle Bin"),
    ("App & GPU Caches", "Inspecting browser and shader caches"),
    ("Developer Caches", "Scanning Gradle, Pub, npm, pip, and NuGet"),
    ("Project Build Junk", "Locating regenerable build artifacts"),
    ("Duplicate Archives", "Matching archives to extracted folders"),
];

pub const DISK_SCAN_STAGES: [(&str, &str); 4] = [
    ("Drive Layout", "Reading fixed volume capacity"),
    ("Folder Tree", "Walking top-level directories safely"),
    ("Parallel Sizing", "Measuring nested folders without reparse loops"),
    ("Largest Files", "Ranking biggest space consumers"),
];

pub const REPAIR_SCAN_STAGES: [(&str, &str); 4] = [
    ("VC++ Runtimes", "Checking 2005–2022 redistributables"),
    ("DirectX & Gaming", "Verifying D3DX, XInput, and XAudio DLLs"),
    (".NET & WebView2", "Inspecting installed runtime frameworks"),
    ("Core System DLLs", "Checking Windows system library presence"),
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
pub const REPAIR_SCANNING: &str =
    "Checking VC++ 2005–2022, DirectX, .NET 8/9, WebView2, and core Windows DLLs…";
pub const SCANNING_FOLDER: &str = "Scanning folder executables for missing DLLs…";
pub const REPAIR_RUNNING: &str = "Downloading and verifying official Microsoft repairs…";
pub const REPAIR_EMPTY_HELP: &str =
    "Click Full scan to detect missing runtimes, DirectX DLLs, or damaged Windows system files.";
pub const CONFIRM_REPAIR: &str = "Run selected repairs?";
pub const REPAIR_NO_ITEMS: &str = "Check one or more items to repair first.";
pub const PE_SCAN_TITLE: &str = "DLL Dependency Check";
pub const DLL_LOOKUP_TITLE: &str = "DLL Lookup Result";
pub const FOLDER_SCAN_TITLE: &str = "Folder DLL Scan";
pub const BADGE_PROTECTED: &str = "Protected";
pub const BADGE_OPEN_ONLY: &str = "Open inside";
pub const DISK_PROTECTED_STATUS: &str =
    "Protected Windows system item — cannot be deleted or moved to Recycle Bin.";
pub const DISK_CONTAINER_STATUS: &str =
    "Core folder — cannot be deleted itself. Double-click to open and clean items inside.";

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

pub fn app_size_summary(report: &AppSizeReport) -> String {
    if report.total_bytes == 0 {
        return SIZE_UNAVAILABLE.to_owned();
    }
    let prefix = if report.is_estimate { "~" } else { "" };
    let mut parts = vec![format!(
        "Total: {prefix}{}",
        format_bytes(report.total_bytes)
    )];
    if report.install_bytes > 0 {
        parts.push(format!(
            "Install: {prefix}{}",
            format_bytes(report.install_bytes)
        ));
    }
    if report.data_bytes > 0 {
        parts.push(format!("Data: {}", format_bytes(report.data_bytes)));
    }
    if report.cache_bytes > 0 {
        parts.push(format!("Cache: {}", format_bytes(report.cache_bytes)));
    }
    parts.join("  •  ")
}

pub fn clean_category(category: CleanCategory) -> &'static str {
    match category {
        CleanCategory::System => "System & Temp",
        CleanCategory::AppCache => "App & GPU Caches",
        CleanCategory::DevCache => "Developer Caches",
        CleanCategory::ProjectBuild => "Project Build Junk",
        CleanCategory::Duplicates => "Duplicate Archives",
    }
}

pub fn safety_label(safety: SafetyLevel) -> &'static str {
    match safety {
        SafetyLevel::Safe => "Safe",
        SafetyLevel::Review => "Review",
        SafetyLevel::SystemTool => "Windows Tool",
    }
}

pub fn delete_mode_label(mode: DeleteMode) -> &'static str {
    match mode {
        DeleteMode::RecycleBin => "Mode: Recycle Bin",
        DeleteMode::Permanent => "Mode: Direct delete",
    }
}

pub fn smart_summary_title(total_bytes: u64) -> String {
    format!("{} reclaimable", format_bytes(total_bytes))
}

pub fn smart_summary_details(
    selected_count: usize,
    selected_bytes: u64,
    total_count: usize,
    mode: DeleteMode,
) -> String {
    let mode_hint = match mode {
        DeleteMode::RecycleBin => "Recycle Bin mode (reversible)",
        DeleteMode::Permanent => "Direct delete mode (bypasses Recycle Bin)",
    };
    if selected_count == 0 {
        format!("{total_count} item(s) found  |  {mode_hint}")
    } else {
        format!(
            "{selected_count} selected ({})  |  {mode_hint}",
            format_bytes(selected_bytes)
        )
    }
}

pub fn smart_clean_button(selected_count: usize) -> String {
    if selected_count == 0 {
        CLEAN_SELECTED.to_owned()
    } else {
        format!("Clean selected ({selected_count})")
    }
}

pub fn smart_clean_warning(count: usize, bytes: u64, mode: DeleteMode, has_tool: bool) -> String {
    let action = match mode {
        DeleteMode::RecycleBin => "Files will be sent to the Recycle Bin when supported.",
        DeleteMode::Permanent => {
            "Direct delete is enabled: selected files will be permanently deleted."
        }
    };
    let tool = if has_tool {
        " Windows Disk Cleanup will also open for protected system items."
    } else {
        ""
    };
    format!(
        "{count} item(s) totaling {}. {action}{tool}",
        format_bytes(bytes)
    )
}

pub fn close_apps_before_clean(apps: &[BlockingApp]) -> String {
    let list = apps
        .iter()
        .map(|app| format!("• {}", app.name))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "These apps are currently running and may lock selected cache files:\n\n{list}\n\n• Yes — Close them and clean everything\n• No — Keep them open and skip locked files silently\n• Cancel — Do nothing"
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
        "Freed {} so far.\n\n{skipped_files} locked file(s) ({}) are still in use by:\n\n{list}\n\nClose these apps and retry cleaning the remaining items?",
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
            parts.push(format!("{skipped_locked} in-use file(s) skipped"));
        } else {
            let names: Vec<&str> = locking_apps.iter().map(|app| app.name.as_str()).collect();
            parts.push(format!(
                "{skipped_locked} in-use file(s) skipped ({})",
                names.join(", ")
            ));
        }
    }
    if failed > 0 {
        parts.push(format!("{failed} skipped/failed"));
    }
    if launched_tool {
        parts.push("Disk Cleanup launched".to_owned());
    }
    if needs_admin {
        parts.push("Restart as Admin for protected items".to_owned());
    }
    parts.join("  |  ")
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
            "Scanned: {}  |  Drive free: {}  |  {entry_count} {label}",
            format_bytes(scanned_bytes),
            format_bytes(free)
        ),
        None => format!(
            "Scanned: {}  |  {entry_count} {label}",
            format_bytes(scanned_bytes)
        ),
    }
}

pub fn recycle_path_warning(path: &str, bytes: u64) -> String {
    format!(
        "{path} ({}) will be moved to the Recycle Bin.",
        format_bytes(bytes)
    )
}

pub fn repair_category(category: RepairCategory) -> &'static str {
    match category {
        RepairCategory::Runtimes => "Runtime Libraries",
        RepairCategory::DirectX => "DirectX & Gaming",
        RepairCategory::SystemDlls => "System DLL Files",
        RepairCategory::AppScan => "App / DLL Search",
    }
}

pub fn repair_status_label(status: RepairStatus) -> &'static str {
    match status {
        RepairStatus::Missing => "Missing",
        RepairStatus::Incomplete => "Incomplete",
    }
}

pub fn repair_summary_title(issue_count: usize, _scanned_count: usize) -> String {
    if issue_count == 0 {
        "No issues found".to_owned()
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
        format!("{selected_count} selected  |  Official Microsoft downloads (signature verified)")
    } else if issue_count == 0 {
        format!("Verified {scanned_count} runtimes, DirectX, and core Windows DLLs")
    } else {
        format!("Scanned {scanned_count} components  |  Only missing or broken items are listed")
    }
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
        format!(
            "{} is present and valid on this PC:\n\n{paths}",
            result.query
        )
    } else if let Some(item) = &result.repair_item {
        format!(
            "{} was not found in Windows system folders.\n\nAdded to the repair list:\n• {}\n• {}",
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
            "Folder: {}\n\nScanned {} executable(s).\nFound {} missing DLL(s):\n{preview}\n\nAdded {added} item(s) to the repair list.",
            report.folder_name,
            report.files_scanned,
            report.missing_dlls.len()
        )
    }
}

pub fn repair_button(selected_count: usize) -> String {
    if selected_count == 0 {
        REPAIR_SELECTED.to_owned()
    } else {
        format!("Repair selected ({selected_count})")
    }
}

pub fn repair_warning(count: usize, needs_admin: bool) -> String {
    let admin = if needs_admin {
        " Some items require administrator privileges."
    } else {
        ""
    };
    format!(
        "{count} selected item(s). Downloads use official Microsoft servers with Authenticode signature verification.{admin}"
    )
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
    parts.join("  |  ")
}

pub fn sfc_verify_status(report: &SfcVerifyReport) -> String {
    match report.status {
        SfcVerifyStatus::Healthy => {
            "Windows Integrity Check passed — no violations found (sfc /verifyonly)".to_owned()
        }
        SfcVerifyStatus::ViolationsFound => {
            "Windows Integrity Check found violations — DISM + SFC repair added".to_owned()
        }
        SfcVerifyStatus::NeedsAdmin => {
            "Windows Integrity Check requires Administrator privileges".to_owned()
        }
        SfcVerifyStatus::Failed => {
            format!(
                "Windows Integrity Check finished with exit code {}",
                report.exit_code
            )
        }
    }
}

pub fn sfc_verify_message(report: &SfcVerifyReport) -> String {
    let detail = if report.detail.trim().is_empty() {
        String::new()
    } else {
        format!("\n\n{}", report.detail.trim())
    };
    match report.status {
        SfcVerifyStatus::Healthy => {
            format!(
                "Microsoft Windows Resource Protection verified your protected system files with no integrity violations.{detail}"
            )
        }
        SfcVerifyStatus::ViolationsFound => {
            format!(
                "Microsoft Windows Resource Protection found integrity violations.\n\nWindows System File Integrity (DISM + SFC) has been added and checked in the repair list.{detail}"
            )
        }
        SfcVerifyStatus::NeedsAdmin => {
            format!(
                "Administrator privileges are required to run sfc /verifyonly. Click Restart as Admin and try again.{detail}"
            )
        }
        SfcVerifyStatus::Failed => {
            format!(
                "Windows Integrity Check could not confirm system file status (exit code {}).{detail}",
                report.exit_code
            )
        }
    }
}

pub fn pe_scan_message(report: &PeScanResult, auto_selected: usize) -> String {
    let arch = if report.is_64bit { "64-bit" } else { "32-bit" };
    if report.missing_dlls.is_empty() {
        format!(
            "{} ({arch})\n\nScanned {} imported DLL(s).\nAll required DLLs were found on this PC!",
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
            format!(
                "\n\n{auto_selected} matching official Microsoft repair(s) were automatically checked."
            )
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
        Uninstaller::Package => "Microsoft Store / MSIX",
        Uninstaller::Executable { .. } => "Desktop app",
        Uninstaller::Settings => "Removal through Windows Settings",
    }
}

pub fn category(kind: Kind) -> &'static str {
    match kind {
        Kind::Cache => "Cache",
        Kind::InstalledFiles => "Installed files",
        Kind::AndroidData => "BlueStacks apps and instances",
        Kind::AppData => "App data",
        Kind::Shortcut => "Shortcut",
        Kind::RegistrySettings => "Registry settings",
    }
}

pub fn apps_count(shown: usize, total: usize) -> String {
    if shown == total {
        total.to_string()
    } else {
        format!("{shown} / {total}")
    }
}

pub fn selected_count(selected: usize, total: usize) -> String {
    format!("{selected} of {total} items selected")
}

pub fn cleanup_button(selected: usize) -> String {
    format!("Remove &selected ({selected})")
}

pub fn uninstall_warning(app: &App) -> String {
    let details = match app.uninstaller {
        Uninstaller::Package => {
            "Windows will remove this app and the data it manages for your account."
        }
        _ => "Its uninstaller may remove app data. You can review any leftovers separately.",
    };
    format!("{} will be uninstalled. {details}", app.name)
}

pub fn removal_warning(count: usize, has_android: bool, has_settings: bool) -> String {
    let android = if has_android {
        " This includes BlueStacks Android apps, instances, and local progress."
    } else {
        ""
    };
    let settings = if has_settings {
        " Registry settings are backed up first."
    } else {
        ""
    };
    format!(
        "{count} selected item(s). Files go to the Recycle Bin when supported.{android}{settings}"
    )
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
            "The app registration changed. Refresh and select the app again.".to_owned()
        }
        UninstallResult::Exit(code) => {
            format!("The uninstaller returned exit code {code}. Leftover cleanup was skipped.")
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
