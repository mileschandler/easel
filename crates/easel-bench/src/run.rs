//! Running the agent on tasks, checking its scenes and judging them.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::util::*;

pub const CRITERIA: [&str; 5] = ["fidelity", "clarity", "text", "motion", "craft"];

pub fn config() -> Res<Value> {
    read_json(&here().join("config.json"))
}

/// This program, for configs whose agent is `{bench} diffuse ...`.
fn bench_bin() -> String {
    std::env::current_exe().map(|p| posix(&p)).unwrap_or_else(|_| "easel-bench".into())
}

/// Builds easel (a no-op when it is current) so a run never uses a stale binary.
pub fn easel_bin() -> Res<PathBuf> {
    let ok = std::process::Command::new("cargo")
        .args(["build", "--release", "--quiet", "-p", "easel"])
        .current_dir(repo())
        .status()
        .map_err(|e| format!("cargo: {e}"))?
        .success();
    if !ok {
        return Err("cargo build --release -p easel failed".into());
    }
    let exe = repo().join("target").join("release").join(if cfg!(windows) { "easel.exe" } else { "easel" });
    exe.is_file().then_some(exe.clone()).ok_or(format!("no easel binary at {}", exe.display()))
}

pub fn tasks(names: Option<&str>) -> Res<Vec<Value>> {
    let all: Vec<Value> = dir_sorted(&tasks_dir())
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .map(|p| read_json(&p))
        .collect::<Res<_>>()?;
    let Some(names) = names else { return Ok(all) };
    let want: Vec<&str> = names.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    let missing: Vec<&str> = want.iter().copied().filter(|w| !all.iter().any(|t| t["id"] == *w)).collect();
    if !missing.is_empty() {
        let have: Vec<&str> = all.iter().filter_map(|t| t["id"].as_str()).collect();
        return Err(format!("unknown tasks: {} (have: {})", missing.join(", "), have.join(", ")));
    }
    Ok(all.into_iter().filter(|t| want.iter().any(|w| t["id"] == *w)).collect())
}

/// `{key}` holes filled from `vars`.
fn fill(s: &str, vars: &[(&str, String)]) -> String {
    vars.iter().fold(s.to_string(), |s, (k, v)| s.replace(&format!("{{{k}}}"), v))
}

fn argv(cfg: &Value, key: &str, vars: &[(&str, String)]) -> Res<Vec<String>> {
    let a: Vec<String> = cfg[key].as_array().ok_or(format!("config.json: \"{key}\" must be a list"))?.iter().map(|v| fill(v.as_str().unwrap_or(""), vars)).collect();
    if a.is_empty() {
        return Err(format!("config.json: \"{key}\" is empty"));
    }
    Ok(a)
}

fn agent_prompt(task: &Value, template: &str) -> String {
    let secs = task["seconds"].as_f64().unwrap_or(0.0);
    let length = if secs > 0.0 {
        format!("It should run for about {} seconds, then may hold or loop.", short(secs))
    } else {
        "It should loop forever (or never stop moving); no fixed length.".into()
    };
    // `{language}` pastes docs/LANGUAGE.md into the prompt, for prompts that give the agent the
    // reference up front instead of having it read the file.
    let language = if template.contains("{language}") { read(&repo().join("docs").join("LANGUAGE.md")).unwrap_or_default() } else { String::new() };
    fill(template, &[("prompt", task["prompt"].as_str().unwrap_or("").into()), ("length", length), ("repo", posix(&repo())), ("language", language)])
}

/// Whether a shell command runs easel (`easel ...` or `easel.exe ...`).
fn is_easel(cmd: &str) -> bool {
    let rest = cmd.trim_start();
    let Some(rest) = rest.strip_prefix("easel") else { return false };
    let rest = rest.strip_prefix(".exe").unwrap_or(rest);
    !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_')
}

