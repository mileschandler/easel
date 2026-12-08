//! A non-agent scene writer for A/B tests: a chat model (built for diffusion LLMs such as
//! Inception's Mercury, through any OpenAI-style `/chat/completions` endpoint) writes the
//! whole scene in one reply, `easel check` validates it, and failures go back to the model
//! for a few fix rounds. `--samples N` writes N drafts in parallel and keeps the best.
//!
//! It is run by `cargo bench-agent run --config bench/agent/config-mercury.json` in place of
//! Claude Code, with the same task prompt on stdin and the same folder, and it prints a
//! stream-json log in Claude Code's shape, so checks, judging, reports and `compare` work
//! unchanged. Requests go through `curl`; the API key is read from an environment variable
//! and handed to curl on stdin, never on the command line or to disk.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::util::*;

const SYSTEM: &str = "You write scenes for easel, a tool that turns JSON into animated pixel graphics in a terminal. \
The full language reference and example scenes follow. Reply with ONLY the contents of the scene file \
(scene.jsonl): JSON documents, the first being the scene, later ones ops. No prose, no explanations, no code fences.";

pub struct Args {
    pub model: String,
    pub api_base: String,
    pub key_env: String,
    pub samples: usize,
    pub rounds: usize,
    pub examples: Vec<String>,
    pub reasoning: Option<String>,
    pub max_tokens: u64,
    pub temperature: Option<f64>,
    pub price_in: f64,
    pub price_out: f64,
    /// Requests per minute allowed by the provider (0 = no pacing).
    pub rpm: f64,
}

pub const USAGE: &str = "cargo bench-agent diffuse --model M [--api-base URL] [--key-env NAME]
      [--samples N] [--rounds N] [--examples a.json,b.jsonl] [--reasoning instant|low|medium|high]
      [--max-tokens N] [--temperature X] [--price-in USD/Mtok] [--price-out USD/Mtok] [--rpm N]
  Writes scene.jsonl in the current folder from the task prompt on stdin, with a chat model
  instead of an agent; prints a stream-json log. Used as the \"agent\" in a bench config.";

pub fn parse(rest: &[String]) -> Res<Args> {
    let mut a = Args {
        model: String::new(),
        api_base: "https://api.inceptionlabs.ai/v1".into(),
        key_env: "INCEPTION_API_KEY".into(),
        samples: 1,
        rounds: 3,
        examples: vec!["dog-swing.json".into(), "earth.jsonl".into(), "explainer-engine.jsonl".into()],
        reasoning: None,
        max_tokens: 16384,
        temperature: None,
        price_in: 0.0,
        price_out: 0.0,
        rpm: 0.0,
    };
    let mut it = rest.iter();
    while let Some(flag) = it.next() {
        let v = it.next().ok_or(format!("{flag} needs a value"))?;
        let num = |v: &str| v.parse::<f64>().map_err(|_| format!("{flag} needs a number"));
        match flag.as_str() {
            "--model" => a.model = v.clone(),
            "--api-base" => a.api_base = v.trim_end_matches('/').to_string(),
            "--key-env" => a.key_env = v.clone(),
            "--samples" => a.samples = num(v)?.max(1.0) as usize,
            "--rounds" => a.rounds = num(v)?.max(1.0) as usize,
            "--examples" => a.examples = v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            "--reasoning" => a.reasoning = Some(v.clone()).filter(|s| !s.is_empty()),
            "--max-tokens" => a.max_tokens = num(v)? as u64,
            "--temperature" => a.temperature = Some(num(v)?),
            "--price-in" => a.price_in = num(v)?,
            "--price-out" => a.price_out = num(v)?,
            "--rpm" => a.rpm = num(v)?,
            _ => return Err(format!("unexpected argument \"{flag}\"\n\n{USAGE}")),
        }
    }
    if a.model.is_empty() {
        return Err(format!("--model is required\n\n{USAGE}"));
    }
    Ok(a)
}

/// One draft's history: its fix rounds, usage and final check.
#[derive(Default)]
struct Draft {
    scene: Option<String>,
    check: Value,
    calls: u64,
    checks: u64,
    input_tokens: u64,
    output_tokens: u64,
    cached_tokens: u64,
    /// Time spent on requests and checks, not waiting on the rate limit.
    active: Duration,
    /// Time spent waiting on the rate limit (pacing and 429 retries).
    waited: Duration,
    error: Option<String>,
}

