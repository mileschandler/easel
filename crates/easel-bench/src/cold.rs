//! A writer gets one self-contained prompt on stdin and returns a scene on stdout.
//! Time the whole path, including the viewer's terminal encoding and flush.
use crate::{run as agent, util::*};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const CARD: &str = include_str!("../../../docs/cold-prompt.txt");

fn trial(
    card: &str,
    task: &Value,
    dir: &Path,
    writer: &[String],
    easel: &Path,
    cwd: &Path,
) -> Res<Value> {
    let seconds = task["seconds"].as_f64().unwrap_or(0.0);
    let length = if seconds > 0.0 {
        format!("Duration: {seconds} seconds.")
    } else if task["seconds"].is_number() {
        "Loop continuously.".into()
    } else {
        String::new()
    };
    let start = Instant::now();
    let prompt = format!(
        "{}\nRequest: {}\n{length}\n",
        card,
        task["prompt"].as_str().ok_or("missing prompt")?
    );
    write(&dir.join("prompt.txt"), &prompt)?;
    let mut request = prompt.clone();
    let mut attempts = Vec::new();
    for k in 1..=3 {
        let attempt = dir.join(format!("attempt{k}"));
        std::fs::create_dir(&attempt).map_err(|e| e.to_string())?;
        let wrote = Instant::now();
        let reply = super::util::run(writer, &request, cwd, None, Duration::from_secs(120), None)?;
        let writer_s = wrote.elapsed().as_secs_f64();
        write(&attempt.join("writer-stderr.txt"), &reply.stderr)?;
        let filename = if reply.stdout.trim_start().starts_with('{') {
            "scene.jsonl"
        } else {
            "scene.js"
        };
        let scene = attempt.join(filename);
        write(&scene, &reply.stdout)?;
        if !reply.success {
            return Err(format!(
                "writer {} (see attempt{k}/writer-stderr.txt)",
                if reply.timed_out {
                    "timed out"
                } else {
                    "failed"
                }
            ));
        }

        let mut check = vec![
            posix(easel),
            "check".into(),
            posix(&scene),
            "--sheet".into(),
            posix(&attempt.join("sheet.png")),
            "--json".into(),
        ];
        if task["motion"] == "staged" {
            check.push("--staged".into());
        }
        if seconds > 0.0 {
            check.extend(["--seconds".into(), seconds.to_string()]);
        }
        let check_start = Instant::now();
        let inspected = super::util::run(&check, "", cwd, None, Duration::from_secs(60), None)?;
        let check_s = check_start.elapsed().as_secs_f64();
        let checks: Value = serde_json::from_str(&inspected.stdout)
            .map_err(|_| format!("check failed: {}", inspected.stderr))?;
        write_json(&attempt.join("check.json"), &checks)?;
        attempts.push(
            json!({"writer_s":writer_s,"check_s":check_s,"scene_bytes":reply.stdout.len(),"checks":checks["checks"]}),
        );
        if !inspected.success || checks["ok"] != true {
            let feedback = json!({"checks":checks["checks"],"errors":checks["errors"],"warnings":checks["warnings"]});
            if k == 3 {
                return Ok(json!({"ok":false,"attempts":attempts,"diagnostics":feedback}));
            }
            request = format!("{prompt}\nRevise your draft below. The renderer reported {feedback}. Blank frames mean too little visible content. For missing motion, interpolate the primary subject visibly between key poses throughout the sequence. Keep labels readable at each hold. Return the complete corrected scene in the requested format.\n\n{}", reply.stdout);
            write(&attempt.join("repair-prompt.txt"), &request)?;
            continue;
        }
        let viewer_start = Instant::now();
        let delivered = crate::terminal::two_frames(easel, &scene, cwd)?;
        let paint_s = delivered.duration_since(start).as_secs_f64();
        return Ok(
            json!({"ok":true,"attempts":attempts,"prompt_to_paint_s":paint_s,"viewer_s":delivered.duration_since(viewer_start).as_secs_f64(),
            "scene":format!("attempt{k}/{filename}"),"sheet":format!("attempt{k}/sheet.png")}),
        );
    }
    unreachable!("the last attempt returns its result")
}

