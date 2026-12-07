//! Exercise path forwarding and validation at the host CLI boundary.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::process::{Command, Stdio};

#[test]
fn open_checks_the_seed_and_preserves_its_asset_directory() {
    let root = std::env::temp_dir().join(format!("easel-open-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let fixture = root.join("rex");
    fs::write(
        &fixture,
        r#"#!/bin/sh
case "$1" in
  session) echo '{"session_id":"session:test"}' ;;
  split) printf '%s\n' "$@" > "$REVIEW_ARGS"; exit 1 ;;
  *) exit 2 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&fixture, fs::Permissions::from_mode(0o700)).unwrap();
    let forwarded = root.join("args");
    let make = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_easel"));
        cmd.current_dir(&root)
            .args(["open", "--host", "rex"])
            .stdin(Stdio::null())
            .env("REX_BLOCK", "block:other")
            .env("EASEL_SESSIONS_DIR", root.join("sessions"))
            .env("REVIEW_ARGS", &forwarded)
            .env("PATH", &root);
        cmd
    };
    let implicit = make().output().unwrap();
    assert!(!implicit.status.success());
    assert!(String::from_utf8_lossy(&implicit.stderr).contains("--block"));

    let shared = root.join("shared");
    fs::create_dir(&shared).unwrap();
    let template = shared.join("template.json");
    let link = root.join("drawing.json");
    symlink(&template, &link).unwrap();
    let open = || {
        make()
            .args(["--block", "block:test", "drawing.json"])
            .output()
            .unwrap()
    };
    fs::write(&template, r#"{"op":"patch","id":"missing","fill":"red"}"#).unwrap();
    assert!(String::from_utf8_lossy(&open().stderr).contains("unknown node"));
    assert!(!forwarded.exists());

    fs::write(&template, r#"{"layout":"graph","nodes":["broker"]}"#).unwrap();
    let _ = open();
    let args = fs::read_to_string(&forwarded).unwrap();
    let path = std::path::Path::new(args.lines().last().unwrap());
    assert!(path.is_absolute() && path.is_symlink());
    assert_eq!(path.file_name(), link.file_name());
    fs::remove_dir_all(root).unwrap();
}
