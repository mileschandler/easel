//! Behavior parameters: parsed and checked when a behavior is attached, so the agent hears
//! about a typo at once rather than seeing nothing move.

use resvg::tiny_skia::Path;
use serde_json::{Map, Value};

use crate::color::{parse_paint, Paint, Rgba, Theme};
use crate::scene::{parse_path, Error, Kind, Scene, Target};

/// Most particles in flight at once, across all emitters. Exceeding it is an error, not a slowdown.
pub const MAX_PARTICLES: usize = 2000;
/// Highest emit rate per emitter, particles per second.
pub const MAX_RATE: f32 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ease {
    Linear,
    In,
    Out,
    InOut,
}

impl Ease {
    pub const NAMES: &'static str = "linear, in, out, in-out";

    pub fn parse(s: &str) -> Option<Ease> {
        Some(match s {
            "linear" => Ease::Linear,
            "in" | "ease-in" => Ease::In,
            "out" | "ease-out" => Ease::Out,
            "in-out" | "inout" | "ease-in-out" | "ease" => Ease::InOut,
            _ => return None,
        })
    }

    /// Map linear progress 0..1 to eased progress 0..1 (cubic curves).
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Linear => t,
            Ease::In => t * t * t,
            Ease::Out => 1.0 - (1.0 - t).powi(3),
            Ease::InOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TweenValue {
    Num(f32),
    Color(Rgba),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Dot,
    Square,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Travel {
    Ms(f32),
    /// Canvas units per second.
    Speed(f32),
}

#[derive(Clone, Debug)]
pub enum FollowPath {
    Edge(String, String),
    Data(String, Path),
}

/// What happens when a one-shot particle arrives.
#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    Flash { node: Option<String>, color: Rgba, ms: f32 },
    Patch { id: String, props: Map<String, Value> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct EmitSpec {
    /// Particles per second; 0 for a one-shot `emit` op.
    pub rate: f32,
    pub shape: Shape,
    pub color: Rgba,
    /// Radius (dot) or half the side (square), canvas units.
    pub size: f32,
    pub travel: Travel,
    /// 0..1: how much spawn intervals vary (seeded, so runs repeat exactly).
    pub jitter: f32,
    pub label: Option<String>,
    pub then: Vec<Then>,
}

#[derive(Clone, Debug)]
pub enum BehaviorSpec {
    /// Degrees per second: turns a globe's longitude, rotates anything else.
    Spin { rate: f32 },
    /// Opacity (and optionally scale) breathing.
    Pulse { period: f32, min: f32, scale: f32 },
    Tween { prop: String, from: Option<TweenValue>, to: TweenValue, ms: f32, ease: Ease },
    Follow { path: FollowPath, ms: f32, ease: Ease, remove: bool, looped: bool },
    Emit(EmitSpec),
    Flash { color: Rgba, ms: f32 },
}

impl PartialEq for BehaviorSpec {
    fn eq(&self, other: &Self) -> bool {
        format!("{self:?}") == format!("{other:?}")
    }
}

impl BehaviorSpec {
    /// Continuous behaviors run until cleared; one-shots end by themselves.
    pub fn is_continuous(&self) -> bool {
        match self {
            BehaviorSpec::Spin { .. } | BehaviorSpec::Pulse { .. } => true,
            BehaviorSpec::Emit(e) => e.rate > 0.0,
            BehaviorSpec::Follow { looped, .. } => *looped,
            BehaviorSpec::Tween { .. } | BehaviorSpec::Flash { .. } => false,
        }
    }

    pub fn parse(name: &str, params: &Value, at: &str) -> Result<BehaviorSpec, Error> {
        let at_name = format!("{at}: {name}");
        let mut p = Params::new(params, &at_name)?;
        let spec = match name {
            "spin" => BehaviorSpec::Spin { rate: p.num("rate", Some(30.0), -3600.0, 3600.0)? },
            "pulse" => BehaviorSpec::Pulse {
                period: p.num("period", Some(1200.0), 50.0, 600_000.0)?,
                min: p.num("min", Some(0.35), 0.0, 1.0)?,
                scale: p.num("scale", Some(0.0), 0.0, 1.0)?,
            },
            "tween" => {
                let prop = p.string("prop")?.ok_or_else(|| p.err("needs \"prop\" (the property to animate)"))?;
                if !TWEEN_PROPS.contains(&prop.as_str()) {
                    return Err(p.err(&format!("can't animate \"{prop}\"; tween works on {}", TWEEN_PROPS.join(", "))));
                }
                let is_color = matches!(prop.as_str(), "fill" | "stroke");
                let to = p.tween_value("to", is_color)?.ok_or_else(|| p.err("needs \"to\""))?;
                let from = p.tween_value("from", is_color)?;
                BehaviorSpec::Tween { prop, from, to, ms: p.num("ms", Some(400.0), 1.0, 3_600_000.0)?, ease: p.ease(Ease::InOut)? }
            }
            "follow" => {
                let raw = p.string("path")?.ok_or_else(|| p.err("needs \"path\": \"edge:a->b\" or SVG path data"))?;
                let path = match Target::parse(&raw) {
                    Target::Edge(a, b) => FollowPath::Edge(a, b),
                    Target::Node(_) => FollowPath::Data(raw.clone(), parse_path(&raw).map_err(|e| p.err(&e))?),
                };
                BehaviorSpec::Follow {
                    path,
                    ms: p.num("ms", Some(1000.0), 1.0, 3_600_000.0)?,
                    ease: p.ease(Ease::Linear)?,
                    remove: p.bool("remove", false)?,
                    looped: p.bool("loop", false)?,
                }
            }
            "emit" => BehaviorSpec::Emit(EmitSpec::parse_from(&mut p, false)?),
            "flash" => BehaviorSpec::Flash { color: p.color("color", "accent")?, ms: p.num("ms", Some(500.0), 1.0, 60_000.0)? },
            _ => unreachable!("checked by Behavior::from_value"),
        };
        p.done()?;
        Ok(spec)
    }

    /// Check the behavior suits its target: emit needs an edge, the rest a node of a fitting kind.
    pub fn check_target(&self, scene: &Scene, on: &Target, at: &str) -> Result<(), Error> {
        let fail = |m: String| Err(Error(format!("{at}: {m}")));
        match (self, on) {
            (BehaviorSpec::Emit(_), Target::Edge(a, b)) => {
                if scene.edge(a, b).is_none() {
                    return fail(format!("unknown edge \"{a}->{b}\""));
                }
            }
            (BehaviorSpec::Emit(_), Target::Node(n)) => {
                return fail(format!("emit runs along an edge: use \"on\":\"edge:a->b\", not \"{n}\""))
            }
            (_, Target::Edge(a, b)) => return fail(format!("this behavior needs a node, not edge {a}->{b}")),
            (spec, Target::Node(id)) => {
                let Some(node) = scene.find(id) else { return fail(format!("unknown node \"{id}\"")) };
                match spec {
                    BehaviorSpec::Spin { .. } if node.kind == Kind::Text => {
                        return fail(format!("text can't spin (node \"{id}\")"))
                    }
                    BehaviorSpec::Tween { prop, .. } if !node.kind.accepts(prop) => {
                        return fail(format!("{} has no \"{prop}\" to tween (node \"{id}\")", node.kind.name()))
                    }
                    BehaviorSpec::Follow { path: FollowPath::Edge(a, b), .. } if scene.edge(a, b).is_none() => {
                        return fail(format!("follow: unknown edge \"{a}->{b}\""))
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

/// Props a tween can animate (numbers, then colours).
pub const TWEEN_PROPS: &[&str] = &[
    "x", "y", "w", "h", "r", "x2", "y2", "opacity", "width", "size", "lon", "lat", "rotate", "scale", "fill", "stroke",
];

impl EmitSpec {
    /// Parse emit params. `one_shot` is the `emit` op: no rate, but label and then are allowed.
    pub fn parse_from(p: &mut Params, one_shot: bool) -> Result<EmitSpec, Error> {
        let rate = if one_shot { 0.0 } else { p.num("rate", Some(2.0), 0.01, MAX_RATE)? };
        let shape = match p.string("shape")?.as_deref() {
            None | Some("dot") => Shape::Dot,
            Some("square") => Shape::Square,
            Some(s) => return Err(p.err(&format!("unknown shape \"{s}\"; use dot or square"))),
        };
        let color = p.color("color", "accent")?;
        let size = p.num("size", Some(5.0), 0.5, 100.0)?;
        let travel = match (p.has("ms"), p.has("speed")) {
            (true, true) => return Err(p.err("give \"ms\" or \"speed\", not both")),
            (true, false) => Travel::Ms(p.num("ms", None, 1.0, 3_600_000.0)?),
            (false, _) => Travel::Speed(p.num("speed", Some(220.0), 1.0, 100_000.0)?),
        };
        let jitter = p.num("jitter", Some(0.0), 0.0, 1.0)?;
        let (label, then) = if one_shot {
            (p.string("label")?, p.then()?)
        } else {
            (p.string("label")?, Vec::new())
        };
        Ok(EmitSpec { rate, shape, color, size, travel, jitter, label, then })
    }

    /// Travel time in ms for a path of `len` canvas units.
    pub fn travel_ms(&self, len: f32) -> f32 {
        match self.travel {
            Travel::Ms(ms) => ms,
            Travel::Speed(s) => (len / s * 1000.0).max(1.0),
        }
    }
}

/// A behavior's parameter object, with typed getters that record which keys were used,
/// so `done()` can reject the rest.
pub struct Params<'a> {
    obj: Map<String, Value>,
    used: Vec<&'static str>,
    at: &'a str,
}

impl<'a> Params<'a> {
    pub fn new(v: &Value, at: &'a str) -> Result<Params<'a>, Error> {
        match v {
            Value::Object(o) => Ok(Params { obj: o.clone(), used: Vec::new(), at }),
            Value::Null => Ok(Params { obj: Map::new(), used: Vec::new(), at }),
            _ => Err(Error(format!("{at}: parameters must be an object, e.g. {{}}"))),
        }
    }

    /// Params from an op line: every key except the listed ones.
    pub fn from_op(o: &Map<String, Value>, skip: &[&str], at: &'a str) -> Params<'a> {
        let obj = o.iter().filter(|(k, _)| !skip.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
        Params { obj, used: Vec::new(), at }
    }

    pub fn err(&self, msg: &str) -> Error {
        Error(format!("{}: {msg}", self.at))
    }

    fn take(&mut self, key: &'static str) -> Option<&Value> {
        self.used.push(key);
        self.obj.get(key).filter(|v| !v.is_null())
    }

    pub fn has(&self, key: &str) -> bool {
        self.obj.get(key).is_some_and(|v| !v.is_null())
    }

    /// A number in [lo, hi]; a missing key gives `default`, or an error if there is none.
    pub fn num(&mut self, key: &'static str, default: Option<f32>, lo: f32, hi: f32) -> Result<f32, Error> {
        let at = self.at;
        match self.take(key) {
            None => default.ok_or_else(|| Error(format!("{at}: needs \"{key}\""))),
            Some(v) => {
                let n = v.as_f64().ok_or_else(|| Error(format!("{at}: \"{key}\" must be a number")))? as f32;
                if !(lo..=hi).contains(&n) {
                    return Err(Error(format!("{at}: \"{key}\" must be between {lo} and {hi} (got {n})")));
                }
                Ok(n)
            }
        }
    }

    pub fn string(&mut self, key: &'static str) -> Result<Option<String>, Error> {
        let at = self.at;
        match self.take(key) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(Error(format!("{at}: \"{key}\" must be a string"))),
        }
    }

    pub fn bool(&mut self, key: &'static str, default: bool) -> Result<bool, Error> {
        let at = self.at;
        match self.take(key) {
            None => Ok(default),
            Some(Value::Bool(b)) => Ok(*b),
            Some(_) => Err(Error(format!("{at}: \"{key}\" must be true or false"))),
        }
    }

    pub fn color(&mut self, key: &'static str, default: &str) -> Result<Rgba, Error> {
        let at = self.at;
        let s = self.string(key)?.unwrap_or_else(|| default.to_string());
        match parse_paint(&s).map_err(|e| Error(format!("{at}: {e}")))? {
            Paint::Color(c) => Ok(c),
            Paint::None => Ok(Rgba { a: 0, ..Theme::get("bg") }),
        }
    }

    pub fn ease(&mut self, default: Ease) -> Result<Ease, Error> {
        match self.string("ease")? {
            None => Ok(default),
            Some(s) => Ease::parse(&s).ok_or_else(|| self.err(&format!("unknown ease \"{s}\"; use {}", Ease::NAMES))),
        }
    }

    fn tween_value(&mut self, key: &'static str, color: bool) -> Result<Option<TweenValue>, Error> {
        let at = self.at;
        match self.take(key).cloned() {
            None => Ok(None),
            Some(Value::Number(n)) if !color => Ok(Some(TweenValue::Num(n.as_f64().unwrap_or(0.0) as f32))),
            Some(Value::String(s)) if color => match parse_paint(&s).map_err(|e| Error(format!("{at}: {e}")))? {
                Paint::Color(c) => Ok(Some(TweenValue::Color(c))),
                Paint::None => Err(Error(format!("{at}: \"{key}\" can't be none; tween opacity instead"))),
            },
            Some(_) if color => Err(Error(format!("{at}: \"{key}\" must be a colour"))),
            Some(_) => Err(Error(format!("{at}: \"{key}\" must be a number"))),
        }
    }

    /// `then`: {"flash":{...}} / {"patch":{...}}, or a list of them.
    fn then(&mut self) -> Result<Vec<Then>, Error> {
        let at = self.at;
        let Some(v) = self.take("then").cloned() else { return Ok(Vec::new()) };
        let items = match v {
            Value::Array(a) => a,
            other => vec![other],
        };
        let mut out = Vec::new();
        for item in items {
            let o = item.as_object().ok_or_else(|| Error(format!("{at}: \"then\" items look like {{\"flash\":{{\"node\":\"w2\"}}}}")))?;
            for (k, v) in o {
                let sub = format!("{at}: then.{k}");
                match k.as_str() {
                    "flash" => {
                        let mut p = Params::new(v, &sub)?;
                        let t = Then::Flash { node: p.string("node")?, color: p.color("color", "accent")?, ms: p.num("ms", Some(500.0), 1.0, 60_000.0)? };
                        p.done()?;
                        out.push(t);
                    }
                    "patch" => {
                        let o = v.as_object().ok_or_else(|| Error(format!("{sub}: must be an object with \"id\"")))?;
                        let id = o.get("id").and_then(Value::as_str).ok_or_else(|| Error(format!("{sub}: needs \"id\"")))?;
                        out.push(Then::Patch { id: id.to_string(), props: o.clone() });
                    }
                    _ => return Err(Error(format!("{at}: unknown \"then\" action \"{k}\"; use flash or patch"))),
                }
            }
        }
        Ok(out)
    }

    /// Reject keys no getter asked for.
    pub fn done(&self) -> Result<(), Error> {
        if let Some(k) = self.obj.keys().find(|k| !self.used.contains(&k.as_str())) {
            let mut ok: Vec<&str> = self.used.clone();
            ok.dedup();
            let list = if ok.is_empty() { "none".to_string() } else { ok.join(", ") };
            return Err(Error(format!("{}: unknown parameter \"{k}\"; accepts {list}", self.at)));
        }
        Ok(())
    }
}