impl Draft {
    fn passed(&self) -> bool {
        self.check["ok"].as_bool() == Some(true)
    }
    /// How many of the named checks passed (to rank drafts that all fail).
    fn checks_passed(&self) -> usize {
        self.check["checks"].as_object().map(|m| m.values().filter(|v| v.as_bool() == Some(true)).count()).unwrap_or(0)
    }
}

pub fn cmd(rest: &[String]) -> Res<()> {
    let a = parse(rest)?;
    let mut task = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut task).map_err(|e| e.to_string())?;
    let key = std::env::var(&a.key_env).map_err(|_| format!("set {} to the API key", a.key_env))?;
    let easel = which("easel")?;
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let system = system_prompt(&a)?;
    let start = Instant::now();
    let pace = Pace::new(a.rpm);

    let drafts: Vec<Draft> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..a.samples).map(|k| {
            let (a, key, easel, cwd, system, task, pace) = (&a, &key, &easel, &cwd, &system, &task, &pace);
            s.spawn(move || draft(a, key, easel, cwd, system, task, k, pace))
        }).collect();
        handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Draft { error: Some("draft thread panicked".into()), ..Draft::default() })).collect()
    });

    // The best draft: passing first, then fewer fix rounds; failing ones by checks passed.
    let best = drafts
        .iter()
        .enumerate()
        .filter(|(_, d)| d.scene.is_some())
        .max_by_key(|(k, d)| (d.passed(), d.checks_passed(), std::cmp::Reverse(d.calls), std::cmp::Reverse(*k)))
        .map(|(k, _)| k);
    if let Some(k) = best {
        write(&cwd.join("scene.jsonl"), drafts[k].scene.as_deref().unwrap_or(""))?;
    }

    // Claude Code's stream-json shape, so parse_stream counts it the same way.
    let sum = |f: fn(&Draft) -> u64| drafts.iter().map(f).sum::<u64>();
    for _ in 0..sum(|d| d.checks) {
        println!("{}", json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Bash", "input": {"command": "easel check scene.jsonl --json"}}]}}));
    }
    let (inp, out) = (sum(|d| d.input_tokens), sum(|d| d.output_tokens));
    let cost = (inp as f64 * a.price_in + out as f64 * a.price_out) / 1e6;
    // Wall time as if unthrottled: drafts run in parallel, so the slowest draft's active time.
    let active_ms = drafts.iter().map(|d| d.active.as_millis() as u64).max().unwrap_or(0);
    let waited_ms = drafts.iter().map(|d| d.waited.as_millis() as u64).max().unwrap_or(0);
    let error = if best.is_none() { drafts.iter().find_map(|d| d.error.clone()).or(Some("no draft".into())) } else { None };
    println!(
        "{}",
        json!({"type": "result", "subtype": error.clone().unwrap_or("success".into()), "is_error": error.is_some(),
            "num_turns": sum(|d| d.calls), "total_cost_usd": (cost * 1e6).round() / 1e6,
            "duration_ms": start.elapsed().as_millis() as u64,
            "active_ms": active_ms, "rate_limit_wait_ms": waited_ms,
            "usage": {"input_tokens": inp, "output_tokens": out, "cache_read_input_tokens": sum(|d| d.cached_tokens), "cache_creation_input_tokens": 0},
            "writer": {"model": a.model, "samples": a.samples, "rounds": a.rounds, "chosen": best,
                "drafts": drafts.iter().map(|d| json!({"passed": d.passed(), "calls": d.calls, "error": d.error})).collect::<Vec<_>>()}})
    );
    match error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

fn system_prompt(a: &Args) -> Res<String> {
    let mut s = format!("{SYSTEM}\n\n# Language reference\n\n{}", read(&repo().join("docs").join("LANGUAGE.md"))?);
    for ex in &a.examples {
        let p = repo().join("examples").join(ex);
        s += &format!("\n\n# Example: {ex}\n\n{}", read(&p)?);
    }
    Ok(s)
}

/// Writes one draft: a first reply, then up to `rounds - 1` fixes from `easel check`.
#[allow(clippy::too_many_arguments)]
fn draft(a: &Args, key: &str, easel: &Path, cwd: &Path, system: &str, task: &str, k: usize, pace: &Pace) -> Draft {
    let mut d = Draft::default();
    let log = cwd.join(format!("draft{k}.jsonl"));
    let file = cwd.join(format!("draft{k}.scene.jsonl"));
    let mut messages = vec![json!({"role": "system", "content": system}), json!({"role": "user", "content": task})];
    for round in 0..a.rounds {
        let reply = match chat(a, key, &messages, pace, &mut d) {
            Ok(r) => r,
            Err(e) => {
                d.error = Some(e);
                break;
            }
        };
        d.calls += 1;
        let u = &reply["usage"];
        d.input_tokens += u["prompt_tokens"].as_u64().unwrap_or(0);
        d.output_tokens += u["completion_tokens"].as_u64().unwrap_or(0);
        d.cached_tokens += u["prompt_tokens_details"]["cached_tokens"].as_u64().or(u["cached_input_tokens"].as_u64()).unwrap_or(0);
        let text = reply["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string();
        let _ = append(&log, &json!({"round": round, "usage": u, "finish": reply["choices"][0]["finish_reason"], "text": text}));
        let scene = extract(&text);
        let _ = write(&file, &scene);
        d.checks += 1;
        let t = Instant::now();
        d.check = check(easel, &file, cwd);
        d.active += t.elapsed();
        d.scene = Some(scene.clone());
        if d.passed() {
            break;
        }
        messages.push(json!({"role": "assistant", "content": scene}));
        messages.push(json!({"role": "user", "content": feedback(&d.check)}));
    }
    d
}

/// The scene text from a reply: the largest fenced block if there is one, else all of it.
pub fn extract(text: &str) -> String {
    let parts: Vec<&str> = text.split("```").collect();
    let fenced = parts.iter().skip(1).step_by(2).map(|b| {
        // Drop a language tag on the fence line ("json", "jsonl").
        match b.split_once('\n') {
            Some((tag, body)) if !tag.trim().starts_with(['{', '[']) => body,
            _ => b,
        }
    });
    let best = fenced.max_by_key(|b| b.len());
    best.unwrap_or(text).trim().to_string() + "\n"
}

fn check(easel: &Path, file: &Path, cwd: &Path) -> Value {
    let out = Command::new(easel).args(["check".as_ref(), file.as_os_str(), "--json".as_ref()]).current_dir(cwd).output();
    match out {
        Ok(o) => serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
            json!({"ok": false, "errors": [String::from_utf8_lossy(&o.stderr).trim().to_string()], "checks": {"loads": false}})
        }),
        Err(e) => json!({"ok": false, "errors": [e.to_string()], "checks": {"loads": false}}),
    }
}

