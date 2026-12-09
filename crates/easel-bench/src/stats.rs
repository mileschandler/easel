//! Reports for a results folder, and comparisons between two of them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::run::CRITERIA;
use crate::util::*;

/// What a run is measured by, read from its result.json.
fn metric(r: &Value, key: &str) -> Option<f64> {
    let (j, a) = (&r["judge"], &r["agent"]);
    match key {
        "pass" => Some(if r["ok"].as_bool().unwrap_or_else(|| truthy(&r["check"]["ok"])) { 1.0 } else { 0.0 }),
        "paint_s" => r["prompt_to_paint_s"].as_f64(),
        "draft_s" => r["attempts"][0]["writer_s"].as_f64(),
        "attempts" => r["attempts"].as_array().map(|v| v.len() as f64),
        "score" => j["median"]["overall"].as_f64(),
        "vs_ref" => j["pairwise"]["vs_reference"].as_f64(),
        "out_tokens" => a["output_tokens"].as_f64(),
        "scene_bytes" => r["check"]["bytes"].as_f64(),
        "frame_ms" => r["check"]["frame_ms"].as_f64(),
        c if CRITERIA.contains(&c) => j["median"][c].as_f64(),
        k => a[k].as_f64(),
    }
}

fn truthy(v: &Value) -> bool {
    v.as_bool().unwrap_or_else(|| v.as_f64().is_some_and(|n| n != 0.0))
}

/// Per task: each run's result.
fn by_task(results: &[Value]) -> BTreeMap<String, Vec<&Value>> {
    let mut m: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for r in results {
        m.entry(r["task"].as_str().unwrap_or("?").to_string()).or_default().push(r);
    }
    m
}

fn values(rs: &[&Value], key: &str) -> Vec<f64> {
    let values = nums(&rs.iter().map(|r| metric(r, key)).collect::<Vec<_>>());
    if key == "paint_s" && values.len() != rs.len() { Vec::new() } else { values }
}

const COLS: [&str; 9] = ["pass", "score", "score_sd", "vs_ref", "wall_s", "turns", "easel_calls", "out_tokens", "cost_usd"];
const TOTALS: [&str; 8] = ["pass", "score", "vs_ref", "wall_s", "turns", "easel_calls", "out_tokens", "cost_usd"];

pub fn summarise(root: &Path) -> Res<Value> {
    let results = results(root)?;
    let mut tasks = Map::new();
    for (tid, rs) in by_task(&results) {
        let mut t = Map::new();
        t.insert("runs".into(), json!(rs.len()));
        for k in TOTALS.iter().chain(&CRITERIA).chain(&["scene_bytes", "frame_ms"]) {
            t.insert((*k).into(), json!(mean(&values(&rs, k)).map(round2)));
        }
        t.insert("score_sd".into(), json!(variance(&values(&rs, "score")).map(|v| round2(v.sqrt())).unwrap_or(0.0)));
        let mut failed: Vec<String> = rs
            .iter()
            .flat_map(|r| r["check"]["checks"].as_object().into_iter().flatten().filter(|(_, v)| v.as_bool() != Some(true)).map(|(k, _)| k.clone()))
            .collect();
        failed.sort();
        failed.dedup();
        t.insert("failed_checks".into(), json!(failed));
        tasks.insert(tid, Value::Object(t));
    }
    let mut total = Map::new();
    for k in TOTALS {
        let per: Vec<f64> = tasks.values().filter_map(|t| t[k].as_f64()).collect();
        total.insert(k.into(), json!(mean(&per).map(round2)));
    }
    Ok(json!({"tasks": tasks, "total": total, "runs": results.len()}))
}

