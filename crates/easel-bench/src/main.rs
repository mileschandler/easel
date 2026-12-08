//! The agent benchmark for easel: how well, how fast and how cheaply an agent makes scenes.
//! A dev tool for this repo, kept out of the `easel` binary on purpose: easel never needs to
//! know about agents, judges or rubrics. See bench/README.md.

mod diffuse;
mod run;
mod stats;
mod util;
mod viz;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::json;

const USAGE: &str = "cargo bench-agent <command>

  run [--tasks a,b] [--runs N] [--model M] [--judge-model M] [--jobs N]
      [--judge-samples N] [--budget-usd X] [--label NAME] [--prompt FILE]
      [--out DIR] [--no-judge] [--config FILE]
                                     run the agent on tasks, check and judge
  diffuse --model M [...]            a chat-model scene writer (no agent) to use as the
                                     \"agent\" in a config; see bench/agent/config-mercury.json
  judge <dir>                        judge (again) every run in a results folder
  report <dir>                       write report.md / report.json for a results folder
  compare <before> <after>           what got better or worse, beyond the noise
  compare <run>                      ... against the baseline
  baseline <dir>                     make a results folder the baseline
  bless <dir>/<task>/run<k>          make one run's sheet the reference for its task
  viz <runtime.json> <agent dir> [-o bench/results/report.jsonl]
                                     the results as an easel scene to play

Settings are in bench/agent/config.json; results go to bench/results/ (not committed).
compare exits 1 if anything got worse.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match dispatch(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn one_dir(rest: &[String], what: &str) -> Result<PathBuf, String> {
    match rest {
        [d] => Ok(PathBuf::from(d)),
        _ => Err(format!("{what} takes one folder\n\n{USAGE}")),
    }
}

fn dispatch(args: &[String]) -> Result<ExitCode, String> {
    let Some((cmd, rest)) = args.split_first() else {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    };
    match cmd.as_str() {
        "run" => run::cmd_run(run_args(rest)?)?,
        "diffuse" => diffuse::cmd(rest)?,
        "judge" => run::cmd_judge(&one_dir(rest, "judge")?)?,
        "report" => stats::report(&one_dir(rest, "report")?)?,
        "baseline" => stats::cmd_baseline(&one_dir(rest, "baseline")?)?,
        "bless" => run::cmd_bless(&one_dir(rest, "bless")?)?,
        "compare" => {
            let worse = match rest {
                [a] => stats::cmd_compare(Path::new(a), None)?,
                [a, b] => stats::cmd_compare(Path::new(a), Some(Path::new(b)))?,
                _ => return Err(format!("compare takes one or two folders\n\n{USAGE}")),
            };
            if worse > 0 {
                return Ok(ExitCode::FAILURE);
            }
        }
        "viz" => {
            let mut pos = Vec::new();
            let mut out = PathBuf::from("bench/results/report.jsonl");
            let mut it = rest.iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "-o" | "--out" => out = PathBuf::from(it.next().ok_or("-o needs a path")?),
                    _ => pos.push(a),
                }
            }
            let [runtime, agent] = pos[..] else { return Err(format!("viz takes a runtime report and an agent results folder\n\n{USAGE}")) };
            let rt = util::read_json(Path::new(runtime))?;
            let abs = |p: &Path| std::path::absolute(p).map_err(|e| e.to_string());
            viz::build(&rt, &abs(Path::new(agent))?, &abs(&out)?)?;
        }
        "help" | "-h" | "--help" => println!("{USAGE}"),
        other => return Err(format!("unknown command \"{other}\"\n\n{USAGE}")),
    }
    Ok(ExitCode::SUCCESS)
}

fn run_args(rest: &[String]) -> Result<run::RunArgs, String> {
    let mut a = run::RunArgs { tasks: None, overrides: Vec::new(), label: None, prompt: None, out: None, judge: true, config: None };
    let mut it = rest.iter();
    while let Some(flag) = it.next() {
        if flag == "--no-judge" {
            a.judge = false;
            continue;
        }
        let v = it.next().ok_or(format!("{flag} needs a value"))?;
        let int = |v: &str| v.parse::<u64>().map(|n| json!(n)).map_err(|_| format!("{flag} needs a whole number"));
        match flag.as_str() {
            "--tasks" => a.tasks = Some(v.clone()),
            "--label" => a.label = Some(v.clone()),
            "--prompt" => a.prompt = Some(PathBuf::from(v)),
            "--out" => a.out = Some(PathBuf::from(v)),
            "--config" => a.config = Some(PathBuf::from(v)),
            "--model" => a.overrides.push(("model", json!(v))),
            "--judge-model" => a.overrides.push(("judge_model", json!(v))),
            "--runs" => a.overrides.push(("runs", int(v)?)),
            "--jobs" => a.overrides.push(("jobs", int(v)?)),
            "--judge-samples" => a.overrides.push(("judge_samples", int(v)?)),
            "--budget-usd" => a.overrides.push(("budget_usd", json!(v.parse::<f64>().map_err(|_| "--budget-usd needs a number")?))),
            _ => return Err(format!("unexpected argument \"{flag}\"\n\n{USAGE}")),
        }
    }
    Ok(a)
}
