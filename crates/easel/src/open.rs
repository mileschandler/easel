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
            let block = block
                .or_else(|| env::var("REX_BLOCK").ok())
                .ok_or("pass --block BLOCK_ID")?;
            Pane::rex(session.as_deref(), block)?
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
    let name = name.unwrap_or_else(|| anchor.clone());
    live::check_name(&name)?;
    let dir = live::sessions_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Serialize even the readiness check: concurrent agents must not both create a split.
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(format!("{name}.open.lock")))
        .map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    let record = dir.join(format!("{name}.pane.json"));
    if let Ok(stream) = live::connect(&name) {
        viewer_pid(&name, &anchor)?;
        ready(stream)?;
        return Ok(name);
    }
    let file = scene
        .map(fs::canonicalize)
        .transpose()
        .map_err(|e| format!("scene: {e}"))?;
    if let Some(path) = &file {
        let source = fs::read_to_string(path).map_err(|e| format!("scene: {e}"))?;
        crate::load(&source)?;
    }
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let cwd = env::current_dir().map_err(|e| e.to_string())?;
    let dir = fs::canonicalize(dir).map_err(|e| e.to_string())?;
    let id = pane.launch(&exe, &cwd, file.as_deref(), &name, &dir)?;
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        if let Ok(stream) = live::connect(&name) {
            let entry = json!({"anchor": anchor, "pane": id, "pid": viewer_pid(&name, &anchor)?});
            fs::write(&record, entry.to_string()).map_err(|e| e.to_string())?;
            ready(stream)?;
            return Ok(name);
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
