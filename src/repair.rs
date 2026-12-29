use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::win::registry::{Hive, Key, View};
use crate::win::{shell, storage, system_directory};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const REPARSE_POINT: u32 = 0x0400;
const MAX_PE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_FOLDER_EXES: usize = 64;
const MAX_FOLDER_DEPTH: usize = 3;
const ERROR_REBOOT_REQUIRED: i32 = 3010;
const ERROR_REBOOT_INITIATED: i32 = 1641;
const ERROR_NEWER_VERSION_INSTALLED: i32 = 1638;

const VC14_X64_URL: &str = "https://aka.ms/vs/17/release/vc_redist.x64.exe";
const VC14_X86_URL: &str = "https://aka.ms/vs/17/release/vc_redist.x86.exe";
const VC13_X64_URL: &str = "https://aka.ms/highdpimfc2013x64enu";
const VC13_X86_URL: &str = "https://aka.ms/highdpimfc2013x86enu";
const VC12_X64_URL: &str = "https://download.microsoft.com/download/1/6/B/16B06F60-3B20-4FF2-B699-5E9B7962F9AE/VSU_4/vcredist_x64.exe";
const VC12_X86_URL: &str = "https://download.microsoft.com/download/1/6/B/16B06F60-3B20-4FF2-B699-5E9B7962F9AE/VSU_4/vcredist_x86.exe";
const VC10_X64_URL: &str = "https://download.microsoft.com/download/1/6/5/165255E7-1014-4D0A-B094-B6A430A6BFFC/vcredist_x64.exe";
const VC10_X86_URL: &str = "https://download.microsoft.com/download/1/6/5/165255E7-1014-4D0A-B094-B6A430A6BFFC/vcredist_x86.exe";
const VC08_X64_URL: &str = "https://download.microsoft.com/download/5/D/8/5D8C65CB-C849-4025-8E95-C3966CAFD8AE/vcredist_x64.exe";
const VC08_X86_URL: &str = "https://download.microsoft.com/download/5/D/8/5D8C65CB-C849-4025-8E95-C3966CAFD8AE/vcredist_x86.exe";
const VC05_X64_URL: &str = "https://download.microsoft.com/download/8/B/4/8B42259F-5D70-43F4-AC2E-4B208FD8D66A/vcredist_x64.EXE";
const VC05_X86_URL: &str = "https://download.microsoft.com/download/8/B/4/8B42259F-5D70-43F4-AC2E-4B208FD8D66A/vcredist_x86.EXE";
const WEBVIEW2_URL: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
const DOTNET8_X64_URL: &str = "https://aka.ms/dotnet/8.0/windowsdesktop-runtime-win-x64.exe";
const DOTNET9_X64_URL: &str = "https://aka.ms/dotnet/9.0/windowsdesktop-runtime-win-x64.exe";
const DIRECTX_URL: &str = "https://download.microsoft.com/download/1/7/1/1718CCC4-6315-4D8E-9543-8E28A4E18C4C/dxwebsetup.exe";

const DX_LEGACY_DLLS: &[&str] = &[
    "d3dx9_43.dll",
    "d3dx10_43.dll",
    "d3dx11_43.dll",
    "xinput1_3.dll",
    "X3DAudio1_7.dll",
    "XAudio2_7.dll",
    "d3dcompiler_43.dll",
];

const CORE_SYSTEM_DLLS: &[&str] = &[
    "kernel32.dll",
    "user32.dll",
    "gdi32.dll",
    "advapi32.dll",
    "shell32.dll",
    "ole32.dll",
    "oleaut32.dll",
    "comctl32.dll",
    "comdlg32.dll",
    "ucrtbase.dll",
    "msvcrt.dll",
    "ws2_32.dll",
    "winhttp.dll",
    "crypt32.dll",
    "d3d11.dll",
    "d3d12.dll",
    "dxgi.dll",
    "d2d1.dll",
    "dwrite.dll",
    "opengl32.dll",
    "xinput1_4.dll",
    "xinput9_1_0.dll",
    "bcrypt.dll",
    "ncrypt.dll",
    "secur32.dll",
    "netapi32.dll",
    "iphlpapi.dll",
    "dbghelp.dll",
    "version.dll",
    "shlwapi.dll",
    "uxtheme.dll",
    "dwmapi.dll",
    "propsys.dll",
    "rpcrt4.dll",
    "wintrust.dll",
    "msi.dll",
    "cabinet.dll",
    "setupapi.dll",
    "winmm.dll",
    "dsound.dll",
    "mfplat.dll",
];

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum RepairCategory {
    Runtimes,
    DirectX,
    SystemDlls,
    AppScan,
}

