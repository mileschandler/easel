//! Where nodes are, and where edges run. Shared by the rasterizer and (in M2) the
//! `follow` and `emit` behaviors, which move particles along edges.

use crate::scene::{Edge, Kind, Scene};
use crate::text::ADVANCE_EM;

/// The shape an edge attaches to, in canvas coordinates (group offsets applied).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    Rect { x: f32, y: f32, w: f32, h: f32 },
    Circle { cx: f32, cy: f32, r: f32 },
    Point { x: f32, y: f32 },
}

impl Anchor {
    pub fn center(&self) -> (f32, f32) {
        match *self {
            Anchor::Rect { x, y, w, h } => (x + w / 2.0, y + h / 2.0),
            Anchor::Circle { cx, cy, .. } => (cx, cy),
            Anchor::Point { x, y } => (x, y),
        }
    }

    /// Distance from the centre to the outline along unit direction (`ux`, `uy`).
    fn reach(&self, ux: f32, uy: f32) -> f32 {
        match *self {
            Anchor::Rect { w, h, .. } => {
                let tx = if ux.abs() > 1e-6 { w / 2.0 / ux.abs() } else { f32::INFINITY };
                let ty = if uy.abs() > 1e-6 { h / 2.0 / uy.abs() } else { f32::INFINITY };
                tx.min(ty)
            }
            Anchor::Circle { r, .. } => r,
            Anchor::Point { .. } => 0.0,
        }
    }
}

pub fn anchor(scene: &Scene, id: &str) -> Option<Anchor> {
    let (n, ox, oy) = scene.find_with_offset(id)?;
    let s = &n.spec;
    let (x, y) = (s.x.unwrap_or(0.0) + ox, s.y.unwrap_or(0.0) + oy);
    Some(match n.kind {
        Kind::Rect => Anchor::Rect { x, y, w: s.w.unwrap_or(0.0), h: s.h.unwrap_or(0.0) },
        Kind::Image | Kind::Svg => match (s.w, s.h) {
            (Some(w), Some(h)) => Anchor::Rect { x, y, w, h },
            _ => Anchor::Point { x, y },
        },
        Kind::Circle | Kind::Globe => Anchor::Circle { cx: x, cy: y, r: s.r.unwrap_or(0.0) },
        Kind::Line => Anchor::Point { x: (x + s.x2.unwrap_or(0.0) + ox) / 2.0, y: (y + s.y2.unwrap_or(0.0) + oy) / 2.0 },
        Kind::Text => {
            // Hack is monospaced, so the box is exact without measuring glyphs.
            let size = s.size.unwrap_or(16.0);
            let w = n.caption().unwrap_or("").chars().count() as f32 * ADVANCE_EM * size;
            let left = match s.align.as_deref() {
                Some("center") => x - w / 2.0,
                Some("right") => x - w,
                _ => x,
            };
            Anchor::Rect { x: left, y: y - size * 0.6, w, h: size * 1.2 }
        }
        Kind::Path | Kind::Group => Anchor::Point { x, y },
    })
}

/// Gap left between an edge's end and the node outline.
pub const EDGE_GAP: f32 = 3.0;

/// Start and end of an edge: centre to centre, trimmed to each node's outline.
pub fn edge_endpoints(scene: &Scene, e: &Edge) -> Option<((f32, f32), (f32, f32))> {
    let (a, b) = (anchor(scene, &e.from)?, anchor(scene, &e.to)?);
    let (ca, cb) = (a.center(), b.center());
    let (dx, dy) = (cb.0 - ca.0, cb.1 - ca.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-3 {
        return Some((ca, cb));
    }
    let (ux, uy) = (dx / len, dy / len);
    let ra = a.reach(ux, uy) + EDGE_GAP;
    let rb = b.reach(ux, uy) + EDGE_GAP;
    if ra + rb >= len {
        return Some((ca, cb)); // overlapping nodes: run centre to centre
    }
    Some(((ca.0 + ux * ra, ca.1 + uy * ra), (cb.0 - ux * rb, cb.1 - uy * rb)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_stop_at_node_outlines() {
        let s = Scene::parse(r#"{"nodes":[
            {"id":"a","type":"rect","x":0,"y":0,"w":100,"h":50},
            {"id":"b","type":"circle","x":300,"y":25,"r":20}],
            "edges":[["a","b"]]}"#)
        .unwrap();
        let (p, q) = edge_endpoints(&s, &s.edges[0]).unwrap();
        assert_eq!(p, (100.0 + EDGE_GAP, 25.0));
        assert_eq!(q, (280.0 - EDGE_GAP, 25.0));
    }
}
