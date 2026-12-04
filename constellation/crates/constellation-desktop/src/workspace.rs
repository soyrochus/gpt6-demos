use crate::scene::View;
use anyhow::{Result, ensure};
use constellation_formats::Fingerprint;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Plan,
    Spatial,
    Data,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Saved {
    pub name: String,
    pub node_limit: u16,
    pub mode: Mode,
    pub plan: View,
    pub spatial: View,
    pub search: String,
    pub hidden_labels: std::collections::BTreeSet<String>,
    pub hidden_types: std::collections::BTreeSet<String>,
    pub neighborhood: Option<std::collections::BTreeSet<String>>,
    pub hide_labels: bool,
    pub hide_edges: bool,
}
impl Default for Saved {
    fn default() -> Self {
        Self {
            name: "Overview".into(),
            node_limit: 200,
            mode: Mode::Plan,
            plan: Default::default(),
            spatial: Default::default(),
            search: String::new(),
            hidden_labels: Default::default(),
            hidden_types: Default::default(),
            neighborhood: None,
            hide_labels: false,
            hide_edges: false,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub id: String,
    pub kind: String,
    pub path: PathBuf,
    pub fingerprint: Fingerprint,
    pub graph_scope: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    pub format: String,
    pub version: u32,
    pub source: Source,
    pub active_view: usize,
    pub views: Vec<Saved>,
    pub query_history: Vec<String>,
}
impl Workspace {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.format == "constellation.workspace" && self.version == 1,
            "unsupported workspace"
        );
        ensure!(
            self.views.len() <= 100 && self.active_view < self.views.len(),
            "invalid saved views"
        );
        uuid::Uuid::parse_str(&self.source.id)?;
        ensure!(
            self.source.graph_scope == "default",
            "unsupported graph scope"
        );
        ensure!(
            self.query_history.len() <= 100 && self.query_history.iter().all(|q| q.len() <= 65536),
            "query history exceeds budget"
        );
        for v in &self.views {
            ensure!((1..=5000).contains(&v.node_limit), "invalid view limit");
            for c in [&v.plan, &v.spatial] {
                ensure!(
                    c.positions.len() <= 5000
                        && c.pins.len() <= 5000
                        && (0.03..=40.).contains(&c.zoom)
                        && c.target
                            .iter()
                            .chain(c.offset.iter())
                            .all(|x| x.is_finite() && x.abs() < 1e9)
                        && c.yaw.is_finite()
                        && (-1.54..=1.54).contains(&c.pitch)
                        && c.positions
                            .values()
                            .flatten()
                            .all(|x| x.is_finite() && x.abs() < 1e9),
                    "invalid view coordinates"
                );
            }
        }
        Ok(())
    }
}
