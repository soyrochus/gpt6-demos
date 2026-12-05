use anyhow::{Context, Result, bail, ensure};
use constellation_core::{Edge, Graph, Node, Props, Value as Property};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
};
use tokio_util::sync::CancellationToken;

const PAGE: usize = 16;
const RESULT_BYTES: usize = 24 * 1024;
const SEARCH_BUDGET: usize = 50_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Citation {
    pub reference: String,
    pub caption: String,
}
impl Citation {
    pub fn entity(&self) -> (bool, &str) {
        if let Some(id) = self.reference.strip_prefix("edge/") {
            (true, id)
        } else {
            (false, self.reference.strip_prefix("node/").unwrap_or(""))
        }
    }
}

pub struct Reply {
    pub data: Value,
    pub citations: Vec<Citation>,
}
#[derive(Default)]
struct Item {
    value: Value,
    refs: Vec<Citation>,
}

fn preview(s: &str) -> String {
    if s.len() <= 256 {
        s.into()
    } else {
        format!("{}…", &s[..s.floor_char_boundary(252)])
    }
}
fn entity(kind: &str, id: &str, name: &str, props: &Props) -> Item {
    let reference = format!("{kind}/{id}");
    let model_id = match props.get("modelId") {
        Some(Property::String(s)) => Some(preview(s)),
        _ => None,
    };
    let caption = preview(name);
    Item {
        value: json!({"ref":reference,"name":caption,"modelId":model_id}),
        refs: vec![Citation { reference, caption }],
    }
}
fn node(n: &Node) -> Item {
    entity("node", &n.id, n.caption(), &n.properties)
}
fn edge(e: &Edge) -> Item {
    entity(
        "edge",
        &e.id,
        e.relationship.as_deref().unwrap_or(&e.id),
        &e.properties,
    )
}

