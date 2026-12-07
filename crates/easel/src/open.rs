//! Open a named viewer in a sibling pane and wait for its live protocol.
use crate::live;
use easel_host::pane::Pane;
use serde_json::{json, Value};
use std::env;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, IsTerminal, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub fn open(args: &[String]) -> Result<String, String> {
    let (mut host, mut session, mut block, mut surface, mut name) = (None, None, None, None, None);
    let mut scene = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let slot = match arg.as_str() {
            "--host" => &mut host,
            "--session" => &mut session,
            "--block" => &mut block,
            "--surface" => &mut surface,
            "--name" => &mut name,
            word if !word.starts_with('-') && scene.is_none() => {
                scene = Some(PathBuf::from(word));
                continue;
            }
            _ => return Err(format!("unexpected open argument: {arg}")),
        };
        *slot = Some(
            it.next()
                .ok_or_else(|| format!("{arg} needs a value"))?
                .to_owned(),
        );
    }
    let host = host.as_deref().or_else(|| {
        if surface.is_some() {
            Some("ghostty")
        } else if block.is_some() || session.is_some() || env::var_os("REX_BLOCK").is_some() {
            Some("rex")
        } else if env::var("TERM_PROGRAM").as_deref() == Ok("ghostty") {
            Some("ghostty")
        } else {
            None
        }
    });
    let pane = match host {
        Some("rex") if surface.is_none() => {
            let implicit = block.is_none();
            let block = if let Some(block) = block {
                block
            } else if std::io::stdin().is_terminal() {
                env::var("REX_BLOCK").map_err(|_| "pass --block BLOCK_ID")?
            } else {
                return Err("background Rex callers must pass the task's --block BLOCK_ID".into());
            };
            let pane = Pane::rex(session.as_deref(), block)?;
            if implicit {
                pane.verify_interactive_rex()?;
            }
            pane
        }
        Some("ghostty") if session.is_none() && block.is_none() => {
            let target = surface
                .as_deref()
                .or_else(|| std::io::stdin().is_terminal().then_some("focused"))
                .ok_or(
                    "pass --surface SURFACE_ID (or --surface focused to use the active terminal)",
                )?;
            Pane::ghostty(target)?
        }
        _ => {
            return Err(
                "choose --host rex with --session/--block, or --host ghostty with --surface".into(),
            )
        }
    };
    let anchor = pane.viewer_name();
    let dir = live::sessions_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut candidate = name.clone().unwrap_or_else(|| anchor.clone());
    for suffix in 2.. {
        live::check_name(&candidate)?;
        if open_at(&pane, &anchor, &candidate, &dir, scene.as_deref())? {
            return Ok(candidate);
        }
        if name.is_some() {
            return Err(format!(
                "viewer {candidate} is in another tab; move it back or choose a different --name"
            ));
        }
        candidate = format!("{anchor}-{suffix}");
    }
    unreachable!()
}

// False means the live viewer was moved away from this source tab.
fn open_at(
    pane: &Pane,
    anchor: &str,
    name: &str,
    dir: &std::path::Path,
    scene: Option<&std::path::Path>,
) -> Result<bool, String> {
    // Serialize even the readiness check: concurrent agents must not both create a split.
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(format!("{name}.open.lock")))
        .map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    let record = dir.join(format!("{name}.pane.json"));
    if let Ok(stream) = live::connect(name) {
        let pid = viewer_pid(name, anchor)?;
        let bytes = fs::read(&record)
            .map_err(|e| format!("cannot verify placement of viewer {name}: {e}"))?;
        let entry: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if entry["pid"].as_u64() != Some(pid) || entry["anchor"] != anchor {
            return Err(format!(
                "placement record for viewer {name} is stale; choose a different --name"
            ));
        }
        let id = entry["pane"]
            .as_str()
            .ok_or("viewer record has no pane ID")?;
        if !pane.shares_tab(id)? {
            return Ok(false);
        }
        ready(stream)?;
        return Ok(true);
    }
    let cwd = env::current_dir().map_err(|e| e.to_string())?;
    // Retain the user-visible scene directory for relative assets, even for symlinks.
    let file = scene.map(|path| cwd.join(path));
    if let Some(path) = &file {
        let source = fs::read_to_string(path).map_err(|e| format!("scene: {e}"))?;
        crate::seed_viewer(&source, path.parent().unwrap_or(&cwd))
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let dir = fs::canonicalize(dir).map_err(|e| e.to_string())?;
    let id = pane.launch(&exe, &cwd, file.as_deref(), name, &dir)?;
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        if let Ok(stream) = live::connect(name) {
            let entry = json!({"anchor": anchor, "pane": id, "pid": viewer_pid(name, anchor)?});
            fs::write(&record, entry.to_string()).map_err(|e| e.to_string())?;
            ready(stream)?;
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "opened pane {id}, but viewer {name} did not become ready; check its output"
            ));
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

fn viewer_pid(name: &str, anchor: &str) -> Result<u64, String> {
    let bytes =
        fs::read(live::sessions_dir().join(format!("{name}.json"))).map_err(|e| e.to_string())?;
    let session: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if session["anchor"] != anchor {
        return Err(format!(
            "viewer {name} already exists outside this anchor; choose a different --name"
        ));
    }
    session["pid"]
        .as_u64()
        .ok_or("viewer did not publish a pid".into())
}

fn ready(mut stream: std::net::TcpStream) -> Result<(), String> {
    writeln!(stream, r#"{{"op":"summary"}}"#).map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(stream)
        .read_line(&mut line)
        .map_err(|e| format!("viewer readiness: {e}"))?;
    let reply: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    if reply["ok"] == true {
        Ok(())
    } else {
        Err(format!("viewer readiness: {reply}"))
    }
}
