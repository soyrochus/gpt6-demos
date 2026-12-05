//! Build or verify the first demo using the workbench's own codecs and Grafeo adapter.
use anyhow::{Context, Result, bail, ensure};
use constellation_core::{Graph, Props, Value};
use constellation_formats::{Format, decode, read};
use constellation_grafeo::Database;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

fn string_property<'a>(properties: &'a Props, key: &str) -> Result<&'a str> {
    match properties.get(key) {
        Some(Value::String(key)) => Ok(key),
        _ => bail!("missing string property {key}"),
    }
}

fn merge_record<T: PartialEq>(
    records: &mut Vec<T>,
    indices: &mut BTreeMap<String, usize>,
    id: String,
    record: T,
) -> Result<()> {
    if let Some(index) = indices.get(&id) {
        ensure!(records[*index] == record, "conflicting definitions of {id}");
    } else {
        indices.insert(id, records.len());
        records.push(record);
    }
    Ok(())
}

fn load_views(dir: &Path) -> Result<Graph> {
    let mut paths = fs::read_dir(dir)?
        .map(|entry| Ok(entry?.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    paths.retain(|p| p.extension().is_some_and(|ext| ext == "graphjson"));
    paths.sort();
    ensure!(
        !paths.is_empty(),
        "no .graphjson files in {}",
        dir.display()
    );

    // Import in reading order so the first bounded database sample includes the tour.
    let mut union = Graph::default();
    let mut node_indices = BTreeMap::new();
    let mut edge_indices = BTreeMap::new();
    for path in paths {
        let (view, format) = decode(&read(&path)?).with_context(|| path.display().to_string())?;
        ensure!(format == Format::Native, "expected GraphJSON v1");
        Database::preflight(&view)?;
        for node in view.nodes {
            ensure!(
                string_property(&node.properties, "modelId")? == node.id,
                "node ID mismatch"
            );
            merge_record(&mut union.nodes, &mut node_indices, node.id.clone(), node)?;
        }
        for edge in view.edges {
            ensure!(
                string_property(&edge.properties, "modelId")? == edge.id,
                "edge ID mismatch"
            );
            merge_record(&mut union.edges, &mut edge_indices, edge.id.clone(), edge)?;
        }
    }
    Database::preflight(&union)?;
    check_bindings(&union)?;
    Ok(union)
}

/// Check the compact ontology bindings after all the standalone views have been joined.
fn check_bindings(graph: &Graph) -> Result<()> {
    let nodes: BTreeMap<_, _> = graph.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut source_hashes = BTreeSet::new();
    for n in &graph.nodes {
        if n.labels == ["SourceRevision"] {
            source_hashes.insert(string_property(&n.properties, "sha256")?);
        }
    }
    let records = graph
        .nodes
        .iter()
        .map(|n| &n.properties)
        .chain(graph.edges.iter().map(|e| &e.properties));
    for p in records {
        let id = string_property(p, "modelId")?;
        let baseline = string_property(p, "baseline")?;
        ensure!(
            nodes
                .get(baseline)
                .is_some_and(|n| n.labels == ["ModelBaseline"]),
            "{id}: missing baseline"
        );
        ensure!(
            source_hashes.contains(string_property(p, "sourceHash")?),
            "{id}: missing source revision"
        );
        ensure!(
            !string_property(p, "sourceAnchor")?.is_empty(),
            "{id}: missing source anchor"
        );
    }
    for node in &graph.nodes {
        let [label] = node.labels.as_slice() else {
            bail!("{} needs one element type", node.id)
        };
        let type_id = format!("type-{label}");
        ensure!(
            nodes
                .get(type_id.as_str())
                .is_some_and(|n| n.labels == ["ElementTypeDefinition"]),
            "{}: undeclared type",
            node.id
        );
    }
    for edge in &graph.edges {
        let predicate = edge.relationship.as_deref().context("missing predicate")?;
        let id = format!("pred-{predicate}");
        let definition = nodes
            .get(id.as_str())
            .context("missing predicate definition")?;
        let from = nodes[edge.source.as_str()];
        let to = nodes[edge.target.as_str()];
        let pair = format!("{} → {}", from.labels[0], to.labels[0]);
        ensure!(
            string_property(&definition.properties, "endpointPairs")?
                .split(" | ")
                .any(|p| p == pair),
            "{}: invalid endpoint types",
            edge.id
        );
        ensure!(
            edge.properties.get("fromRevision") == from.properties.get("revision")
                && edge.properties.get("toRevision") == to.properties.get("revision"),
            "{}: endpoint revision mismatch",
            edge.id
        );
    }
    Ok(())
}

fn verify(path: &Path, expected: &Graph) -> Result<()> {
    let db = Database::open(path, false, false)?;
    let mut actual = db.export()?;
    let mut ids = BTreeMap::new();
    for n in &mut actual.nodes {
        let key = string_property(&n.properties, "modelId")?.to_owned();
        ids.insert(n.id.clone(), key.clone());
        n.id = key;
    }
    for e in &mut actual.edges {
        e.id = string_property(&e.properties, "modelId")?.to_owned();
        e.source = ids.get(&e.source).context("missing source node")?.clone();
        e.target = ids.get(&e.target).context("missing target node")?.clone();
    }
    let mut expected = expected.clone();
    expected.validate()?;
    actual.validate()?;
    ensure!(
        actual == expected,
        "native graph differs from the GraphJSON union"
    );
    // Exercise the three reader queries as well as the full data comparison.
    let queries = [
        (
            "import path",
            "MATCH p=(i:Interaction)-[:issues]->(c:CommandDefinition)-[:handledBy]->(u:UseCase)-[:invokes]->(f:FunctionDefinition) WHERE u.modelId = 'uc-import' RETURN p",
            1,
        ),
        (
            "import journey",
            "MATCH (j:Journey)-[:containsStep]->(a:JourneyStep)-[:precedes]->(b:JourneyStep) WHERE j.modelId = 'journey-db' RETURN a.name AS step, b.name AS next_step",
            3,
        ),
        (
            "recorded run",
            "MATCH (r:TestRun)-[:executes]->(t:TestCase)-[:checks]->(s:Scenario) WHERE s.modelId = 'scenario-db' RETURN t.name AS test, r.result AS result",
            1,
        ),
    ];
    for (name, query, count) in queries {
        let result = db.query_result(query, true, Props::new()).context(name)?;
        ensure!(
            result.table["rows"]
                .as_array()
                .is_some_and(|r| r.len() == count),
            "{name} returned an unexpected result: {}",
            result.display
        );
        if name == "import path" {
            let entities = result.entities.context("import path was not drawable")?;
            ensure!(
                entities.nodes.len() == 4 && entities.edges.len() == 3,
                "incomplete import path"
            );
        }
    }
    db.close()?;
    println!(
        "Verified {} nodes, {} relationships and three reader queries.",
        actual.nodes.len(),
        actual.edges.len()
    );
    Ok(())
}

fn build(destination: &Path, graph: &Graph) -> Result<()> {
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut wal = destination.as_os_str().to_owned();
    wal.push(".wal");
    ensure!(
        !destination.try_exists()? && !Path::new(&wal).try_exists()?,
        "choose an unused database path without a WAL sidecar"
    );
    let stage = tempfile::tempdir_in(parent)?;
    let working = stage.path().join("build.grafeo");
    {
        let db = Database::open(&working, true, true)?;
        db.import(graph)?;
        db.close()?;
    }
    // Verify a copy of the checkpoint in isolation, without the writer's WAL.
    let mut file = tempfile::Builder::new()
        .suffix(".grafeo")
        .tempfile_in(parent)?;
    std::io::copy(&mut fs::File::open(working)?, file.as_file_mut())?;
    file.as_file().sync_all()?;
    verify(file.path(), graph)?;
    file.persist_noclobber(destination)?;
    println!("Created {}", destination.display());
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [op, views, database] = args.as_slice() else {
        bail!("usage: system_design_demo <build|check> <GraphJSON directory> <database.grafeo>");
    };
    let graph = load_views(Path::new(views))?;
    let path = Path::new(database);
    match op.to_str() {
        Some("build") => build(path, &graph),
        Some("check") => verify(path, &graph),
        _ => bail!("expected build or check"),
    }
}