impl RepairCategory {
    pub const ALL: [Self; 4] = [
        Self::Runtimes,
        Self::DirectX,
        Self::SystemDlls,
        Self::AppScan,
    ];
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum RepairStatus {
    Missing,
    Incomplete,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RepairAction {
    OfficialInstaller {
        url: &'static str,
        filename: &'static str,
        args: &'static str,
    },
    WindowsSystemRepair,
    InfoOnly,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepairItem {
    pub id: String,
    pub category: RepairCategory,
    pub status: RepairStatus,
    pub title: String,
    pub detail: String,
    pub status_note: String,
    pub requires_admin: bool,
    pub action: RepairAction,
}

#[derive(Clone, Debug, Default)]
pub struct RepairScanReport {
    pub scanned_count: usize,
    pub issues: Vec<RepairItem>,
}

#[derive(Clone, Debug, Default)]
pub struct RepairOutcome {
    pub fixed_ids: HashSet<String>,
    pub fixed_count: usize,
    pub needs_reboot: bool,
    pub needs_admin: bool,
    pub failures: Vec<(String, String)>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeScanResult {
    pub file_name: String,
    pub is_64bit: bool,
    pub total_imports: usize,
    pub missing_dlls: Vec<String>,
    pub recommended_ids: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DllLookupResult {
    pub query: String,
    pub found_paths: Vec<PathBuf>,
    pub repair_item: Option<RepairItem>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderScanResult {
    pub folder_name: String,
    pub files_scanned: usize,
    pub missing_dlls: Vec<String>,
    pub repair_items: Vec<RepairItem>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SfcVerifyStatus {
    Healthy,
    ViolationsFound,
    NeedsAdmin,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SfcVerifyReport {
    pub status: SfcVerifyStatus,
    pub exit_code: i32,
    pub detail: String,
    pub repair_item: Option<RepairItem>,
}

fn is_valid_pe_file(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut magic = [0_u8; 2];
    file.read_exact(&mut magic).is_ok() && magic == *b"MZ"
}

fn check_dlls(dir: &Path, dlls: &[&str]) -> (usize, Vec<String>) {
    let mut found = 0_usize;
    let mut missing = Vec::new();
    for &dll in dlls {
        if is_valid_pe_file(&dir.join(dll)) {
            found += 1;
        } else {
            missing.push(dll.to_owned());
        }
    }
    (found, missing)
}

fn find_in_winsxs(windows: &Path, prefix: &str, target_dll: &str) -> Option<PathBuf> {
    let winsxs = windows.join("WinSxS");
    let entries = fs::read_dir(winsxs).ok()?;
    let prefix_lower = prefix.to_ascii_lowercase();
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !name.starts_with(&prefix_lower) {
            continue;
        }
        let candidate = entry.path().join(target_dll);
        if is_valid_pe_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn webview2_installed() -> bool {
    const KEY_PATH: &str =
        r"Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    for (hive, view) in [
        (Hive::Machine, View::Wow32),
        (Hive::Machine, View::Native64),
        (Hive::User, View::Native64),
    ] {
        if let Ok(Some(key)) = Key::open(hive, view, KEY_PATH)
            && key
                .string("pv")
                .is_some_and(|v| !v.to_string_lossy().trim().is_empty())
        {
            return true;
        }
    }
    false
}

fn dotnet_desktop_major_installed(major_prefix: &str) -> bool {
    let Some(pf) = shell::known_folder(&shell::PROGRAM_FILES) else {
        return false;
    };
    let shared = pf
        .join("dotnet")
        .join("shared")
        .join("Microsoft.WindowsDesktop.App");
    let Ok(entries) = fs::read_dir(shared) else {
        return false;
    };
    entries.filter_map(Result::ok).any(|entry| {
        entry.file_type().is_ok_and(|t| t.is_dir())
            && entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(major_prefix))
    })
}

fn windows_dirs() -> (PathBuf, PathBuf, PathBuf) {
    let windows =
        shell::known_folder(&shell::WINDOWS).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let sys32 = system_directory().unwrap_or_else(|_| windows.join("System32"));
    let syswow64 = windows.join("SysWOW64");
    (windows, sys32, syswow64)
}

#[allow(clippy::too_many_arguments)]
fn check_vc_issue(
    issues: &mut Vec<RepairItem>,
    scanned: &mut usize,
    id: &str,
    title: &str,
    dir: &Path,
    dlls: &[&str],
    url: &'static str,
    filename: &'static str,
    args: &'static str,
) {
    *scanned += dlls.len();
    let (found, missing) = check_dlls(dir, dlls);
    if found == dlls.len() {
        return;
    }
    let status = if found == 0 {
        RepairStatus::Missing
    } else {
        RepairStatus::Incomplete
    };
    issues.push(RepairItem {
        id: id.to_owned(),
        category: RepairCategory::Runtimes,
        status,
        title: title.to_owned(),
        detail: "Official Microsoft Visual C++ Redistributable (signature verified)".to_owned(),
        status_note: format!("Missing: {}", missing.join(", ")),
        requires_admin: true,
        action: RepairAction::OfficialInstaller {
            url,
            filename,
            args,
        },
    });
}

#[allow(clippy::too_many_arguments)]
fn check_sxs_vc_issue(
    issues: &mut Vec<RepairItem>,
    scanned: &mut usize,
    id: &str,
    title: &str,
    windows: &Path,
    fallback_dir: &Path,
    sxs_prefix: &str,
    dll: &str,
    url: &'static str,
    filename: &'static str,
    args: &'static str,
) {
    *scanned += 1;
    if is_valid_pe_file(&fallback_dir.join(dll))
        || find_in_winsxs(windows, sxs_prefix, dll).is_some()
    {
        return;
    }
    issues.push(RepairItem {
        id: id.to_owned(),
        category: RepairCategory::Runtimes,
        status: RepairStatus::Missing,
        title: title.to_owned(),
        detail: "Legacy Microsoft Visual C++ Side-by-Side runtime (signature verified)".to_owned(),
        status_note: format!("Missing: {dll} (WinSxS)"),
        requires_admin: true,
        action: RepairAction::OfficialInstaller {
            url,
            filename,
            args,
        },
    });
}

pub fn repair_item_by_id(id: &str) -> Option<RepairItem> {
    let make_vc = |title: &str, url: &'static str, filename: &'static str, args: &'static str| {
        Some(RepairItem {
            id: id.to_owned(),
            category: RepairCategory::Runtimes,
            status: RepairStatus::Missing,
            title: title.to_owned(),
            detail: "Official Microsoft Visual C++ Redistributable (signature verified)".to_owned(),
            status_note: "Recommended for a missing DLL dependency".to_owned(),
            requires_admin: true,
            action: RepairAction::OfficialInstaller {
                url,
                filename,
                args,
            },
        })
    };
    match id {
        "rt:vc2015-2022-x64" => make_vc(
            "Visual C++ 2015–2022 Runtime (x64)",
            VC14_X64_URL,
            "vc_redist.x64.exe",
            "/install /quiet /norestart",
        ),
        "rt:vc2015-2022-x86" => make_vc(
            "Visual C++ 2015–2022 Runtime (x86)",
            VC14_X86_URL,
            "vc_redist.x86.exe",
            "/install /quiet /norestart",
        ),
        "rt:vc2013-x64" => make_vc(
            "Visual C++ 2013 Runtime (x64)",
            VC13_X64_URL,
            "vcredist2013_x64.exe",
            "/install /quiet /norestart",
        ),
        "rt:vc2013-x86" => make_vc(
            "Visual C++ 2013 Runtime (x86)",
            VC13_X86_URL,
            "vcredist2013_x86.exe",
            "/install /quiet /norestart",
        ),
        "rt:vc2012-x64" => make_vc(
            "Visual C++ 2012 Runtime (x64)",
            VC12_X64_URL,
            "vcredist2012_x64.exe",
            "/install /quiet /norestart",
        ),
        "rt:vc2012-x86" => make_vc(
            "Visual C++ 2012 Runtime (x86)",
            VC12_X86_URL,
            "vcredist2012_x86.exe",
            "/install /quiet /norestart",
        ),
        "rt:vc2010-x64" => make_vc(
            "Visual C++ 2010 Runtime (x64)",
            VC10_X64_URL,
            "vcredist2010_x64.exe",
            "/q /norestart",
        ),
        "rt:vc2010-x86" => make_vc(
            "Visual C++ 2010 Runtime (x86)",
            VC10_X86_URL,
            "vcredist2010_x86.exe",
            "/q /norestart",
        ),
        "rt:vc2008-x64" => make_vc(
            "Visual C++ 2008 Runtime (x64)",
            VC08_X64_URL,
            "vcredist2008_x64.exe",
            "/q",
        ),
        "rt:vc2008-x86" => make_vc(
            "Visual C++ 2008 Runtime (x86)",
            VC08_X86_URL,
            "vcredist2008_x86.exe",
            "/q",
        ),
        "rt:vc2005-x64" => make_vc(
            "Visual C++ 2005 Runtime (x64)",
            VC05_X64_URL,
            "vcredist2005_x64.EXE",
            "/q",
        ),
        "rt:vc2005-x86" => make_vc(
            "Visual C++ 2005 Runtime (x86)",
            VC05_X86_URL,
            "vcredist2005_x86.EXE",
            "/q",
        ),
        "rt:webview2" => Some(RepairItem {
            id: id.to_owned(),
            category: RepairCategory::Runtimes,
            status: RepairStatus::Missing,
            title: "Microsoft Edge WebView2 Runtime".to_owned(),
            detail: "Official Microsoft Evergreen WebView2 runtime".to_owned(),
            status_note: "Not installed or missing WebView2Loader support".to_owned(),
            requires_admin: false,
            action: RepairAction::OfficialInstaller {
                url: WEBVIEW2_URL,
                filename: "MicrosoftEdgeWebview2Setup.exe",
                args: "/silent /install",
            },
        }),
        "rt:dotnet8-x64" => Some(RepairItem {
            id: id.to_owned(),
            category: RepairCategory::Runtimes,
            status: RepairStatus::Missing,
            title: ".NET 8 Desktop Runtime (x64)".to_owned(),
            detail: "Official Microsoft Windows Desktop runtime for .NET 8 apps".to_owned(),
            status_note: "Not detected under Program Files\\dotnet".to_owned(),
            requires_admin: true,
            action: RepairAction::OfficialInstaller {
                url: DOTNET8_X64_URL,
                filename: "windowsdesktop-runtime-8-x64.exe",
                args: "/install /quiet /norestart",
            },
        }),
        "rt:dotnet9-x64" => Some(RepairItem {
            id: id.to_owned(),
            category: RepairCategory::Runtimes,
            status: RepairStatus::Missing,
            title: ".NET 9 Desktop Runtime (x64)".to_owned(),
            detail: "Official Microsoft Windows Desktop runtime for .NET 9 apps".to_owned(),
            status_note: "Not detected under Program Files\\dotnet".to_owned(),
            requires_admin: true,
            action: RepairAction::OfficialInstaller {
                url: DOTNET9_X64_URL,
                filename: "windowsdesktop-runtime-9-x64.exe",
                args: "/install /quiet /norestart",
            },
        }),
        "dx:legacy" => Some(RepairItem {
            id: id.to_owned(),
            category: RepairCategory::DirectX,
            status: RepairStatus::Missing,
            title: "DirectX End-User Runtime (Legacy DLLs)".to_owned(),
            detail: "Restores d3dx9/10/11_43, xinput1_3, XAudio2_7, and X3DAudio1_7".to_owned(),
            status_note: "Recommended for a missing DirectX gaming DLL".to_owned(),
            requires_admin: true,
            action: RepairAction::OfficialInstaller {
                url: DIRECTX_URL,
                filename: "dxwebsetup.exe",
                args: "/Q",
            },
        }),
        _ => None,
    }
}

pub fn scan_system() -> RepairScanReport {
    scan_system_with_progress(None)
}

pub fn scan_system_with_progress(progress: Option<&crate::win::ScanProgress>) -> RepairScanReport {
    crate::win::set_current_thread_below_normal();
    let mut issues = Vec::new();
    let mut scanned = 0_usize;
    let (windows, sys32, syswow64) = windows_dirs();

    if let Some(p) = progress {
        p.mark_active(0);
        p.set_detail("Checking Visual C++ 2005–2022 runtimes…");
    }
    // 1. Visual C++ 2015-2022 (v14) — full DLL set
    check_vc_issue(
        &mut issues,
        &mut scanned,
        "rt:vc2015-2022-x64",
        "Visual C++ 2015–2022 Runtime (x64)",
        &sys32,
        &[
            "vcruntime140.dll",
            "vcruntime140_1.dll",
            "msvcp140.dll",
            "msvcp140_1.dll",
            "concrt140.dll",
            "mfc140u.dll",
            "vcomp140.dll",
        ],
        VC14_X64_URL,
        "vc_redist.x64.exe",
        "/install /quiet /norestart",
    );
    check_vc_issue(
        &mut issues,
        &mut scanned,
        "rt:vc2015-2022-x86",
        "Visual C++ 2015–2022 Runtime (x86)",
        &syswow64,
        &[
            "vcruntime140.dll",
            "msvcp140.dll",
            "msvcp140_1.dll",
            "concrt140.dll",
            "mfc140u.dll",
            "vcomp140.dll",
        ],
        VC14_X86_URL,
        "vc_redist.x86.exe",
        "/install /quiet /norestart",
    );

    // 2. Visual C++ 2013 / 2012 / 2010
    check_vc_issue(
        &mut issues,
        &mut scanned,
        "rt:vc2013-x64",
        "Visual C++ 2013 Runtime (x64)",
        &sys32,
        &["msvcr120.dll", "msvcp120.dll"],
        VC13_X64_URL,
        "vcredist2013_x64.exe",
        "/install /quiet /norestart",
    );
    check_vc_issue(
        &mut issues,
        &mut scanned,
        "rt:vc2013-x86",
        "Visual C++ 2013 Runtime (x86)",
        &syswow64,
        &["msvcr120.dll", "msvcp120.dll"],
        VC13_X86_URL,
        "vcredist2013_x86.exe",
        "/install /quiet /norestart",
    );
    check_vc_issue(
        &mut issues,
        &mut scanned,
        "rt:vc2012-x64",
        "Visual C++ 2012 Runtime (x64)",
        &sys32,
        &["msvcr110.dll", "msvcp110.dll"],
        VC12_X64_URL,
        "vcredist2012_x64.exe",
        "/install /quiet /norestart",
    );
    check_vc_issue(
        &mut issues,
        &mut scanned,
        "rt:vc2012-x86",
        "Visual C++ 2012 Runtime (x86)",
        &syswow64,
        &["msvcr110.dll", "msvcp110.dll"],
        VC12_X86_URL,
        "vcredist2012_x86.exe",
        "/install /quiet /norestart",
    );
    check_vc_issue(
        &mut issues,
        &mut scanned,
        "rt:vc2010-x64",
        "Visual C++ 2010 Runtime (x64)",
        &sys32,
        &["msvcr100.dll", "msvcp100.dll"],
        VC10_X64_URL,
        "vcredist2010_x64.exe",
        "/q /norestart",
    );
    check_vc_issue(
        &mut issues,
        &mut scanned,
        "rt:vc2010-x86",
        "Visual C++ 2010 Runtime (x86)",
        &syswow64,
        &["msvcr100.dll", "msvcp100.dll"],
        VC10_X86_URL,
        "vcredist2010_x86.exe",
        "/q /norestart",
    );

    // 3. Visual C++ 2008 / 2005 (WinSxS side-by-side assemblies)
    check_sxs_vc_issue(
        &mut issues,
        &mut scanned,
        "rt:vc2008-x64",
        "Visual C++ 2008 Runtime (x64)",
        &windows,
        &sys32,
        "amd64_microsoft.vc90.crt_",
        "msvcr90.dll",
        VC08_X64_URL,
        "vcredist2008_x64.exe",
        "/q",
    );
    check_sxs_vc_issue(
        &mut issues,
        &mut scanned,
        "rt:vc2008-x86",
        "Visual C++ 2008 Runtime (x86)",
        &windows,
        &syswow64,
        "x86_microsoft.vc90.crt_",
        "msvcr90.dll",
        VC08_X86_URL,
        "vcredist2008_x86.exe",
        "/q",
    );
    check_sxs_vc_issue(
        &mut issues,
        &mut scanned,
        "rt:vc2005-x64",
        "Visual C++ 2005 Runtime (x64)",
        &windows,
        &sys32,
        "amd64_microsoft.vc80.crt_",
        "msvcr80.dll",
        VC05_X64_URL,
        "vcredist2005_x64.EXE",
        "/q",
    );
    check_sxs_vc_issue(
        &mut issues,
        &mut scanned,
        "rt:vc2005-x86",
        "Visual C++ 2005 Runtime (x86)",
        &windows,
        &syswow64,
        "x86_microsoft.vc80.crt_",
        "msvcr80.dll",
        VC05_X86_URL,
        "vcredist2005_x86.EXE",
        "/q",
    );

    if let Some(p) = progress {
        p.mark_done(0);
        p.mark_active(2);
        p.set_detail("Checking WebView2 & .NET Desktop runtimes…");
    }
    // 4. WebView2 & .NET 8 / 9 Desktop Runtimes
    scanned += 1;
    if !webview2_installed()
        && let Some(item) = repair_item_by_id("rt:webview2")
    {
        issues.push(item);
    }
    scanned += 1;
    if !dotnet_desktop_major_installed("8.")
        && let Some(item) = repair_item_by_id("rt:dotnet8-x64")
    {
        issues.push(item);
    }
    scanned += 1;
    if !dotnet_desktop_major_installed("9.")
        && let Some(item) = repair_item_by_id("rt:dotnet9-x64")
    {
        issues.push(item);
    }

    if let Some(p) = progress {
        p.mark_done(2);
        p.mark_active(1);
        p.set_detail("Checking DirectX legacy gaming DLLs…");
    }
    // 5. DirectX End-User Legacy DLLs (x64 + x86)
    scanned += DX_LEGACY_DLLS.len() * 2;
    let (dx64_found, dx64_missing) = check_dlls(&sys32, DX_LEGACY_DLLS);
    let (dx32_found, dx32_missing) = check_dlls(&syswow64, DX_LEGACY_DLLS);
    let dx_found = dx64_found + dx32_found;
    let dx_total = DX_LEGACY_DLLS.len() * 2;
    if dx_found < dx_total {
        let mut missing_summary = Vec::new();
        for dll in &dx64_missing {
            missing_summary.push(format!("{dll} (x64)"));
        }
        for dll in &dx32_missing {
            missing_summary.push(format!("{dll} (x86)"));
        }
        let preview: Vec<&str> = missing_summary.iter().take(4).map(String::as_str).collect();
        let extra = if missing_summary.len() > 4 {
            format!(" (+{} more)", missing_summary.len() - 4)
        } else {
            String::new()
        };
        issues.push(RepairItem {
            id: "dx:legacy".to_owned(),
            category: RepairCategory::DirectX,
            status: if dx_found == 0 {
                RepairStatus::Missing
            } else {
                RepairStatus::Incomplete
            },
            title: "DirectX End-User Runtime (Legacy DLLs)".to_owned(),
            detail: "Restores d3dx9/10/11_43, xinput1_3, XAudio2_7, and X3DAudio1_7 for games"
                .to_owned(),
            status_note: format!("Missing: {}{extra}", preview.join(", ")),
            requires_admin: true,
            action: RepairAction::OfficialInstaller {
                url: DIRECTX_URL,
                filename: "dxwebsetup.exe",
                args: "/Q",
            },
        });
    }

    if let Some(p) = progress {
        p.mark_done(1);
        p.mark_active(3);
        p.set_detail("Verifying core Windows system DLLs…");
    }
    // 6. Core Windows System DLL integrity check (System32 + SysWOW64)
    for (dir, arch_label) in [(&sys32, "x64"), (&syswow64, "x86")] {
        for &dll in CORE_SYSTEM_DLLS {
            scanned += 1;
            let path = dir.join(dll);
            if !is_valid_pe_file(&path) {
                issues.push(RepairItem {
                    id: format!("sysdll:{arch_label}:{}", dll.to_ascii_lowercase()),
                    category: RepairCategory::SystemDlls,
                    status: RepairStatus::Missing,
                    title: format!("{dll} ({arch_label})"),
                    detail: "Core Windows system DLL — restored officially via DISM + SFC"
                        .to_owned(),
                    status_note: format!("Missing or unreadable in {}", dir.display()),
                    requires_admin: true,
                    action: RepairAction::WindowsSystemRepair,
                });
            }
        }
    }

    if let Some(p) = progress {
        p.mark_done(3);
    }

    issues.sort_by(|a, b| {
        a.status
            .cmp(&b.status)
            .then_with(|| a.category.cmp(&b.category))
            .then_with(|| a.title.cmp(&b.title))
    });

    RepairScanReport {
        scanned_count: scanned,
        issues,
    }
}

pub fn recommend_repair_for_dll(dll: &str, is_64bit: bool) -> Option<&'static str> {
    let lower = dll.trim().to_ascii_lowercase();
    if lower.starts_with("vcruntime140")
        || lower.starts_with("msvcp140")
        || lower.starts_with("concrt140")
        || lower.starts_with("vccorlib140")
        || lower.starts_with("mfc140")
        || lower.starts_with("vcomp140")
    {
        return Some(if is_64bit {
            "rt:vc2015-2022-x64"
        } else {
            "rt:vc2015-2022-x86"
        });
    }
    if lower == "msvcr120.dll" || lower == "msvcp120.dll" || lower.starts_with("mfc120") {
        return Some(if is_64bit {
            "rt:vc2013-x64"
        } else {
            "rt:vc2013-x86"
        });
    }
    if lower == "msvcr110.dll" || lower == "msvcp110.dll" || lower.starts_with("mfc110") {
        return Some(if is_64bit {
            "rt:vc2012-x64"
        } else {
            "rt:vc2012-x86"
        });
    }
    if lower == "msvcr100.dll" || lower == "msvcp100.dll" || lower.starts_with("mfc100") {
        return Some(if is_64bit {
            "rt:vc2010-x64"
        } else {
            "rt:vc2010-x86"
        });
    }
    if lower == "msvcr90.dll" || lower == "msvcp90.dll" || lower.starts_with("mfc90") {
        return Some(if is_64bit {
            "rt:vc2008-x64"
        } else {
            "rt:vc2008-x86"
        });
    }
    if lower == "msvcr80.dll" || lower == "msvcp80.dll" || lower.starts_with("mfc80") {
        return Some(if is_64bit {
            "rt:vc2005-x64"
        } else {
            "rt:vc2005-x86"
        });
    }
    if lower.starts_with("d3dx9_")
        || lower.starts_with("d3dx10_")
        || lower.starts_with("d3dx11_")
        || lower.starts_with("xinput1_")
        || lower.starts_with("xaudio2_")
        || lower.starts_with("x3daudio")
        || lower.starts_with("d3dcompiler_")
    {
        return Some("dx:legacy");
    }
    if lower == "webview2loader.dll" {
        return Some("rt:webview2");
    }
    None
}

pub fn lookup_dll(raw_query: &str) -> DllLookupResult {
    let trimmed = raw_query
        .trim()
        .trim_matches('"')
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim();
    if trimmed.is_empty() {
        return DllLookupResult {
            query: String::new(),
            found_paths: Vec::new(),
            repair_item: None,
        };
    }
    let query = if trimmed.contains('.') {
        trimmed.to_owned()
    } else {
        format!("{trimmed}.dll")
    };
    let lower = query.to_ascii_lowercase();
    let (windows, sys32, syswow64) = windows_dirs();

    let mut found_paths = Vec::new();
    for dir in [&sys32, &syswow64, &windows] {
        let candidate = dir.join(&query);
        if is_valid_pe_file(&candidate) {
            found_paths.push(candidate);
        }
    }
    if lower.starts_with("msvcr90") || lower.starts_with("msvcp90") || lower.starts_with("mfc90") {
        for prefix in ["amd64_microsoft.vc90.crt_", "x86_microsoft.vc90.crt_"] {
            if let Some(hit) = find_in_winsxs(&windows, prefix, &query) {
                found_paths.push(hit);
            }
        }
    } else if lower.starts_with("msvcr80")
        || lower.starts_with("msvcp80")
        || lower.starts_with("mfc80")
    {
        for prefix in ["amd64_microsoft.vc80.crt_", "x86_microsoft.vc80.crt_"] {
            if let Some(hit) = find_in_winsxs(&windows, prefix, &query) {
                found_paths.push(hit);
            }
        }
    }

    let repair_item = if found_paths.is_empty() {
        if let Some(rec_id) = recommend_repair_for_dll(&lower, true) {
            repair_item_by_id(rec_id)
        } else if CORE_SYSTEM_DLLS
            .iter()
            .any(|&d| d.eq_ignore_ascii_case(&lower))
        {
            Some(RepairItem {
                id: format!("sysdll:lookup:{lower}"),
                category: RepairCategory::SystemDlls,
                status: RepairStatus::Missing,
                title: query.clone(),
                detail: "Core Windows system DLL — restored officially via DISM + SFC".to_owned(),
                status_note: "Missing from System32/SysWOW64".to_owned(),
                requires_admin: true,
                action: RepairAction::WindowsSystemRepair,
            })
        } else {
            Some(RepairItem {
                id: format!("appscan:lookup:{lower}"),
                category: RepairCategory::AppScan,
                status: RepairStatus::Missing,
                title: query.clone(),
                detail:
                    "App-specific or third-party DLL (not part of Windows or Microsoft runtimes)"
                        .to_owned(),
                status_note: "Reinstall the affected app or game to restore safely".to_owned(),
                requires_admin: false,
                action: RepairAction::InfoOnly,
            })
        }
    } else {
        None
    };

    DllLookupResult {
        query,
        found_paths,
        repair_item,
    }
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_c_string(bytes: &[u8], offset: usize) -> Option<String> {
    let tail = bytes.get(offset..)?;
    let end = tail.iter().take(260).position(|&b| b == 0)?;
    let text = std::str::from_utf8(&tail[..end]).ok()?;
    Some(text.to_owned())
}

struct PeSection {
    virtual_address: u32,
    span: u32,
    raw_offset: u32,
}

fn rva_to_offset(sections: &[PeSection], rva: u32) -> Option<usize> {
    for section in sections {
        let end = section.virtual_address.checked_add(section.span)?;
        if rva >= section.virtual_address && rva < end {
            let delta = rva - section.virtual_address;
            return section.raw_offset.checked_add(delta).map(|v| v as usize);
        }
    }
    None
}

pub fn inspect_pe_imports(path: &Path) -> io::Result<PeScanResult> {
    let meta = fs::metadata(path)?;
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Selected path is not a regular file",
        ));
    }
    if meta.len() > MAX_PE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Selected file is larger than the 256 MB inspection limit",
        ));
    }
    let bytes = fs::read(path)?;
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "File is not a valid Windows executable or DLL (missing MZ header)",
        ));
    }
    let pe_offset = read_u32(&bytes, 0x3C)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Truncated DOS header"))?
        as usize;
    if bytes.get(pe_offset..pe_offset + 4) != Some(b"PE\0\0") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "File is not a valid PE binary (missing PE signature)",
        ));
    }
    let coff_offset = pe_offset + 4;
    let num_sections = read_u16(&bytes, coff_offset + 2)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Truncated COFF header"))?
        as usize;
    let opt_size = read_u16(&bytes, coff_offset + 16)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Truncated COFF header"))?
        as usize;
    let opt_offset = coff_offset + 20;
    let magic = read_u16(&bytes, opt_offset)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Truncated optional header"))?;
    let (is_64bit, import_dir_offset) = match magic {
        0x10b => (false, opt_offset + 104),
        0x20b => (true, opt_offset + 120),
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unsupported PE optional header format",
            ));
        }
    };
    let import_rva = read_u32(&bytes, import_dir_offset).unwrap_or(0);
    let sections_offset = opt_offset + opt_size;
    let mut sections = Vec::with_capacity(num_sections);
    for idx in 0..num_sections {
        let base = sections_offset + idx * 40;
        let Some(vsize) = read_u32(&bytes, base + 8) else {
            break;
        };
        let Some(va) = read_u32(&bytes, base + 12) else {
            break;
        };
        let Some(raw_size) = read_u32(&bytes, base + 16) else {
            break;
        };
        let Some(raw_offset) = read_u32(&bytes, base + 20) else {
            break;
        };
        sections.push(PeSection {
            virtual_address: va,
            span: vsize.max(raw_size),
            raw_offset,
        });
    }

    let mut imported = Vec::new();
    let mut seen_dlls = HashSet::new();
    if import_rva != 0
        && let Some(mut desc_off) = rva_to_offset(&sections, import_rva)
    {
        for _ in 0..2048 {
            let Some(chunk) = bytes.get(desc_off..desc_off + 20) else {
                break;
            };
            if chunk.iter().all(|&b| b == 0) {
                break;
            }
            let name_rva = read_u32(&bytes, desc_off + 12).unwrap_or(0);
            if name_rva != 0
                && let Some(name_off) = rva_to_offset(&sections, name_rva)
                && let Some(name) = read_c_string(&bytes, name_off)
            {
                let lower = name.to_ascii_lowercase();
                if !lower.starts_with("api-ms-win-")
                    && !lower.starts_with("ext-ms-win-")
                    && seen_dlls.insert(lower)
                {
                    imported.push(name);
                }
            }
            desc_off += 20;
        }
    }

    let (windows, sys32, syswow64) = windows_dirs();
    let mut search_dirs = Vec::new();
    if let Some(parent) = path.parent() {
        search_dirs.push(parent.to_path_buf());
    }
    search_dirs.push(if is_64bit { sys32 } else { syswow64 });
    search_dirs.push(windows);
    if let Some(path_env) = std::env::var_os("PATH") {
        search_dirs.extend(std::env::split_paths(&path_env));
    }

    let mut missing_dlls = Vec::new();
    let mut recommended_ids = Vec::new();
    let mut seen_rec = HashSet::new();
    for dll in &imported {
        let found = search_dirs.iter().any(|dir| dir.join(dll).is_file());
        if !found {
            missing_dlls.push(dll.clone());
            if let Some(rec) = recommend_repair_for_dll(dll, is_64bit)
                && seen_rec.insert(rec)
            {
                recommended_ids.push(rec.to_owned());
            }
        }
    }

    Ok(PeScanResult {
        file_name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned()),
        is_64bit,
        total_imports: imported.len(),
        missing_dlls,
        recommended_ids,
    })
}

