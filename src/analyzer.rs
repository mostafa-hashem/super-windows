use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::cleaner::{PathProtection, classify_path_protection};
use crate::win::ScanProgress;
use crate::win::process;
use crate::win::shell;
use crate::win::storage::{self, DriveInfo, ScannedEntry};

const LARGE_FILE_THRESHOLD: u64 = 200 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct AnalyzerEntry {
    pub name: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub share_percent: f32,
    pub is_dir: bool,
    pub protection: PathProtection,
}

#[derive(Clone, Debug)]
pub struct AnalyzerSnapshot {
    pub root: PathBuf,
    pub total_bytes: u64,
    pub entries: Vec<AnalyzerEntry>,
    pub large_files: Vec<AnalyzerEntry>,
}

pub fn drives() -> Vec<DriveInfo> {
    storage::fixed_drives()
}

pub fn scan_path(root: &Path, cancel: &AtomicBool) -> io::Result<AnalyzerSnapshot> {
    scan_path_with_progress(root, cancel, None)
}

pub fn scan_path_with_progress(
    root: &Path,
    cancel: &AtomicBool,
    progress: Option<&ScanProgress>,
) -> io::Result<AnalyzerSnapshot> {
    scan_path_with_threshold(root, LARGE_FILE_THRESHOLD, cancel, progress)
}

fn scan_path_with_threshold(
    root: &Path,
    large_threshold: u64,
    cancel: &AtomicBool,
    progress: Option<&ScanProgress>,
) -> io::Result<AnalyzerSnapshot> {
    if !root.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "The selected folder does not exist",
        ));
    }
    let tree =
        storage::scan_children_parallel_with_progress(root, large_threshold, cancel, progress);
    let total = tree.total_bytes;
    let map_entry = |entry: ScannedEntry| {
        let protection = classify_path_protection(&entry.path);
        AnalyzerEntry {
            name: entry.name,
            path: entry.path,
            bytes: entry.bytes,
            share_percent: if total == 0 {
                0.0
            } else {
                ((entry.bytes as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
            },
            is_dir: entry.is_dir,
            protection,
        }
    };
    Ok(AnalyzerSnapshot {
        root: root.to_path_buf(),
        total_bytes: total,
        entries: tree.entries.into_iter().map(map_entry).collect(),
        large_files: tree.large_files.into_iter().map(map_entry).collect(),
    })
}

pub fn recycle_entry(path: &Path, owner: usize) -> io::Result<()> {
    match classify_path_protection(path) {
        PathProtection::SystemLocked => {
            return Err(io::Error::other(
                "Protected Windows system item cannot be deleted or moved to Recycle Bin",
            ));
        }
        PathProtection::ContainerOnly => {
            return Err(io::Error::other(
                "Core folder cannot be deleted itself. Open it to clean specific items inside",
            ));
        }
        PathProtection::Deletable => {}
    }
    let _ = shell::recycle(path, owner);
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
        Ok(meta) => {
            let samples = if meta.is_dir() {
                sample_files_in_dir(path, 8)
            } else {
                vec![path.to_path_buf()]
            };
            let apps = process::find_locking_apps(&samples);
            if !apps.is_empty() {
                let names: Vec<&str> = apps.iter().map(|app| app.name.as_str()).collect();
                Err(io::Error::other(format!(
                    "In use by {}. Close the app and try again.",
                    names.join(", ")
                )))
            } else {
                Err(io::Error::other(
                    "Windows reports that the selected item is still present",
                ))
            }
        }
    }
}

fn sample_files_in_dir(root: &Path, limit: usize) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if files.len() >= limit {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            if files.len() >= limit {
                break;
            }
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                files.push(path);
            }
        }
    }
    files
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
                "super-windows-analyzer-{}-{}",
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
    fn computes_shares_and_collects_large_files() {
        let fixture = Fixture::new();
        let big_dir = fixture.0.join("videos");
        let small_dir = fixture.0.join("notes");
        fs::create_dir_all(&big_dir).unwrap();
        fs::create_dir_all(&small_dir).unwrap();
        fs::write(big_dir.join("movie.mp4"), vec![0_u8; 300]).unwrap();
        fs::write(small_dir.join("note.txt"), vec![0_u8; 100]).unwrap();

        let cancel = AtomicBool::new(false);
        let snap = scan_path_with_threshold(&fixture.0, 200, &cancel, None).unwrap();
        assert_eq!(snap.total_bytes, 400);
        assert_eq!(snap.entries.len(), 2);
        assert_eq!(snap.entries[0].name, "videos");
        assert!((snap.entries[0].share_percent - 75.0).abs() < 0.01);
        assert!((snap.entries[1].share_percent - 25.0).abs() < 0.01);
        assert_eq!(snap.large_files.len(), 1);
        assert_eq!(snap.large_files[0].name, "movie.mp4");
    }

    #[test]
    fn refuses_to_recycle_protected_system_paths() {
        for path in [
            r"C:\Windows",
            r"C:\pagefile.sys",
            r"C:\$Recycle.Bin",
            r"C:\Users",
        ] {
            let err = recycle_entry(Path::new(path), 0).unwrap_err();
            let msg = err.to_string().to_lowercase();
            assert!(
                msg.contains("protected") || msg.contains("core folder"),
                "{path}: {msg}"
            );
        }
    }
}
