//! Launch the local Easel executable in a sibling terminal.
use std::path::Path;
use std::process::Command;

/// A resolved, stable anchor (never a moving focus selector).
pub enum Pane {
    /// A Rex session and its source block.
    Rex {
        /// Full Rex session ID.
        session: String,
        /// Full block ID to split beside.
        block: String,
    },
    /// A Ghostty terminal surface on macOS.
    Ghostty(String),
}

fn output(cmd: &mut Command) -> Result<String, String> {
    let result = cmd
        .output()
        .map_err(|e| format!("{}: {e}", cmd.get_program().to_string_lossy()))?;
    if !result.status.success() {
        return Err(format!(
            "{}: {}",
            cmd.get_program().to_string_lossy(),
            String::from_utf8_lossy(&result.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

impl Pane {
    /// Resolve the session that owns a block. Rex shells may export only REX_BLOCK.
    pub fn rex(expected_session: Option<&str>, block: String) -> Result<Self, String> {
        if !block.starts_with("block:") {
            return Err("Rex requires a full block: ID".into());
        }
        let reply = output(Command::new("rex").args(["session", "inspect", "--json", &block]))?;
        let view: serde_json::Value = serde_json::from_str(&reply).map_err(|e| e.to_string())?;
        let session = view["session_id"]
            .as_str()
            .ok_or("Rex returned no session ID")?;
        if expected_session.is_some_and(|expected| expected != session) {
            return Err(format!(
                "{block} belongs to {session}, which differs from the requested session"
            ));
        }
        Ok(Self::Rex {
            session: session.to_owned(),
            block,
        })
    }

    /// Check that an inherited Rex block actually owns the caller's terminal.
    pub fn verify_interactive_rex(&self) -> Result<(), String> {
        let Self::Rex { session, block } = self else {
            return Err("expected Rex block".into());
        };
        let hint = "cannot verify inherited Rex pane; pass the task's --block BLOCK_ID";
        let reply = output(
            Command::new("rex").args(["block", "call", "-s", session, "-b", block, "process"]),
        )
        .map_err(|_| hint)?;
        let info: serde_json::Value = serde_json::from_str(&reply).map_err(|_| hint)?;
        let pid = u64::from(std::process::id());
        if info["foreground"]["pid"].as_u64() == Some(pid)
            || info["child"]["pid"].as_u64() == Some(pid)
        {
            return Ok(());
        }
        #[cfg(unix)]
        {
            let child = info["child"]["pid"].as_u64().ok_or(hint)?;
            let terms =
                output(Command::new("ps").args(["-p", &format!("{pid},{child}"), "-o", "tty="]))
                    .map_err(|_| hint)?;
            let mut rows = terms.split_whitespace();
            if let (Some(ours), Some(theirs), None) = (rows.next(), rows.next(), rows.next()) {
                if ours == theirs && !ours.contains('?') && ours != "-" {
                    return Ok(());
                }
            }
        }
        Err(hint.into())
    }

    /// Resolve a Ghostty ID, or snapshot the focused surface when requested.
    pub fn ghostty(surface: &str) -> Result<Self, String> {
        if !cfg!(target_os = "macos") {
            return Err("Ghostty pane opening requires macOS".into());
        }
        if surface != "focused" {
            return Ok(Self::Ghostty(surface.to_owned()));
        }
        let id = output(Command::new("/usr/bin/osascript").args(["-e",
            r#"tell application "Ghostty" to get id of focused terminal of selected tab of front window"#]))?;
        Ok(Self::Ghostty(id))
    }

    /// Stable default viewer name for this anchor.
    pub fn viewer_name(&self) -> String {
        match self {
            Self::Rex { block, .. } => format!("rex-{}", block.trim_start_matches("block:")),
            Self::Ghostty(id) => format!("ghostty-{}", id.to_ascii_lowercase()),
        }
    }

    /// Whether a live viewer still occupies the same host tab as its source.
    pub fn shares_tab(&self, viewer: &str) -> Result<bool, String> {
        match self {
            Self::Rex { session, block } => {
                let reply =
                    output(Command::new("rex").args(["session", "inspect", "--json", session]))?;
                let view: serde_json::Value =
                    serde_json::from_str(&reply).map_err(|e| e.to_string())?;
                for window in view["windows"]
                    .as_array()
                    .ok_or("Rex returned no windows")?
                {
                    let ids = || {
                        window["layers"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .flat_map(|layer| layer["blocks"].as_array().into_iter().flatten())
                            .filter_map(|entry| entry["block_id"].as_str())
                    };
                    if ids().any(|id| id == block) {
                        return Ok(ids().any(|id| id == viewer));
                    }
                }
                Err(format!("source {block} is no longer in {session}"))
            }
            Self::Ghostty(source) => {
                let result = output(Command::new("/usr/bin/osascript").args([
                    "-e",
                    include_str!("same-tab.applescript"),
                    "--",
                    source,
                    viewer,
                ]))?;
                Ok(result == "true")
            }
        }
    }

    /// Return the ID of the newly created split.
    pub fn launch(
        &self,
        bin: &Path,
        cwd: &Path,
        file: Option<&Path>,
        name: &str,
        sessions_dir: &Path,
    ) -> Result<String, String> {
        match self {
            Self::Rex { session, block } => {
                let mut cmd = Command::new("rex");
                cmd.args([
                    "split",
                    "-s",
                    session,
                    "-b",
                    block,
                    "--split=right",
                    "--focus=false",
                    "--label",
                    "Easel",
                    "--shell=none",
                    "--json",
                    "-c",
                ])
                .arg(cwd)
                .args([
                    "--env",
                    &format!("EASEL_SESSIONS_DIR={}", sessions_dir.display()),
                    "--env",
                    &format!("EASEL_OPEN_ANCHOR={}", self.viewer_name()),
                ])
                .arg("--")
                .arg(bin)
                .args(["play", "--name", name]);
                if let Some(file) = file {
                    cmd.arg(file);
                }
                let reply: serde_json::Value =
                    serde_json::from_str(&output(&mut cmd)?).map_err(|e| e.to_string())?;
                reply["block_ids"][0]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or("Rex did not return a block ID".into())
            }
            Self::Ghostty(id) => {
                let mut cmd = Command::new("/usr/bin/osascript");
                cmd.args(["-e", include_str!("split.applescript"), "--", id])
                    .arg(bin)
                    .arg(cwd)
                    .arg(name)
                    .arg(sessions_dir)
                    .arg(self.viewer_name());
                if let Some(file) = file {
                    cmd.arg(file);
                }
                output(&mut cmd)
            }
        }
    }
}