/// Totals and tool use from the agent's stream-json log.
pub fn parse_stream(path: &Path) -> Map<String, Value> {
    let mut m = json!({"turns": 0, "tool_calls": 0, "easel_calls": 0, "checks_run": 0, "renders_run": 0,
        "cost_usd": null, "agent_ms": null, "input_tokens": 0, "output_tokens": 0,
        "cache_read_tokens": 0, "cache_write_tokens": 0, "error": null});
    let Ok(text) = std::fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()) else {
        return m.as_object().unwrap().clone();
    };
    let (mut tools, mut easel, mut checks, mut renders) = (0, 0, 0, 0);
    for line in text.lines() {
        let Ok(ev) = serde_json::from_str::<Value>(line) else { continue };
        match ev["type"].as_str() {
            Some("assistant") => {
                for c in ev["message"]["content"].as_array().into_iter().flatten() {
                    if c["type"] != "tool_use" {
                        continue;
                    }
                    tools += 1;
                    let cmd = if c["name"] == "Bash" { c["input"]["command"].as_str().unwrap_or("") } else { "" };
                    if is_easel(cmd) {
                        let padded = format!(" {cmd} ");
                        easel += 1;
                        checks += usize::from(padded.contains(" check "));
                        renders += usize::from(padded.contains(" render "));
                    }
                }
            }
            Some("result") => {
                let u = &ev["usage"];
                let n = |v: &Value| v.as_u64().unwrap_or(0);
                m["turns"] = json!(n(&ev["num_turns"]));
                m["cost_usd"] = ev["total_cost_usd"].clone();
                m["agent_ms"] = ev["duration_ms"].clone();
                if ev["active_ms"].is_u64() {
                    m["active_ms"] = ev["active_ms"].clone();
                    m["rate_limit_wait_ms"] = ev["rate_limit_wait_ms"].clone();
                }
                m["input_tokens"] = json!(n(&u["input_tokens"]));
                m["output_tokens"] = json!(n(&u["output_tokens"]));
                m["cache_read_tokens"] = json!(n(&u["cache_read_input_tokens"]));
                m["cache_write_tokens"] = json!(n(&u["cache_creation_input_tokens"]));
                if ev["is_error"].as_bool() == Some(true) {
                    m["error"] = json!(ev["subtype"].as_str().unwrap_or("error"));
                }
            }
            _ => {}
        }
    }
    m["tool_calls"] = json!(tools);
    m["easel_calls"] = json!(easel);
    m["checks_run"] = json!(checks);
    m["renders_run"] = json!(renders);
    m.as_object().unwrap().clone()
}

