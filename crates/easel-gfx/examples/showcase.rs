//! Several effects built from general parts, none of them built in:
//! a lit globe (shader), a ring that draws on (trim), a packet stream along a curve
//! (spawned copies + motion path), a morph (circle to star), and gradient text.
//!
//! `cargo run -p easel-gfx --example showcase -- out_dir` writes frames as PNGs.

use std::f32::consts::PI;

use easel_gfx::*;

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let st = showcase();
    for (i, t) in [0.0, 0.6, 1.2, 2.5].iter().enumerate() {
        let path = format!("{out}/showcase-{i}.png");
        st.frame(*t, 960, 540).save_png(&path).expect("write png");
        println!("{path}");
    }
}

fn showcase() -> Stage {
    let mut st = Stage::new(960.0, 540.0);
    st.background = Some(Color::from_hex("#0f1117").unwrap());
    let accent = Color::from_hex("#6aa7ff").unwrap();
    let pink = Color::from_hex("#ff6ab0").unwrap();

    // 1. a globe: per-pixel lighting and a graticule that turns with time
    st.add(Node::shader("globe", Path::circle(Point::ZERO, 110.0), move |cx, p| {
        let (nx, ny) = (p.x / 110.0, p.y / 110.0);
        let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
        let lon = nx.atan2(nz) + cx.t as f32 * 0.8;
        let lat = ny.asin();
        let grid = |a: f32| ((a * 6.0).sin().abs() < 0.08) as u8 as f32;
        let light = (0.25 + 0.75 * (-0.5 * nx - 0.5 * ny + 0.7 * nz).max(0.0)).min(1.0);
        let base = Color::from_hsl(215.0, 0.6, 0.25 + 0.3 * light, 1.0);
        base.lerp(Color::WHITE, 0.6 * grid(lon).max(grid(lat)) * light)
    })
    .at(180.0, 200.0));

    // 2. a progress ring drawing on with an overshooting ease, then a label fading in
    st.add(
        Node::path("ring", Path::arc(Point::ZERO, 70.0, -90.0, 360.0))
            .stroke(Paint::linear(pt(-70.0, 0.0), pt(70.0, 0.0), accent, pink), Stroke::new(14.0).round())
            .trim(0.0, Keyframes::new(0.0f32).key(1.2, 0.8, Ease::OutCubic))
            .at(480.0, 200.0),
    );
    st.add(
        Node::text("pct", Anim::func(|cx: &Ctx| format!("{:.0}%", 80.0 * Ease::OutCubic.apply((cx.t / 1.2) as f32))), TextStyle::new(30.0).align(Align::Center))
            .fill(Color::WHITE)
            .at(480.0, 200.0),
    );

    // 3. a stream of packets along a curve, each with its own size and hue
    let route = Path::from_svg("M 640 120 C 760 40, 880 220, 800 300 S 680 420, 900 460").unwrap();
    st.add(Node::path("route", route.clone()).stroke(Color::rgba(255, 255, 255, 40), Stroke::new(2.0).dashed(&[6.0, 6.0], 0.0)));
    st.add(
        Node::path("pkt", Path::circle(Point::ZERO, 6.0))
            .fill(Anim::func(|cx: &Ctx| Paint::Solid(Color::from_hsl(190.0 + 60.0 * cx.rand(1), 0.9, 0.65, 1.0))))
            .scale(Anim::func(|cx: &Ctx| 0.6 + 0.8 * cx.rand(2)))
            .follow(route, Anim::func(|cx: &Ctx| Ease::InOutSine.apply((cx.life / 1.6) as f32)), false)
            .opacity(Anim::func(|cx: &Ctx| (1.0 - (cx.life / 1.6) as f32).min(cx.life as f32 * 8.0)))
            .blend(Blend::Plus)
            .spawn(5.0, 1.6, None),
    );

    // 4. a circle that morphs into a star and back, spinning
    let circle = Path::circle(Point::ZERO, 60.0);
    let star = Path::star(Point::ZERO, 70.0, 30.0, 5);
    st.add(
        Node::path("morph", Keyframes::new(circle.clone()).key(1.0, star, Ease::InOutCubic).key(2.0, circle, Ease::InOutCubic).forever())
            .fill(Paint::radial(Point::ZERO, 70.0, pink, accent))
            .rotate(Keyframes::new(0.0f32).key(2.0, 72.0, Ease::InOutCubic).forever())
            .at(180.0, 430.0),
    );

    // 5. gradient text, swaying and outlined
    st.add(
        Node::text("title", "easel-gfx", TextStyle::new(64.0).align(Align::Center))
            .fill(Paint::linear(pt(-180.0, 0.0), pt(180.0, 0.0), accent, pink))
            .stroke(Color::WHITE, Stroke::new(1.0))
            .rotate(Anim::func(|cx: &Ctx| 4.0 * (cx.t as f32 * 2.0).sin()))
            .at(480.0, 430.0),
    );
    st
}
