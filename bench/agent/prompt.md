Make an animated terminal graphic with easel. The task:

{prompt}

{length}

Write the scene to `scene.jsonl` in the current folder. The language is documented in
{repo}/docs/LANGUAGE.md (read it first); complete examples are in {repo}/examples.

To see your work, run `easel check scene.jsonl --sheet sheet.png` and read sheet.png: it
shows 8 stills from start to end, and the checks must all pass. You can also run
`easel render scene.jsonl --at 2.5` (writes scene.png) and
`easel render scene.jsonl --at 2.5 --summary` (the scene as text).

Work on your own until it passes every check and looks right, then stop. Do not ask
questions.
