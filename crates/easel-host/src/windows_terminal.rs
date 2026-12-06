//! Windows Terminal.
//!
//! Windows Terminal draws Sixel on virtual 10x20-pixel cells and resamples images to the
//! real cell size, which blurs every frame. The fix is a profile whose cells are exactly
//! 10x20 at 96 DPI, installed as a settings fragment; open it with `wt -p easel`.
//! Windows Terminal reads fragments when it starts, so all its windows must be closed for
//! a change to show.

use std::path::PathBuf;

/// The profile fragment.
pub const FRAGMENT: &str = include_str!("../assets/windows-terminal.json");

/// The profile's name (`wt -p easel`).
pub const PROFILE: &str = "easel";

/// The folder the fragment goes in.
pub fn fragment_dir() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set (Windows Terminal runs on Windows)")?;
    Ok(PathBuf::from(base).join("Microsoft").join("Windows Terminal").join("Fragments").join("easel"))
}

/// Write the profile fragment.
pub fn install() -> Result<String, String> {
    let dir = fragment_dir()?;
    let file = dir.join("easel.json");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    std::fs::write(&file, FRAGMENT).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(format!("wrote {}\nclose every Windows Terminal window, then open the viewer with: wt -p {PROFILE}", file.display()))
}

/// Delete the profile fragment.
pub fn uninstall() -> Result<String, String> {
    let dir = fragment_dir()?;
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => Ok(format!("removed {}", dir.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok("no easel profile to remove".into()),
        Err(e) => Err(format!("{}: {e}", dir.display())),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn fragment_names_the_profile() {
        assert!(super::FRAGMENT.contains(r#""name": "easel""#));
    }
}
