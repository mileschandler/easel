# Benchmarks

easel's goal is TUI animation that is cheap and fast: cheap for an agent to write, cheap
to run, fast to the screen. Three benchmarks measure that.

## Cold prompt to terminal animation

The December 9 suite delivered 30 checked animations in a mean of 23.02 seconds. [Results, timings and animated examples](../docs/EXPERIMENT-cold.md)

```sh
cargo bench-agent cold --runs 3 -- codex exec --ignore-user-config --ephemeral \
  --skip-git-repo-check --disable plugins --disable hooks --disable apps \
  --disable shell_tool --disable memories --enable skip_host_skill_discovery \
  -s read-only -m gpt-5.6-luna -c 'model_reasoning_effort="low"' \
  -c 'web_search="disabled"' -c 'project_doc_max_bytes=0' --color never -
```

Arguments after `--` are the writer executable and its arguments. Any stateless writer that reads the prompt on stdin and writes the finished scene on stdout can use this benchmark. Configure the writer to start a fresh session and disable its own memory or retrieval. Each trial gets an empty temporary working directory outside the checkout. Its input is the same drawing reference printed by `easel prompt`, the ordinary natural-language task and its duration. The expected features and other runs' scenes stay with the evaluator.

The timer starts before prompt assembly and includes writer startup, inference, checks and any repairs. A failed check sends the draft and diagnostics back to a fresh writer invocation, up to three attempts in total. The clock stops when a 120×40 pseudo-terminal receives the second complete synchronized half-block frame from the normal player. The PTY does not answer capability probes, so the measurement includes the viewer's probe timeout. Physical display scanout, installation, compilation and subsequent playback of the full animation are outside the interval.

By default the suite runs all tasks three times serially. `--tasks a,b`, `--runs N` and `--out DIR` select the workload and a fresh destination. To measure the effect of a different authoring reference, pass `--reference FILE` with the same model and tasks. The harness saves the exact reference in its manifest. Results include the exact input, writer stderr, drafts, per-attempt checks, eight-frame contact sheets, writer durations and per-trial wall times. The command succeeds only when every trial delivers a checked animation and their arithmetic mean is below 30 seconds. An incomplete suite has no qualifying mean. Inspect sheets against each task's `expect` criteria for visual fidelity.

Use `--request "A lighthouse beam sweeping over a fishing boat"` to benchmark your own prompt. This option defaults to one run and accepts the same writer and timing options. Run `cargo bench-agent report <result-directory>` to rebuild the per-task timing report. Use `cargo bench-agent compare <before> <after>` to compare pass rates, first-draft times, attempt counts and prompt-to-paint times across matching tasks. Use `cargo bench-agent judge <result-directory>` for the optional configured visual judge on tasks with a rubric.

For tasks with a duration, the checker samples the whole requested sequence. Tasks explicitly marked `"motion":"staged"` may also satisfy the motion check by changing visibly between at least two pairs of consecutive sampled stills. The short-window motion score is recorded for both modes. Continuous-motion tasks keep the standard motion test. The original agent loop and runtime benchmark remain available below.

## 1. Runtime: how fast scenes render (free, no agent)

```sh
cargo build --release
./target/release/easel bench --out bench/results/runtime.json
```

For every scene in `examples/`, it reports render time per frame (mean and p95) at 800x450
and 1920x1080, and the bytes each frame sends to the terminal with Sixel, Kitty graphics
and half-blocks. Pass files to benchmark others; `--frames N` and `--sizes` change the
sampling. The JSON records the commit, so two runs can be compared across a change.

`easel check <file>` runs the plain checks on one scene (it loads, renders without
warnings, moves, has no blank frames, renders within 33 ms at 800x450) and with
`--sheet out.png` draws 8 stills in a grid. Agents can use it on their own work too.

## 2. Agent: how well an agent makes scenes (costs tokens)

```sh
cargo bench-agent run                       # all tasks, 3 runs each
cargo bench-agent run --tasks planet,loading --runs 1 --label quick
cargo bench-agent help                      # every command
```

