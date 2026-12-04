use crate::Graph;
use std::collections::{BTreeMap, BTreeSet};
pub type Positions = BTreeMap<String, [f64; 3]>;
pub fn seed(i: usize, n: usize, spatial: bool) -> [f64; 3] {
    let a = std::f64::consts::TAU * i as f64 / n.max(1) as f64;
    let r = if n <= 1 { 0. } else { 0.77 };
    if spatial {
        let z = 1. - 2. * (i as f64 + 0.5) / n.max(1) as f64;
        let t = i as f64 * 2.39996323;
        [
            r * (1. - z * z).sqrt() * t.cos(),
            r * (1. - z * z).sqrt() * t.sin(),
            r * z,
        ]
    } else {
        [r * a.cos(), r * a.sin(), 0.]
    }
}
// A cell approximates a distant group by its center of mass. Leaves are
// evaluated exactly, except at the depth limit for coincident coordinates.
struct Cell {
    center: [f64; 3],
    half: f64,
    mass: usize,
    mean: [f64; 3],
    members: Vec<usize>,
    children: Vec<Cell>,
}
impl Cell {
    fn build(points: &[[f64; 3]], ids: Vec<usize>, center: [f64; 3], half: f64, depth: u8) -> Self {
        let mass = ids.len();
        let mean =
            std::array::from_fn(|a| ids.iter().map(|&i| points[i][a]).sum::<f64>() / mass as f64);
        let mut cell = Self {
            center,
            half,
            mass,
            mean,
            members: Vec::new(),
            children: Vec::new(),
        };
        if mass <= 8 || depth == 16 {
            cell.members = ids;
            return cell;
        }
        let mut groups: [Vec<usize>; 8] = Default::default();
        for i in ids {
            let p = points[i];
            let octant = (p[0] >= center[0]) as usize
                + 2 * (p[1] >= center[1]) as usize
                + 4 * (p[2] >= center[2]) as usize;
            groups[octant].push(i)
        }
        for (index, group) in groups.into_iter().enumerate() {
            if !group.is_empty() {
                let next = std::array::from_fn(|a| {
                    center[a]
                        + if index & (1 << a) != 0 {
                            half / 2.
                        } else {
                            -half / 2.
                        }
                });
                cell.children
                    .push(Self::build(points, group, next, half / 2., depth + 1));
            }
        }
        cell
    }
    fn repel(&self, i: usize, points: &[[f64; 3]], k2: f64, force: &mut [f64; 3]) {
        let p = points[i];
        let outside = (0..3).any(|a| (p[a] - self.center[a]).abs() > self.half);
        let delta: [f64; 3] = std::array::from_fn(|a| p[a] - self.mean[a]);
        let squared = delta.iter().map(|x| x * x).sum::<f64>();
        if outside && 4. * self.half * self.half < 0.49 * squared {
            for a in 0..3 {
                force[a] += delta[a] * k2 * self.mass as f64 / squared
            }
            return;
        }
        if self.members.len() > 8 {
            // The depth limit only groups points in a minute region. Remove
            // this point's mass whenever it belongs to that region.
            let weight = self.mass - usize::from(!outside);
            if weight > 0 {
                let d = squared.max(1e-8);
                for a in 0..3 {
                    force[a] += delta[a] * k2 * weight as f64 / d
                }
                if squared < 1e-16 {
                    force[0] += k2 * (i as f64 * 2.39996323).cos();
                    force[1] += k2 * (i as f64 * 2.39996323).sin()
                }
            }
            return;
        }
        for &j in &self.members {
            if i != j {
                let d: [f64; 3] = std::array::from_fn(|a| p[a] - points[j][a]);
                let dist = d.iter().map(|x| x * x).sum::<f64>().max(1e-8);
                for a in 0..3 {
                    force[a] += d[a] * k2 / dist
                }
            }
        }
        for c in &self.children {
            c.repel(i, points, k2, force)
        }
    }
}
pub fn layout(
    graph: Graph,
    mut positions: Positions,
    pins: BTreeSet<String>,
    spatial: bool,
    iterations: usize,
    spacing: f64,
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<Positions> {
    let n = graph.nodes.len();
    let mut points: Vec<_> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, node)| {
            positions
                .get(&node.id)
                .copied()
                .unwrap_or(seed(i, n, spatial))
        })
        .collect();
    let ids: BTreeMap<_, _> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, v)| (v.id.as_str(), i))
        .collect();
    let edges: Vec<_> = graph
        .edges
        .iter()
        .filter_map(|e| Some((*ids.get(e.source.as_str())?, *ids.get(e.target.as_str())?)))
        .collect();
    let iterations = iterations.clamp(1, 1000);
    let spacing = spacing.clamp(0.1, 10.);
    for step in 0..iterations {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        let mut f = vec![[0.; 3]; n];
        let k = 1.5 * spacing / (n.max(1) as f64).sqrt();
        if n > 500 {
            let half = points.iter().flatten().map(|v| v.abs()).fold(1., f64::max) + 1e-6;
            let root = Cell::build(&points, (0..n).collect(), [0.; 3], half, 0);
            for (i, force) in f.iter_mut().enumerate() {
                if i % 64 == 0 && cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    return None;
                }
                root.repel(i, &points, k * k, force);
            }
        } else {
            for i in 0..n {
                for j in 0..i {
                    let mut d: [f64; 3] = std::array::from_fn(|a| points[i][a] - points[j][a]);
                    if d.iter().all(|v| v.abs() < 1e-8) {
                        d[0] = 0.0001 * (1 + i % 3) as f64;
                        d[1] = 0.0001
                    }
                    let dist = d.iter().map(|v| v * v).sum::<f64>().max(1e-8);
                    for a in 0..3 {
                        let repel = k * k * d[a] / dist;
                        f[i][a] += repel;
                        f[j][a] -= repel
                    }
                }
            }
        }
        for &(i, j) in &edges {
            let d: [f64; 3] = std::array::from_fn(|a| points[i][a] - points[j][a]);
            let dist = d.iter().map(|x| x * x).sum::<f64>().sqrt();
            for a in 0..3 {
                let spring = d[a] * dist / k;
                f[i][a] -= spring;
                f[j][a] += spring
            }
        }
        for i in 0..n {
            if pins.contains(&graph.nodes[i].id) {
                continue;
            }
            let cap = 0.035 * (1. - step as f64 / (iterations + 1) as f64);
            for a in 0..if spatial { 3 } else { 2 } {
                points[i][a] += (0.035 * (f[i][a] - points[i][a] * 0.1)).clamp(-cap, cap)
            }
        }
    }
    for (n, p) in graph.nodes.iter().zip(points) {
        positions.insert(n.id.clone(), p);
    }
    Some(positions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Edge, Node};
    use std::sync::atomic::AtomicBool;
    #[test]
    fn deterministic_pinned_coincident_and_cancelled() {
        let mut g = Graph::default();
        for id in ["a", "b", "c", "d"] {
            g.nodes.push(Node {
                id: id.into(),
                labels: vec![],
                properties: Default::default(),
            });
        }
        g.edges.push(Edge {
            id: "e".into(),
            source: "b".into(),
            target: "c".into(),
            directed: true,
            relationship: None,
            properties: Default::default(),
        });
        for spatial in [false, true] {
            let start: Positions = g.nodes.iter().map(|n| (n.id.clone(), [0.; 3])).collect();
            let run = |cancel: bool| {
                layout(
                    g.clone(),
                    start.clone(),
                    ["a".into()].into(),
                    spatial,
                    35,
                    1.,
                    &AtomicBool::new(cancel),
                )
            };
            let out = run(false).unwrap();
            assert_eq!(out, run(false).unwrap());
            assert_eq!(out["a"], start["a"]);
            assert!(out.values().flatten().all(|v| v.is_finite()));
            assert!(run(true).is_none());
        }
    }
}