fn run_agent(task: &Value, run_dir: &Path, cfg: &Value, template: &str, easel: &Path) -> Res<Map<String, Value>> {
    std::fs::create_dir_all(run_dir).map_err(|e| format!("{}: {e}", run_dir.display()))?;
    let prompt = agent_prompt(task, template);
    write(&run_dir.join("prompt.txt"), &prompt)?;
    let vars = [("model", cfg["model"].as_str().unwrap_or("").to_string()), ("repo", posix(&repo())), ("budget", cfg["budget_usd"].to_string()), ("bench", bench_bin())];
    let argv = argv(cfg, "agent", &vars)?;
    let limit = Duration::from_secs_f64(cfg["time_limit_s"].as_f64().unwrap_or(900.0));
    let start = Instant::now();
    let (log, err) = (run_dir.join("agent.jsonl"), run_dir.join("agent-stderr.txt"));
    let ran = run(&argv, &prompt, run_dir, easel.parent(), limit, Some((&log, &err)))?;
    let mut m = parse_stream(&log);
    let elapsed = (start.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    // A writer that waited on a provider's rate limit reports its time without the waiting;
    // that is the comparable wall time. The raw time is kept beside it.
    match m.get("active_ms").and_then(Value::as_f64) {
        Some(ms) => {
            m.insert("wall_s".into(), json!((ms / 100.0).round() / 10.0));
            m.insert("wall_s_raw".into(), json!(elapsed));
        }
        None => {
            m.insert("wall_s".into(), json!(elapsed));
        }
    }
    m.insert("timed_out".into(), json!(ran.timed_out));
    m.insert("model".into(), cfg["model"].clone());
    Ok(m)
}

fn run_check(run_dir: &Path, easel: &Path) -> Value {
    let scene = run_dir.join("scene.jsonl");
    if !scene.is_file() {
        return json!({"ok": false, "errors": ["the agent wrote no scene.jsonl"], "checks": {"loads": false}});
    }
    let argv = [posix(easel), "check".into(), posix(&scene), "--json".into(), "--sheet".into(), posix(&run_dir.join("sheet.png"))];
    match run(&argv, "", run_dir, None, Duration::from_secs(300), None) {
        Ok(r) => serde_json::from_str(&r.stdout)
            .unwrap_or_else(|_| json!({"ok": false, "errors": [if r.stderr.trim().is_empty() { "easel check failed" } else { r.stderr.trim() }], "checks": {"loads": false}})),
        Err(e) => json!({"ok": false, "errors": [e], "checks": {"loads": false}}),
    }
}

// ---- judging ----

fn ask_judge(cfg: &Value, cwd: &Path, prompt: &str, extra: &[String]) -> String {
    let vars = [("model", cfg["judge_model"].as_str().unwrap_or("").to_string()), ("dir", posix(cwd))];
    let Ok(mut argv) = argv(cfg, "judge", &vars) else { return String::new() };
    argv.extend_from_slice(extra);
    match run(&argv, prompt, cwd, None, Duration::from_secs(600), None) {
        Ok(r) => serde_json::from_str::<Value>(&r.stdout).ok().and_then(|v| v["result"].as_str().map(String::from)).unwrap_or(r.stdout),
        Err(e) => e,
    }
}

fn judge_scores(task: &Value, run_dir: &Path, cfg: &Value) -> Res<Value> {
    let rubric = read(&here().join("rubric.md"))?;
    let must: Vec<String> = task["expect"].as_array().into_iter().flatten().map(|e| format!("- {}", e.as_str().unwrap_or(""))).collect();
    let shape: Vec<String> = CRITERIA.iter().map(|c| format!("\"{c}\": 1-5")).collect();
    let prompt = format!(
        "{rubric}\n\n## The task\n\n{}\n\nMust show:\n{}\n\nRead the contact sheet at {} and score it. Reply with only a JSON object: {{{}, \"note\": \"one sentence\"}}",
        task["prompt"].as_str().unwrap_or(""),
        must.join("\n"),
        posix(&run_dir.join("sheet.png")),
        shape.join(", ")
    );
    let mut samples = Vec::new();
    for _ in 0..cfg["judge_samples"].as_u64().unwrap_or(3) {
        if let Some(s) = last_json(&ask_judge(cfg, run_dir, &prompt, &[])) {
            if CRITERIA.iter().all(|c| s[*c].is_number()) {
                samples.push(s);
            }
        }
    }
    if samples.is_empty() {
        return Ok(json!({"error": "the judge gave no usable scores"}));
    }
    let mut med = Map::new();
    let mut sum = 0.0;
    for c in CRITERIA {
        let m = median(&samples.iter().filter_map(|s| s[c].as_f64()).collect::<Vec<_>>()).unwrap_or(0.0);
        sum += m;
        med.insert(c.into(), json!(m));
    }
    med.insert("overall".into(), json!(round2(sum / CRITERIA.len() as f64)));
    Ok(json!({"median": med, "samples": samples, "judge_model": cfg["judge_model"]}))
}

/// Head to head with the blessed reference, both orders (judges favour a position).
fn judge_pairwise(task: &Value, run_dir: &Path, cfg: &Value) -> Option<Value> {
    let id = task["id"].as_str()?;
    let reference = refs_dir().join(format!("{id}.png"));
    if !reference.is_file() {
        return None;
    }
    let sheet = run_dir.join("sheet.png");
    let mut wins = Vec::new();
    for swap in [false, true] {
        let (a, b) = if swap { (&reference, &sheet) } else { (&sheet, &reference) };
        let prompt = format!(
            "Two contact sheets (8 stills each, in time order) answer the same task:\n\n{}\n\nSheet A: {}\nSheet B: {}\n\nRead both. Which better does the task, with clearer composition, legible text, purposeful motion and more polish? Reply with only JSON: {{\"winner\": \"A\" | \"B\" | \"tie\", \"note\": \"one sentence\"}}",
            task["prompt"].as_str().unwrap_or(""),
            posix(a),
            posix(b)
        );
        let v = last_json(&ask_judge(cfg, run_dir, &prompt, &["--add-dir".into(), posix(&refs_dir())])).unwrap_or(Value::Null);
        let ours = if swap { "B" } else { "A" };
        wins.push(match v["winner"].as_str() {
            Some(w) if w == ours => json!(1.0),
            Some("tie") => json!(0.5),
            Some("A" | "B") => json!(0.0),
            _ => Value::Null,
        });
    }
    let got: Vec<f64> = wins.iter().filter_map(Value::as_f64).collect();
    Some(json!({"vs_reference": mean(&got).map(round2), "votes": wins}))
}

fn judge_run(task: &Value, run_dir: &Path, cfg: &Value) -> Value {
    if !run_dir.join("sheet.png").is_file() {
        return json!({"error": "no sheet to judge"});
    }
    let mut j = judge_scores(task, run_dir, cfg).unwrap_or_else(|e| json!({"error": e}));
    if let Some(pw) = judge_pairwise(task, run_dir, cfg) {
        j["pairwise"] = pw;
    }
    j
}

// ---- driving it ----

fn one(task: &Value, k: u64, root: &Path, cfg: &Value, template: &str, judge: bool, easel: &Path) -> Res<()> {
    let id = task["id"].as_str().unwrap_or("?");
    let run_dir = root.join(id).join(format!("run{k}"));
    let metrics = run_agent(task, &run_dir, cfg, template, easel)?;
    let check = run_check(&run_dir, easel);
    write_json(&run_dir.join("check.json"), &check)?;
    let mut result = json!({"task": id, "run": k, "agent": metrics, "check": check});
    if judge {
        result["judge"] = judge_run(task, &run_dir, cfg);
    }
    write_json(&run_dir.join("result.json"), &result)?;
    let ok = if result["check"]["ok"].as_bool() == Some(true) { "pass" } else { "FAIL" };
    let score = result["judge"]["median"]["overall"].as_f64().map(short).unwrap_or("-".into());
    let a = &result["agent"];
    let cost = a["cost_usd"].as_f64().map(|c| format!("${c:.2}")).unwrap_or("$?".into());
    println!("  {id} run{k}: {ok}, judged {score}, {}s, {} turns, {cost}", a["wall_s"], a["turns"]);
    Ok(())
}

pub struct RunArgs {
    pub tasks: Option<String>,
    pub overrides: Vec<(&'static str, Value)>,
    pub label: Option<String>,
    pub prompt: Option<PathBuf>,
    pub out: Option<PathBuf>,
    pub judge: bool,
    /// Another config file (for example config-mercury.json) instead of config.json.
    pub config: Option<PathBuf>,
}

pub fn cmd_run(a: RunArgs) -> Res<()> {
    let mut cfg = match &a.config {
        Some(p) => read_json(p)?,
        None => config()?,
    };
    for (k, v) in a.overrides {
        cfg[k] = v;
    }
    let template = read(&a.prompt.unwrap_or_else(|| here().join("prompt.md")))?;
    let easel = easel_bin()?;
    let ts = tasks(a.tasks.as_deref())?;
    let stamp = stamp();
    let model = cfg["model"].as_str().unwrap_or("agent").to_string();
    let root = a.out.unwrap_or_else(|| results_dir().join(format!("{stamp}-{}", a.label.clone().unwrap_or(model.clone()))));
    let ids: Vec<&Value> = ts.iter().map(|t| &t["id"]).collect();
    let meta = json!({"started": stamp, "label": a.label, "commit": git_commit(), "config": cfg, "prompt_template": template, "tasks": ids});
    write_json(&root.join("meta.json"), &meta)?;
    let runs = cfg["runs"].as_u64().unwrap_or(3);
    println!("{} tasks x {runs} runs, {model}, judged by {} -> {}", ts.len(), cfg["judge_model"].as_str().unwrap_or("?"), root.display());
    let jobs: Vec<(&Value, u64)> = ts.iter().flat_map(|t| (1..=runs).map(move |k| (t, k))).collect();
    let next = AtomicUsize::new(0);
    let errors = Mutex::new(Vec::new());
    let workers = cfg["jobs"].as_u64().unwrap_or(4).max(1) as usize;
    std::thread::scope(|s| {
        for _ in 0..workers.min(jobs.len()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                let Some(&(t, k)) = jobs.get(i) else { break };
                if let Err(e) = one(t, k, &root, &cfg, &template, a.judge, &easel) {
                    eprintln!("  {} run{k}: {e}", t["id"].as_str().unwrap_or("?"));
                    errors.lock().unwrap().push(e);
                }
            });
        }
    });
    crate::stats::report(&root)?;
    let errors = errors.into_inner().unwrap();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("{} run(s) could not finish", errors.len()))
    }
}

