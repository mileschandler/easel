use super::*;
use crate::{NoAssets, Renderer};

const PACKETS: &str = r#"{"op":"scene","nodes":[
 {"id":"prod","type":"rect","x":40,"y":200,"w":120,"h":50,"label":"producer"},
 {"id":"q","type":"rect","x":300,"y":200,"w":120,"h":50,"label":"queue (0)"},
 {"id":"w1","type":"rect","x":600,"y":100,"w":120,"h":50,"label":"worker 1"},
 {"id":"w2","type":"rect","x":600,"y":300,"w":120,"h":50,"label":"worker 2"}],
 "edges":[["prod","q"],["q","w1"],["q","w2"]]}"#;

const STEP: f64 = 1000.0 / 30.0;

fn anim(json: &str) -> Animator {
    Animator::new(Scene::parse(json).unwrap(), 7)
}

fn ok(a: &mut Animator, line: &str) {
    let r = a.apply(line);
    assert_eq!(r, Reply::Ok, "{line}");
}

fn err(a: &mut Animator, line: &str) -> String {
    match a.apply(line) {
        Reply::Err(e) => e,
        r => panic!("expected an error for {line}, got {r:?}"),
    }
}

fn x_of(a: &Animator, id: &str) -> f32 {
    a.frame().find(id).unwrap().spec.x.unwrap()
}

#[test]
fn easing_hits_endpoints_and_is_monotonic() {
    for e in [Ease::Linear, Ease::In, Ease::Out, Ease::InOut] {
        assert_eq!(e.apply(0.0), 0.0);
        assert!((e.apply(1.0) - 1.0).abs() < 1e-6);
        let mut prev = 0.0;
        for i in 1..=100 {
            let v = e.apply(i as f32 / 100.0);
            assert!(v >= prev, "{e:?} not monotonic at {i}");
            prev = v;
        }
    }
    assert_eq!(Ease::InOut.apply(0.5), 0.5);
    assert!(Ease::In.apply(0.25) < 0.25 && Ease::Out.apply(0.25) > 0.25);
}

