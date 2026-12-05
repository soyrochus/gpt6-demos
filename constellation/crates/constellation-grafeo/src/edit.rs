use super::*;
use constellation_core::Edit;
fn node(id: &str) -> Result<NodeId> {
    Ok(NodeId(
        id.strip_prefix("g:n:")
            .context("invalid node ID")?
            .parse()?,
    ))
}
fn edge(id: &str) -> Result<EdgeId> {
    Ok(EdgeId(
        id.strip_prefix("g:e:")
            .context("invalid edge ID")?
            .parse()?,
    ))
}
fn incident(s: &Session, id: NodeId, limit: usize) -> Result<std::collections::BTreeSet<EdgeId>> {
    let rows = s.execute_cypher(&format!(
        "MATCH (a)-[r]->(b) WHERE id(a) = {} OR id(b) = {} RETURN id(r) ORDER BY id(r) LIMIT {}",
        id.0, id.0, limit
    ))?;
    rows.rows()
        .iter()
        .map(|r| Ok(EdgeId(integer(r.first())?)))
        .collect()
}
impl Database {
    pub fn neighborhood(&self, key: &str) -> Result<Graph> {
        let id = node(key)?;
        self.transaction(|s| projection(s, [id].into(), incident(s, id, 20000)?, true, false))
    }
    pub fn cited_entity(&self, is_edge: bool, key: &str) -> Result<Graph> {
        self.transaction(|s| {
            if is_edge {
                projection(s, Default::default(), [edge(key)?].into(), true, false)
            } else {
                projection(s, [node(key)?].into(), Default::default(), false, false)
            }
        })
    }
    pub fn incident_ids(&self, key: &str) -> Result<Vec<u64>> {
        let edges = incident(&self.db.session(), node(key)?, 20001)?;
        ensure!(
            edges.len() <= 20000,
            "incident relationship count exceeds the deletion limit"
        );
        Ok(edges.into_iter().map(|id| id.0).collect())
    }
    pub fn delete_confirmed(&self, key: &str, expected: &[u64]) -> Result<()> {
        ensure!(self.writable, "database is read-only");
        let id = node(key)?;
        self.transaction(|s| {
            let current = incident(s, id, 20001)?;
            ensure!(
                current.len() <= 20000 && current.iter().map(|x| x.0).eq(expected.iter().copied()),
                "incident relationships changed. Review the deletion again"
            );
            ensure!(s.detach_delete_node(id)?, "node no longer exists");
            Ok(())
        })
    }
    pub fn export_projection<'a>(
        &self,
        nodes: impl Iterator<Item = &'a String>,
        edges: impl Iterator<Item = &'a String>,
    ) -> Result<Graph> {
        let nodes = nodes.map(|id| node(id)).collect::<Result<_>>()?;
        let edges = edges.map(|id| edge(id)).collect::<Result<_>>()?;
        self.transaction(|s| projection(s, nodes, edges, false, true))
    }
    /// Refresh the displayed native entities after a commit or a handle change.
    /// A full projection gives the oldest native ID’s slot to the newly created entity.
    pub fn refresh_projection(&self, before: &Graph, edited: Option<&str>) -> Result<Graph> {
        use std::collections::BTreeSet;
        let mut nodes = before
            .nodes
            .iter()
            .map(|n| node(&n.id))
            .collect::<Result<BTreeSet<_>>>()?;
        let mut edges = before
            .edges
            .iter()
            .map(|e| edge(&e.id))
            .collect::<Result<BTreeSet<_>>>()?;
        if let Some(key) = edited {
            if key.starts_with("g:e:") {
                let id = edge(key)?;
                if !edges.contains(&id) && edges.len() >= 4000 {
                    edges.pop_first();
                }
                edges.insert(id);
            } else {
                let id = node(key)?;
                if !nodes.contains(&id) && nodes.len() >= 200 {
                    nodes.pop_first();
                }
                nodes.insert(id);
            }
        }
        self.transaction(|s| projection(s, nodes, edges, false, false))
    }
    pub fn edit(&self, edit: &Edit, before: &Graph) -> Result<String> {
        ensure!(self.writable, "database is read-only");
        self.transaction(|s| match edit {
            Edit::Append(_) | Edit::RemoveAppended { .. } => {
                bail!("use the transactional Grafeo import operation")
            }
            Edit::AddNode(n) => {
                let labels = n.labels.iter().map(String::as_str).collect::<Vec<_>>();
                Ok(format!(
                    "g:n:{}",
                    s.create_node_with_props(&labels, native_props(&n.properties)?)?
                        .0
                ))
            }
            Edit::AddEdge(e) => {
                ensure!(e.directed, "Grafeo requires directed edges");
                Ok(format!(
                    "g:e:{}",
                    s.create_edge_with_props(
                        node(&e.source)?,
                        node(&e.target)?,
                        e.relationship
                            .as_deref()
                            .context("relationship type required")?,
                        native_props(&e.properties)?
                    )?
                    .0
                ))
            }
            Edit::RemoveEdge(id) => {
                ensure!(s.delete_edge(edge(id)?)?, "edge no longer exists");
                Ok(id.clone())
            }
            Edit::RemoveNode(id) => {
                ensure!(s.delete_node(node(id)?)?, "node no longer exists");
                Ok(id.clone())
            }
            Edit::SetNode(n) => {
                let id = node(&n.id)?;
                let old = before.node(&n.id).context("missing node")?;
                let current = s.get_node(id)?.context("missing native node")?;
                for k in n.properties.keys() {
                    ensure!(
                        old.properties.contains_key(k) || current.get_property(k).is_none(),
                        "cannot overwrite a read-only property {k}"
                    );
                }
                for l in &old.labels {
                    if !n.labels.contains(l) {
                        s.remove_node_label(id, l)?;
                    }
                }
                for l in &n.labels {
                    if !old.labels.contains(l) {
                        s.add_node_label(id, l)?;
                    }
                }
                for k in old.properties.keys() {
                    if !n.properties.contains_key(k) {
                        s.remove_node_property(id, k)?;
                    }
                }
                for (k, v) in &n.properties {
                    if old.properties.get(k) != Some(v) {
                        s.set_node_property(id, k, native(v)?)?
                    }
                }
                Ok(n.id.clone())
            }
            Edit::SetEdge(e) => {
                let id = edge(&e.id)?;
                let old = before
                    .edges
                    .iter()
                    .find(|x| x.id == e.id)
                    .context("missing edge")?;
                let current = s.get_edge(id)?.context("missing native edge")?;
                for k in e.properties.keys() {
                    ensure!(
                        old.properties.contains_key(k) || current.get_property(k).is_none(),
                        "cannot overwrite a read-only property {k}"
                    );
                }
                ensure!(
                    old.source == e.source
                        && old.target == e.target
                        && e.directed
                        && old.relationship == e.relationship,
                    "Grafeo cannot modify edge topology in place"
                );
                for k in old.properties.keys() {
                    if !e.properties.contains_key(k) {
                        s.remove_edge_property(id, k)?;
                    }
                }
                for (k, v) in &e.properties {
                    if old.properties.get(k) != Some(v) {
                        s.set_edge_property(id, k, native(v)?)?
                    }
                }
                Ok(e.id.clone())
            }
        })
    }
}