pub fn run(args: &[String]) -> Res<()> {
    let split = args
        .iter()
        .position(|s| s == "--")
        .ok_or("cold needs -- followed by a writer command (stdin prompt, stdout scene)")?;
    let writer = &args[split + 1..];
    if writer.is_empty() {
        return Err("missing writer command".into());
    }
    let mut runs = None;
    let mut custom = None;
    let mut card = CARD.to_owned();
    let mut names = None;
    let mut root = results_dir().join(format!("{}-cold", stamp()));
    let mut options = args[..split].iter();
    while let Some(flag) = options.next() {
        let v = options
            .next()
            .ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--request" if !v.trim().is_empty() => custom = Some(v),
            "--tasks" => names = Some(v.as_str()),
            "--reference" => card = read(Path::new(v))?,
            "--runs" => {
                runs = Some(
                    v.parse::<u32>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or("--runs must be positive")?,
                )
            }
            "--out" => root = PathBuf::from(v),
            _ => return Err(format!("unknown cold option {flag}")),
        }
    }
    let runs = runs.unwrap_or(if custom.is_some() { 1 } else { 3 });
    let tasks = match (custom, names) {
        (Some(_), Some(_)) => return Err("choose either --request or --tasks".into()),
        (Some(brief), None) => vec![json!({"id":"request","prompt":brief,"expect":[]})],
        (None, names) => agent::tasks(names)?,
    };
    let built = agent::easel_bin()?;
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(root.parent().ok_or("output directory needs a parent")?)
        .map_err(|e| e.to_string())?;
    std::fs::create_dir(&root)
        .map_err(|e| format!("{}: {e}; choose a fresh output directory", root.display()))?;
    let easel = root.join(built.file_name().ok_or("missing Easel binary name")?);
    std::fs::copy(built, &easel).map_err(|e| e.to_string())?;
    write_json(
        &root.join("meta.json"),
        &json!({"kind":"cold","commit":git_commit(),"task_specs":tasks,"writer":writer,"tasks":tasks.iter().map(|t| &t["id"]).collect::<Vec<_>>(),
        "runs":runs,"instructions":card,"backend":"halfblock","frames":2,"terminal":{"type":"pty","columns":120,"rows":40},"max_attempts":3}),
    )?;
    for k in 1..=runs {
        for (index, task) in tasks.iter().enumerate() {
            let id = task["id"].as_str().ok_or("task needs id")?;
            let dir = root.join(id).join(format!("run{k}"));
            // Start outside the checkout. The writer cannot pick up prior scenes
            // from its cwd or repository instructions through parent discovery.
            let cwd = std::env::temp_dir().join(format!(
                "easel-cold-{}-{}-{index}-{k}",
                std::process::id(),
                stamp()
            ));
            std::fs::create_dir(&cwd).map_err(|e| e.to_string())?;
            let started = Instant::now();
            let mut row = trial(&card, task, &dir, writer, &easel, &cwd)
                .unwrap_or_else(|e| json!({"ok":false,"error":e}));
            std::fs::remove_dir_all(&cwd).map_err(|e| format!("clean {}: {e}", cwd.display()))?;
            row["elapsed_s"] = json!(started.elapsed().as_secs_f64());
            row["task"] = json!(id);
            row["run"] = json!(k);
            write_json(&dir.join("result.json"), &row)?;
            println!(
                "{id} #{k}: {}  {}s",
                if row["ok"] == true { "pass" } else { "FAIL" },
                cell(row["prompt_to_paint_s"].as_f64())
            );
        }
    }
    if report(&root)? {
        Ok(())
    } else {
        Err("cold benchmark missed its mechanical checks or sub-30s mean".into())
    }
}

/// Regenerate the report, including the denominator from the original run manifest.
pub fn report(root: &Path) -> Res<bool> {
    use std::fmt::Write as _;
    let meta = read_json(&root.join("meta.json"))?;
    let tasks = meta["tasks"]
        .as_array()
        .ok_or("cold manifest needs tasks")?;
    let runs = meta["runs"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or("cold manifest needs a run count")?;
    let trials = results(root)?;
    let mut table = String::from(
        "| Task | Checked trials | Mean total (s) | Mean writer (s) | Mean checks and delivery (s) | Contact sheets |\n|---|---:|---:|---:|---:|---|\n",
    );
    let mut total_times = Vec::new();
    let total = tasks.len() as u64 * runs;
    for id in tasks {
        let id = id.as_str().ok_or("invalid task id")?;
        let mut links = Vec::new();
        let mut times = Vec::new();
        let mut writing = Vec::new();
        let mut delivery = Vec::new();
        for k in 1..=runs {
            if let Some(row) = trials
                .iter()
                .find(|r| r["task"] == id && r["run"] == k && r["ok"] == true)
            {
                if let Some(t) = row["prompt_to_paint_s"].as_f64() {
                    times.push(t);
                    if let Some(attempts) = row["attempts"].as_array() {
                        if let Some(durations) = attempts
                            .iter()
                            .map(|a| a["writer_s"].as_f64())
                            .collect::<Option<Vec<_>>>()
                        {
                            let writer_s = durations.iter().sum::<f64>();
                            writing.push(writer_s);
                            delivery.push(t - writer_s);
                        }
                    }
                    links.push(format!(
                        "[{}]({id}/run{k}/{})",
                        k,
                        row["sheet"].as_str().unwrap_or("sheet.png")
                    ));
                }
            }
        }
        let task_mean = if times.len() as u64 == runs {
            mean(&times)
        } else {
            None
        };
        writeln!(
            table,
            "| {id} | {}/{} | {} | {} | {} | {} |",
            times.len(),
            runs,
            cell(task_mean),
            cell(mean(&writing).filter(|_| writing.len() as u64 == runs)),
            cell(mean(&delivery).filter(|_| delivery.len() as u64 == runs)),
            links.join(", ")
        )
        .unwrap();
        total_times.extend(times);
    }
    let passed = total_times.len();
    let average = if passed as u64 == total {
        mean(&total_times)
    } else {
        None
    };
    let within = average.is_some_and(|v| v < 30.);
    write_json(
        &root.join("summary.json"),
        &json!({"trials":trials,"passed":passed,"total":total,
        "mean_prompt_to_paint_s":average,"under_30s_with_all_checks":within,
        "semantic_review":"inspect contact sheets against task expectations"}),
    )?;
    let verdict = match average {
        Some(s) => format!("Mean time from prompt to terminal output was **{s:.2} seconds**."),
        None => {
            "A suite mean requires every scheduled trial to deliver a checked animation.".into()
        }
    };
    write(&root.join("report.md"), &format!("# Cold animation benchmark\n\n{passed} of {total} trials delivered checked animations. {verdict}\n\n{table}"))?;
    println!(
        "{passed}/{total} passed; mean prompt to terminal output: {}s ({})",
        cell(average),
        root.display()
    );
    Ok(within)
}
