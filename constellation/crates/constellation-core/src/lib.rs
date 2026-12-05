use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub mod analysis;
pub mod conversion;
pub type Props = BTreeMap<String, Value>;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "value",
    rename_all = "lowercase",
    deny_unknown_fields
)]
pub enum Value {
    Null(()),
    Bool(bool),
    I64(#[serde(with = "decimal")] i64),
    F64(f64),
    String(String),
    Date(String),
    Timestamp(String),
    List(Vec<Value>),
    Map(Props),
    Vector(Vec<f32>),
}
mod decimal {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(x: &i64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&x.to_string())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
        let s = String::deserialize(d)?;
        let x: i64 = s.parse().map_err(serde::de::Error::custom)?;
        if x.to_string() != s {
            return Err(serde::de::Error::custom("expected canonical i64 string"));
        }
        Ok(x)
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    pub labels: Vec<String>,
    pub properties: Props,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub directed: bool,
    pub relationship: Option<String>,
    pub properties: Props,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    pub properties: Props,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}
fn name(s: &str) -> Result<()> {
    ensure!(
        !s.is_empty() && s.len() <= 1024,
        "identifier must be 1–1024 bytes"
    );
    Ok(())
}
fn props(p: &mut Props, d: usize, budget: &mut usize) -> Result<()> {
    ensure!(p.len() <= 100000, "map exceeds 100000 entries");
    for (k, v) in p {
        name(k)?;
        *budget += k.len();
        value(v, d, budget).with_context(|| format!("property {k:?}"))?
    }
    Ok(())
}
fn value(v: &mut Value, d: usize, budget: &mut usize) -> Result<()> {
    ensure!(d <= 32, "property nesting exceeds 32");
    *budget += 16;
    match v {
        Value::String(s) => {
            ensure!(s.len() <= 1 << 20, "string too long");
            *budget += s.len()
        }
        Value::Date(s) => {
            let date = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")?;
            ensure!(s.len() == 10 && date.to_string() == *s, "invalid date")
        }
        Value::Timestamp(s) => {
            use chrono::Timelike;
            let t = chrono::DateTime::parse_from_rfc3339(s)?;
            ensure!(
                t.nanosecond() < 1_000_000_000
                    && s.split_once('.').is_none_or(|(_, f)| f
                        .chars()
                        .take_while(char::is_ascii_digit)
                        .count()
                        <= 6),
                "unsupported leap second or timestamp precision"
            );
            *s = t
                .to_utc()
                .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
        }
        Value::F64(x) => ensure!(x.is_finite(), "nonfinite float"),
        Value::Vector(xs) => {
            ensure!(
                xs.len() <= 4096 && xs.iter().all(|x| x.is_finite()),
                "invalid vector"
            );
            *budget += xs.len() * 4
        }
        Value::List(xs) => {
            ensure!(xs.len() <= 100000, "list too large");
            for x in xs {
                value(x, d + 1, budget)?
            }
        }
        Value::Map(m) => props(m, d + 1, budget)?,
        _ => {}
    }
    ensure!(*budget <= 32 << 20, "decoded property budget exceeded");
    Ok(())
}
impl Graph {
    pub fn validate(&mut self) -> Result<()> {
        ensure!(
            self.nodes.len() <= 100000 && self.edges.len() <= 400000,
            "document exceeds node/edge limits"
        );
        let mut budget = 0;
        props(&mut self.properties, 0, &mut budget)?;
        self.nodes.sort_by(|a, b| a.id.cmp(&b.id));
        self.edges.sort_by(|a, b| a.id.cmp(&b.id));
        let mut ids = BTreeSet::new();
        for n in &mut self.nodes {
            name(&n.id)?;
            ensure!(ids.insert(n.id.as_str()), "duplicate node {}", n.id);
            n.labels.sort();
            ensure!(
                !n.labels.windows(2).any(|p| p[0] == p[1]),
                "duplicate label on {}",
                n.id
            );
            for l in &n.labels {
                name(l)?
            }
            props(&mut n.properties, 0, &mut budget).with_context(|| format!("node {}", n.id))?;
        }
        let mut edges = BTreeSet::new();
        for e in &mut self.edges {
            name(&e.id)?;
            ensure!(edges.insert(&e.id), "duplicate edge {}", e.id);
            ensure!(
                ids.contains(e.source.as_str()) && ids.contains(e.target.as_str()),
                "edge {} has missing endpoint",
                e.id
            );
            if let Some(t) = &e.relationship {
                name(t)?
            }
            props(&mut e.properties, 0, &mut budget).with_context(|| format!("edge {}", e.id))?;
        }
        Ok(())
    }
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes
            .binary_search_by(|n| n.id.as_str().cmp(id))
            .ok()
            .map(|i| &self.nodes[i])
    }
}
impl Node {
    pub fn caption(&self) -> &str {
        match self.properties.get("name") {
            Some(Value::String(s)) => s,
            _ => &self.id,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Edit {
    Append(Graph),
    RemoveAppended {
        nodes: BTreeSet<String>,
        edges: BTreeSet<String>,
        keys: BTreeSet<String>,
    },
    AddNode(Node),
    AddEdge(Edge),
    SetNode(Node),
    SetEdge(Edge),
    RemoveNode(String),
    RemoveEdge(String),
}
impl Edit {
    fn apply(self, g: &mut Graph) -> Result<Vec<Edit>> {
        Ok(match self {
            Self::Append(other) => {
                ensure!(
                    other
                        .properties
                        .keys()
                        .all(|k| !g.properties.contains_key(k)),
                    "incoming graph property collides with existing key"
                );
                let reverse = Self::RemoveAppended {
                    nodes: other.nodes.iter().map(|n| n.id.clone()).collect(),
                    edges: other.edges.iter().map(|e| e.id.clone()).collect(),
                    keys: other.properties.keys().cloned().collect(),
                };
                g.nodes.extend(other.nodes);
                g.edges.extend(other.edges);
                g.properties.extend(other.properties);
                vec![reverse]
            }
            Self::RemoveAppended { nodes, edges, keys } => {
                let mut removed = Graph {
                    nodes: g.nodes.extract_if(.., |n| nodes.contains(&n.id)).collect(),
                    edges: g.edges.extract_if(.., |e| edges.contains(&e.id)).collect(),
                    ..Default::default()
                };
                for k in keys {
                    if let Some(v) = g.properties.remove(&k) {
                        removed.properties.insert(k, v);
                    }
                }
                vec![Self::Append(removed)]
            }
            Self::AddNode(n) => {
                ensure!(
                    !g.nodes.iter().any(|v| v.id == n.id),
                    "duplicate node {}",
                    n.id
                );
                let undo = Self::RemoveNode(n.id.clone());
                g.nodes.push(n);
                vec![undo]
            }
            Self::AddEdge(e) => {
                ensure!(
                    !g.edges.iter().any(|v| v.id == e.id),
                    "duplicate edge {}",
                    e.id
                );
                let undo = Self::RemoveEdge(e.id.clone());
                g.edges.push(e);
                vec![undo]
            }
            Self::SetNode(n) => {
                let item = g
                    .nodes
                    .iter_mut()
                    .find(|v| v.id == n.id)
                    .context("unknown node")?;
                vec![Self::SetNode(std::mem::replace(item, n))]
            }
            Self::SetEdge(e) => {
                let item = g
                    .edges
                    .iter_mut()
                    .find(|v| v.id == e.id)
                    .context("unknown edge")?;
                vec![Self::SetEdge(std::mem::replace(item, e))]
            }
            Self::RemoveNode(id) => {
                let pos = g
                    .nodes
                    .iter()
                    .position(|v| v.id == id)
                    .context("unknown node")?;
                let mut restore = vec![Self::AddNode(g.nodes.remove(pos))];
                g.edges.retain(|e| {
                    if e.source == id || e.target == id {
                        restore.push(Self::AddEdge(e.clone()));
                        false
                    } else {
                        true
                    }
                });
                restore
            }
            Self::RemoveEdge(id) => {
                let pos = g
                    .edges
                    .iter()
                    .position(|v| v.id == id)
                    .context("unknown edge")?;
                vec![Self::AddEdge(g.edges.remove(pos))]
            }
        })
    }
}
fn transaction(graph: &Graph, edits: Vec<Edit>) -> Result<(Graph, Vec<u8>)> {
    let mut next = graph.clone();
    let mut inverse = vec![];
    for edit in edits {
        inverse.extend(edit.apply(&mut next)?.into_iter().rev())
    }
    next.validate()?;
    inverse.reverse();
    Ok((next, serde_json::to_vec(&inverse)?))
}
#[derive(Default)]
pub struct Document {
    graph: std::sync::Arc<Graph>,
    incident: BTreeMap<String, Vec<usize>>,
    pub revision: u64,
    token: u64,
    saved: u64,
    undo: VecDeque<(u64, Vec<u8>)>,
    redo: VecDeque<(u64, Vec<u8>)>,
}
impl Document {
    fn index(graph: &Graph) -> BTreeMap<String, Vec<usize>> {
        let mut incident = BTreeMap::<String, Vec<usize>>::new();
        for (i, e) in graph.edges.iter().enumerate() {
            incident.entry(e.source.clone()).or_default().push(i);
            if e.target != e.source {
                incident.entry(e.target.clone()).or_default().push(i);
            }
        }
        incident
    }
    pub fn incident_edges(&self, id: &str) -> impl Iterator<Item = &Edge> {
        self.incident
            .get(id)
            .into_iter()
            .flatten()
            .map(|&i| &self.graph.edges[i])
    }
    pub fn new(mut graph: Graph) -> Result<Self> {
        graph.validate()?;
        Ok(Self {
            incident: Self::index(&graph),
            graph: graph.into(),
            ..Self::default()
        })
    }
    pub fn graph(&self) -> &Graph {
        &self.graph
    }
    pub fn snapshot(&self) -> std::sync::Arc<Graph> {
        self.graph.clone()
    }
    pub fn dirty(&self) -> bool {
        self.token != self.saved
    }
    pub fn mark_saved(&mut self) {
        self.saved = self.token
    }
    pub fn apply(&mut self, edits: Vec<Edit>) -> Result<()> {
        let (next, undo) = transaction(&self.graph, edits)?;
        self.undo.push_back((self.token, undo));
        self.redo.clear();
        while self.undo.len() > 100
            || self.undo.iter().map(|(_, b)| b.len()).sum::<usize>() > 64 << 20
        {
            self.undo.pop_front();
        }
        self.incident = Self::index(&next);
        self.graph = next.into();
        self.revision += 1;
        self.token = self.revision;
        Ok(())
    }
    pub fn history(&mut self, redo: bool) -> Result<()> {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let Some((token, data)) = from.back() else {
            bail!("No further history")
        };
        let token = *token;
        let (next, inverse) = transaction(&self.graph, serde_json::from_slice(data)?)?;
        from.pop_back();
        to.push_back((self.token, inverse));
        while from
            .iter()
            .chain(to.iter())
            .map(|(_, b)| b.len())
            .sum::<usize>()
            > 64 << 20
        {
            if from.pop_front().is_none() {
                to.pop_front();
            }
        }
        self.incident = Self::index(&next);
        self.graph = next.into();
        self.token = token;
        self.revision += 1;
        Ok(())
    }
}

pub mod layout;