pub fn report(root: &Path) -> Res<()> {
    let meta = read_json(&root.join("meta.json")).unwrap_or(json!({}));
    if meta["writer"].is_array() && meta["terminal"].is_object() {
        return crate::cold::report(root).map(|_| ());
    }
    let s = summarise(root)?;
    let mut full = json!({"meta": meta});
    for (k, v) in s.as_object().unwrap() {
        full[k] = v.clone();
    }
    write_json(&root.join("report.json"), &full)?;
    let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let get = |v: &Value| v.as_str().unwrap_or("?").to_string();
    let mut lines = vec![
        format!("# easel agent benchmark: {name}"),
        String::new(),
        format!(
            "commit {}, agent {}, judge {}, {} runs",
            get(&meta["commit"]),
            get(&meta["config"]["model"]),
            get(&meta["config"]["judge_model"]),
            s["runs"]
        ),
        String::new(),
        format!("| task | {} | failed checks |", COLS.join(" | ")),
        "|---".repeat(COLS.len() + 2) + "|",
    ];
    for (tid, t) in s["tasks"].as_object().unwrap() {
        let cells: Vec<String> = COLS.iter().map(|c| cell(t[*c].as_f64())).collect();
        let failed: Vec<&str> = t["failed_checks"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        lines.push(format!("| {tid} | {} | {} |", cells.join(" | "), if failed.is_empty() { "-".into() } else { failed.join(", ") }));
    }
    let totals: Vec<String> = COLS.iter().map(|c| if *c == "score_sd" { String::new() } else { cell(s["total"][*c].as_f64()) }).collect();
    lines.push(format!("| **all** | {} | |", totals.join(" | ")));
    lines.extend([
        String::new(),
        "pass: share of runs passing every check. score: median judge score (1-5) over the rubric, averaged".into(),
        "over runs. vs_ref: share of head-to-head wins against the blessed reference (0.5 = as good).".into(),
        "Sheets: <task>/run<k>/sheet.png.".into(),
    ]);
    let text = lines.join("\n") + "\n";
    write(&root.join("report.md"), &text)?;
    print!("{text}");
    Ok(())
}

// ---- comparing ----

/// What compare reports, and which way is better: +1 higher, -1 lower, 0 neither (shown only).
const METRICS: [(&str, i32); 8] = [("pass", 1), ("score", 1), ("vs_ref", 1), ("cost_usd", -1), ("wall_s", -1), ("turns", -1), ("out_tokens", -1), ("easel_calls", 0)];

fn baseline_file() -> PathBuf {
    results_dir().join("baseline-agent.txt")
}

/// (mean before, mean after, difference, standard error of the difference if both sides
/// have 2 or more runs).
fn shift(xs: &[f64], ys: &[f64]) -> Option<(f64, f64, f64, Option<f64>)> {
    let (mx, my) = (mean(xs)?, mean(ys)?);
    let se = match (variance(xs), variance(ys)) {
        (Some(vx), Some(vy)) => Some((vx / xs.len() as f64 + vy / ys.len() as f64).sqrt()),
        _ => None,
    };
    Some((mx, my, my - mx, se))
}

/// better / WORSE when the change is more than twice its standard error (about 95% sure it
/// is real), same when it is not, ? when there are too few runs to tell.
fn verdict(d: f64, se: Option<f64>, way: i32) -> &'static str {
    let Some(se) = se else { return if way == 0 { "" } else { "?" } };
    if way == 0 {
        ""
    } else if d.abs() <= 2.0 * se && !(se == 0.0 && d != 0.0) {
        "same"
    } else if d * way as f64 > 0.0 {
        "better"
    } else {
        "WORSE"
    }
}

fn two(x: f64) -> String {
    if x.abs() < 10.0 {
        format!("{x:.2}")
    } else {
        format!("{x:.0}")
    }
}

