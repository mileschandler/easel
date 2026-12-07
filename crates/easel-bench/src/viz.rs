//! Benchmark results as an easel scene you can play: three panels (render time, bytes per
//! frame, the agent run) and a story that visits each. Numbers come from the results; the
//! camera, captions and timing come from the engine.

use std::path::Path;

use serde_json::{json, Value};

use crate::run::CRITERIA;
use crate::util::*;

// the house look: dark navy, a glowing limited palette (see examples/earth.jsonl)
const PALETTE: [&str; 26] = [
    "#04050b", "#0b0f1f", "#141a33", "#1e2a4f", "#26406e", "#2f5d94", "#3f7fbf", "#5aa6d9", "#8fd0ee", "#1f5a3a", "#2e7a3f", "#4c9a44", "#79b552",
    "#a7c766", "#c9b27a", "#e0cd96", "#8a6a45", "#dfe8f2", "#ffffff", "#b8c2d6", "#7d869c", "#4d5468", "#ffd36b", "#ff9b45", "#ff4d5e", "#9ad8ff",
];
const INK: &str = "#dfe8f2";
const DIM: &str = "#7d869c";
const FAINT: &str = "#4d5468";
const CYAN: &str = "#8fd0ee";
const GOOD: &str = "#79b552";
const OK: &str = "#ffd36b";
const HOT: &str = "#ff9b45";
const BAD: &str = "#ff4d5e";
const PANEL_W: f64 = 760.0;
const PANEL_H: f64 = 560.0;
const GAP: f64 = 50.0;
const BUDGET_MS: f64 = 33.0;
const CHECKS: [(&str, &str); 6] = [("loads", "loads"), ("renders", "renders"), ("no_warnings", "no warnings"), ("moves", "moves"), ("no_blank_frames", "no blanks"), ("fast", "fast")];

fn text(id: &str, x: f64, y: f64, s: &str, size: f64, fill: &str) -> Value {
    json!({"id": id, "type": "text", "x": x, "y": y, "text": s, "size": size, "fill": fill, "font": "pixel"})
}

