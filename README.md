# Super Windows

Super Windows is a native zero-dependency Rust utility for Windows 10 and 11 (x64) with three modes: **Apps** (uninstaller with opt-in leftover cleanup), **Smart Clean** (system, app, GPU, developer, project build, and duplicate archive cleanup), and **Disk Analyzer** (fixed-drive usage breakdown and largest files explorer).

## Run

Open **super-windows.exe** and switch modes from the top navigation bar:

- **Apps**: Search by app name or publisher, filter to desktop or Store apps, uninstall with confirmation, and optionally review leftovers (files, caches, shortcuts, BlueStacks instance disks, and backed-up HKCU registry leaves).
- **Smart Clean**: Scan temp files, Recycle Bin, Windows upgrade/update caches, GPU shader caches (NVIDIA/D3D), browser caches (cache folders only), Clipchamp/Stremio/G HUB/Google DriveFS caches, Gradle/Pub/Dart/npm/pip/NuGet/VS Code cpptools/Cursor backup, older Android NDK & FVM Flutter SDK versions (newest kept), regenerable project build artifacts (`build`, `target`, `.dart_tool`, `.next`, `__pycache__`, `node_modules`, test emulators), and duplicate archives alongside extracted folders. Choose Recycle Bin (default) or Direct delete, open Windows Disk Cleanup for protected system items (`Windows.old`, `Windows\Panther`), and use **Restart as Admin** when protected folders require elevation.
- **Disk Analyzer**: View fixed drive usage bars, scan any drive or folder in parallel without traversing reparse points, toggle between **Largest folders** and **Largest files**, double-click folders to drill down, reveal items in File Explorer, or move non-protected items to the Recycle Bin.

Press **Ctrl+F** to search in Apps mode, **F5** to refresh the active mode, and **Esc** to cancel a confirmation. Interface motion follows the Windows animation setting. High-contrast mode uses Windows system colors.

## Safety

- Destructive operations require explicit opt-in selection and a separate confirmation step, and run off the UI thread.
- Files use the Windows Recycle Bin by default; Direct delete is an explicit toggle in Smart Clean.
- Scanning and cleanup never follow junctions, symlinks, or other reparse points.
- Protected Windows locations (`Windows`, `System32`, `Program Files`, `ProgramData`, `Users`, profile roots, `$Recycle.Bin`, `System Volume Information`, `Recovery`, `Boot`) are blocked from deletion. Protected Windows upgrade artifacts open Windows Disk Cleanup instead.
- Registry cleanup in Apps mode backs up each selected key to a `.reg` file before removal.

## Build and verify

Use a Windows Rust stable toolchain with the MSVC linker and Windows SDK. The application builds without third-party Rust crates.

~~~powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
~~~

The executable is at **target/release/super-windows.exe**.

The Windows SDK resource compiler embeds the icon from **assets/super-windows.ico**. The editable generator **assets/render-logo.ps1** also produces the PNG logo.

~~~powershell
cargo test -- --ignored
~~~

Ignored integration tests exercise live registrations, disposable uninstallers, Recycle Bin cleanup with synthetic fixtures, and Registry backup/deletion.