pub fn cmd_judge(root: &Path) -> Res<()> {
    let cfg = config()?;
    let all = tasks(None)?;
    for rp in result_files(root) {
        let mut r = read_json(&rp)?;
        let Some(task) = all.iter().find(|t| t["id"] == r["task"]) else {
            eprintln!("  {}: no such task any more", rp.display());
            continue;
        };
        r["judge"] = judge_run(task, rp.parent().unwrap(), &cfg);
        write_json(&rp, &r)?;
        let shown = r["judge"]["median"]["overall"].as_f64().map(short).unwrap_or_else(|| r["judge"].to_string());
        println!("  {} run{}: {shown}", r["task"].as_str().unwrap_or("?"), r["run"]);
    }
    crate::stats::report(root)
}

pub fn cmd_bless(run_dir: &Path) -> Res<()> {
    let r = read_json(&run_dir.join("result.json"))?;
    let id = r["task"].as_str().ok_or("result.json has no task")?;
    let refs = refs_dir();
    std::fs::create_dir_all(&refs).map_err(|e| e.to_string())?;
    for (from, to) in [("sheet.png", format!("{id}.png")), ("scene.jsonl", format!("{id}.jsonl"))] {
        std::fs::copy(run_dir.join(from), refs.join(&to)).map_err(|e| format!("{from}: {e}"))?;
    }
    println!("reference for {id} is now {}", run_dir.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_easel_commands() {
        assert!(is_easel("easel check scene.jsonl"));
        assert!(is_easel("  easel.exe render x --at 2"));
        assert!(!is_easel("easelx check"));
        assert!(!is_easel("echo easel"));
    }

    #[test]
    fn finds_the_last_json_object() {
        let v = last_json("Here you go: {\"a\": 1} and then {\"winner\": \"B\", \"note\": \"x\"} done").unwrap();
        assert_eq!(v["winner"], "B");
        assert!(last_json("no json {here").is_none());
    }

    #[test]
    fn fills_holes() {
        assert_eq!(fill("--model {model} {x}", &[("model", "m".into())]), "--model m {x}");
    }
}
