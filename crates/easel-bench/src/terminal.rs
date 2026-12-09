//! Observe the viewer's synchronized-output boundaries on a real PTY.
use crate::util::Res;
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use std::{
    io::Read,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

pub fn two_frames(easel: &Path, scene: &Path, cwd: &Path) -> Res<Instant> {
    let size = PtySize {
        rows: 40,
        cols: 120,
        pixel_width: 0,
        pixel_height: 0,
    };
    let pty = native_pty_system()
        .openpty(size)
        .map_err(|e| format!("open PTY: {e}"))?;
    let mut cmd = CommandBuilder::new(easel);
    cmd.arg("play");
    cmd.arg(scene);
    cmd.args([
        "--backend",
        "halfblock",
        "--frames",
        "2",
        "--name",
        "benchmark",
    ]);
    cmd.cwd(cwd);
    cmd.env("EASEL_SESSIONS_DIR", cwd.join("viewer"));
    let mut reader = pty.master.try_clone_reader().map_err(|e| e.to_string())?;
    let mut child = pty
        .slave
        .spawn_command(cmd)
        .map_err(|e| format!("start viewer: {e}"))?;
    drop(pty.slave);

    let (send, recv) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = [0; 8192];
        let mut output = Vec::new();
        let mut frames = 0;
        let mut cursor = 0;
        let end = b"\x1b[?2026l";
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 || output.len() > 2 * 1024 * 1024 {
                break;
            }
            output.extend_from_slice(&buf[..n]);
            while cursor + end.len() <= output.len() {
                if output[cursor..].starts_with(end) {
                    frames += 1;
                    if frames == 2 {
                        let _ = send.send(Ok(Instant::now()));
                        // The OS may wait for the final alternate-screen escape
                        // sequences to be consumed before the child can exit.
                        let _ = std::io::copy(&mut reader, &mut std::io::sink());
                        return;
                    }
                }
                cursor += 1;
            }
        }
        let _ = send.send(Err(format!(
            "viewer stopped after {frames} complete frames"
        )));
    });
    let observed = recv
        .recv_timeout(Duration::from_secs(15))
        .map_err(|e| format!("waiting for viewer: {e}"))
        .and_then(|v| v);
    if observed.is_err() {
        let _ = child.kill();
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if Instant::now() >= deadline {
            drop(pty.master);
            let _ = child.kill();
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return Err("viewer did not exit after the frame capture".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let time = observed?;
    if !status.success() {
        return Err(format!("viewer exited with {status}"));
    }
    Ok(time)
}
