//! Layered placement for directed graphs. Scene edges retain their IDs and styling.
use super::{geom::P, Engine, R};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const LAYER_GAP: f64 = 64.0;
const NODE_GAP: f64 = 28.0;
const MARGIN: f64 = 24.0;

#[derive(Clone, Copy)]
pub(super) enum Direction {
    Right,
    Down,
}

impl Direction {
    pub(super) fn parse(layout: &Value) -> R<Self> {
        if layout == "graph" {
            return Ok(Self::Right);
        }
        let options = layout
            .as_object()
            .filter(|o| o.get("type").and_then(Value::as_str) == Some("graph"))
            .ok_or(
                "scene layout must be \"graph\" or {\"type\":\"graph\",\"direction\":\"down\"}",
            )?;
        for key in options.keys() {
            if key != "direction" && key != "type" {
                return Err(format!("unknown graph layout option \"{key}\""));
            }
        }
        match options.get("direction") {
            None => Ok(Self::Right),
            Some(v) if v == "right" => Ok(Self::Right),
            Some(v) if v == "down" => Ok(Self::Down),
            _ => Err("graph direction must be \"right\" or \"down\"".into()),
        }
    }

    fn axes(self, (x, y): P) -> P {
        match self {
            Self::Right => (x, y),
            Self::Down => (y, x),
        }
    }
}

impl Engine {
    pub(super) fn place_graph(
        &mut self,
        nodes: &[Value],
        edges: Option<&Value>,
        direction: Direction,
        explicit_canvas: bool,
    ) -> R<Vec<(bool, Value)>> {
        let mut items = Vec::new();
        let mut ids = HashMap::new();
        for raw in self.expand_list(nodes)? {
            let mut node = match self.lets_in(&raw) {
                Value::String(id) => json!({"id": id}),
                other => other,
            };
            let id = node
                .get("id")
                .and_then(Value::as_str)
                .ok_or("each graph node needs a string id")?
                .to_owned();
            if ids.insert(id.clone(), items.len()).is_some() {
                return Err(format!("duplicate graph node \"{id}\""));
            }
            let props = node.as_object_mut().expect("object with id");
            if !props.contains_key("type") && !props.contains_key("layout") {
                props.insert("type".into(), json!("rect"));
            }
            if props.get("type").and_then(Value::as_str) == Some("rect")
                && !props.contains_key("layout")
            {
                let font_size = props.get("size").and_then(Value::as_f64).unwrap_or(16.0);
                let label = props.entry("label").or_insert(json!(id));
                let lines: Vec<_> = label.as_str().unwrap_or(&id).split('\n').collect();
                let width = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f64
                    * font_size
                    * 0.72
                    + 32.0;
                let height = lines.len() as f64 * font_size * 1.4 + 18.0;
                props.entry("w").or_insert(json!(width.ceil().max(80.0)));
                props.entry("h").or_insert(json!(height.ceil().max(44.0)));
            }
            let mut item = self.prep(node)?;
            self.measure(&mut item, (None, None));
            let measurable = match item.kind.as_deref() {
                Some("line") => item.size.0 > 0.0 || item.size.1 > 0.0,
                Some(_) => item.size.0 > 0.0 && item.size.1 > 0.0,
                None => false,
            };
            if !measurable {
                return Err(format!(
                    "graph node \"{id}\" needs a drawable shape with measurable dimensions"
                ));
            }
            items.push(item);
        }
        let mut graph = Graph::new(items.len());
        if let Some(edges) = edges {
            for edge in edges.as_array().ok_or("graph edges must be a list")? {
                let (from, to) = match edge.as_array().map(Vec::as_slice) {
                    Some([from, to]) => (from.as_str(), to.as_str()),
                    _ => (edge["from"].as_str(), edge["to"].as_str()),
                };
                let index = |id: Option<&str>| -> R<usize> {
                    let id = id.ok_or("a graph edge needs two string endpoints")?;
                    ids.get(id)
                        .copied()
                        .ok_or_else(|| format!("unknown graph endpoint \"{id}\""))
                };
                graph.connect(index(from)?, index(to)?)?;
            }
        }
        let sizes: Vec<_> = items.iter().map(|item| direction.axes(item.size)).collect();
        let (positions, bounds) = graph.place(&sizes, direction, self.world);
        let minimum = if explicit_canvas || items.is_empty() {
            self.world
        } else {
            (0.0, 0.0)
        };
        self.world = (
            minimum.0.max(bounds.0 + 2.0 * MARGIN),
            minimum.1.max(bounds.1 + 2.0 * MARGIN),
        );
        let offset = (
            (self.world.0 - bounds.0) / 2.0,
            (self.world.1 - bounds.1) / 2.0,
        );
        let mut placed = Vec::new();
        for (item, (x, y)) in items.into_iter().zip(positions) {
            let screen = item.screen;
            self.place(
                item,
                Some((x + offset.0, y + offset.1)),
                screen,
                &mut placed,
            )?;
        }
        Ok(placed)
    }
}

struct Graph {
    outgoing: Vec<Vec<usize>>,
    incoming: Vec<Vec<usize>>,
}

impl Graph {
    fn new(n: usize) -> Self {
        Self {
            outgoing: vec![vec![]; n],
            incoming: vec![vec![]; n],
        }
    }

    fn connect(&mut self, from: usize, to: usize) -> R<()> {
        if from == to {
            return Err("a graph edge must join two different nodes".into());
        }
        if self.outgoing[from].contains(&to) {
            return Err("duplicate graph edge".into());
        }
        self.outgoing[from].push(to);
        self.incoming[to].push(from);
        Ok(())
    }

