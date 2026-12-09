# Cold prompt to terminal animation

On December 9, 2026, Easel delivered 30 checked animations in **23.02 seconds on average**. Ten ordinary-language requests ran three times each with GPT-5.6-luna at low reasoning effort. The median was 20.78 seconds, the 95th percentile was 35.79 seconds (nearest rank), and 27 of 30 trials finished in under 30 seconds.

![The first generated animation for each of the ten prompts, replayed side by side](images/cold-benchmark.gif)

The gallery takes the first trial for every task, including the imperfect examples. Each tile replays 37 sampled frames. Finite sequences lasting 10–30 seconds are accelerated to the same preview length, and loops show the first six seconds.

## Where the time went

| Phase | Mean seconds per request |
|---|---:|
| Writer process, first draft | 19.63 |
| Writer processes for repairs, distributed across all 30 requests | 1.61 |
| Validation, contact sheets, terminal setup and delivery | 1.79 |
| **Prompt to second terminal frame** | **23.02** |

Each writer time includes process startup, service latency, model processing, and receiving its complete output. The experiment measures those together. Validation includes rendering eight stills along the requested sequence and checking for motion, sparse frames, warnings and frame time. Terminal delivery includes the viewer's capability probe and two complete synchronized half-block frames in a 120-column, 40-row pseudo-terminal. Physical display scanout and full playback duration sit outside the clock.

| Request | Trial 1 (s) | Trial 2 (s) | Trial 3 (s) | Mean (s) |
|---|---:|---:|---:|---:|
| bar-chart | 17.94 | 21.08 | 18.03 | 19.02 |
| cat-seesaw | 21.48 | 22.96 | 23.10 | 22.51 |
| git-merge | 25.51 | 23.16 | 75.67 | 41.44 |
| http-request | 22.86 | 27.53 | 35.79 | 28.73 |
| job-queue | 33.47 | 24.62 | 23.39 | 27.16 |
| loading | 15.67 | 14.88 | 15.81 | 15.45 |
| loom | 21.87 | 19.55 | 21.23 | 20.88 |
| planet | 18.49 | 20.39 | 19.01 | 19.29 |
| rain-city | 19.36 | 20.47 | 17.72 | 19.18 |
| title-card | 16.92 | 16.24 | 16.55 | 16.57 |

Twenty-nine animations passed on the first draft. The third Git merge trial needed two repairs because the early diagram contained too little visible content. It took 75.67 seconds and pushed the three-trial mean for Git merge to 41.44 seconds.

## Visual fidelity

The three seesaws visibly tip with both riders, and the loom produces growing striped fabric. Some character sprites are hard to identify. The first job-queue trial omits the ordinary queue and clips its caption. In the third planet trial the moon orbits, but a late fill paints over the rotating surface. These examples passed the automated motion and rendering checks. The benchmark measures time to a playable animation and publishes contact sheets for a separate review of the requested action.

## Method

Each trial launched a new Codex process on an Apple Silicon Mac in an empty directory outside the repository. The writer received the 2.1 KB drawing reference, the request, and its requested duration or loop instruction. The CLI ran without shell tools, plugins, conversation history, or project instructions. The harness supplied no task-specific reference art, examples, or hidden rubric. All retries were timed. The release player was copied into the run directory before the suite began (SHA-256 `9fff68ab7efb1731660aa191e82a2b2bc4c85a8c8e29415c06ce302e93c819a7`). A later release build also passed the same checks on every archived scene.

The player accepts a time-sampled JavaScript function, ordinary math and loops, grouped transforms, sprites and an arbitrary pixel-color callback. Authors can implement new subjects and motions without adding a drawing primitive. QuickJS runs locally with a 16 MiB heap and a 200 ms execution budget per sample. The benchmark connects writers through standard input and output.

The earlier Sonnet agent loop averaged 72.9 seconds and 17.5 turns on nine tasks. That result used a different model, host, workflow, task mix and timing boundary. The matching-model comparisons below examine authoring and layout more directly. [Earlier experiment](https://github.com/mileschandler/easel/blob/f46302073a0b3d0bf9effcf34eedffbbde1e5a60/docs/EXPERIMENT-diffusion.md)

## What did the original syntax cost?

Two further repetitions of the seesaw and HTTP prompts used the original JSON/JSONL language reference. The table compares them with the first two sketch repetitions of the same tasks. Both arms used the same cold writer, model, rendering checks and two-frame terminal endpoint, with up to three drafts per request.

| Authoring interface | Mean writer time for first draft | Mean first-draft bytes | First draft passed | Delivered within three drafts |
|---|---:|---:|---:|---:|
| Original scene JSON | 41.65 s | 4,516 | 0/4 | 1/4 |
| JavaScript drawing | 21.94 s | 1,265 | 4/4 | 4/4 |

The JSON writer repeatedly produced unclosed lists in the nested seesaw geometry. In the HTTP trace it confused the camera and route contracts, including the required `view` and `travel.along` fields. The sketch writer could express a moving assembly with one group and a packet route as timed coordinates. Both references were supplied inline. The comparison measures the combined cost of the notation, its reference length (9.7 KB and 2.1 KB respectively), and the resulting output length. It does not isolate model time spent reading from time spent planning or emitting tokens.

## Does supplying the spatial plan help?

For two tasks, three additional cold writers received explicit coordinates, pivots or routing, and timing. The model, reasoning setting and drawing reference were the same. The comparison uses first-draft writer time so differing check sample spans cannot affect the result. The arms were collected in separate batches, with some overlap in service traffic. Three samples per condition support a directional comparison.

| Request | Writer with ordinary brief | Writer with supplied plan | Mean change |
|---|---:|---:|---:|
| Cat and bird on a seesaw | 20.74 s | 17.37 s | −3.37 s |
| HTTP request and cache trace | 26.96 s | 27.57 s | +0.61 s |

A shared pivot and rider positions helped the seesaw. Coordinates, a route and timing for the HTTP trace gave no observed speedup. In both arms the HTTP writer still had to express two paths, state changes, timing annotations and labels. Its ordinary briefs produced 1,958 bytes of code on average, compared with 859 for the seesaw. Output size and content complexity vary together here. These samples cannot recover how long a model spent reasoning internally.

## Portability and an unseen request

A separate cold request asked for a violet kite with a curling golden tail above a green hillside. GPT-5.6-luna delivered it on the first draft in 20.47 seconds, including 18.39 seconds for the writer and 1.56 seconds for the viewer. The on-device Apple Foundation Models adapter accepted the same standard input and returned executable drawings with a structured output request, but its drafts were static and failed the motion check. The 23.02-second suite average applies to the measured Codex configuration.

The benchmark invocation, alternate reference option and commands for reviewing an arbitrary request are in the [benchmark guide](../bench/README.md). The full local run includes the prompts, generated scenes, per-attempt diagnostics, terminal timings and eight-frame contact sheets in `bench/results/cold-terminal/`.


## Shaded pixel art

A follow-up used an upper-left light source, warm highlights, cooler shadows and material-specific pixel clusters in the authoring reference. One fresh trial per task delivered 10 of 10 checked animations in a mean of **22.04 seconds**. Job queue took 31.13 seconds. The timed outputs are in `bench/results/shaded-cold/`. Some generated subjects still have large flat areas, even when a secondary object has shading.

The eleven live gallery scenes received a separate art pass. The rotating planet uses different colour ramps for water, land and cloud, the loom alternates light and dark stitches, and the diagrams use a quieter palette behind their labels. [Gallery sources](../examples/gallery/shaded) · [Before and after](images/shaded-comparison.gif)