/// Returns how many things got worse.
pub fn compare(before: &Path, after: &Path) -> Res<usize> {
    println!("before: {}\nafter:  {}", before.display(), after.display());
    let metas = [before, after].map(|d| read_json(&d.join("meta.json")).unwrap_or(json!({})));
    let cold = |m: &Value| m["writer"].is_array() && m["terminal"].is_object();
    if cold(&metas[0]) != cold(&metas[1]) {
        return Err("the two benchmarks measure different timing intervals; compare two cold suites or two agent suites".into());
    }
    let metrics: &[(&str, i32)] = if cold(&metas[0]) {
        &[("pass", 1), ("paint_s", -1), ("draft_s", -1), ("attempts", -1), ("score", 1)]
    } else { &METRICS };
    for k in ["model", "judge_model", "judge_samples"] {
        let (a, b) = (&metas[0]["config"][k], &metas[1]["config"][k]);
        if a != b {
            println!("warning: {k} differs ({a} vs {b}): this compares that too");
        }
    }
    let changed: Vec<&str> = [("commit", "commit"), ("prompt_template", "prompt"), ("instructions", "reference"), ("writer", "writer"), ("terminal", "terminal")].iter().filter(|(k, _)| metas[0][*k] != metas[1][*k]).map(|(_, n)| *n).collect();
    println!("changed between runs: {}", if changed.is_empty() { "nothing recorded".into() } else { changed.join(", ") });
    let (ra, rb) = (results(before)?, results(after)?);
    let (a, b) = (by_task(&ra), by_task(&rb));
    for (name, x, y) in [("before", &a, &b), ("after", &b, &a)] {
        let only: Vec<&str> = x.keys().filter(|k| !y.contains_key(*k)).map(String::as_str).collect();
        if !only.is_empty() {
            println!("only {name}, left out: {}", only.join(", "));
        }
    }
    let tasks: Vec<&String> = a.keys().filter(|k| b.contains_key(*k)).collect();
    if tasks.is_empty() {
        return Err("no task is in both runs".into());
    }

    println!();
    println!("{:<14}{}", "task", metrics.iter().map(|(k, _)| format!("{k:>20}")).collect::<String>());
    let (mut good, mut bad, mut unsure) = (Vec::new(), Vec::new(), Vec::new());
    let mut pooled: BTreeMap<&str, Vec<(f64, Option<f64>)>> = BTreeMap::new();
    for tid in &tasks {
        let mut row = format!("{tid:<14}");
        for &(k, way) in metrics {
            let Some((mx, my, d, se)) = shift(&values(&a[*tid], k), &values(&b[*tid], k)) else {
                row += &format!("{:>20}", "-");
                continue;
            };
            pooled.entry(k).or_default().push((d, se));
            let v = verdict(d, se, way);
            match v {
                "better" => good.push(format!("{k} on {tid}")),
                "WORSE" => bad.push(format!("{k} on {tid}")),
                "?" if !unsure.contains(tid) => unsure.push(*tid),
                _ => {}
            }
            row += &format!("{:>20}", format!("{}->{} {v}", two(mx), two(my)).trim_end());
        }
        println!("{row}");
    }
    // All tasks: the mean of the per-task changes, so one hard task does not swamp the rest.
    let mut row = format!("{:<14}", "all (change)");
    for &(k, way) in metrics {
        let Some(ds) = pooled.get(k).filter(|d| !d.is_empty() && (k != "paint_s" || d.len() == tasks.len())) else {
            row += &format!("{:>20}", "-");
            continue;
        };
        let d = ds.iter().map(|x| x.0).sum::<f64>() / ds.len() as f64;
        let se = ds.iter().map(|x| x.1).collect::<Option<Vec<f64>>>().map(|es| es.iter().map(|e| e * e).sum::<f64>().sqrt() / ds.len() as f64);
        let v = verdict(d, se, way);
        match v {
            "better" => good.push(format!("{k} overall")),
            "WORSE" => bad.push(format!("{k} overall")),
            _ => {}
        }
        let d = if d.abs() < 10.0 { format!("{d:+.2}") } else { format!("{d:+.0}") };
        row += &format!("{:>20}", format!("{d} {v}").trim_end());
    }
    println!("{row}");
    println!();
    println!("better: {}", if good.is_empty() { "nothing clearly".into() } else { good.join(", ") });
    println!("worse:  {}", if bad.is_empty() { "nothing clearly".into() } else { bad.join(", ") });
    if !unsure.is_empty() {
        let names: Vec<&str> = unsure.iter().map(|s| s.as_str()).collect();
        println!("?: one run of {} on a side, so no verdict; use --runs 3 or more", names.join(", "));
    }
    println!("A change counts only past twice its standard error across runs; 'same' means no clear difference.");
    Ok(bad.len())
}

pub fn cmd_compare(a: &Path, b: Option<&Path>) -> Res<usize> {
    match b {
        Some(b) => compare(a, b),
        None => {
            let f = baseline_file();
            if !f.is_file() {
                return Err("no baseline yet: cargo bench-agent baseline bench/results/<run>".into());
            }
            compare(Path::new(read(&f)?.trim()), a)
        }
    }
}

pub fn cmd_baseline(dir: &Path) -> Res<()> {
    let root = std::path::absolute(dir).map_err(|e| e.to_string())?;
    if result_files(&root).is_empty() {
        return Err(format!("{} has no results", root.display()));
    }
    write(&baseline_file(), &root.display().to_string())?;
    println!("agent baseline is now {}; `compare <run>` checks a run against it", root.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdicts_need_more_than_noise() {
        // planet: 3.7 -> 4.6 with small spread is real; loading's noisy change is not.
        let (_, _, d, se) = shift(&[3.6, 3.8, 3.7], &[4.6, 4.7, 4.5]).unwrap();
        assert_eq!(verdict(d, se, 1), "better");
        assert_eq!(verdict(d, se, -1), "WORSE");
        let (_, _, d, se) = shift(&[4.0, 2.5, 4.5], &[4.2, 3.0, 4.4]).unwrap();
        assert_eq!(verdict(d, se, 1), "same");
        let (_, _, d, se) = shift(&[4.8], &[4.0]).unwrap();
        assert_eq!(verdict(d, se, 1), "?");
        // no spread at all but a change: counts
        let (_, _, d, se) = shift(&[1.0, 1.0], &[0.0, 0.0]).unwrap();
        assert_eq!(verdict(d, se, 1), "WORSE");
    }
}