#[derive(Deserialize)]
#[serde(
    tag = "tool",
    content = "args",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Query {
    GraphSummary(Page),
    GetSelection(Page),
    SearchNodes(Search),
    InspectEntity(Inspect),
    Neighbors(Neighbors),
    FindPath(PathQuery),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    #[serde(default)]
    offset: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    #[serde(default)]
    query: String,
    label: Option<String>,
    #[serde(default)]
    offset: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inspect {
    reference: String,
    property: Option<String>,
    #[serde(default)]
    offset: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Neighbors {
    reference: String,
    relationship: Option<String>,
    #[serde(default)]
    offset: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathQuery {
    start: String,
    end: String,
    #[serde(default)]
    offset: usize,
}

pub struct GraphApi {
    graph: Arc<Graph>,
    incident: BTreeMap<String, Vec<usize>>,
    selection: Vec<String>,
    scope: String,
    cancel: CancellationToken,
}

impl GraphApi {
    pub fn new(
        graph: Arc<Graph>,
        scope: String,
        selection: Vec<String>,
        cancel: CancellationToken,
    ) -> Result<Self> {
        let mut incident = BTreeMap::<String, Vec<usize>>::new();
        for (i, e) in graph.edges.iter().enumerate() {
            if i % 256 == 0 {
                ensure!(!cancel.is_cancelled(), "Cancelled");
            }
            incident.entry(e.source.clone()).or_default().push(i);
            if e.source != e.target {
                incident.entry(e.target.clone()).or_default().push(i);
            }
        }
        Ok(Self {
            graph,
            incident,
            selection,
            scope,
            cancel,
        })
    }
    fn page(&self, items: impl Iterator<Item = Item>, offset: usize) -> Result<Reply> {
        let mut rows = vec![];
        let mut refs = vec![];
        let mut bytes = 0;
        let mut next = None;
        for (i, item) in items.skip(offset).enumerate() {
            ensure!(!self.cancel.is_cancelled(), "Cancelled");
            bytes += serde_json::to_vec(&item.value)?.len();
            if rows.len() >= PAGE || bytes > RESULT_BYTES {
                next = Some(offset + i);
                break;
            }
            rows.push(item.value);
            refs.extend(item.refs);
        }
        ensure!(!self.cancel.is_cancelled(), "Cancelled");
        Ok(Reply {
            data: json!({"scope":self.scope,"items":rows,"next_offset":next,"truncated":next.is_some()}),
            citations: refs,
        })
    }
    fn n(&self, r: &str) -> Result<&Node> {
        self.graph
            .node(r.strip_prefix("node/").context("Expected node reference")?)
            .context("Unknown node")
    }
    fn e(&self, r: &str) -> Result<&Edge> {
        let id = r
            .strip_prefix("edge/")
            .context("Expected entity reference")?;
        self.graph
            .edges
            .binary_search_by(|e| e.id.as_str().cmp(id))
            .ok()
            .map(|i| &self.graph.edges[i])
            .context("Unknown relationship")
    }
    fn reference(&self, r: &str) -> Result<Item> {
        if r.starts_with("node/") {
            Ok(node(self.n(r)?))
        } else {
            Ok(edge(self.e(r)?))
        }
    }
    pub fn display_evidence(&self, references: &[String]) -> Result<Vec<Citation>> {
        let mut citations = Vec::with_capacity(references.len());
        for reference in references {
            citations.extend(self.reference(reference)?.refs);
        }
        Ok(citations)
    }
    /// A bounded induced subgraph for the current window. Explicit edges always
    /// bring both endpoints. All entity data comes from the same turn snapshot.
    pub fn projection(&self, references: &[String]) -> Result<Graph> {
        use std::collections::BTreeSet;
        ensure!(
            (1..=96).contains(&references.len()),
            "Choose between 1 and 96 entity references"
        );
        let mut ids = BTreeSet::new();
        for r in references {
            if r.starts_with("node/") {
                ids.insert(self.n(r)?.id.as_str());
            } else {
                let edge = self.e(r)?;
                ids.extend([edge.source.as_str(), edge.target.as_str()]);
            }
        }
        let mut edge_indices = BTreeSet::new();
        for id in &ids {
            for &index in self.incident.get(*id).into_iter().flatten() {
                ensure!(!self.cancel.is_cancelled(), "Cancelled");
                let e = &self.graph.edges[index];
                if ids.contains(e.source.as_str()) && ids.contains(e.target.as_str()) {
                    edge_indices.insert(index);
                    ensure!(
                        edge_indices.len() <= 512,
                        "Too many relationships to display. Choose a smaller group."
                    );
                }
            }
        }
        Ok(Graph {
            nodes: ids
                .into_iter()
                .map(|id| self.graph.node(id).expect("validated endpoint").clone())
                .collect(),
            edges: edge_indices
                .into_iter()
                .map(|i| self.graph.edges[i].clone())
                .collect(),
            ..Default::default()
        })
    }
    pub fn query(&self, q: Query) -> Result<Reply> {
        ensure!(!self.cancel.is_cancelled(), "Cancelled");
        match q {
            Query::GraphSummary(p) => {
                let mut counts = BTreeMap::new();
                for n in &self.graph.nodes {
                    ensure!(!self.cancel.is_cancelled(), "Cancelled");
                    for l in &n.labels {
                        *counts.entry(("label", l.as_str())).or_insert(0usize) += 1;
                    }
                }
                for e in &self.graph.edges {
                    ensure!(!self.cancel.is_cancelled(), "Cancelled");
                    *counts
                        .entry(("relationship", e.relationship.as_deref().unwrap_or("")))
                        .or_insert(0) += 1;
                }
                let mut r = self.page(
                    counts.into_iter().map(|((kind, name), count)| Item {
                        value: json!({"kind":kind,"name":name,"count":count}),
                        ..Default::default()
                    }),
                    p.offset,
                )?;
                r.data["nodes"] = json!(self.graph.nodes.len());
                r.data["relationships"] = json!(self.graph.edges.len());
                Ok(r)
            }
            Query::GetSelection(p) => self.page(
                self.selection.iter().filter_map(|r| self.reference(r).ok()),
                p.offset,
            ),
            Query::SearchNodes(p) => {
                let term = p.query.to_lowercase();
                let matches = self.graph.nodes.iter()
                    .take_while(|_| !self.cancel.is_cancelled())
                    .filter(|n| p.label.as_ref().is_none_or(|label| n.labels.contains(label)))
                    .filter(|n| {
                        term.is_empty() || n.id.to_lowercase().contains(&term)
                            || n.caption().to_lowercase().contains(&term)
                            || n.labels.iter().any(|l| l.to_lowercase().contains(&term))
                            || matches!(n.properties.get("modelId"), Some(Property::String(id)) if id.to_lowercase().contains(&term))
                    });
                self.page(matches.map(node), p.offset)
            }
            Query::InspectEntity(p) => {
                let mut head = self.reference(&p.reference)?;
                let (labels, props) = if p.reference.starts_with("node/") {
                    let n = self.n(&p.reference)?;
                    (n.labels.as_slice(), &n.properties)
                } else {
                    let e = self.e(&p.reference)?;
                    head.value["directed"] = json!(e.directed);
                    for (key, id) in [("source", &e.source), ("target", &e.target)] {
                        let n = node(self.graph.node(id).context("Missing endpoint")?);
                        head.value[key] = n.value;
                        head.refs.extend(n.refs);
                    }
                    head.value["relationship"] = json!(e.relationship);
                    (&[][..], &e.properties)
                };
                if let Some(key) = p.property {
                    let value = props.get(&key).context("Unknown property")?;
                    let encoded = serde_json::to_string(value)?;
                    ensure!(
                        p.offset <= encoded.len() && encoded.is_char_boundary(p.offset),
                        "Invalid property byte offset"
                    );
                    let end = encoded.floor_char_boundary((p.offset + 2048).min(encoded.len()));
                    let next = (end < encoded.len()).then_some(end);
                    return Ok(Reply {
                        data: json!({"scope":self.scope,"entity":head.value,"property":key,"typed_json_chunk":&encoded[p.offset..end],"next_offset":next,"truncated":next.is_some()}),
                        citations: head.refs,
                    });
                }
                let label_rows = labels.iter().map(|label| Item {
                    value: json!({"label":label}),
                    ..Default::default()
                });
                let prop_rows=props.iter().map(|(key,v)|{
                    let raw=serde_json::to_value(v).expect("validated graph property");
                    let encoded=raw.to_string();
                    let value=if encoded.len()>2048 {
                        json!({"type":raw["type"],"preview":preview(&encoded),"truncated":true,"continue_with":{"property":key,"offset":0}})
                    }else{raw};
                    Item{value:json!({"property":key,"value":value}),..Default::default()}
                });
                let mut r = self.page(label_rows.chain(prop_rows), p.offset)?;
                r.data["entity"] = head.value;
                r.citations.extend(head.refs);
                Ok(r)
            }
            Query::Neighbors(p) => {
                let id = &self.n(&p.reference)?.id;
                let neighbors = self
                    .incident
                    .get(id)
                    .into_iter()
                    .flatten()
                    .take_while(|_| !self.cancel.is_cancelled())
                    .map(|&i| &self.graph.edges[i])
                    .filter(|e| {
                        p.relationship
                            .as_ref()
                            .is_none_or(|t| Some(t) == e.relationship.as_ref())
                    });
                self.page(neighbors.map(|e| self.neighbor_item(id, e)), p.offset)
            }
            Query::FindPath(p) => self.path(p, SEARCH_BUDGET),
        }
    }
    fn neighbor_item(&self, id: &str, e: &Edge) -> Item {
        let outgoing = e.source == id;
        let other = if outgoing { &e.target } else { &e.source };
        let direction = if !e.directed {
            "undirected"
        } else if e.source == e.target {
            "loop"
        } else if outgoing {
            "out"
        } else {
            "in"
        };
        let mut edge = edge(e);
        let other = node(self.graph.node(other).expect("validated endpoint"));
        edge.refs.extend(other.refs);
        Item {
            value: json!({"edge":edge.value,"node":other.value,"direction":direction}),
            refs: edge.refs,
        }
    }
    fn path(&self, p: PathQuery, budget: usize) -> Result<Reply> {
        let start = self.n(&p.start)?.id.as_str();
        let end = self.n(&p.end)?.id.as_str();
        let mut queue = VecDeque::from([start]);
        let mut previous = BTreeMap::from([(start, None)]);
        let mut visits = 0;
        while !previous.contains_key(end) {
            let Some(id) = queue.pop_front() else {
                return Ok(self.path_status("unreachable"));
            };
            for &i in self.incident.get(id).into_iter().flatten() {
                ensure!(!self.cancel.is_cancelled(), "Cancelled");
                visits += 1;
                if visits > budget {
                    return Ok(self.path_status("traversal_limit"));
                }
                let e = &self.graph.edges[i];
                let next = if e.source == id {
                    e.target.as_str()
                } else if !e.directed {
                    e.source.as_str()
                } else {
                    continue;
                };
                if let std::collections::btree_map::Entry::Vacant(v) = previous.entry(next) {
                    v.insert(Some((id, i)));
                    queue.push_back(next);
                    if next == end {
                        break;
                    }
                }
            }
        }
        let mut path = vec![format!("node/{end}")];
        let mut id = end;
        while let Some((parent, i)) = previous[id] {
            ensure!(!self.cancel.is_cancelled(), "Cancelled");
            path.push(format!("edge/{}", self.graph.edges[i].id));
            path.push(format!("node/{parent}"));
            id = parent;
        }
        let mut r = self.page(
            path.iter()
                .rev()
                .map(|r| self.reference(r).expect("validated path")),
            p.offset,
        )?;
        r.data["status"] = json!("found");
        Ok(r)
    }
    fn path_status(&self, status: &str) -> Reply {
        Reply {
            data: json!({"scope":self.scope,"status":status,"truncated":status=="traversal_limit"}),
            citations: vec![],
        }
    }
}
pub fn parse(name: &str, args: Value) -> Result<Query> {
    if !args.is_object() {
        bail!("Expected a JSON object");
    }
    Ok(serde_json::from_value(json!({"tool":name,"args":args}))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn directed_parallel_edges_and_limits() {
        let mut g = Graph::default();
        for id in ["a", "b", "c"] {
            g.nodes.push(Node {
                id: id.into(),
                labels: vec![],
                properties: Props::default(),
            });
        }
        for i in 0..20 {
            g.edges.push(Edge {
                id: format!("e{i}"),
                source: "a".into(),
                target: "b".into(),
                directed: true,
                relationship: Some("USES".into()),
                properties: Props::default(),
            });
        }
        g.validate().unwrap();
        let cancel = CancellationToken::new();
        let api = GraphApi::new(g.into(), "test".into(), vec![], cancel.clone()).unwrap();
        let neighbors = |offset| {
            api.query(
                parse(
                    "neighbors",
                    json!({"reference":"node/a","relationship":"USES","offset":offset}),
                )
                .unwrap(),
            )
            .unwrap()
        };
        assert_eq!(neighbors(0).data["next_offset"], PAGE);
        assert_eq!(neighbors(PAGE).data["items"].as_array().unwrap().len(), 4);
        let path = |a: &str, b: &str, budget| {
            api.path(
                PathQuery {
                    start: format!("node/{a}"),
                    end: format!("node/{b}"),
                    offset: 0,
                },
                budget,
            )
            .unwrap()
            .data
        };
        assert_eq!(path("b", "a", 100)["status"], "unreachable");
        assert_eq!(path("a", "b", 0)["status"], "traversal_limit");
        assert_eq!(path("a", "b", 1)["status"], "found");
        assert!(parse("delete_node", json!({"id":"a"})).is_err());
        cancel.cancel();
        assert!(
            api.query(parse("graph_summary", json!({})).unwrap())
                .is_err()
        );
    }
}