fn with(mut v: Value, extra: Value) -> Value {
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

fn hidden(v: Value) -> Value {
    with(v, json!({"opacity": 0}))
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// 1,924 style thousands.
fn thousands(x: f64) -> String {
    let s = format!("{:.0}", x);
    let (neg, digits) = s.strip_prefix('-').map(|d| (true, d)).unwrap_or((false, &s));
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if neg {
        format!("-{out}")
    } else {
        out
    }
}

fn file_name(p: &str) -> String {
    Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn panel(id: &str, px: f64, py: f64, title: &str, sub: &str) -> Vec<Value> {
    vec![
        json!({"id": id, "type": "rect", "x": px, "y": py, "w": PANEL_W, "h": PANEL_H, "r": 8, "fill": "#0b0f1f", "width": 2,
               "stroke": {"keys": [[0, "#1e2a4f"], [1.6, "#3f7fbf", "in-out-sine"]], "repeat": "forever", "alternate": true}}),
        text(&format!("{id}_t"), px + 24.0, py + 32.0, title, 16.0, INK),
        text(&format!("{id}_s"), px + 24.0, py + 54.0, sub, 10.0, DIM),
    ]
}

fn timed(rt: &Value) -> Vec<&Value> {
    rt["scenes"].as_array().into_iter().flatten().filter(|s| s.get("sizes").is_some()).collect()
}

/// Mean ms per frame at the first size, one bar per scene, against the 33 ms budget.
fn runtime_panel(rt: &Value, px: f64, py: f64) -> (Vec<Value>, Vec<Value>) {
    let mut nodes = panel("p1", px, py, "render time per frame", &format!("800x450, mean and p95 over {} frames, {} build", rt["frames"], rt["profile"].as_str().unwrap_or("?")));
    let scenes = timed(rt);
    let (x0, span, top, row) = (px + 210.0, 470.0, py + 92.0, 29.0);
    let scale = span / BUDGET_MS;
    let mut grow = Vec::new();
    for (k, s) in scenes.iter().enumerate() {
        let y = top + k as f64 * row;
        let (mean, p95) = (s["sizes"][0]["mean_ms"].as_f64().unwrap_or(0.0), s["sizes"][0]["p95_ms"].as_f64().unwrap_or(0.0));
        let share = mean / BUDGET_MS;
        let color = if share < 0.5 { GOOD } else if share < 0.8 { OK } else if share <= 1.0 { HOT } else { BAD };
        nodes.extend([
            with(text(&format!("rn{k}"), x0 - 14.0, y, &file_name(s["file"].as_str().unwrap_or("")), 10.0, DIM), json!({"align": "right"})),
            json!({"id": format!("rb{k}"), "type": "rect", "x": x0, "y": y - 8.0, "w": 0, "h": 16, "r": 2, "fill": color, "stroke": "none"}),
            json!({"id": format!("rp{k}"), "type": "rect", "x": r1(x0 + p95 * scale - 1.0), "y": y - 10.0, "w": 2, "h": 20, "fill": INK, "stroke": "none", "opacity": 0}),
            hidden(text(&format!("rv{k}"), r1(x0 + mean.max(p95) * scale + 10.0), y, &format!("{mean:.1}"), 10.0, INK)),
        ]);
        grow.push(json!([format!("rb{k}"), r1(mean * scale), format!("rp{k}"), format!("rv{k}")]));
    }
    let bx = x0 + span;
    nodes.extend([
        json!({"id": "budget", "type": "line", "x": bx, "y": top - 26.0, "x2": bx, "y2": top + scenes.len() as f64 * row - 10.0,
               "stroke": BAD, "width": 2, "dash": [4, 4], "opacity": 0.8}),
        with(text("budget_t", bx, top - 36.0, "33 ms = 30 fps", 10.0, BAD), json!({"align": "center"})),
    ]);
    (nodes, grow)
}

/// Average bytes per frame each backend sends to the terminal.
fn bytes_panel(rt: &Value, px: f64, py: f64) -> (Vec<Value>, Vec<Value>, f64) {
    let all = rt["scenes"].as_array().map(Vec::len).unwrap_or(0);
    let mut nodes = panel("p2", px, py, "bytes per frame to the terminal", &format!("800x450, average over {all} scenes"));
    let scenes: Vec<&Value> = rt["scenes"].as_array().into_iter().flatten().filter(|s| s.get("bytes").is_some()).collect();
    let avg = |k: &str| scenes.iter().map(|s| s["bytes"][k].as_f64().unwrap_or(0.0)).sum::<f64>() / scenes.len().max(1) as f64 / 1024.0;
    let (sixel, kitty, half) = (avg("sixel"), avg("kitty"), avg("halfblock"));
    let (x0, span, top) = (px + 170.0, 500.0, py + 120.0);
    let scale = span / sixel.max(kitty).max(half).max(1e-9);
    let mut grow = Vec::new();
    for (k, (label, v, color)) in [("sixel", sixel, GOOD), ("half-blocks", half, "#5aa6d9"), ("kitty graphics", kitty, BAD)].into_iter().enumerate() {
        let y = top + k as f64 * 64.0;
        nodes.extend([
            with(text(&format!("bn{k}"), x0 - 16.0, y, label, 12.0, DIM), json!({"align": "right"})),
            json!({"id": format!("bb{k}"), "type": "rect", "x": x0, "y": y - 14.0, "w": 0, "h": 28, "r": 3, "fill": color, "stroke": "none"}),
            hidden(text(&format!("bv{k}"), r1(x0 + (v * scale).max(4.0) + 12.0), y, &format!("{} KB", thousands(v)), 12.0, INK)),
        ]);
        grow.push(json!([format!("bb{k}"), r1((v * scale).max(3.0)), format!("bv{k}")]));
    }
    let ratio = kitty / sixel.max(1e-9);
    let note = [
        format!("kitty sends {ratio:.0}x more than sixel, whatever the scene:"),
        "every frame is raw RGBA in base64, uncompressed.".into(),
        "fix: compressed frames (zlib) or PNG; Ghostty speaks kitty,".into(),
        "so this is the first thing to fix for it.".into(),
    ];
    nodes.push(json!({"id": "bnote", "type": "rect", "x": px + 24.0, "y": py + 330.0, "w": PANEL_W - 48.0, "h": 150, "r": 6,
                      "fill": "#141a33", "stroke": BAD, "width": 1, "opacity": 0}));
    for (i, line) in note.iter().enumerate() {
        nodes.push(hidden(text(&format!("bnote{i}"), px + 44.0, py + 362.0 + i as f64 * 28.0, line, 12.0, if i == 0 { INK } else { DIM })));
    }
    (nodes, grow, ratio)
}

struct Agent {
    nodes: Vec<Value>,
    grow: Vec<Value>,
    checks: Vec<Value>,
    best: Value,
    overall: f64,
    quotes: usize,
}

fn agent_panel(agent_dir: &Path, report_dir: &Path, px: f64, py: f64) -> Res<Agent> {
    let results = results(agent_dir)?;
    let meta = read_json(&agent_dir.join("meta.json")).unwrap_or(json!({}));
    let overall_of = |r: &Value| r["judge"]["median"]["overall"].as_f64().unwrap_or(0.0);
    let best = results.iter().max_by(|a, b| overall_of(a).total_cmp(&overall_of(b))).ok_or(format!("{} has no results", agent_dir.display()))?.clone();
    let (a, c, j) = (&best["agent"], &best["check"], &best["judge"]["median"]);
    let mut tasks: Vec<&str> = results.iter().filter_map(|r| r["task"].as_str()).collect();
    tasks.sort();
    tasks.dedup();
    let task = best["task"].as_str().unwrap_or("?");
    let mut nodes = panel(
        "p3",
        px,
        py,
        &format!("agent run: {task}"),
        &format!(
            "{}, judged by {}, {} run(s), {} task(s)",
            meta["config"]["model"].as_str().unwrap_or("?"),
            meta["config"]["judge_model"].as_str().unwrap_or("?"),
            results.len(),
            tasks.len()
        ),
    );
    let sheet = agent_dir.join(task).join(format!("run{}", best["run"])).join("sheet.png");
    let (tw, th) = (236.0, (236.0_f64 * 1840.0 / 1624.0).round());
    nodes.extend([
        json!({"id": "thumb", "type": "image", "x": px + 24.0, "y": py + 80.0, "w": tw, "h": th, "src": posix(&relative(&sheet, report_dir)), "opacity": 0}),
        json!({"id": "thumb_f", "type": "rect", "x": px + 24.0, "y": py + 80.0, "w": tw, "h": th, "fill": "none", "stroke": "#26406e", "width": 2}),
    ]);
    let sx = px + 290.0;
    nodes.push(text("chk_t", sx, py + 92.0, "checks", 10.0, DIM));
    let mut checks = Vec::new();
    for (i, (key, label)) in CHECKS.iter().enumerate() {
        let x = sx + (i % 3) as f64 * 150.0;
        let y = py + 116.0 + (i / 3) as f64 * 26.0;
        let ok = c["checks"][*key].as_bool() == Some(true);
        nodes.extend([
            json!({"id": format!("chk{i}"), "type": "rect", "x": x, "y": y - 7.0, "w": 14, "h": 14, "r": 2, "fill": FAINT, "stroke": "none"}),
            text(&format!("chkl{i}"), x + 22.0, y, label, 10.0, DIM),
        ]);
        checks.push(json!([format!("chk{i}"), if ok { GOOD } else { BAD }]));
    }
    let f = |k: &str| a[k].as_f64().unwrap_or(0.0);
    let stats = [
        ("time", format!("{:.0} s", f("wall_s"))),
        ("turns", short(f("turns"))),
        ("easel calls", short(f("easel_calls"))),
        ("cost", format!("${:.2}", f("cost_usd"))),
        ("tokens out", format!("{:.1}k", f("output_tokens") / 1000.0)),
    ];
    for (i, (k, v)) in stats.iter().enumerate() {
        let x = sx + i as f64 * 92.0;
        nodes.extend([text(&format!("st{i}k"), x, py + 196.0, k, 9.0, DIM), hidden(text(&format!("st{i}v"), x, py + 218.0, v, 15.0, CYAN))]);
    }
    nodes.push(text("jd_t", sx, py + 262.0, "judge (1-5)", 10.0, DIM));
    let mut grow = Vec::new();
    for (i, crit) in CRITERIA.iter().enumerate() {
        let y = py + 288.0 + i as f64 * 26.0;
        let v = j[*crit].as_f64().unwrap_or(0.0);
        nodes.extend([
            text(&format!("jn{i}"), sx, y, crit, 10.0, DIM),
            json!({"id": format!("jt{i}"), "type": "rect", "x": sx + 80.0, "y": y - 6.0, "w": 250, "h": 12, "r": 2, "fill": "#141a33", "stroke": "none"}),
            json!({"id": format!("jb{i}"), "type": "rect", "x": sx + 80.0, "y": y - 6.0, "w": 0, "h": 12, "r": 2,
                   "fill": if v >= 4.0 { GOOD } else if v >= 3.0 { OK } else { BAD }, "stroke": "none"}),
            hidden(text(&format!("jv{i}"), sx + 345.0, y, &short(v), 10.0, INK)),
        ]);
        grow.push(json!([format!("jb{i}"), r1(v / 5.0 * 250.0), format!("jv{i}")]));
    }
    let overall = j["overall"].as_f64().unwrap_or(0.0);
    nodes.extend([
        hidden(with(text("ov", px + PANEL_W - 64.0, py + 44.0, &short(overall), 40.0, OK), json!({"align": "right"}))),
        hidden(text("ov5", px + PANEL_W - 58.0, py + 54.0, "/ 5", 12.0, DIM)),
    ]);
    // The judge's note, wrapped, in straight quotes (the pixel font has no curly ones).
    let note = best["judge"]["samples"][0]["note"].as_str().unwrap_or("");
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for w in note.split_whitespace() {
        if cur.len() + w.len() > 92 {
            lines.push(std::mem::take(&mut cur));
            cur = w.into();
        } else {
            cur = if cur.is_empty() { w.into() } else { format!("{cur} {w}") };
        }
    }
    lines.push(cur);
    lines.truncate(3);
    let last = lines.len() - 1;
    for (i, line) in lines.iter().enumerate() {
        let s = format!("{}{line}{}", if i == 0 { "\"" } else { " " }, if i == last { "\"" } else { "" });
        nodes.push(hidden(text(&format!("jq{i}"), px + 24.0, py + 470.0 + i as f64 * 20.0, &s, 9.0, DIM)));
    }
    Ok(Agent { nodes, grow, checks, best, overall, quotes: lines.len() })
}

fn fade(ids: Value) -> Value {
    json!({"set": ids, "opacity": {"keys": [[0, 0], [0.3, 1]]}})
}

pub fn build(rt: &Value, agent_dir: &Path, out: &Path) -> Res<()> {
    let py = 170.0;
    let xs: Vec<f64> = (0..3).map(|k| GAP + k as f64 * (PANEL_W + GAP)).collect();
    let world = (xs[2] + PANEL_W + GAP, py + PANEL_H + 110.0);
    let report_dir = out.parent().ok_or("--out needs a folder")?;
    let (n1, g1) = runtime_panel(rt, xs[0], py);
    let (n2, g2, ratio) = bytes_panel(rt, xs[1], py);
    let ag = agent_panel(agent_dir, report_dir, xs[2], py)?;
    let scenes = timed(rt);
    let within = scenes.iter().filter(|s| s["sizes"][0]["mean_ms"].as_f64().unwrap_or(f64::MAX) <= BUDGET_MS).count();
    let a = &ag.best["agent"];
    let passed = ag.best["check"]["checks"].as_object().map(|m| m.values().filter(|v| v.as_bool() == Some(true)).count()).unwrap_or(0);
    let (w, h) = world;

    let mut nodes = vec![
        json!({"id": "stars", "type": "circle", "copies": 260, "x": format!("=rand(i)*{w}"), "y": format!("=rand(i, 7)*{h}"),
               "r": "=0.8 + rand(i, 3)*1.6", "fill": INK, "stroke": "none", "opacity": "=0.1 + 0.8*pingpong(t*0.6 + rand(i, 5)*2)"}),
        json!({"id": "comet", "type": "line", "spawn": {"rate": 0.5, "life": 1.6}, "x": format!("=rand(i)*{w} + life*420"),
               "y": "=rand(i, 9)*160 + life*120", "x2": format!("=rand(i)*{w} + life*420 - 40"), "y2": "=rand(i, 9)*160 + life*120 - 12",
               "stroke": "#9ad8ff", "width": 2, "opacity": "=pingpong(life/1.6)"}),
        with(text("title", w / 2.0, 80.0, "EASEL BENCHMARK", 34.0, INK), json!({"align": "center"})),
        with(
            text("title_s", w / 2.0, 122.0, &format!("commit {} - {}, {} cpus", rt["commit"].as_str().unwrap_or("?"), rt["os"].as_str().unwrap_or("?"), rt["cpus"]), 12.0, DIM),
            json!({"align": "center"}),
        ),
    ];
    nodes.extend(n1);
    nodes.extend(n2);
    nodes.extend(ag.nodes);
    nodes.extend([
        json!({"type": "rect", "screen": true, "x": 0, "y": 394, "w": 800, "h": 56, "fill": "#04050be0", "stroke": "none"}),
        json!({"id": "cap", "type": "text", "text": "", "screen": true, "x": 20, "y": 422, "size": 12, "font": "pixel", "fill": CYAN, "chars": "$typing"}),
    ]);
    let scene = json!({
        "canvas": [w, h], "view": [800, 450], "safe": "0 0 56", "background": "#04050b",
        "look": {"pixel": 300, "dither": 0.3, "glow": 0.35, "text": "crisp", "palette": PALETTE},
        "let": {"typing": {"keys": [[0, 0], [2.0, 1]]}, "grow": "out-cubic"},
        "nodes": nodes,
    });
    let everything = json!([0, 0, w, h]);
    let best_task = ag.best["task"].as_str().unwrap_or("?");
    let story = json!({"op": "story", "text_to": "cap", "move": 2.2, "gap": 1.0, "beats": [
        {"focus": everything, "text": "how easel did on its first benchmark: render speed, terminal bytes, and one agent run", "hold": 2},
        {"focus": "p1", "text": format!("render time: {within} of {} scenes draw inside the 33 ms budget at 800x450 (white ticks: p95)", scenes.len()), "steps": [
            {"each": g1, "stagger": 0.12, "do": [
                {"set": "$1", "w": {"keys": [[0, 0], [0.7, "$2", "$grow"]]}},
                with(fade(json!(["$3", "$4"])), json!({"start": "+0.5", "with": "prev"}))]}], "hold": 3},
        {"focus": "p2", "text": format!("bytes: sixel and half-blocks are small; kitty sends {ratio:.0}x more, raw pixels every frame"), "steps": [
            {"each": g2, "stagger": 0.5, "do": [
                {"set": "$1", "w": {"keys": [[0, 0], [1.0, "$2", "$grow"]]}},
                with(fade(json!("$3")), json!({"start": "+0.9", "with": "prev"}))]},
            {"wait": 0.6},
            {"set": ["bnote", "bnote0", "bnote1", "bnote2", "bnote3"], "opacity": {"keys": [[0, 0], [0.4, 1]]}, "stagger": 0.35}], "hold": 3},
        {"focus": "p3", "text": format!("agent: {} made the {best_task} in {:.0} s for ${:.2}; {passed}/6 checks, judged {}/5",
                a["model"].as_str().unwrap_or("?"), a["wall_s"].as_f64().unwrap_or(0.0), a["cost_usd"].as_f64().unwrap_or(0.0), short(ag.overall)), "steps": [
            {"set": "thumb", "opacity": {"keys": [[0, 0], [0.6, 1]]}},
            {"each": ag.checks, "stagger": 0.18, "do": [{"set": "$1", "fill": "$2"}]},
            {"each": (0..5).map(|i| json!([format!("st{i}v")])).collect::<Vec<_>>(), "stagger": 0.15, "do": [fade(json!("$1"))]},
            {"each": ag.grow, "stagger": 0.2, "do": [
                {"set": "$1", "w": {"keys": [[0, 0], [0.8, "$2", "$grow"]]}},
                with(fade(json!("$3")), json!({"start": "+0.6", "with": "prev"}))]},
            {"set": ["ov", "ov5"], "opacity": {"keys": [[0, 0], [0.5, 1]]}},
            {"set": (0..ag.quotes).map(|i| format!("jq{i}")).collect::<Vec<_>>(), "opacity": {"keys": [[0, 0], [0.5, 1]]}, "stagger": 0.3}], "hold": 3},
        {"focus": everything, "text": "next: the full run (8 tasks x 3), blessed references, and compressed kitty frames", "hold": 6},
    ]});
    let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let body = format!("// generated by `cargo bench-agent viz` from benchmark results; play with: easel play {name}\n{scene}\n{story}\n");
    write(out, &body)?;
    println!("{}", out.display());
    Ok(())
}
