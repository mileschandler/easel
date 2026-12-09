//! Paths, JSON files, processes and small number helpers.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

pub type Res<T> = Result<T, String>;

pub fn repo() -> PathBuf {
    let mut p = PathBuf::new();
    for c in Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").components() {
        match c {
            std::path::Component::ParentDir => {
                p.pop();
            }
            c => p.push(c),
        }
    }
    p
}
pub fn here() -> PathBuf {
    repo().join("bench").join("agent")
}
pub fn tasks_dir() -> PathBuf {
    here().join("tasks")
}
pub fn refs_dir() -> PathBuf {
    here().join("references")
}
pub fn results_dir() -> PathBuf {
    repo().join("bench").join("results")
}

/// A path with forward slashes, as the agent and judge are given it.
pub fn posix(p: &Path) -> String {
    p.display().to_string().replace('\\', "/")
}

pub fn read(p: &Path) -> Res<String> {
    std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))
}

pub fn read_json(p: &Path) -> Res<Value> {
    serde_json::from_str(&read(p)?).map_err(|e| format!("{}: {e}", p.display()))
}

pub fn write(p: &Path, text: &str) -> Res<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(p, text).map_err(|e| format!("{}: {e}", p.display()))
}

pub fn write_json(p: &Path, v: &Value) -> Res<()> {
    write(p, &serde_json::to_string_pretty(v).expect("json"))
}

/// Every `<root>/<task>/run<k>/result.json`, in order.
pub fn result_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for task in dir_sorted(root).into_iter().filter(|p| p.is_dir()) {
        for run in dir_sorted(&task) {
            let name = run.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let r = run.join("result.json");
            if name.starts_with("run") && r.is_file() {
                out.push(r);
            }
        }
    }
    out
}

pub fn results(root: &Path) -> Res<Vec<Value>> {
    result_files(root).iter().map(|p| read_json(p)).collect()
}

pub fn dir_sorted(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
    v.sort();
    v
}

/// Finds a program on PATH, with Windows extensions (claude.exe, claude.cmd).
pub fn which(name: &str) -> Res<PathBuf> {
    let p = Path::new(name);
    if p.components().count() > 1 {
        return Ok(p.to_path_buf());
    }
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT").unwrap_or(".EXE;.CMD;.BAT".into()).split(';').map(|s| s.to_lowercase()).collect()
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
        for ext in &exts {
            let c = dir.join(format!("{name}{ext}"));
            if c.is_file() {
                return Ok(c);
            }
        }
    }
    Err(format!("`{name}` not found on PATH"))
}

pub struct Ran {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

/// Runs `argv` with `input` on stdin, killing it after `limit`. Output goes to the given
/// files when set (the agent's log can be large), otherwise it is returned.
pub fn run(argv: &[String], input: &str, cwd: &Path, path_first: Option<&Path>, limit: Duration, out_files: Option<(&Path, &Path)>) -> Res<Ran> {
    let mut cmd = Command::new(which(&argv[0])?);
    cmd.args(&argv[1..]).current_dir(cwd).stdin(Stdio::piped());
    if let Some(dir) = path_first {
        let mut paths = vec![dir.to_path_buf()];
        paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
        cmd.env("PATH", std::env::join_paths(paths).map_err(|e| e.to_string())?);
    }
    let temp = std::env::temp_dir();
    let tag = format!("easel-bench-{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], "");
    let (out_p, err_p) = match out_files {
        Some((o, e)) => (o.to_path_buf(), e.to_path_buf()),
        None => (temp.join(format!("{tag}.out")), temp.join(format!("{tag}.err"))),
    };
    let file = |p: &Path| std::fs::File::create(p).map_err(|e| format!("{}: {e}", p.display()));
    cmd.stdout(file(&out_p)?).stderr(file(&err_p)?);
    let mut child = cmd.spawn().map_err(|e| format!("{}: {e}", argv[0]))?;
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_string();
        std::thread::spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        });
    }
    let start = Instant::now();
    let (success, timed_out) = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break (s.success(), false);
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            break (false, true);
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let grab = |p: &Path| std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let ran = if out_files.is_some() {
        Ran { success, stdout: String::new(), stderr: String::new(), timed_out }
    } else {
        let r = Ran { success, stdout: grab(&out_p), stderr: grab(&err_p), timed_out };
        let _ = std::fs::remove_file(&out_p);
        let _ = std::fs::remove_file(&err_p);
        r
    };
    Ok(ran)
}

pub fn git_commit() -> String {
    Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(repo())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

/// Local-free UTC stamp, `YYYYmmdd-HHMMSS`.
pub fn stamp() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // civil-from-days (Howard Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// The last flat `{...}` in `text` that parses as JSON (judges sometimes add prose).
pub fn last_json(text: &str) -> Option<Value> {
    let b = text.as_bytes();
    let mut end = b.len();
    while let Some(close) = text[..end].rfind('}') {
        if let Some(open) = text[..close].rfind(['{', '}']).filter(|&o| b[o] == b'{') {
            if let Ok(v @ Value::Object(_)) = serde_json::from_str::<Value>(&text[open..=close]) {
                return Some(v);
            }
        }
        end = close;
    }
    None
}

pub fn nums(xs: &[Option<f64>]) -> Vec<f64> {
    xs.iter().flatten().copied().collect()
}

pub fn mean(xs: &[f64]) -> Option<f64> {
    (!xs.is_empty()).then(|| xs.iter().sum::<f64>() / xs.len() as f64)
}

/// Sample variance (n - 1).
pub fn variance(xs: &[f64]) -> Option<f64> {
    let m = mean(xs)?;
    (xs.len() > 1).then(|| xs.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (xs.len() - 1) as f64)
}

pub fn median(xs: &[f64]) -> Option<f64> {
    if xs.is_empty() {
        return None;
    }
    let mut v = xs.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

pub fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// A number the short way: 4.8, 12, 0.29.
pub fn short(x: f64) -> String {
    let r = round2(x);
    if r == r.trunc() {
        format!("{r:.0}")
    } else {
        format!("{r}")
    }
}

/// An optional number for tables: `-` when missing.
pub fn cell(x: Option<f64>) -> String {
    x.map(short).unwrap_or_else(|| "-".into())
}

/// Path of `to` relative to the folder `from` (both absolute).
pub fn relative(to: &Path, from: &Path) -> PathBuf {
    let a: Vec<_> = to.components().collect();
    let b: Vec<_> = from.components().collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut out = PathBuf::new();
    for _ in common..b.len() {
        out.push("..");
    }
    for c in &a[common..] {
        out.push(c);
    }
    out
}