pub fn scan_folder_for_missing_dlls(
    root: &Path,
    cancel: &AtomicBool,
) -> io::Result<FolderScanResult> {
    if !root.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Selected folder does not exist",
        ));
    }
    let mut stack = vec![(root.to_path_buf(), 0_usize)];
    let mut exes = Vec::new();
    while let Some((dir, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) || exes.len() >= MAX_FOLDER_EXES {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            if cancel.load(Ordering::Relaxed) || exes.len() >= MAX_FOLDER_EXES {
                break;
            }
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & REPARSE_POINT != 0 {
                continue;
            }
            if meta.is_dir() && depth < MAX_FOLDER_DEPTH {
                stack.push((path, depth + 1));
            } else if meta.is_file()
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            {
                exes.push(path);
            }
        }
    }

    let mut files_scanned = 0_usize;
    let mut seen_missing = HashSet::new();
    let mut missing_dlls = Vec::new();
    let mut seen_items = HashSet::new();
    let mut repair_items = Vec::new();
    let folder_name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.to_string_lossy().into_owned());

    for exe in exes {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(report) = inspect_pe_imports(&exe) else {
            continue;
        };
        files_scanned += 1;
        for dll in report.missing_dlls {
            let lower = dll.to_ascii_lowercase();
            if seen_missing.insert(lower.clone()) {
                missing_dlls.push(dll.clone());
            }
            if let Some(rec_id) = recommend_repair_for_dll(&dll, report.is_64bit) {
                if seen_items.insert(rec_id.to_owned())
                    && let Some(item) = repair_item_by_id(rec_id)
                {
                    repair_items.push(item);
                }
            } else {
                let info_id = format!("appscan:folder:{lower}");
                if seen_items.insert(info_id.clone()) {
                    repair_items.push(RepairItem {
                        id: info_id,
                        category: RepairCategory::AppScan,
                        status: RepairStatus::Missing,
                        title: dll,
                        detail: format!("Missing dependency required by {}", report.file_name),
                        status_note: "Reinstall the app or game to restore safely".to_owned(),
                        requires_admin: false,
                        action: RepairAction::InfoOnly,
                    });
                }
            }
        }
    }

    Ok(FolderScanResult {
        folder_name,
        files_scanned,
        missing_dlls,
        repair_items,
    })
}

