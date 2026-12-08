# Experiment: a diffusion LLM as the scene writer

**Date:** 2026-12-08. **Verdict: no go.** Mercury 3 is far cheaper than Claude but only about 3x
faster, and its scenes are clearly worse. It does not remove the authoring bottleneck.
**Harness:** `cargo bench-agent diffuse` and `bench/agent/config-mercury*.json` (see
`bench/README.md`). Run on Miles's Windows machine.

## Question

Can a diffusion LLM (about 1,000 tokens a second) replace the agent as the writer of easel
scenes, and what does it cost in quality?

## Setup

Same 9 tasks (`bench/agent/tasks`, including the new open-ended `cat-seesaw`), same prompt
template, same `easel check`, 3 runs per task.

| Arm | Writer |
|---|---|
| Claude | Claude Code, `claude-sonnet-5-5`, full agent loop (reads docs and examples, renders, looks at stills, fixes) |
| Mercury | `inception/mercury-3` via Vercel AI Gateway: whole scene in one reply, `easel check` text fed back, up to 3 rounds |
| Mercury best of 4 | the same, 4 drafts in parallel, best one kept |

Mercury got `docs/LANGUAGE.md` plus three examples inline and never saw its stills. Vercel limits
Mercury 3 to 5 requests a minute on a default account, so the writer paces itself and its wall time
excludes rate-limit waiting.

## Results

| | Claude | Mercury | Mercury best of 4 |
|---|---|---|---|
| Pass rate (all checks) | 100% | 85% | 93% |
| Wall time per run | 72.9 s | 22.1 s | 35.5 s |
| Cost per run | $0.34 | $0.01 | $0.03 |
| Output tokens per run | 10.6k | 12.8k | 56.9k |
| Turns per run | 17.5 | 2.0 | 9.1 |
| Judge score (1-5) | 4.69 | not judged | not judged |

Results folders (not committed): `bench/results/20261208-012358-claude`,
`20261208-014641-mercury-v3`, `20261208-020027-mercury-best4-v3`.

Against the hypotheses written before the runs:

- **H1, speed, at least 5x faster:** failed. 3.3x on the mean; per task, the median was about 2.9x
  and only job-queue passed 5x.
- **H2, cost, at least 10x cheaper:** held. About 30x (single), 11x (best of 4).
- **Pass rate, at least 80%:** held (85%, 93%). Failures: blank frames (git-merge, title-card),
  a scene that did not load (http-request), and one that did not move or render (rain-city).
- **H3, quality within 0.5 of Claude:** not formally judged; the experiment was stopped first.
  Looking at the sheets was enough: on a dog on a swing set (Mercury never shown the existing
  `dog-swing.json`) the layout was tidy but the swing never moved, only a bird and clouds did, and
  the dog read as a cat or monkey. Claude's planets were much richer than Mercury's.

## Learnings

1. **Text checks are not enough.** The dog scene passed every check because something moved. Most
   of Claude's advantage likely comes from looking at its stills and fixing what is wrong; a
   writer that only sees check text misses the point of the scene. Checks that would have caught it
   ("the named subject moves") need knowledge of the scene's intent.
2. **Diffusion speed went into reasoning, not scene code.** Mercury wrote more tokens per scene
   than Claude (12.8k vs 10.6k), mostly hidden reasoning at its default effort. Raw tokens per
   second did not translate into a 5x faster scene.
3. **Claude's wall time is already modest.** About 73 s and $0.34 per scene with every scene
   passing; the agent loop is the cost, and it is also where the quality comes from.
4. **Provider churn is real.** Inception closed API sign-ups, OpenRouter dropped Mercury mid-session,
   Vercel serves only Mercury 3 and lists it as deprecated on 2026-12-28. Anything built on a
   hosted diffusion model would need a fallback.
5. **Untested idea worth keeping:** a fast model drafts and Claude looks once and fixes. It would
   test whether the gap is blindness or model strength. Not run.

The harness stays useful for any future writer A/B: point a config's `agent` at
`easel-bench diffuse` with another OpenAI-style model.
