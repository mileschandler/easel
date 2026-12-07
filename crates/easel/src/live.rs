//! The live channel between `easel play` and `easel send`.
//!
//! A viewer listens on 127.0.0.1 at a random port and writes a session file
//! (`<sessions dir>/<name>.json`: port, token, pid). A client reads that file, connects,
//! sends the token as its first line, then one op per line; each op gets one reply line.
//! The token keeps other local programs from driving the window.

use std::io::{self, BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use serde_json::{json, Value};

/// An op from a client, and where its reply goes.
pub struct Request {
    pub op: String,
    pub reply: Sender<String>,
}

/// Where session files live.
pub fn sessions_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("EASEL_SESSIONS_DIR") { return PathBuf::from(dir); }
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_RUNTIME_DIR"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("easel").join("sessions")
}

fn session_file(name: &str) -> PathBuf {
    sessions_dir().join(format!("{name}.json"))
}

/// Session names are file names: keep them simple.
pub fn check_name(name: &str) -> Result<(), String> {
    let ok = !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then_some(()).ok_or(format!("session name \"{name}\" must be letters, digits, - or _"))
}

fn token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut s = String::new();
    for i in 0..2u64 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(i);
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        h.write_u32(std::process::id());
        s.push_str(&format!("{:016x}", h.finish()));
    }
    s
}

/// A listening viewer. Removes its session file on drop.
pub struct Server {
    pub name: String,
    pub requests: Receiver<Request>,
    file: PathBuf,
    _owner: std::fs::File,
}

impl Server {
    /// Listen and publish the session file. Fails if a viewer with this name is running.
    pub fn start(name: &str) -> Result<Server, String> {
        check_name(name)?;
        let file = session_file(name);
        std::fs::create_dir_all(sessions_dir()).map_err(|e| format!("{}: {e}", sessions_dir().display()))?;
        // Keep the name until Drop has removed the endpoint, even across simultaneous launches.
        let owner = std::fs::File::options().create(true).truncate(false).write(true)
            .open(sessions_dir().join(format!("{name}.viewer.lock"))).map_err(|e| e.to_string())?;
        if owner.try_lock().is_err() || connect(name).is_ok() {
            return Err(format!("a viewer named \"{name}\" is already running; pick another with --name"));
        }
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("listen: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let tok = token();
        let info = json!({"port": port, "token": tok, "pid": std::process::id(),
                          "anchor": std::env::var("EASEL_OPEN_ANCHOR").ok()});
        std::fs::write(&file, info.to_string()).map_err(|e| format!("{}: {e}", file.display()))?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (tx, tok) = (tx.clone(), tok.clone());
                std::thread::spawn(move || {
                    let _ = serve(stream, &tok, &tx);
                });
            }
        });
        Ok(Server { name: name.to_string(), requests: rx, file, _owner: owner })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
        let _ = std::fs::remove_file(self.file.with_extension("pane.json"));
    }
}

fn serve(stream: TcpStream, tok: &str, tx: &Sender<Request>) -> io::Result<()> {
    let mut out = stream.try_clone()?;
    let mut lines = BufReader::new(stream).lines();
    match lines.next() {
        Some(Ok(t)) if t.trim() == tok => {}
        _ => {
            writeln!(out, r#"{{"ok":false,"error":"bad token"}}"#)?;
            return out.shutdown(Shutdown::Both);
        }
    }
    for line in lines {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let (rtx, rrx) = mpsc::channel();
        if tx.send(Request { op: line, reply: rtx }).is_err() {
            break;
        }
        let reply = rrx.recv().unwrap_or_else(|_| r#"{"ok":false,"error":"viewer closed"}"#.to_string());
        writeln!(out, "{reply}")?;
    }
    Ok(())
}

/// Connect to the viewer `name` and authenticate.
pub fn connect(name: &str) -> Result<TcpStream, String> {
    check_name(name)?;
    let file = session_file(name);
    let text = std::fs::read_to_string(&file).map_err(|_| format!("no viewer named \"{name}\" is running (start one with `easel play`)"))?;
    let info: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    let port = info["port"].as_u64().ok_or("session file has no port")? as u16;
    let tok = info["token"].as_str().ok_or("session file has no token")?;
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(2))
        .map_err(|_| format!("the viewer named \"{name}\" is not running (stale session file)"))?;
    s.set_read_timeout(Some(Duration::from_secs(10))).ok();
    writeln!(s, "{tok}").map_err(|e| e.to_string())?;
    Ok(s)
}

/// Read one complete JSON value at a time, including pretty-printed objects.
pub fn send_stream(name: &str, input: impl io::Read) -> Result<bool, String> {
    let ops = serde_json::Deserializer::from_reader(input).into_iter::<Value>();
    send_ops(name, numbered(ops))
}

/// Validate all positional arguments before changing the viewer.
pub fn send_batch(name: &str, text: &str) -> Result<bool, String> {
    let ops = serde_json::Deserializer::from_str(text).into_iter::<Value>();
    let batch: Vec<Value> = numbered(ops).collect::<Result<_, _>>()?;
    send_ops(name, batch.into_iter().map(Ok))
}

fn numbered(ops: impl Iterator<Item = serde_json::Result<Value>>) -> impl Iterator<Item = Result<Value, String>> {
    ops.enumerate().map(|(i, op)| op.map_err(|e| format!("op {}: {e}", i + 1)))
}

fn send_ops(name: &str, mut ops: impl Iterator<Item = Result<Value, String>>) -> Result<bool, String> {
    let first = ops.next().ok_or("nothing to send")??;
    let mut stream = BufReader::new(connect(name)?);
    let mut output = io::stdout().lock();
    let mut all_ok = true;
    for op in std::iter::once(Ok(first)).chain(ops) {
        writeln!(stream.get_mut(), "{}", op?).map_err(|e| format!("send: {e}"))?;
        let mut reply = String::new();
        if stream.read_line(&mut reply).map_err(|e| format!("no reply: {e}"))? == 0 {
            return Err("the viewer closed the connection".into());
        }
        all_ok &= reply.starts_with(r#"{"ok":true"#);
        output.write_all(reply.as_bytes()).and_then(|_| output.flush()).map_err(|e| format!("stdout: {e}"))?;
    }
    Ok(all_ok)
}
