use std::fs;
use std::path::PathBuf;

use directories::BaseDirs;
use govor_core::APP_NAME;

use crate::PlatformError;

fn desktop_file_path() -> Option<PathBuf> {
    let dirs = BaseDirs::new()?;
    Some(dirs.config_dir().join("autostart").join("govor.desktop"))
}

pub fn set_autostart(enabled: bool) -> Result<(), PlatformError> {
    let path = desktop_file_path()
        .ok_or_else(|| PlatformError::Unavailable("could not find XDG config directory".into()))?;
    if !enabled {
        let _ = fs::remove_file(path);
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| PlatformError::Other(e.to_string()))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| PlatformError::Other(e.to_string()))?;
    }
    let content = format!(
        "[Desktop Entry]\nType=Application\nName={APP_NAME}\nExec=\"{}\" --hidden\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exe.display()
    );
    fs::write(&path, content).map_err(|e| PlatformError::Other(e.to_string()))?;
    Ok(())
}

pub fn is_autostart_enabled() -> bool {
    desktop_file_path().is_some_and(|p| p.exists())
}