fn run_hidden(program: &Path, args: &[&str]) -> io::Result<i32> {
    let status = Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()?;
    Ok(status.code().unwrap_or(-1))
}

fn download_and_run_official(url: &str, filename: &str, args: &str) -> io::Result<i32> {
    let system = system_directory()?;
    let ps = system.join(r"WindowsPowerShell\v1.0\powershell.exe");
    let temp_dir = std::env::temp_dir().join("super-windows-repair");
    fs::create_dir_all(&temp_dir)?;
    let target = temp_dir.join(format!("{}-{filename}", std::process::id()));
    let target_str = target.to_string_lossy().into_owned();

    let download_script = "$ErrorActionPreference='Stop'; \
         [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
         $ProgressPreference='SilentlyContinue'; \
         Invoke-WebRequest -Uri $env:SW_REPAIR_URL -OutFile $env:SW_REPAIR_OUT -UseBasicParsing; \
         $sig = Get-AuthenticodeSignature -FilePath $env:SW_REPAIR_OUT; \
         if ($sig.Status -ne 'Valid' -or !$sig.SignerCertificate -or ($sig.SignerCertificate.Subject -notlike '*Microsoft*')) { \
             Remove-Item -LiteralPath $env:SW_REPAIR_OUT -Force -ErrorAction SilentlyContinue; \
             throw 'Official Microsoft digital signature check failed'; \
         }";
    let output = Command::new(&ps)
        .creation_flags(CREATE_NO_WINDOW)
        .env("SW_REPAIR_URL", url)
        .env("SW_REPAIR_OUT", &target_str)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            download_script,
        ])
        .output()?;
    if !output.status.success() {
        let _ = fs::remove_file(&target);
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(io::Error::other(if stderr.is_empty() {
            "Download or signature verification failed".to_owned()
        } else {
            stderr
        }));
    }

    let arg_list: Vec<&str> = args.split_whitespace().collect();
    let run_result = Command::new(&target)
        .args(&arg_list)
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    let _ = fs::remove_file(&target);
    let status = run_result?;
    Ok(status.code().unwrap_or(-1))
}