    // DFS finishing order is topological after excluding back edges. Keep those
    // edges in the scene; only forward edges constrain longest-path ranks.
    fn ranks(&self) -> Vec<usize> {
        let n = self.outgoing.len();
        let mut seen = vec![false; n];
        let mut finished = Vec::with_capacity(n);
        for root in 0..n {
            if seen[root] {
                continue;
            }
            seen[root] = true;
            let mut stack = vec![(root, 0)];
            while let Some((node, next)) = stack.last_mut() {
                if let Some(&child) = self.outgoing[*node].get(*next) {
                    *next += 1;
                    if !seen[child] {
                        seen[child] = true;
                        stack.push((child, 0));
                    }
                } else {
                    finished.push(*node);
                    stack.pop();
                }
            }
        }
        let mut rank = vec![0; n];
        let mut processed = vec![false; n];
        for node in finished.into_iter().rev() {
            processed[node] = true;
            for &child in &self.outgoing[node] {
                if !processed[child] {
                    rank[child] = rank[child].max(rank[node] + 1);
                }
            }
        }
        rank
    }

    fn components(&self) -> Vec<Vec<usize>> {
        let mut seen = HashSet::new();
        let mut components = Vec::new();
        for root in 0..self.outgoing.len() {
            if !seen.insert(root) {
                continue;
            }
            let mut group = vec![root];
            let mut i = 0;
            while i < group.len() {
                let node = group[i];
                for &other in self.outgoing[node].iter().chain(&self.incoming[node]) {
                    if seen.insert(other) {
                        group.push(other);
                    }
                }
                i += 1;
            }
            group.sort_unstable();
            components.push(group);
        }
        components
    }

    fn place(&self, sizes: &[P], direction: Direction, world: P) -> (Vec<P>, P) {
        let rank = self.ranks();
        let mut positions = vec![(0.0, 0.0); sizes.len()];
        let mut order = vec![0; sizes.len()];
        let mut blocks = Vec::new();
        for nodes in self.components() {
            let mut layers =
                vec![Vec::new(); 1 + nodes.iter().map(|&n| rank[n]).max().unwrap_or(0)];
            for &node in &nodes {
                order[node] = layers[rank[node]].len();
                layers[rank[node]].push(node);
            }
            // Sweep from both ends so fan-outs and fan-ins both influence ordering.
            for pass in 0..4 {
                for i in 0..layers.len() {
                    let forward = pass % 2 == 0;
                    let layer = if forward { i } else { layers.len() - 1 - i };
                    layers[layer].sort_by_cached_key(|&n| {
                        let neighbors = if forward {
                            &self.incoming[n]
                        } else {
                            &self.outgoing[n]
                        };
                        let (sum, count) = neighbors
                            .iter()
                            .filter(|&&m| {
                                if forward {
                                    rank[m] < layer
                                } else {
                                    rank[m] > layer
                                }
                            })
                            .fold((0, 0), |(sum, count), &m| (sum + order[m], count + 1));
                        if count == 0 {
                            order[n] * 1024
                        } else {
                            sum * 1024 / count
                        }
                    });
                    for (slot, &node) in layers[layer].iter().enumerate() {
                        order[node] = slot;
                    }
                }
            }
            let breadth = |layer: &[usize]| {
                layer.iter().map(|&n| sizes[n].1).sum::<f64>()
                    + NODE_GAP * layer.len().saturating_sub(1) as f64
            };
            // A shortcut or feedback edge through a chain would otherwise run through
            // the middle of each intervening card. Keep singleton layers off its axis.
            let mut spans = vec![0i64; layers.len()];
            for &n in &nodes {
                for &m in &self.outgoing[n] {
                    let (lo, hi) = (rank[n].min(rank[m]), rank[n].max(rank[m]));
                    if hi > lo + 1 {
                        spans[lo + 1] += 1;
                        spans[hi] -= 1;
                    }
                }
            }
            let mut active = 0;
            let mut cross = 0.0_f64;
            let mut offsets = Vec::new();
            for (layer, delta) in layers.iter().zip(spans) {
                active += delta;
                let width = breadth(layer);
                let offset = if layer.len() == 1 && active > 0 {
                    (width + NODE_GAP) / 2.0
                } else {
                    0.0
                };
                offsets.push(offset);
                cross = cross.max(width + 2.0 * offset);
            }
            let mut main = 0.0;
            for (layer, offset) in layers.iter().zip(offsets) {
                let thickness = layer.iter().map(|&n| sizes[n].0).fold(0.0, f64::max);
                let mut cursor = (cross - breadth(layer)) / 2.0 + offset;
                for &n in layer {
                    positions[n] = direction.axes((main + (thickness - sizes[n].0) / 2.0, cursor));
                    cursor += sizes[n].1 + NODE_GAP;
                }
                main += thickness + LAYER_GAP;
            }
            blocks.push((nodes, direction.axes((main - LAYER_GAP, cross))));
        }
        // Pack disconnected components into shelves near the canvas aspect ratio.
        let area: f64 = blocks
            .iter()
            .map(|(_, (w, h))| (w + NODE_GAP) * (h + NODE_GAP))
            .sum();
        let wrap = (area * world.0 / world.1).sqrt();
        let (mut x, mut y, mut row_h, mut width) = (0.0, 0.0, 0.0_f64, 0.0_f64);
        for (nodes, (w, h)) in blocks {
            if x > 0.0 && x + w > wrap {
                x = 0.0;
                y += row_h + NODE_GAP;
                row_h = 0.0;
            }
            for n in nodes {
                positions[n].0 += x;
                positions[n].1 += y;
            }
            width = width.max(x + w);
            row_h = row_h.max(h);
            x += w + NODE_GAP;
        }
        (positions, (width, y + row_h))
    }
}
