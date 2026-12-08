# Benchmarks

easel's goal is TUI animation that is cheap and fast: cheap for an agent to write, cheap
to run, fast to the screen. Two benchmarks measure that.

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

## Experiment: a diffusion model as the writer

Question: can a diffusion LLM, which writes about 1,000 tokens a second, replace the agent as
the scene writer, and what does it cost in quality? `cargo bench-agent diffuse` is a writer with
no agent loop: a chat model (Inception's Mercury, through Vercel AI Gateway's OpenAI-style API) writes the whole
scene in one reply, `easel check --json` validates it, and failed checks go back to the model
for up to `--rounds` tries. `--samples N` writes N drafts in parallel and keeps the best one
(passing first, then fewer rounds). It never sees the stills: only the text of the checks.

It plugs in as the `agent` of a config and prints a log in Claude Code's shape, so checks,
judging, reports and `compare` are the same for every arm. Its own files land beside the run:
`draft<k>.jsonl` (each reply and its usage) and `draft<k>.scene.jsonl`.

Arms, all on the same tasks, prompt template, checks and judge:

| Arm | Command |
|---|---|
| A. Claude Code (`config.json`) | `cargo bench-agent run --label claude` |
| B. Mercury 3, one draft, up to 3 check rounds | `cargo bench-agent run --config bench/agent/config-mercury.json --label mercury` |
| C. Mercury 3, best of 4 drafts | `cargo bench-agent run --config bench/agent/config-mercury-best4.json --label mercury-best4` |

```sh
export AI_GATEWAY_API_KEY=...         # read by the writer, handed to curl on stdin
cargo bench-agent compare bench/results/<claude> bench/results/<mercury>
cargo bench-agent compare bench/results/<claude> bench/results/<mercury-best4>
```

Written down before the first run, so the result can't move the goalposts:

- **H1, speed:** B's median wall time per task is at least 5x lower than A's.
- **H2, cost:** B costs at least 10x less per task than A, judge excluded.
- **H3, quality:** B's mean judge score is within 0.5 of A's; C closes at least half of any gap.
- **Pass rate** is reported for every arm; an arm under 80% fails regardless of speed.

Rate limits: Vercel allows Mercury 3 5 requests a minute on a default account, so the Mercury
configs run one task at a time (`jobs: 1`) and pace requests (`--rpm 5`). Refused requests (429)
are retried after the wait the provider names. The writer reports its time without the waiting
(`active_ms`), and that is its `wall_s`, as if unthrottled: for best of N, the slowest draft's
time, since drafts run in parallel. The raw time is kept as `wall_s_raw`, and the waiting as
`rate_limit_wait_ms`.

Differences between arms, on purpose: the writer gets `docs/LANGUAGE.md` and three examples
(`--examples`, default dog-swing, earth, explainer-engine) inline, where the agent reads what it
chooses; the agent can look at its stills, the writer can't. `cat-seesaw` is the open-ended
"anything" task (a subject not in `examples/`). Mercury 3 prices on Vercel ($0.10 in / $0.35 out per
million tokens, checked 2026-12-08) are in the configs. The hypotheses were written with Mercury 2
in mind and are unchanged; Vercel only serves Mercury 3, which it lists as deprecated on
2026-12-28; set `--price-in` / `--price-out` for other models, and
`--model` to try others. The configs go through Vercel AI Gateway because
Inception's own API is closed to new sign-ups and OpenRouter no longer serves Mercury; `--api-base https://api.inceptionlabs.ai/v1
--key-env INCEPTION_API_KEY --model mercury-2` uses it directly for existing accounts.

## Experiment: fewer agent steps

The diffusion experiment showed Claude's time is its agent loop (17.5 turns a scene), not its
typing. Two arms test cheap ways to cut it, against the Claude baseline (`claude-sonnet-5-5`,
default prompt):

| Arm | Command |
|---|---|
| Haiku as the agent | `cargo bench-agent run --model claude-haiku-5-5 --label haiku` |
| Reference in the prompt | `cargo bench-agent run --prompt bench/agent/prompt-inline.md --label sonnet-inline` |

`prompt-inline.md` pastes `docs/LANGUAGE.md` into the prompt (`{language}`), so the agent needn't
spend turns reading it. Written down before the runs: an arm is a win if its wall time per run is
at least 30% lower than the baseline's, its judge score is within 0.3, and its pass rate stays at
or above 90%.