pub fn execute_repairs(items: &[RepairItem]) -> RepairOutcome {
    let mut outcome = RepairOutcome::default();
    let elevated = storage::is_elevated();
    let system = system_directory().unwrap_or_else(|_| PathBuf::from(r"C:\Windows\System32"));
    let mut ran_system_repair = false;

    for item in items {
        if item.action == RepairAction::InfoOnly {
            outcome.notes.push(format!(
                "{}: reinstall the affected app or game to restore safely.",
                item.title
            ));
            continue;
        }
        if item.requires_admin && !elevated {
            outcome.needs_admin = true;
            outcome.failures.push((
                item.title.clone(),
                "Requires administrator privileges — click Restart as Admin".to_owned(),
            ));
            continue;
        }
        match &item.action {
            RepairAction::OfficialInstaller {
                url,
                filename,
                args,
            } => match download_and_run_official(url, filename, args) {
                Ok(0) | Ok(ERROR_NEWER_VERSION_INSTALLED) => {
                    outcome.fixed_ids.insert(item.id.clone());
                    outcome.fixed_count += 1;
                }
                Ok(ERROR_REBOOT_REQUIRED) | Ok(ERROR_REBOOT_INITIATED) => {
                    outcome.fixed_ids.insert(item.id.clone());
                    outcome.fixed_count += 1;
                    outcome.needs_reboot = true;
                }
                Ok(code) => outcome.failures.push((
                    item.title.clone(),
                    format!("Installer exited with code {code}"),
                )),
                Err(error) => outcome
                    .failures
                    .push((item.title.clone(), error.to_string())),
            },
            RepairAction::WindowsSystemRepair => {
                if ran_system_repair {
                    outcome.fixed_ids.insert(item.id.clone());
                    continue;
                }
                let dism = system.join("dism.exe");
                let sfc = system.join("sfc.exe");
                let dism_ok = run_hidden(&dism, &["/Online", "/Cleanup-Image", "/RestoreHealth"]);
                let sfc_ok = run_hidden(&sfc, &["/scannow"]);
                match (dism_ok, sfc_ok) {
                    (Ok(0), Ok(0)) => {
                        ran_system_repair = true;
                        outcome.fixed_ids.insert(item.id.clone());
                        outcome.fixed_count += 1;
                        outcome.needs_reboot = true;
                    }
                    (d, s) => outcome.failures.push((
                        item.title.clone(),
                        format!("System repair returned DISM={d:?}, SFC={s:?}"),
                    )),
                }
            }
            RepairAction::InfoOnly => {}
        }
    }

    outcome
}