/// What to tell the model after a failed check.
pub fn feedback(check: &Value) -> String {
    let failed: Vec<&str> = check["checks"].as_object().map(|m| m.iter().filter(|(_, v)| v.as_bool() == Some(false)).map(|(k, _)| k.as_str()).collect()).unwrap_or_default();
    let list = |k: &str| check[k].as_array().map(|v| v.iter().filter_map(Value::as_str).map(|s| format!("- {s}")).collect::<Vec<_>>().join("\n")).unwrap_or_default();
    format!(
        "`easel check` failed. Failed checks: {}.\nErrors:\n{}\nWarnings:\n{}\n\nReply with the whole corrected scene file only.",
        if failed.is_empty() { "none named".into() } else { failed.join(", ") },
        list("errors"),
        list("warnings")
    )
}

/// Spaces requests out to a provider's requests-per-minute limit, across draft threads.
pub struct Pace {
    gap: Duration,
    next: std::sync::Mutex<Instant>,
}

impl Pace {
    pub fn new(rpm: f64) -> Pace {
        let gap = if rpm > 0.0 { Duration::from_secs_f64(60.0 / rpm) } else { Duration::ZERO };
        Pace { gap, next: std::sync::Mutex::new(Instant::now()) }
    }
    /// Waits for this request's slot; returns how long it waited.
    fn wait(&self) -> Duration {
        let slot = {
            let mut next = self.next.lock().unwrap();
            let slot = (*next).max(Instant::now());
            *next = slot + self.gap;
            slot
        };
        let wait = slot.saturating_duration_since(Instant::now());
        std::thread::sleep(wait);
        wait
    }
    /// After a 429, pushes every later slot back by `d`.
    fn back_off(&self, d: Duration) {
        let mut next = self.next.lock().unwrap();
        *next = (*next).max(Instant::now() + d);
    }
}

