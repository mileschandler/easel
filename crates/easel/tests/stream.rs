use serde_json::Value;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_easel");
const TIMEOUT: Duration = Duration::from_secs(10);

struct Viewer {
    dir: PathBuf,
    child: Child,
}

impl Drop for Viewer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn stdin_updates_the_viewer_before_eof() {
    let root = std::env::temp_dir().join(format!("easel-stream-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let child = Command::new(BIN)
        .args(["play", "--backend", "halfblock"])
        .env("EASEL_SESSIONS_DIR", &root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut viewer = Viewer { dir: root, child };
    let deadline = Instant::now() + TIMEOUT;
    while fs::read(viewer.dir.join("default.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_none()
    {
        assert!(viewer.child.try_wait().unwrap().is_none(), "viewer exited");
        assert!(Instant::now() < deadline, "viewer did not start");
        thread::sleep(Duration::from_millis(10));
    }

    let mut sender = Command::new(BIN)
        .args(["send", "-"])
        .env("EASEL_SESSIONS_DIR", &viewer.dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = sender.stdin.take().unwrap();
    let output = BufReader::new(sender.stdout.take().unwrap());
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in output.lines() {
            if tx.send(line.unwrap()).is_err() {
                break;
            }
        }
    });
    let reply = || -> Value {
        let line = rx
            .recv_timeout(TIMEOUT)
            .expect("expected a reply with stdin still open");
        serde_json::from_str(&line).unwrap()
    };

    // Split the first object across writes and omit the trailing newline.
    input.write_all(b"{\n\"op\":\"add\",\n").unwrap();
    input
        .write_all(br#""type":"rect","id":"drawn","w":40,"h":20}"#)
        .unwrap();
    assert_eq!(reply()["ok"], true);
    writeln!(input, r#"{{"op":"patch","id":"missing","fill":"red"}}"#).unwrap();
    assert_eq!(reply()["ok"], false);
    writeln!(input, r#"{{"op":"summary"}}"#).unwrap();
    assert!(reply()["summary"].as_str().unwrap().contains("drawn rect"));
    drop(input);
    assert!(!sender.wait().unwrap().success());

    // An argument batch with a syntax error must leave the first op unapplied.
    let send = |args: &[&str]| {
        Command::new(BIN)
            .arg("send")
            .args(args)
            .env("EASEL_SESSIONS_DIR", &viewer.dir)
            .output()
            .unwrap()
    };
    let batch = send(&[r#"{"op":"remove","id":"drawn"}"#, "{"]);
    assert!(!batch.status.success());
    assert!(String::from_utf8_lossy(&batch.stderr).contains("op 2"));
    let summary = send(&[r#"{"op":"summary"}"#]);
    assert!(summary.status.success());
    assert!(String::from_utf8_lossy(&summary.stdout).contains("drawn rect"));
}