#[test]
fn emitter_spawns_on_schedule_and_particles_land() {
    let mut a = anim(PACKETS);
    ok(&mut a, r#"{"op":"behave","on":"edge:prod->q","emit":{"rate":4}}"#);
    // edge runs 163 -> 297 (134 units) at the default 220 units/s: 609 ms per particle
    a.step(30, STEP); // t = 1000 ms: born at 0, 250, 500, 750, 1000; the first two have landed
    assert!((a.time_ms() - 1000.0).abs() < 1e-6);
    assert_eq!(a.particle_count(), 3);
    assert!(a.is_animating());
}

#[test]
fn long_gap_does_not_burst() {
    let mut a = anim(PACKETS);
    ok(&mut a, r#"{"op":"behave","on":"edge:prod->q","emit":{"rate":10}}"#);
    a.advance(60_000.0); // a minute hidden: only particles still in flight exist
    assert!(a.particle_count() <= 7, "{}", a.particle_count());
}

#[test]
fn same_seed_same_frames_and_jitter_uses_the_seed() {
    let script = [r#"{"op":"behave","on":"edge:prod->q","emit":{"rate":6,"jitter":0.8}}"#];
    let run = |seed: u64| {
        let mut a = Animator::new(Scene::parse(PACKETS).unwrap(), seed);
        for l in script {
            assert!(a.apply(l).is_ok());
        }
        a.step(45, STEP);
        Renderer::new(NoAssets).render(&a.frame(), 400, 225).pixmap.data().to_vec()
    };
    assert!(run(1) == run(1), "same seed must give identical pixels");
    assert!(run(1) != run(2), "jitter should depend on the seed");
}

#[test]
fn one_shot_emit_flashes_on_arrival_then_goes_idle() {
    let mut a = anim(PACKETS);
    assert!(!a.is_animating(), "a static scene is idle");
    ok(&mut a, r#"{"op":"emit","on":"edge:q->w2","label":"pkt#412","ms":300,"then":{"flash":{"ms":200}}}"#);
    assert!(a.is_animating());
    let frame = a.frame();
    assert!(frame.find("~p0l").is_some(), "particle label drawn");
    a.step(10, STEP); // 333 ms: landed at 300, flash running
    assert_eq!(a.particle_count(), 0);
    assert!(a.summary().contains("behavior: flash on w2"), "{}", a.summary());
    assert_ne!(a.frame().find("w2").unwrap().stroke, a.scene().find("w2").unwrap().stroke);
    a.step(10, STEP); // flash over at 500
    assert!(!a.is_animating());
    assert!(a.summary().contains("idle"), "{}", a.summary());
}

#[test]
fn then_patch_applies_on_arrival() {
    let mut a = anim(PACKETS);
    ok(&mut a, r#"{"op":"emit","on":"edge:prod->q","ms":100,"then":{"patch":{"id":"q","label":"queue (1)"}}}"#);
    a.step(4, STEP);
    assert_eq!(a.scene().find("q").unwrap().spec.label.as_deref(), Some("queue (1)"));
}

#[test]
fn tween_interpolates_then_commits() {
    let mut a = anim(PACKETS);
    ok(&mut a, r#"{"op":"behave","on":"q","tween":{"prop":"x","to":400,"ms":500,"ease":"linear"}}"#);
    a.advance(250.0);
    assert!((x_of(&a, "q") - 350.0).abs() < 0.01);
    assert_eq!(a.scene().find("q").unwrap().spec.x, Some(300.0), "base unchanged mid-tween");
    a.advance(250.0);
    assert_eq!(a.scene().find("q").unwrap().spec.x, Some(400.0), "committed at the end");
    assert!(!a.is_animating());
}

#[test]
fn colour_tween_and_replacing_a_tween_starts_from_what_is_shown() {
    let mut a = anim(PACKETS);
    ok(&mut a, r##"{"op":"behave","on":"w1","tween":{"prop":"fill","to":"#ff0000","ms":100,"ease":"linear"}}"##);
    a.advance(50.0);
    let mid = a.frame().find("w1").unwrap().fill;
    assert!(matches!(mid, Some(Paint::Color(c)) if c.r > 100 && c.r < 220), "{mid:?}");

    ok(&mut a, r#"{"op":"behave","on":"q","tween":{"prop":"x","to":500,"ms":100,"ease":"linear"}}"#);
    a.advance(50.0); // x = 400
    ok(&mut a, r#"{"op":"behave","on":"q","tween":{"prop":"x","to":0,"ms":100,"ease":"linear"}}"#);
    assert!((x_of(&a, "q") - 400.0).abs() < 0.01, "no jump when replaced");
}

#[test]
fn follow_moves_along_an_edge_and_can_remove() {
    let mut a = anim(PACKETS);
    ok(&mut a, r#"{"op":"add","id":"job","type":"circle","x":0,"y":0,"r":6,"fill":"warn"}"#);
    ok(&mut a, r#"{"op":"behave","on":"job","follow":{"path":"edge:prod->q","ms":200}}"#);
    a.advance(100.0);
    let n = a.frame().find("job").unwrap().spec.clone();
    assert!((n.x.unwrap() - 230.0).abs() < 0.01 && (n.y.unwrap() - 225.0).abs() < 0.01, "{n:?}");
    a.advance(100.0);
    assert_eq!(a.scene().find("job").unwrap().spec.x, Some(297.0), "lands at the edge's end");

    ok(&mut a, r#"{"op":"behave","on":"job","follow":{"path":"M 0 0 L 100 0","ms":100,"remove":true}}"#);
    a.advance(100.0);
    assert!(a.scene().find("job").is_none());
}

#[test]
fn spin_pulse_and_pause() {
    let mut a = anim(r#"{"nodes":[{"id":"g","type":"globe","x":100,"y":100,"r":50,"lon":10},
        {"id":"b","type":"rect","x":0,"y":0,"w":10,"h":10}],
        "behaviors":[{"on":"g","spin":{"rate":90}},{"on":"b","spin":{"rate":-45}},{"on":"b","pulse":{"period":1000,"min":0.2}}]}"#);
    a.advance(1000.0);
    // the pulse replaced... no: spin and pulse are different behaviors and both run
    let f = a.frame();
    assert_eq!(f.find("g").unwrap().spec.lon, Some(100.0));
    assert_eq!(f.find("b").unwrap().spec.rotate, Some(-45.0));
    assert!((f.find("b").unwrap().opacity - 1.0).abs() < 1e-4, "full period: back to 1");
    a.advance(500.0);
    assert!((a.frame().find("b").unwrap().opacity - 0.2).abs() < 1e-4, "half period: min");
    a.pause();
    a.advance(5000.0);
    assert_eq!(a.time_ms(), 1500.0);
    assert!(!a.is_animating());
    a.resume();
    ok(&mut a, r#"{"op":"behave","on":"b","clear":"pulse"}"#);
    assert!((a.frame().find("b").unwrap().opacity - 1.0).abs() < 1e-6);
    ok(&mut a, r#"{"op":"behave","on":"b","clear":true}"#);
    assert_eq!(a.frame().find("b").unwrap().spec.rotate, None);
}

#[test]
fn errors_are_one_line_and_change_nothing() {
    let mut a = anim(PACKETS);
    let e = err(&mut a, r#"{"op":"emit","on":"w2"}"#);
    assert_eq!(e, "emit runs along an edge: use \"on\":\"edge:a->b\", not \"w2\"");
    let e = err(&mut a, r#"{"op":"emit","on":"edge:q->w9"}"#);
    assert_eq!(e, "emit: unknown edge \"q->w9\"");
    let e = err(&mut a, r#"{"op":"emit","on":"edge:q->w2","rate":3}"#);
    assert!(e.starts_with("emit: unknown parameter \"rate\""), "{e}");
    let e = err(&mut a, r#"{"op":"emit","on":"edge:q->w2","then":{"flash":{"node":"w9"}}}"#);
    assert_eq!(e, "emit: then.flash: unknown node \"w9\"");
    let e = err(&mut a, r#"{"op":"behave","on":"edge:prod->q","emit":{"rat":4}}"#);
    assert!(e.starts_with("behave: emit: unknown parameter \"rat\"; accepts rate"), "{e}");
    let e = err(&mut a, r#"{"op":"behave","on":"q","tween":{"prop":"lon","to":4}}"#);
    assert_eq!(e, "behave: rect has no \"lon\" to tween (node \"q\")");
    let e = err(&mut a, r##"{"op":"behave","on":"q","tween":{"prop":"x","to":"#fff"}}"##);
    assert_eq!(e, "behave: tween: \"to\" must be a number");
    let e = err(&mut a, r#"{"op":"behave","on":"q","wobble":{}}"#);
    assert!(e.starts_with("behave: unknown behavior \"wobble\""), "{e}");
    let e = err(&mut a, r#"{"op":"behave","on":"edge:prod->q","emit":{"rate":60,"speed":1}}"#);
    assert!(e.contains("the limit is 2000"), "{e}");
    let e = err(&mut a, r#"{"op":"fly"}"#);
    assert!(e.starts_with("unknown op \"fly\"; one of scene, add, patch"), "{e}");
    assert_eq!(err(&mut a, "nope").split(':').next(), Some("not valid JSON"));
    assert!(!a.is_animating(), "nothing was attached");
}

#[test]
fn removing_a_node_drops_its_behaviors_and_particles() {
    let mut a = anim(PACKETS);
    ok(&mut a, r#"{"op":"behave","on":"edge:q->w1","emit":{"rate":5}}"#);
    ok(&mut a, r#"{"op":"behave","on":"w1","pulse":{}}"#);
    a.step(10, STEP);
    assert!(a.particle_count() > 0);
    ok(&mut a, r#"{"op":"remove","id":"w1"}"#);
    assert_eq!(a.particle_count(), 0);
    assert!(!a.is_animating());
    ok(&mut a, r#"{"op":"edge","from":"q","to":"w2","remove":true}"#);
    assert!(a.scene().edges.iter().all(|e| e.id() != "q->w2"));
}

#[test]
fn replies_are_one_line_json() {
    let mut a = anim(PACKETS);
    assert_eq!(a.apply(r#"{"op":"patch","id":"q","label":"queue (17)"}"#).to_json(), r#"{"ok":true}"#);
    assert_eq!(a.apply(r#"{"op":"patch","id":"w9"}"#).to_json(), r#"{"ok":false,"error":"unknown node \"w9\""}"#);
    let s = a.apply(r#"{"op":"summary"}"#).to_json();
    assert!(s.starts_with(r#"{"ok":true,"summary":"scene 800x450: 4 nodes, 3 edges\n"#), "{s}");
    assert!(!s.contains("\n"), "reply is one line");
    assert_eq!(a.apply(r#"{"op":"snapshot","path":"x.png"}"#), Reply::Snapshot(Some("x.png".into())));
}
