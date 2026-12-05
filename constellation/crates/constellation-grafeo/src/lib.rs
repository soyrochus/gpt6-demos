mod edit;
use anyhow::{Context, Result, bail, ensure};
use constellation_core::{Edge, Graph, Node, Props, Value};
use grafeo::{Config, DurabilityMode, EdgeId, GrafeoDB, NodeId, Session, Value as Native};
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::Read,
    path::Path,
    time::Duration,
};

pub struct ImportIds {
    pub nodes: BTreeMap<String, NodeId>,
    pub edges: BTreeMap<String, EdgeId>,
}
pub struct QueryResult {
    pub display: String,
    pub table: serde_json::Value,
    pub entities: Option<Graph>,
}
pub struct Database {
    db: GrafeoDB,
    pub writable: bool,
}
impl Database {
    pub fn open(path: &Path, create: bool, writable: bool) -> Result<Self> {
        if create {
            ensure!(
                writable && !path.try_exists()?,
                "new database requires unused path"
            );
            let mut wal = path.as_os_str().to_owned();
            wal.push(".wal");
            ensure!(!Path::new(&wal).try_exists()?, "orphan WAL exists");
        } else {
            ensure!(
                std::fs::symlink_metadata(path)?.is_file(),
                "expected existing database file"
            );
            let mut header = [0u8; 8];
            File::open(path)?.read_exact(&mut header)?;
            ensure!(&header[..4] == b"GRAF", "not a Grafeo file");
            ensure!(
                !writable || header[4..] == 3u32.to_le_bytes(),
                "writable open requires v3; migrate an offline backup externally"
            );
        }
        let config = if writable {
            Config::persistent(path)
                .with_wal()
                .with_wal_durability(DurabilityMode::Sync)
        } else {
            Config::read_only(path)
        };
        let db = GrafeoDB::with_config(
            config
                .with_memory_limit(512 << 20)
                .with_query_memory_limit(128 << 20)
                .with_path_search_budget(32 << 20)
                .with_spill_limit(512 << 20)
                .with_query_timeout(Duration::from_secs(30)),
        )?;
        Ok(Self { db, writable })
    }
    pub fn close(&self) -> Result<()> {
        Ok(self.db.close()?)
    }
    fn transaction<T>(&self, f: impl FnOnce(&Session) -> Result<T>) -> Result<T> {
        let mut s = self.db.session();
        s.begin_transaction()?;
        match f(&s) {
            Ok(out) => {
                s.commit()
                    .context("commit failed; verify state before retrying")?;
                Ok(out)
            }
            Err(e) => {
                s.rollback().context("rollback failed")?;
                Err(e)
            }
        }
    }
    pub fn preflight(g: &Graph) -> Result<()> {
        ensure!(
            g.nodes.len() <= 20000 && g.edges.len() <= 80000,
            "import transaction exceeds limit"
        );
        let mut g = g.clone();
        g.validate()?;
        let mut report = constellation_core::conversion::ConversionReport::default();
        for k in g.properties.keys() {
            report.reject(
                "graph_property",
                "graph",
                k,
                "Use a document to retain graph properties",
            );
        }
        for e in &g.edges {
            if !e.directed || e.relationship.is_none() {
                report.reject(
                    "edge_topology",
                    &e.id,
                    "relationship",
                    "Grafeo requires a directed, typed relationship",
                );
            }
        }
        for (id, p) in g
            .nodes
            .iter()
            .map(|n| (&n.id, &n.properties))
            .chain(g.edges.iter().map(|e| (&e.id, &e.properties)))
        {
            for (k, v) in p {
                if let Err(e) = native(v) {
                    report.reject("property_type", id, k, e.to_string());
                }
            }
        }
        report.finish()
    }
    pub fn import(&self, g: &Graph) -> Result<BTreeMap<String, NodeId>> {
        Ok(self.import_cancellable(g, &false.into())?.nodes)
    }
    pub fn import_cancellable(
        &self,
        g: &Graph,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ImportIds> {
        ensure!(self.writable, "database is read-only");
        Self::preflight(g)?;
        self.transaction(|s| {
            let mut map = BTreeMap::new();
            let mut edges = BTreeMap::new();
            for n in &g.nodes {
                ensure!(
                    !cancel.load(std::sync::atomic::Ordering::Relaxed),
                    "import cancelled before commit"
                );
                let labels = n.labels.iter().map(String::as_str).collect::<Vec<_>>();
                let id = s.create_node_with_props(&labels, native_props(&n.properties)?)?;
                map.insert(n.id.clone(), id);
            }
            for e in &g.edges {
                ensure!(
                    !cancel.load(std::sync::atomic::Ordering::Relaxed),
                    "import cancelled before commit"
                );
                let id = s.create_edge_with_props(
                    map[&e.source],
                    map[&e.target],
                    e.relationship.as_deref().context("missing type")?,
                    native_props(&e.properties)?,
                )?;
                edges.insert(e.id.clone(), id);
            }
            ensure!(
                !cancel.load(std::sync::atomic::Ordering::Relaxed),
                "import cancelled before commit"
            );
            Ok(ImportIds { nodes: map, edges })
        })
    }
    pub fn query(
        &self,
        text: &str,
        cypher: bool,
        params: Props,
    ) -> Result<(String, Option<Graph>)> {
        let r = self.query_result(text, cypher, params)?;
        Ok((r.display, r.entities))
    }
    pub fn query_result(&self, text: &str, cypher: bool, params: Props) -> Result<QueryResult> {
        let s = self.db.session();
        let params: HashMap<_, _> = native_props(&params)?.into_iter().collect();
        ensure!(
            !text.trim().is_empty() && text.len() <= 65536,
            "query must be 1–65536 bytes"
        );
        let r = if cypher {
            s.execute_cypher_with_params(text, params)?
        } else {
            s.execute_with_params(text, params)?
        };
        use std::fmt::Write;
        let mut output = r.columns.join("   |   ");
        output.push('\n');
        let mut cells = 0;
        let mut ambiguous = false;
        let mut rows = Vec::new();
        let mut payload = 0usize;
        let mut truncated = false;
        let mut nodes = std::collections::BTreeSet::new();
        let mut edges = std::collections::BTreeSet::new();
        for (i, row) in r.rows().iter().enumerate() {
            cells += row.len();
            if i >= 1000 || cells > 20000 || output.len() > 1 << 20 {
                truncated = true;
                output.push_str("… result display truncated");
                break;
            }
            let mut values = Vec::with_capacity(row.len());
            for (col, v) in row.iter().enumerate() {
                use grafeo_common::types::{LogicalType, PropertyKey};
                if let Native::Path {
                    nodes: path_nodes,
                    edges: path_edges,
                } = v
                {
                    for v in path_nodes.iter().take(4000) {
                        if let Native::Map(m) = v
                            && let Ok(id) = integer(m.get(&PropertyKey::new("_id")))
                            && nodes.len() < 4000
                        {
                            nodes.insert(NodeId(id));
                        }
                    }
                    for v in path_edges.iter().take(4000) {
                        if let Native::Map(m) = v
                            && let Ok(id) = integer(m.get(&PropertyKey::new("_id")))
                            && edges.len() < 4000
                        {
                            edges.insert(EdgeId(id));
                        }
                    }
                }
                let id = match v {
                    Native::Map(m) => m.get(&PropertyKey::new("_id")),
                    Native::Int64(_) => Some(v),
                    _ => None,
                };
                if let Ok(id) = integer(id) {
                    match r.column_types.get(col) {
                        Some(LogicalType::Node) if nodes.len() < 4000 => {
                            nodes.insert(NodeId(id));
                        }
                        Some(LogicalType::Edge) if edges.len() < 4000 => {
                            edges.insert(EdgeId(id));
                        }
                        _ if matches!(v, Native::Map(_)) => ambiguous = true,
                        _ => {}
                    }
                }
                let display = if v.estimated_size_bytes() > 8192 {
                    format!("<{} · {} bytes>", v.type_name(), v.estimated_size_bytes())
                } else {
                    v.to_string()
                };
                let cell = if v.estimated_size_bytes() <= 8192
                    && let Ok(value) = canonical(v)
                {
                    serde_json::to_value(value)?
                } else {
                    serde_json::json!({"native_type":v.type_name(),"summary":display.chars().take(400).collect::<String>()})
                };
                payload += serde_json::to_vec(&cell)?.len() + 1;
                values.push(cell);
                write!(
                    output,
                    "{}   ",
                    display.chars().take(400).collect::<String>()
                )?;
            }
            if payload > 16 << 20 {
                truncated = true;
                output.push_str("… result payload truncated");
                break;
            }
            rows.push(values);
            output.push('\n');
        }
        if ambiguous {
            output.push_str("Untyped maps are table-only. Return a path variable to visualize graph entities.\n")
        }
        if r.rows().is_empty() {
            output.push_str(r.status_message.as_deref().unwrap_or("Completed (0 rows)"));
        }
        let entities = if nodes.is_empty() && edges.is_empty() {
            None
        } else {
            Some(self.transaction(|s| projection(s, nodes, edges, true, false))?)
        };
        Ok(QueryResult {
            display: output,
            entities,
            table: serde_json::json!({"columns":&r.columns,"rows":rows,"truncated":truncated}),
        })
    }
    pub fn sample(&self) -> Result<Graph> {
        self.scan(false)
    }
    pub fn export(&self) -> Result<Graph> {
        self.scan(true)
    }
    fn scan(&self, whole: bool) -> Result<Graph> {
        let limits = if whole { (20000, 80000) } else { (200, 4000) };
        self.scan_with(whole, limits, &|| false)
    }
    /// Read the analysis snapshot in one transaction, independently of the visible sample.
    pub fn analysis_snapshot(&self, cancelled: impl Fn() -> bool) -> Result<Graph> {
        self.scan_with(true, (100_000, 400_000), &cancelled)
    }
    fn scan_with(
        &self,
        whole: bool,
        (nc, ec): (usize, usize),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Graph> {
        self.transaction(|s| {
            let nodes = s.execute_cypher(&format!(
                "MATCH (n) RETURN id(n) ORDER BY id(n) LIMIT {}",
                nc + 1
            ))?;
            ensure!(!cancelled(), "Cancelled");
            let edges = s.execute_cypher(&format!(
                "MATCH ()-[r]->() RETURN id(r) ORDER BY id(r) LIMIT {}",
                ec + 1
            ))?;
            ensure!(
                !whole || (nodes.rows().len() <= nc && edges.rows().len() <= ec),
                "complete export exceeds transaction limit"
            );
            let nodes = nodes
                .rows()
                .iter()
                .take(nc)
                .map(|row| Ok(NodeId(integer(row.first())?)))
                .collect::<Result<_>>()?;
            let edges = edges
                .rows()
                .iter()
                .take(ec)
                .map(|row| Ok(EdgeId(integer(row.first())?)))
                .collect::<Result<_>>()?;
            collect_projection(s, nodes, edges, false, whole, cancelled)
        })
    }
    pub fn unsupported(&self, edge: bool, id: &str) -> Result<String> {
        let s = self.db.session();
        let properties = if edge {
            s.get_edge(EdgeId(
                id.strip_prefix("g:e:").context("invalid ID")?.parse()?,
            ))?
            .context("missing edge")?
            .properties
        } else {
            s.get_node(NodeId(
                id.strip_prefix("g:n:").context("invalid ID")?.parse()?,
            ))?
            .context("missing node")?
            .properties
        };
        Ok(properties
            .iter()
            .filter(|(_, v)| v.estimated_size_bytes() > 1 << 20 || canonical(v).is_err())
            .map(|(k, v)| {
                format!(
                    "{k}: {} (read-only, {} bytes)",
                    v.type_name(),
                    v.estimated_size_bytes()
                )
            })
            .collect::<Vec<_>>()
            .join("\n"))
    }
}
fn projection(
    s: &Session,
    nodes: std::collections::BTreeSet<NodeId>,
    edges: std::collections::BTreeSet<EdgeId>,
    with_endpoints: bool,
    whole: bool,
) -> Result<Graph> {
    collect_projection(s, nodes, edges, with_endpoints, whole, &|| false)
}
fn collect_projection(
    s: &Session,
    mut nodes: std::collections::BTreeSet<NodeId>,
    edges: std::collections::BTreeSet<EdgeId>,
    with_endpoints: bool,
    whole: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Graph> {
    let mut budget = 0usize;
    let mut convert = |p: &grafeo_common::types::PropertyMap| -> Result<Props> {
        let mut out = Props::new();
        for (k, v) in p.iter() {
            let size = v.estimated_size_bytes();
            if size > 1 << 20 {
                ensure!(!whole, "property {k} exceeds inspection budget");
                continue;
            }
            match canonical(v) {
                Ok(value) => {
                    budget = budget.saturating_add(size + k.as_str().len() + 16);
                    ensure!(budget <= 32 << 20, "projection property budget exceeded");
                    out.insert(k.to_string(), value);
                }
                Err(e) => {
                    if whole {
                        return Err(e.context(format!("property {k}")));
                    }
                }
            }
        }
        Ok(out)
    };
    let mut g = Graph::default();
    for id in edges {
        ensure!(!cancelled(), "Cancelled");
        let Some(e) = s.get_edge(id)? else { continue };
        if with_endpoints {
            if nodes.len() + 2 > 5000 {
                continue;
            }
            nodes.insert(e.src);
            nodes.insert(e.dst);
        }
        if nodes.contains(&e.src) && nodes.contains(&e.dst) {
            g.edges.push(Edge {
                id: format!("g:e:{}", id.0),
                source: format!("g:n:{}", e.src.0),
                target: format!("g:n:{}", e.dst.0),
                directed: true,
                relationship: Some(e.edge_type.to_string()),
                properties: convert(&e.properties)?,
            })
        }
    }
    for id in nodes {
        ensure!(!cancelled(), "Cancelled");
        if let Some(n) = s.get_node(id)? {
            g.nodes.push(Node {
                id: format!("g:n:{}", id.0),
                labels: n.labels.iter().map(ToString::to_string).collect(),
                properties: convert(&n.properties)?,
            })
        }
    }
    g.validate()?;
    Ok(g)
}
fn integer(v: Option<&Native>) -> Result<u64> {
    match v {
        Some(Native::Int64(x)) => Ok(u64::try_from(*x)?),
        _ => bail!("unexpected native ID result {v:?}"),
    }
}
fn canonical(v: &Native) -> Result<Value> {
    Ok(match v {
        Native::Null => Value::Null(()),
        Native::Int64(x) => Value::I64(*x),
        Native::Float64(x) => Value::F64(*x),
        Native::Bool(x) => Value::Bool(*x),
        Native::String(s) => Value::String(s.to_string()),
        Native::Date(d) => Value::Date(d.to_string()),
        Native::Timestamp(t) => Value::Timestamp(
            chrono::DateTime::from_timestamp_micros(t.as_micros())
                .context("timestamp outside canonical range")?
                .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
        ),
        Native::Vector(xs) => Value::Vector(xs.to_vec()),
        Native::List(xs) => Value::List(xs.iter().map(canonical).collect::<Result<_>>()?),
        Native::Map(m) => Value::Map(
            m.iter()
                .map(|(k, v)| Ok((k.to_string(), canonical(v)?)))
                .collect::<Result<_>>()?,
        ),
        _ => bail!(
            "sample contains unsupported native property type {:?}",
            v.type_name()
        ),
    })
}
fn native(v: &Value) -> Result<Native> {
    Ok(match v {
        Value::Bool(x) => Native::Bool(*x),
        Value::I64(x) => Native::Int64(*x),
        Value::F64(x) => Native::Float64(*x),
        Value::String(s) => Native::from(s.as_str()),
        Value::Vector(xs) => Native::Vector(xs.clone().into()),
        Value::List(xs) => Native::List(xs.iter().map(native).collect::<Result<Vec<_>>>()?.into()),
        Value::Map(m) => Native::Map(
            m.iter()
                .map(|(k, v)| Ok((k.as_str().into(), native(v)?)))
                .collect::<Result<BTreeMap<_, _>>>()?
                .into(),
        ),
        Value::Null(()) => bail!("explicit null property import is unsupported"),
        Value::Date(s) => {
            Native::Date(grafeo_common::types::Date::parse(s).context("date outside Grafeo range")?)
        }
        Value::Timestamp(s) => Native::Timestamp(grafeo_common::types::Timestamp::from_micros(
            chrono::DateTime::parse_from_rfc3339(s)?.timestamp_micros(),
        )),
    })
}
fn native_props(p: &Props) -> Result<Vec<(String, Native)>> {
    p.iter().map(|(k, v)| Ok((k.clone(), native(v)?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wal_child() {
        let Some(path) = std::env::var_os("CONSTELLATION_WAL_TEST") else {
            return;
        };
        let db = Database::open(Path::new(&path), true, true).unwrap();
        db.transaction(|s| {
            s.create_node(&["Durable"])?;
            Ok(())
        })
        .unwrap();
        std::process::exit(0)
    }
    #[test]
    fn recover_without_destructor() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.grafeo");
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::wal_child"])
            .env("CONSTELLATION_WAL_TEST", &path)
            .status()
            .unwrap();
        assert!(child.success());
        fn snapshot(dir: &Path) -> BTreeMap<std::path::PathBuf, Vec<u8>> {
            let mut out = BTreeMap::new();
            for entry in std::fs::read_dir(dir).unwrap() {
                let p = entry.unwrap().path();
                if p.is_dir() {
                    out.extend(snapshot(&p));
                } else {
                    out.insert(p.clone(), std::fs::read(&p).unwrap());
                }
            }
            out
        }
        let before = snapshot(dir.path());
        assert!(
            before.keys().any(|p| p != &path),
            "WAL sidecar should exist after abrupt exit"
        );
        let db = Database::open(&path, false, false).unwrap();
        assert_eq!(db.sample().unwrap().nodes[0].labels, ["Durable"]);
        assert!(
            db.query("INSERT (:Forbidden)", false, Props::new())
                .is_err()
        );
        db.close().unwrap();
        assert_eq!(before, snapshot(dir.path()));
    }
    #[test]
    fn rollback_and_query() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.grafeo");
        let db = Database::open(&path, true, true).unwrap();
        assert!(
            db.transaction(|s| {
                let a = s.create_node(&["First"])?;
                s.create_edge(a, NodeId(u64::MAX), "BAD")?;
                Ok(())
            })
            .is_err()
        );
        assert!(db.sample().unwrap().nodes.is_empty());
        for cypher in [false, true] {
            assert!(
                db.query(
                    "RETURN $x",
                    cypher,
                    Props::from([("x".into(), Value::I64(42))])
                )
                .unwrap()
                .0
                .contains("42")
            );
        }
    }
}
