//! Windows: shows a file selected in File Explorer, through the Shell
//! (`SHOpenFolderAndSelectItems`) rather than `explorer /select,`. Rust
//! quotes an argument that has a space whole, `"/select,C:\…"`, which
//! Explorer doesn't read: it opens Documents instead, and every export name
//! has a space. Quoted the way Explorer wants it, `/select,"C:\…"`, it opens
//! the right folder, but on Windows 11 it sometimes leaves the file
//! unselected; that stays only as the fallback.

use std::ffi::OsString;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::PCWSTR;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};

/// Shows a file selected in File Explorer: in its folder's window if one is
/// open, else in a new one. If the file is gone, opens its folder.
pub fn reveal(path: &Path) {
    let path = full_path(path);
    // The Shell needs COM on the thread, and Explorer can take a moment.
    std::thread::spawn(move || show(&path));
}

fn show(path: &Path) {
    if let Err(e) = shell_reveal(path) {
        log::warn!("the Shell couldn't show the export ({e}); asking Explorer");
        explorer_reveal(path);
    }
}

/// The path as the Shell and Explorer read it: absolute, with backslashes
/// (Explorer opens Documents for a relative one or one with forward slashes).
fn full_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn shell_reveal(path: &Path) -> Result<(), String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 path that outlives the
    // call; the item list is checked for null and freed once, after use;
    // COM is only uninitialized if this call initialized it.
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let item = ILCreateFromPathW(PCWSTR(wide.as_ptr()));
        let shown = if item.is_null() {
            Err("not a path the Shell knows (is the file still there?)".to_string())
        } else {
            let shown = SHOpenFolderAndSelectItems(item, None, 0).map_err(|e| e.to_string());
            ILFree(Some(item));
            shown
        };
        if com.is_ok() {
            CoUninitialize();
        }
        shown
    }
}

/// The fallback: Explorer with the file selected, or just its folder if the
/// file is gone.
fn explorer_reveal(path: &Path) {
    let spawned = if path.is_file() {
        Command::new("explorer").raw_arg(select_arg(path)).spawn()
    } else if let Some(folder) = path.parent().filter(|f| f.is_dir()) {
        Command::new("explorer").arg(folder).spawn()
    } else {
        log::warn!("could not show the export: it and its folder are gone");
        return;
    };
    if let Err(e) = spawned {
        log::warn!("could not show the export: {e}");
    }
}

/// `/select,"C:\…\file.mp4"`: the switch and the path in one argument, with
/// only the path quoted (for spaces and commas). Passed with `raw_arg`, as
/// `arg` would quote it whole.
fn select_arg(path: &Path) -> OsString {
    let mut arg = OsString::from("/select,\"");
    arg.push(path);
    arg.push("\"");
    arg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_quotes_only_the_path() {
        let arg = select_arg(Path::new(r"C:\Users\me\My Exports\Tesla 2026-01-15 08-24-23.mp4"));
        assert_eq!(arg, OsString::from(r#"/select,"C:\Users\me\My Exports\Tesla 2026-01-15 08-24-23.mp4""#));
    }

    #[test]
    fn select_keeps_a_comma_inside_the_quotes() {
        // Explorer splits its switches at commas outside quotes.
        let arg = select_arg(Path::new(r"D:\Trips, 2026\Tesla.mp4"));
        assert_eq!(arg, OsString::from(r#"/select,"D:\Trips, 2026\Tesla.mp4""#));
    }

    #[test]
    fn select_takes_a_network_path() {
        let arg = select_arg(Path::new(r"\\nas\Tesla Exports\Tesla 2026-01-15 08-24-23.mp4"));
        assert_eq!(arg, OsString::from(r#"/select,"\\nas\Tesla Exports\Tesla 2026-01-15 08-24-23.mp4""#));
    }

    #[test]
    fn full_path_turns_forward_slashes_back() {
        assert_eq!(full_path(Path::new("C:/My Exports/Tesla 2026-01-15 08-24-23.mp4")), PathBuf::from(r"C:\My Exports\Tesla 2026-01-15 08-24-23.mp4"));
        assert_eq!(full_path(Path::new("//nas/Tesla Exports/a.mp4")), PathBuf::from(r"\\nas\Tesla Exports\a.mp4"));
    }

    #[test]
    fn full_path_leaves_a_full_path_alone() {
        for p in [r"C:\My Exports\Tesla 2026-01-15 08-24-23.mp4", r"\\nas\Tesla Exports\a.mp4"] {
            assert_eq!(full_path(Path::new(p)), PathBuf::from(p));
        }
    }

    /// Opens Explorer for real, so by hand only: SENTRY_REVEAL names a file
    /// (or one that's been deleted, to see its folder open instead), and
    /// SENTRY_REVEAL_EXPLORER skips the Shell for the `explorer` fallback.
    #[test]
    #[ignore]
    fn reveal_for_real() {
        let Some(path) = std::env::var_os("SENTRY_REVEAL") else { return };
        let path = full_path(Path::new(&path));
        if std::env::var_os("SENTRY_REVEAL_EXPLORER").is_some() {
            explorer_reveal(&path);
        } else {
            show(&path);
        }
    }

    #[test]
    fn full_path_makes_a_relative_path_absolute() {
        let full = full_path(Path::new(r"exports\Tesla.mp4"));
        assert!(full.is_absolute(), "{}", full.display());
        assert_eq!(full, std::env::current_dir().unwrap().join(r"exports\Tesla.mp4"));
    }
}