fn decode_windows_cmd_output(bytes: &[u8]) -> String {
    let raw = if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .collect();
        String::from_utf16_lossy(&units)
    } else if bytes.len() >= 2 && bytes.len().is_multiple_of(2) {
        let sample_len = bytes.len().min(64);
        let odd_total = sample_len / 2;
        let odd_zeros = (1..sample_len)
            .step_by(2)
            .filter(|&i| bytes[i] == 0)
            .count();
        if odd_total > 0 && odd_zeros * 2 >= odd_total {
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| u16::from_le_bytes(pair))
                .collect();
            String::from_utf16_lossy(&units)
        } else {
            String::from_utf8_lossy(bytes).into_owned()
        }
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };

    raw.replace('\0', "")
        .split('\n')
        .filter_map(|line| line.split('\r').map(str::trim).rfind(|seg| !seg.is_empty()))
        .collect::<Vec<_>>()
        .join("\n")
}

fn sfc_repair_item() -> RepairItem {
    RepairItem {
        id: "sysdll:sfc-integrity".to_owned(),
        category: RepairCategory::SystemDlls,
        status: RepairStatus::Incomplete,
        title: "Windows System File Integrity (DISM + SFC)".to_owned(),
        detail:
            "Official Microsoft Windows Resource Protection repair (DISM RestoreHealth + sfc /scannow)"
                .to_owned(),
        status_note: "sfc /verifyonly reported integrity violations".to_owned(),
        requires_admin: true,
        action: RepairAction::WindowsSystemRepair,
    }
}

