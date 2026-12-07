//! Opens clip folders in the desktop file manager.

use std::io;
use std::path::Path;

pub fn reveal_label_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "ui.clipBrowser.showInFinder"
    } else if cfg!(target_os = "windows") {
        "ui.clipBrowser.showInExplorer"
    } else {
        "ui.clipBrowser.showInFileManager"
    }
}

pub fn reveal(path: &Path) -> io::Result<()> {
    let path = std::path::absolute(path)?;
    let metadata = path.metadata()?;
    let folder = if metadata.is_dir() {
        &path
    } else {
        path.parent().unwrap_or(&path)
    };

    #[cfg(target_os = "macos")]
    {
        if !crate::mac::open_folder(folder) {
            return Err(io::Error::other("Finder could not open the folder"));
        }
    }

    #[cfg(target_os = "windows")]
    {
        // The exit status isn't a reliable signal when Explorer hands off to
        // the shell.
        std::process::Command::new("explorer.exe")
            .arg(folder)
            .status()?;
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let status = std::process::Command::new("xdg-open")
            .arg(folder)
            .status()?;
        if !status.success() {
            return Err(io::Error::other(format!("xdg-open exited with {status}")));
        }
    }

    Ok(())
}
