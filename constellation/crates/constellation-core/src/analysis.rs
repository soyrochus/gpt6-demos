use super::*;
use petgraph::{algo::kosaraju_scc, graph::DiGraph};
use std::{cmp::Ordering, collections::BinaryHeap};
pub struct Network<'a> {
    g: &'a Graph,
    index: BTreeMap<&'a str, usize>,
    adj: Vec<Vec<(usize, usize)>>,
    degrees: Vec<[usize; 3]>,
}
#[derive(PartialEq)]
struct Step(f64, usize);
impl Eq for Step {}
impl Ord for Step {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0).then_with(|| o.1.cmp(&self.1))
    }
}
impl PartialOrd for Step {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl<'a> Network<'a> {
    pub fn new(g: &'a Graph) -> Result<Self> {
        let index: BTreeMap<_, _> = g
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.as_str(), i))
            .collect();
        let mut degrees = vec![[0; 3]; g.nodes.len()];
        let mut adj = vec![vec![]; g.nodes.len()];
        for (i, e) in g.edges.iter().enumerate() {
            let a = *index.get(e.source.as_str()).context("missing source")?;
            let b = *index.get(e.target.as_str()).context("missing target")?;
            if e.directed {
                degrees[a][1] += 1;
                degrees[b][0] += 1
            } else {
                degrees[a][2] += 1;
                degrees[b][2] += 1
            }
            adj[a].push((b, i));
            if !e.directed && a != b {
                adj[b].push((a, i))
            }
        }
        Ok(Self {
            g,
            index,
            adj,
            degrees,
        })
    }
    pub fn path(&self, start: &str, end: &str, weight: Option<&str>) -> Result<(f64, Vec<String>)> {
        let s = *self.index.get(start).context("unknown start")?;
        let t = *self.index.get(end).context("unknown end")?;
        if weight.is_none() {
            let mut queue = VecDeque::from([s]);
            let mut prev = vec![None; self.adj.len()];
            prev[s] = Some((s, usize::MAX));
            while let Some(u) = queue.pop_front() {
                if u == t {
                    break;
                }
                for &(v, i) in &self.adj[u] {
                    if prev[v].is_none() {
                        prev[v] = Some((u, i));
                        queue.push_back(v)
                    }
                }
            }
            let mut u = t;
            let mut path = vec![];
            while u != s {
                let (v, i) = prev[u].context("no path")?;
                path.push(self.g.edges[i].id.clone());
                u = v
            }
            path.reverse();
            return Ok((path.len() as f64, path));
        }
        let weights = self
            .g
            .edges
            .iter()
            .map(|e| match weight.and_then(|k| e.properties.get(k)) {
                None if weight.is_none() => Ok(1.),
                None => bail!("missing weight on {}", e.id),
                Some(Value::I64(x)) if *x >= 0 && (*x as f64) as i128 == *x as i128 => {
                    Ok(*x as f64)
                }
                Some(Value::F64(x)) if x.is_finite() && *x >= 0. => Ok(*x),
                _ => bail!("invalid weight on {}", e.id),
            })
            .collect::<Result<Vec<_>>>()?;
        let mut dist = vec![f64::INFINITY; self.adj.len()];
        dist[s] = 0.;
        let mut prev = vec![None; dist.len()];
        let mut heap = BinaryHeap::from([Step(0., s)]);
        while let Some(Step(cost, u)) = heap.pop() {
            if cost > dist[u] {
                continue;
            }
            if u == t {
                break;
            }
            for &(v, i) in &self.adj[u] {
                let cost = cost + weights[i];
                ensure!(cost.is_finite(), "path cost overflow");
                if cost < dist[v] {
                    dist[v] = cost;
                    prev[v] = Some((u, i));
                    heap.push(Step(cost, v))
                }
            }
        }
        ensure!(dist[t].is_finite(), "no path");
        let mut path = vec![];
        let mut u = t;
        while let Some((v, i)) = prev[u] {
            path.push(self.g.edges[i].id.clone());
            u = v
        }
        path.reverse();
        Ok((dist[t], path))
    }
    pub fn degree(&self, id: &str) -> usize {
        self.degree_by_direction(id).iter().sum()
    }
    pub fn degree_by_direction(&self, id: &str) -> [usize; 3] {
        self.index
            .get(id)
            .map(|&i| self.degrees[i])
            .unwrap_or_default()
    }
    pub fn components(&self) -> (usize, usize) {
        let (w, s) = self.component_ids();
        (
            w.values().collect::<BTreeSet<_>>().len(),
            s.values().collect::<BTreeSet<_>>().len(),
        )
    }
    pub fn component_ids(&self) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
        let mut graph = DiGraph::<(), ()>::new();
        let nodes: Vec<_> = self.adj.iter().map(|_| graph.add_node(())).collect();
        for (a, row) in self.adj.iter().enumerate() {
            for &(b, _) in row {
                graph.add_edge(nodes[a], nodes[b], ());
            }
        }
        let labels = |sets: Vec<Vec<petgraph::graph::NodeIndex>>| {
            let mut map = BTreeMap::new();
            for set in sets {
                if let Some(first) = set.iter().map(|n| &self.g.nodes[n.index()].id).min() {
                    for n in &set {
                        map.insert(self.g.nodes[n.index()].id.clone(), first.clone());
                    }
                }
            }
            map
        };
        let strong = labels(kosaraju_scc(&graph));
        let weak = labels(kosaraju_scc(
            &graph.into_edge_type::<petgraph::Undirected>(),
        ));
        (weak, strong)
    }
    pub fn ranks(&self) -> Vec<(String, f64)> {
        self.pagerank().0
    }
    pub fn pagerank(&self) -> (Vec<(String, f64)>, usize, bool) {
        let mut iterations = 0;
        let mut converged = false;
        let n = self.adj.len();
        if n == 0 {
            return (vec![], 0, true);
        }
        let mut r = vec![1. / n as f64; n];
        for _ in 0..100 {
            iterations += 1;
            let sinks: f64 = (0..n)
                .filter(|&i| self.adj[i].is_empty())
                .map(|i| r[i])
                .sum();
            let mut next = vec![(0.15 + 0.85 * sinks) / n as f64; n];
            for (i, row) in self.adj.iter().enumerate() {
                for &(j, _) in row {
                    next[j] += 0.85 * r[i] / row.len() as f64
                }
            }
            let delta: f64 = next.iter().zip(&r).map(|(a, b)| (a - b).abs()).sum();
            r = next;
            if delta <= 1e-6 {
                converged = true;
                break;
            }
        }
        let mut result: Vec<_> = self
            .g
            .nodes
            .iter()
            .zip(r)
            .map(|(n, r)| (n.id.clone(), r))
            .collect();
        result.sort_by(|a, b| b.1.total_cmp(&a.1));
        (result, iterations, converged)
    }
}