fn classify_sfc_output(exit_code: i32, stdout_text: &str, stderr_text: &str) -> SfcVerifyReport {
    let all_lines: Vec<&str> = stdout_text
        .lines()
        .chain(stderr_text.lines())
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let meaningful: Vec<&str> = all_lines
        .iter()
        .copied()
        .filter(|line| {
            let lower = line.to_ascii_lowercase();
            !(lower.starts_with("verification ") && lower.ends_with("complete."))
        })
        .collect();
    let detail_source = if meaningful.is_empty() {
        &all_lines
    } else {
        &meaningful
    };
    let start = detail_source.len().saturating_sub(4);
    let detail = detail_source[start..].join("\n");
    let combined = all_lines.join("\n").to_ascii_lowercase();

    let (status, repair_item) = if combined.contains("must be an administrator")
        || combined.contains("administrator running a console session")
    {
        (SfcVerifyStatus::NeedsAdmin, None)
    } else if combined.contains("found integrity violations")
        && !combined.contains("did not find any integrity violations")
    {
        (SfcVerifyStatus::ViolationsFound, Some(sfc_repair_item()))
    } else if combined.contains("did not find any integrity violations") {
        (SfcVerifyStatus::Healthy, None)
    } else if combined.contains("could not perform")
        || combined.contains("could not start")
        || combined.contains("pending system repair")
    {
        (SfcVerifyStatus::Failed, None)
    } else if exit_code == 0 {
        (SfcVerifyStatus::Healthy, None)
    } else {
        (SfcVerifyStatus::Failed, None)
    };

    SfcVerifyReport {
        status,
        exit_code,
        detail,
        repair_item,
    }
}

