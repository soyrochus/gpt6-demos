use super::*;
use constellation_core::{Edge, Node};
use roxmltree::Node as Xml;
use std::collections::BTreeMap;
const NS: &str = "http://graphml.graphdrawing.org/xmlns";
const PREFIX: &str = "constellation.";
fn required<'a>(n: Xml<'a, '_>, field: &str) -> Result<&'a str> {
    n.attribute(field)
        .with_context(|| format!("{} requires {field}", n.tag_name().name()))
}
fn attrs(n: Xml, allowed: &[&str]) -> Result<()> {
    for a in n.attributes() {
        if a.namespace() == Some("http://www.w3.org/2001/XMLSchema-instance")
            && a.name() == "schemaLocation"
        {
            continue;
        }
        ensure!(
            a.namespace().is_none() && allowed.contains(&a.name()),
            "unsupported {} attribute {}",
            n.tag_name().name(),
            a.name()
        )
    }
    Ok(())
}
fn elements<'a, 'b>(n: Xml<'a, 'b>) -> impl Iterator<Item = Xml<'a, 'b>> {
    n.children().filter(Xml::is_element)
}
fn content(n: Xml) -> Result<String> {
    ensure!(
        elements(n).next().is_none(),
        "unsupported XML child in value"
    );
    Ok(n.children()
        .filter(Xml::is_text)
        .filter_map(|x| x.text())
        .collect())
}
fn boolean(s: &str) -> Result<bool> {
    match s.trim() {
        "1" | "true" => Ok(true),
        "0" | "false" => Ok(false),
        _ => bail!("invalid boolean {s}"),
    }
}
fn scalar(s: &str, t: &str) -> Result<Value> {
    let v = s.trim();
    Ok(match t {
        "string" => Value::String(s.into()),
        "boolean" => Value::Bool(boolean(v)?),
        "int" => Value::I64(v.parse::<i32>()?.into()),
        "long" => Value::I64(v.parse()?),
        "double" => Value::F64(v.parse()?),
        "float" => Value::F64(v.parse::<f32>()?.into()),
        _ => bail!("unknown key type {t}"),
    })
}
struct Key {
    name: String,
    scope: String,
    ty: String,
    default: Option<String>,
}
type Keys = BTreeMap<String, Key>;
fn data(n: Xml, keys: &Keys, budget: &mut usize) -> Result<Props> {
    let scope = n.tag_name().name();
    let mut p = Props::new();
    for x in elements(n) {
        match x.tag_name().name() {
            "data" => {
                attrs(x, &["key"])?;
                let k = keys.get(required(x, "key")?).context("unknown data key")?;
                ensure!(
                    k.scope == "all" || k.scope == scope,
                    "data key outside scope"
                );
                let s = content(x)?;
                *budget += s.len() + k.name.len() + 16;
                ensure!(*budget <= 32 << 20, "property budget exceeded");
                ensure!(
                    p.insert(k.name.clone(), scalar(&s, &k.ty)?).is_none(),
                    "duplicate data {}",
                    k.name
                )
            }
            "node" | "edge" if scope == "graph" => {}
            other => bail!("unsupported {other} under {scope}"),
        }
    }
    for k in keys
        .values()
        .filter(|k| k.scope == "all" || k.scope == scope)
    {
        if let Some(s) = &k.default
            && !p.contains_key(&k.name)
        {
            *budget += s.len() + k.name.len() + 16;
            ensure!(*budget <= 32 << 20, "expanded defaults exceed budget");
            p.insert(k.name.clone(), scalar(s, &k.ty)?);
        }
    }
    Ok(p)
}
fn take(p: &mut Props, k: &str) -> Result<String> {
    match p.remove(&format!("{PREFIX}{k}")) {
        Some(Value::String(s)) => Ok(s),
        _ => bail!("missing or invalid extension field {k}"),
    }
}
fn typed(p: &mut Props) -> Result<Props> {
    let s = take(p, "typed-properties")?;
    ensure!(p.is_empty(), "mixed ordinary and extended data");
    Ok(serde_json::from_value(strict(&s)?)?)
}
pub fn read(s: &str) -> Result<(Graph, Format)> {
    use quick_xml::{Reader, events::Event};
    let mut reader = Reader::from_str(s);
    let mut depth = 0usize;
    let mut count = 0usize;
    loop {
        match reader.read_event()? {
            Event::Start(_) => {
                depth += 1;
                count += 1;
                ensure!(depth <= 64, "XML too deep")
            }
            Event::End(_) => depth = depth.checked_sub(1).context("unbalanced XML")?,
            Event::Empty(_) => count += 1,
            Event::DocType(_) | Event::PI(_) => {
                bail!("DTD and processing instructions unsupported")
            }
            Event::Decl(decl) => {
                if let Some(enc) = decl.encoding() {
                    ensure!(enc?.eq_ignore_ascii_case(b"UTF-8"), "only UTF-8 supported")
                }
            }
            Event::Eof => break,
            _ => {}
        }
        ensure!(count <= 1_000_000, "too many XML elements")
    }
    let doc = roxmltree::Document::parse_with_options(
        s,
        roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 2_000_000,
            ..Default::default()
        },
    )?;
    let root = doc.root_element();
    ensure!(root.tag_name().name() == "graphml", "expected graphml");
    attrs(root, &[])?;
    for n in doc.descendants().filter(Xml::is_element) {
        ensure!(
            n.tag_name().namespace() == Some(NS),
            "invalid namespace on {}",
            n.tag_name().name()
        );
        ensure!(n.ancestors().take(65).count() < 65, "XML too deep");
    }
    let mut keys = Keys::new();
    let mut graph = None;
    for x in elements(root) {
        match x.tag_name().name() {
            "graph" => {
                ensure!(graph.replace(x).is_none(), "multiple graphs")
            }
            "key" => {
                attrs(x, &["id", "attr.name", "attr.type", "for"])?;
                let id = required(x, "id")?;
                let name = x.attribute("attr.name").unwrap_or(id).to_owned();
                let ty = x.attribute("attr.type").unwrap_or("string").to_owned();
                ensure!(
                    ["string", "boolean", "int", "long", "float", "double"].contains(&ty.as_str()),
                    "unknown GraphML type {ty}"
                );
                let scope = x.attribute("for").unwrap_or("all").to_owned();
                ensure!(
                    ["node", "graph", "edge", "all"].contains(&scope.as_str()),
                    "unsupported scope"
                );
                ensure!(
                    !keys.values().any(|k| k.name == name
                        && (k.scope == scope || k.scope == "all" || scope == "all")),
                    "overlapping GraphML key {name}"
                );
                let mut default = None;
                for d in elements(x) {
                    ensure!(
                        d.tag_name().name() == "default" && default.is_none(),
                        "unexpected key child"
                    );
                    attrs(d, &[])?;
                    let text = content(d)?;
                    scalar(&text, &ty)?;
                    default = Some(text)
                }
                ensure!(
                    keys.insert(
                        id.to_owned(),
                        Key {
                            name,
                            scope,
                            ty,
                            default
                        }
                    )
                    .is_none(),
                    "duplicate key {id}"
                )
            }
            k => bail!("unsupported root child {k}"),
        }
    }
    let graph = graph.context("missing graph")?;
    attrs(graph, &["id", "edgedefault"])?;
    let directed = match required(graph, "edgedefault")? {
        "directed" => true,
        "undirected" => false,
        _ => bail!("invalid edgedefault"),
    };
    let mut budget = 0;
    let mut p = data(graph, &keys, &mut budget)?;
    let extended = p.contains_key("constellation.version");
    if extended {
        ensure!(
            take(&mut p, "version")? == "1",
            "unknown GraphML extension version"
        );
        p = typed(&mut p)?
    }
    let mut g = Graph {
        properties: p,
        ..Graph::default()
    };
    let mut remap = BTreeMap::new();
    let mut ids: BTreeSet<_> = elements(graph)
        .filter(|x| x.tag_name().name() == "edge")
        .filter_map(|x| x.attribute("id"))
        .map(str::to_owned)
        .collect();
    let mut seq = 0;
    for x in elements(graph) {
        match x.tag_name().name() {
            "node" => {
                attrs(x, &["id"])?;
                let raw = required(x, "id")?;
                let mut p = data(x, &keys, &mut budget)?;
                let (id, labels) = if extended {
                    let id = if p.contains_key("constellation.original-id") {
                        take(&mut p, "original-id")?
                    } else {
                        raw.into()
                    };
                    let labels = serde_json::from_value(strict(&take(&mut p, "labels")?)?)?;
                    p = typed(&mut p)?;
                    (id, labels)
                } else {
                    (raw.into(), vec![])
                };
                ensure!(
                    remap.insert(raw, id.clone()).is_none(),
                    "duplicate XML node id"
                );
                g.nodes.push(Node {
                    id,
                    labels,
                    properties: p,
                })
            }
            "edge" => {
                attrs(x, &["id", "source", "target", "directed"])?;
                let mut id = x.attribute("id").map(str::to_owned).unwrap_or_else(|| {
                    loop {
                        seq += 1;
                        let id = format!("edge{seq}");
                        if ids.insert(id.clone()) {
                            break id;
                        }
                    }
                });
                let mut p = data(x, &keys, &mut budget)?;
                let mut relationship = None;
                if extended {
                    if p.contains_key("constellation.original-id") {
                        id = take(&mut p, "original-id")?
                    }
                    relationship = serde_json::from_value(strict(&take(&mut p, "relationship")?)?)?;
                    p = typed(&mut p)?
                }
                g.edges.push(Edge {
                    id,
                    source: required(x, "source")?.into(),
                    target: required(x, "target")?.into(),
                    directed: x
                        .attribute("directed")
                        .map(boolean)
                        .transpose()?
                        .unwrap_or(directed),
                    relationship,
                    properties: p,
                })
            }
            _ => {}
        }
    }
    for e in &mut g.edges {
        for id in [&mut e.source, &mut e.target] {
            *id = remap
                .get(id.as_str())
                .context("unknown XML endpoint")?
                .clone()
        }
    }
    Ok((
        g,
        if extended {
            Format::Extended
        } else {
            Format::Portable
        },
    ))
}
fn esc(s: &str) -> Result<String> {
    ensure!(s.chars().all(|c|matches!(c,'\t'|'\n'|'\r'|' '..='\u{d7ff}'|'\u{e000}'..='\u{fffd}'|'\u{10000}'..='\u{10ffff}')),"non-XML character");
    Ok(quick_xml::escape::escape(s)
        .replace('\r', "&#13;")
        .replace('\n', "&#10;")
        .replace('\t', "&#9;"))
}
fn scalar_text(v: &Value) -> Result<(&str, String)> {
    Ok(match v {
        Value::String(s) => ("string", s.clone()),
        Value::Bool(x) => ("boolean", x.to_string()),
        Value::I64(i) => ("long", i.to_string()),
        Value::F64(x) => ("double", x.to_string()),
        _ => bail!("value requires extended GraphML"),
    })
}
fn portable_id(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || ".-_".contains(c))
}
pub fn write(g: &Graph, f: Format) -> Result<String> {
    use std::fmt::Write;
    let ext = f == Format::Extended;
    let mut declarations = BTreeMap::new();
    if ext {
        for (scope, k) in [
            ("graph", "version"),
            ("node", "original-id"),
            ("edge", "original-id"),
            ("node", "labels"),
            ("edge", "relationship"),
            ("all", "typed-properties"),
        ] {
            declarations.insert((scope, format!("{PREFIX}{k}")), "string");
        }
    } else {
        let mut ids = BTreeSet::new();
        let mut report = constellation_core::conversion::ConversionReport::default();
        for (kind, id, category) in g
            .nodes
            .iter()
            .map(|n| ("node", &n.id, !n.labels.is_empty()))
            .chain(
                g.edges
                    .iter()
                    .map(|e| ("edge", &e.id, e.relationship.is_some())),
            )
        {
            let at = format!("{kind} {id}");
            if category {
                report.reject(
                    "category",
                    &at,
                    if kind == "node" {
                        "labels"
                    } else {
                        "relationship"
                    },
                    "Choose extended GraphML to preserve the category",
                )
            }
            if !portable_id(id) || !ids.insert(id) {
                report.reject(
                    "identity",
                    &at,
                    "id",
                    "Choose extended GraphML to preserve this ID",
                )
            }
        }
        for (scope, id, p) in std::iter::once(("graph", "", &g.properties))
            .chain(
                g.nodes
                    .iter()
                    .map(|n| ("node", n.id.as_str(), &n.properties)),
            )
            .chain(
                g.edges
                    .iter()
                    .map(|e| ("edge", e.id.as_str(), &e.properties)),
            )
        {
            for (k, v) in p {
                let at = format!("{scope} {id}");
                if k == "constellation.version" && scope == "graph" {
                    report.reject(
                        "reserved",
                        &at,
                        k,
                        "Choose extended GraphML for this reserved marker",
                    )
                }
                match scalar_text(v) {
                    Ok((ty, value)) => {
                        if esc(k).is_err() || esc(&value).is_err() {
                            report.reject(
                                "xml_character",
                                &at,
                                k,
                                "Choose native GraphJSON for this string",
                            )
                        }
                        if declarations
                            .insert((scope, k.clone()), ty)
                            .is_some_and(|old| old != ty)
                        {
                            report.reject(
                                "mixed_types",
                                &at,
                                k,
                                "Choose extended GraphML for mixed scalar types",
                            )
                        }
                    }
                    Err(_) => report.reject(
                        "property_type",
                        &at,
                        k,
                        "Choose extended GraphML for this property type",
                    ),
                }
            }
        }
        report.finish()?;
    }
    let mut xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<graphml xmlns=\"{NS}\">\n");
    let mut keys = BTreeMap::new();
    for (i, ((scope, k), ty)) in declarations.into_iter().enumerate() {
        writeln!(
            xml,
            "<key id=\"k{i}\" for=\"{scope}\" attr.name=\"{}\" attr.type=\"{ty}\"/>",
            esc(&k)?
        )?;
        keys.insert((scope, k), i);
    }
    let datum = |scope, name: &str, text: &str| -> Result<String> {
        let k = keys
            .get(&(scope, name.to_owned()))
            .context("missing declared key")?;
        Ok(format!("<data key=\"k{k}\">{}</data>", esc(text)?))
    };
    let properties = |scope, p: &Props| -> Result<String> {
        if ext {
            datum(
                "all",
                "constellation.typed-properties",
                &serde_json::to_string(p)?,
            )
        } else {
            p.iter()
                .map(|(k, v)| datum(scope, k, &scalar_text(v)?.1))
                .collect()
        }
    };
    xml.push_str("<graph edgedefault=\"directed\">\n");
    if ext {
        xml += &datum("graph", "constellation.version", "1")?
    }
    xml += &properties("graph", &g.properties)?;
    let mut remap = BTreeMap::new();
    for (i, n) in g.nodes.iter().enumerate() {
        let id = if ext { format!("n{i}") } else { esc(&n.id)? };
        write!(xml, "<node id=\"{id}\">")?;
        remap.insert(&n.id, id);
        if ext {
            xml += &datum("node", "constellation.original-id", &n.id)?;
            xml += &datum(
                "node",
                "constellation.labels",
                &serde_json::to_string(&n.labels)?,
            )?
        }
        xml += &properties("node", &n.properties)?;
        xml.push_str("</node>\n");
    }
    for (i, e) in g.edges.iter().enumerate() {
        let id = if ext { format!("e{i}") } else { esc(&e.id)? };
        write!(
            xml,
            "<edge id=\"{id}\" source=\"{}\" target=\"{}\" directed=\"{}\">",
            remap[&e.source], remap[&e.target], e.directed
        )?;
        if ext {
            xml += &datum("edge", "constellation.original-id", &e.id)?;
            xml += &datum(
                "edge",
                "constellation.relationship",
                &serde_json::to_string(&e.relationship)?,
            )?
        }
        xml += &properties("edge", &e.properties)?;
        xml.push_str("</edge>\n");
    }
    xml.push_str("</graph>\n</graphml>");
    Ok(xml)
}