/// Seconds to wait from a rate-limit reply ("... retry after 12s ..."), if it says.
pub fn retry_after(body: &str) -> Option<f64> {
    let lower = body.to_lowercase();
    let at = lower.find("retry after").or_else(|| lower.find("retry-after"))?;
    let rest = &lower[at + 11..];
    let num: String = rest.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    num.parse().ok()
}

/// One chat completion through curl. Rate limits (429) are waited out, up to about ten
/// minutes per request, and counted as waiting, not as the writer's time.
fn chat(a: &Args, key: &str, messages: &[Value], pace: &Pace, d: &mut Draft) -> Res<Value> {
    let mut body = json!({"model": a.model, "messages": messages, "max_completion_tokens": a.max_tokens});
    if let Some(r) = &a.reasoning {
        body["reasoning_effort"] = json!(r);
    }
    if let Some(t) = a.temperature {
        body["temperature"] = json!(t);
    }
    let body_file: PathBuf = std::env::temp_dir().join(format!("easel-diffuse-{}-{:?}.json", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    write(&body_file, &body.to_string())?;
    let url = format!("{}/chat/completions", a.api_base);
    let mut last = String::new();
    let (mut errors, mut limited) = (0, 0);
    while errors < 4 && limited < 30 {
        d.waited += pace.wait();
        let t = Instant::now();
        let mut child = Command::new(which("curl")?)
            .args(["-sS", "--max-time", "600", "--noproxy", "localhost,127.0.0.1", "-w", "\n%{http_code}", "-X", "POST", &url])
            .args(["-H", "@-", "-H", "Content-Type: application/json", "--data-binary"])
            .arg(format!("@{}", body_file.display()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("curl: {e}"))?;
        {
            use std::io::Write;
            let mut stdin = child.stdin.take().ok_or("curl: no stdin")?;
            let _ = writeln!(stdin, "Authorization: Bearer {key}");
        }
        let o = child.wait_with_output().map_err(|e| format!("curl: {e}"))?;
        let took = t.elapsed();
        let text = String::from_utf8_lossy(&o.stdout).into_owned();
        let (resp, code) = text.rsplit_once('\n').unwrap_or((&text, "0"));
        let code: u32 = code.trim().parse().unwrap_or(0);
        if code == 200 {
            d.active += took;
            let _ = std::fs::remove_file(&body_file);
            return serde_json::from_str(resp).map_err(|e| format!("bad reply from {url}: {e}"));
        }
        last = format!("{url}: HTTP {code} {}{}", resp.chars().take(400).collect::<String>(), String::from_utf8_lossy(&o.stderr).trim());
        if code == 429 {
            // A refused request is waiting, not work.
            d.waited += took;
            limited += 1;
            let wait = Duration::from_secs_f64(retry_after(resp).unwrap_or(15.0).clamp(1.0, 120.0) + 0.5);
            pace.back_off(wait);
            continue;
        }
        d.active += took;
        errors += 1;
        if !(code == 0 || code >= 500) {
            break;
        }
        std::thread::sleep(Duration::from_secs(2u64.pow(errors)));
    }
    let _ = std::fs::remove_file(&body_file);
    Err(last)
}

fn append(p: &Path, v: &Value) -> Res<()> {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p).map_err(|e| e.to_string())?;
    writeln!(f, "{v}").map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_scene_text() {
        assert_eq!(extract("{\"a\":1}"), "{\"a\":1}\n");
        assert_eq!(extract("Here:\n```jsonl\n{\"a\":1}\n{\"op\":\"x\"}\n```\nDone"), "{\"a\":1}\n{\"op\":\"x\"}\n");
        assert_eq!(extract("```\n{\"a\":1}\n```"), "{\"a\":1}\n");
    }

    #[test]
    fn reads_retry_after() {
        assert_eq!(retry_after("Rate limit exceeded. Retry after 12 s"), Some(12.0));
        assert_eq!(retry_after("{\"error\":\"retry-after: 3.5\"}"), Some(3.5));
        assert_eq!(retry_after("nope"), None);
    }

    #[test]
    fn feedback_names_failures() {
        let f = feedback(&json!({"ok": false, "checks": {"loads": true, "moves": false}, "errors": ["e1"], "warnings": []}));
        assert!(f.contains("moves") && f.contains("- e1") && !f.contains("loads"));
    }
}