pub fn verify_windows_integrity() -> io::Result<SfcVerifyReport> {
    if !storage::is_elevated() {
        return Ok(SfcVerifyReport {
            status: SfcVerifyStatus::NeedsAdmin,
            exit_code: 1,
            detail: "Administrator privileges are required to run sfc /verifyonly.".to_owned(),
            repair_item: None,
        });
    }
    let system = system_directory()?;
    let output = Command::new(system.join("sfc.exe"))
        .arg("/verifyonly")
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    let stdout = decode_windows_cmd_output(&output.stdout);
    let stderr = decode_windows_cmd_output(&output.stderr);
    Ok(classify_sfc_output(
        output.status.code().unwrap_or(-1),
        &stdout,
        &stderr,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pe_parser_reads_imports_from_windows_binary() {
        let where_exe = system_directory().unwrap().join("where.exe");
        let report = inspect_pe_imports(&where_exe).unwrap();
        assert!(report.total_imports > 0, "expected imports in where.exe");
        assert!(
            report.missing_dlls.is_empty(),
            "unexpected missing DLLs: {:?}",
            report.missing_dlls
        );
    }

    #[test]
    fn maps_missing_dll_names_to_official_runtime_repairs() {
        assert_eq!(
            recommend_repair_for_dll("VCRUNTIME140_1.dll", true),
            Some("rt:vc2015-2022-x64")
        );
        assert_eq!(
            recommend_repair_for_dll("MSVCP140.dll", false),
            Some("rt:vc2015-2022-x86")
        );
        assert_eq!(
            recommend_repair_for_dll("msvcr120.dll", true),
            Some("rt:vc2013-x64")
        );
        assert_eq!(
            recommend_repair_for_dll("msvcp110.dll", false),
            Some("rt:vc2012-x86")
        );
        assert_eq!(
            recommend_repair_for_dll("msvcr100.dll", true),
            Some("rt:vc2010-x64")
        );
        assert_eq!(
            recommend_repair_for_dll("msvcr90.dll", true),
            Some("rt:vc2008-x64")
        );
        assert_eq!(
            recommend_repair_for_dll("msvcr80.dll", false),
            Some("rt:vc2005-x86")
        );
        assert_eq!(
            recommend_repair_for_dll("d3dx9_43.dll", false),
            Some("dx:legacy")
        );
        assert_eq!(
            recommend_repair_for_dll("WebView2Loader.dll", true),
            Some("rt:webview2")
        );
        assert_eq!(recommend_repair_for_dll("kernel32.dll", true), None);
    }

    #[test]
    fn scan_system_verifies_components_and_returns_only_issues() {
        let report = scan_system();
        assert!(
            report.scanned_count >= 90,
            "expected >= 90 checks, got {}",
            report.scanned_count
        );
        assert!(report.issues.iter().all(|item| matches!(
            item.status,
            RepairStatus::Missing | RepairStatus::Incomplete
        )));
    }

    #[test]
    fn lookup_dll_finds_kernel32_and_suggests_repair_for_missing_dll() {
        let found = lookup_dll("kernel32");
        assert_eq!(found.query, "kernel32.dll");
        assert!(!found.found_paths.is_empty());
        assert!(found.repair_item.is_none());

        let missing = lookup_dll("d3dx9_99_missing_fixture.dll");
        assert!(missing.found_paths.is_empty());
        assert!(missing.repair_item.is_some());
    }

    fn encode_utf16le(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn decodes_utf16le_sfc_output_and_classifies_healthy() {
        let raw = encode_utf16le(
            "Verification 100% complete.\r\nWindows Resource Protection did not find any integrity violations.",
        );
        let decoded = decode_windows_cmd_output(&raw);
        let report = classify_sfc_output(0, &decoded, "");
        assert_eq!(report.status, SfcVerifyStatus::Healthy);
        assert!(report.repair_item.is_none());
        assert!(
            report
                .detail
                .contains("did not find any integrity violations")
        );
    }

    #[test]
    fn classifies_sfc_violations_and_attaches_system_repair_item() {
        let raw = encode_utf16le("Windows Resource Protection found integrity violations.");
        let decoded = decode_windows_cmd_output(&raw);
        let report = classify_sfc_output(1, &decoded, "");
        assert_eq!(report.status, SfcVerifyStatus::ViolationsFound);
        let item = report.repair_item.expect("expected DISM+SFC repair item");
        assert_eq!(item.id, "sysdll:sfc-integrity");
        assert_eq!(item.action, RepairAction::WindowsSystemRepair);
    }

    #[test]
    fn classifies_sfc_needs_admin_output() {
        let report = classify_sfc_output(
            1,
            "You must be an administrator running a console session in order to use the sfc utility.",
            "",
        );
        assert_eq!(report.status, SfcVerifyStatus::NeedsAdmin);
        assert!(report.repair_item.is_none());
    }
}