Needs only Rust and the `claude` CLI, signed in. `cargo bench-agent` is an alias (in
`.cargo/config.toml`) for the `easel-bench` crate, a dev tool kept out of the `easel`
binary: easel itself never knows about agents, judges or rubrics. It builds easel first,
so a run never uses a stale binary. For each task
in `bench/agent/tasks/`, Claude Code runs headless with a pinned model in an empty folder,
with `docs/LANGUAGE.md` and `examples/` to read and only `easel` commands to run, and
writes `scene.jsonl`. Then:

- **checks**: `easel check` (pass or fail, no opinion);
- **judge**: a pinned judge model scores the contact sheet from 1 to 5 on fidelity,
  clarity, text, motion and craft (`bench/agent/rubric.md`), taking the median of several
  samples; if `bench/agent/references/<task>.png` exists it also compares head to head
  with both orders, which is steadier than an absolute score;
- **cost**: wall time, turns, tokens, dollars and the number of easel calls, from the
  agent's own log.

Everything lands in `bench/results/<time>-<label>/` (not committed): per run the prompt,
the agent's log, `scene.jsonl`, `sheet.png`, `check.json` and `result.json`, plus a
`report.md` for the whole run.

```sh
cargo bench-agent report  bench/results/<run>          # rebuild the report
cargo bench-agent judge   bench/results/<run>          # judge again
cargo bench-agent compare bench/results/<a> bench/results/<b>
cargo bench-agent bless   bench/results/<run>/planet/run2   # make it the reference
cargo bench-agent viz bench/results/runtime.json bench/results/<run>   # the results as a scene
```

`viz` writes `bench/results/report.jsonl`: render time, bytes per frame and the agent run
as an easel scene with a story; `easel play bench/results/report.jsonl` plays it.

Settings (agent and judge models, runs, parallel jobs, time and dollar limits, and the
exact agent command line) are in `bench/agent/config.json`. The agent command is a
template, so another agent can be benchmarked by changing it.

## Did a change make things better?

Save a baseline before the change, run again after it, and compare. Each comparison says,
for each number, **better**, **WORSE** or **same**, and counts a change only when it is
bigger than the noise. It fails (exit 1) if anything got worse, so it can gate CI.

**Runtime** (seconds, free):

```sh
./target/release/easel bench --out bench/results/baseline/runtime.json    # before
./target/release/easel bench --against bench/results/baseline/runtime.json  # after
```

Each frame is rendered 3 times (`--repeats`). The fastest of the 3 is its time, and the
spread between them is the noise. A render time counts as changed when it moves more than
5% or twice the noise, whichever is larger. When both runs timed the same frames, the change
is the median of frame-by-frame ratios, so one slow frame does not decide it. Bytes per
frame are exact: a change over 1% counts. Only changes are printed. Going over the 33 ms
budget at 800x450 is also a regression. Times only compare on the same machine and build;
it warns when they differ.

**Agent** (costs tokens):

```sh
cargo bench-agent baseline bench/results/<before>   # once
cargo bench-agent run --label my-change            # after the change
cargo bench-agent compare bench/results/<my-change>
```

`compare <a> <b>` compares any two runs. For each task and overall it shows the pass rate,
judge score, head-to-head result against the reference, cost, time, turns and output
tokens (easel calls are shown with no verdict). A change counts when it is more than twice
its standard error across runs, about 95% sure. With one run on a side there is no spread,
so the verdict is "?". Use `--runs 3` or more. "same" means no clear difference: the change
may be real but too small for this many runs to show. It also warns when the agent or judge
model differs between the two runs, and says what changed (commit, prompt).

What counts as better: runtime, faster frames and fewer bytes; agent, a higher pass rate
and score, or the same quality for less cost and fewer turns (cheap for an agent to write
is the point).

To compare changes to easel itself, hold the agent fixed and change one thing: the docs,
the engine, a skill or the prompt. `--prompt other.md` swaps the prompt template
(`bench/agent/prompt.md` is the default), and `--label` names the run.

### Adding a task

A file in `bench/agent/tasks/`: `id`, `category`, the `prompt` the agent sees, `seconds`
(about how long it should run, 0 for a loop) and `expect`, the list of things the judge
checks for. Keep prompts short and concrete, the way a person would ask.
