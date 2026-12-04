use anyhow::{Context, Result, bail, ensure};
use constellation_core::{Graph, Props, Value};
use serde::{
    Deserialize, Serialize,
    de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fmt,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};
mod graphml;
pub const LIMIT: u64 = 64 << 20;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Native,
    Plain,
    Extended,
    Portable,
}

struct Strict(usize);
impl<'de> DeserializeSeed<'de> for Strict {
    type Value = Json;
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Json, D::Error> {
        if self.0 > 64 {
            return Err(de::Error::custom("depth exceeds 64"));
        }
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Strict {
    type Value = Json;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("JSON")
    }
    fn visit_unit<E: de::Error>(self) -> Result<Json, E> {
        Ok(Json::Null)
    }
    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Json, E> {
        Ok(v.into())
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Json, E> {
        Ok(v.into())
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Json, E> {
        Ok(v.into())
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Json, E> {
        Ok(v.into())
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Json, E> {
        Ok(v.into())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Json, A::Error> {
        let mut out = vec![];
        while let Some(v) = a.next_element_seed(Strict(self.0 + 1))? {
            out.push(v)
        }
        Ok(Json::Array(out))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Json, A::Error> {
        let mut m = serde_json::Map::new();
        while let Some(k) = a.next_key::<String>()? {
            if m.contains_key(&k) {
                return Err(de::Error::custom(format!("duplicate key {k:?}")));
            }
            m.insert(k, a.next_value_seed(Strict(self.0 + 1))?);
        }
        Ok(Json::Object(m))
    }
}
fn check_plain_integers(s: &str) -> Result<()> {
    // serde_json can otherwise round an overflowing integer token into a float.
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' {
                        i += 1
                    }
                    i += 1
                }
                i += 1
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && matches!(bytes[i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    i += 1
                }
                let token = &s[start..i];
                if !token.contains(['.', 'e', 'E']) {
                    token
                        .parse::<i64>()
                        .with_context(|| format!("integer at byte {start} outside i64"))?;
                }
            }
            _ => i += 1,
        }
    }
    Ok(())
}
pub fn strict(s: &str) -> Result<Json> {
    let mut d = serde_json::Deserializer::from_str(s);
    let v = Strict(0).deserialize(&mut d)?;
    d.end()?;
    Ok(v)
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    format: String,
    version: u32,
    graph: Graph,
}
fn plain_value(v: Json) -> Result<Value> {
    Ok(match v {
        Json::Null => Value::Null(()),
        Json::Bool(x) => Value::Bool(x),
        Json::String(s) => Value::String(s),
        Json::Number(x) => {
            if let Some(i) = x.as_i64() {
                Value::I64(i)
            } else if x.is_f64() {
                Value::F64(x.as_f64().context("invalid float")?)
            } else {
                bail!("integer outside i64")
            }
        }
        Json::Array(xs) => Value::List(xs.into_iter().map(plain_value).collect::<Result<_>>()?),
        Json::Object(m) => Value::Map(
            m.into_iter()
                .map(|(k, v)| Ok((k, plain_value(v)?)))
                .collect::<Result<_>>()?,
        ),
    })
}
fn plain_props(v: Option<Json>) -> Result<Props> {
    match plain_value(v.unwrap_or_else(|| json!({})))? {
        Value::Map(m) => Ok(m),
        _ => bail!("expected property object"),
    }
}
fn id(v: Json) -> Result<String> {
    if let Json::String(s) = v {
        Ok(s)
    } else {
        Ok(v.as_i64().context("expected string or i64 ID")?.to_string())
    }
}
fn plain(mut v: Json) -> Result<Graph> {
    use constellation_core::{Edge, Node};
    let obj = v.as_object_mut().context("expected graph object")?;
    let mut g = Graph {
        properties: plain_props(obj.remove("properties"))?,
        ..Graph::default()
    };
    let nodes = obj.remove("nodes").context("missing nodes")?;
    let edges = obj.remove("edges").context("missing edges")?;
    ensure!(obj.is_empty(), "unknown graph keys");
    for n in nodes.as_array().context("nodes must be an array")? {
        let mut n = n.as_object().context("invalid node")?.clone();
        let id = id(n.remove("id").context("missing node id")?)?;
        let has_labels = n.contains_key("labels");
        let mut labels: Vec<String> =
            serde_json::from_value(n.remove("labels").unwrap_or(json!([])))?;
        if let Some(l) = n.remove("label") {
            let l: String = serde_json::from_value(l)?;
            ensure!(!has_labels || labels == [l.clone()], "conflicting labels");
            labels = vec![l]
        }
        let properties = plain_props(n.remove("properties"))?;
        ensure!(n.is_empty(), "unknown fields on node {id}");
        g.nodes.push(Node {
            id,
            labels,
            properties,
        })
    }
    let edges = edges.as_array().context("edges must be an array")?;
    let mut ids = edges
        .iter()
        .filter_map(|e| e.get("id").cloned())
        .map(id)
        .collect::<Result<BTreeSet<_>>>()?;
    let mut seq = 0;
    for e in edges {
        let mut e = e.as_object().context("invalid edge")?.clone();
        let eid = match e.remove("id") {
            Some(v) => id(v)?,
            None => loop {
                seq += 1;
                let s = format!("e:{seq}");
                if ids.insert(s.clone()) {
                    break s;
                }
            },
        };
        let source = id(e.remove("source").context("missing source")?)?;
        let target = id(e.remove("target").context("missing target")?)?;
        let t = e.remove("type");
        let r = e.remove("relationship");
        ensure!(
            t.is_none() || r.is_none() || t == r,
            "conflicting relationship"
        );
        let relationship = serde_json::from_value(t.or(r).unwrap_or(Json::Null))?;
        let directed = serde_json::from_value(e.remove("directed").unwrap_or(Json::Bool(true)))?;
        let properties = plain_props(e.remove("properties"))?;
        ensure!(e.is_empty(), "unknown edge fields");
        g.edges.push(Edge {
            id: eid,
            source,
            target,
            relationship,
            directed,
            properties,
        })
    }
    Ok(g)
}
pub fn decode(bytes: &[u8]) -> Result<(Graph, Format)> {
    ensure!(bytes.len() as u64 <= LIMIT, "document exceeds 64 MiB");
    let s = std::str::from_utf8(bytes)?.trim_start_matches('\u{feff}');
    let (mut g, f) = if s.trim_start().starts_with('<') {
        graphml::read(s)?
    } else {
        let v = strict(s)?;
        if v.get("format").is_some() {
            for e in v
                .pointer("/graph/edges")
                .and_then(Json::as_array)
                .into_iter()
                .flatten()
            {
                ensure!(e.get("relationship").is_some(), "missing edge relationship")
            }
            let env: Envelope = serde_json::from_value(v)?;
            ensure!(
                env.format == "constellation.graphjson" && env.version == 1,
                "unsupported format or version"
            );
            (env.graph, Format::Native)
        } else {
            check_plain_integers(s)?;
            (plain(v)?, Format::Plain)
        }
    };
    g.validate()?;
    Ok((g, f))
}
pub fn encode(g: &Graph, f: Format) -> Result<Vec<u8>> {
    let mut g = g.clone();
    g.validate()?;
    let mut bytes = match f {
        Format::Native => serde_json::to_vec_pretty(&Envelope {
            format: "constellation.graphjson".into(),
            version: 1,
            graph: g,
        })?,
        Format::Extended | Format::Portable => graphml::write(&g, f)?.into_bytes(),
        Format::Plain => bail!("plain JSON is import only"),
    };
    bytes.push(b'\n');
    ensure!(
        bytes.len() as u64 <= LIMIT,
        "output exceeds file size limit"
    );
    Ok(bytes)
}
pub fn read(path: &Path) -> Result<Vec<u8>> {
    let mut b = vec![];
    File::open(path)?.take(LIMIT + 1).read_to_end(&mut b)?;
    ensure!(b.len() as u64 <= LIMIT, "file exceeds 64 MiB");
    Ok(b)
}
pub type Fingerprint = [u8; 32];
pub fn hash(b: &[u8]) -> Fingerprint {
    Sha256::digest(b).into()
}
pub fn save(path: &Path, bytes: &[u8], expected: Option<Fingerprint>) -> Result<Fingerprint> {
    let digest = hash(bytes);
    atomic_write(path, expected, |file| Ok(file.write_all(bytes)?))?;
    Ok(digest)
}
fn atomic_write(
    path: &Path,
    expected: Option<Fingerprint>,
    writer: impl FnOnce(&mut File) -> Result<()>,
) -> Result<()> {
    use std::io::{Error, ErrorKind};
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    writer(tmp.as_file_mut())?;
    tmp.as_file_mut().flush()?;
    if let Some(f) = expected {
        let m = fs::symlink_metadata(path)?;
        if !m.is_file() || hash(&read(path)?) != f {
            return Err(Error::new(
                ErrorKind::AlreadyExists,
                "destination changed or is not a regular file; use Save As",
            )
            .into());
        }
        tmp.as_file().set_permissions(m.permissions())?;
        tmp.as_file().sync_all()?;
        tmp.persist(path).map_err(|e| e.error)?;
    } else {
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(path).map_err(|e| e.error)?;
    }
    #[cfg(unix)]
    File::open(parent)?.sync_all()?;
    Ok(())
}
#[cfg(test)]
mod atomic_tests {
    use super::*;
    #[test]
    fn interrupted_write_preserves_original() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("graph");
        let h = save(&path, b"original", None).unwrap();
        assert!(
            atomic_write(&path, Some(h), |f| {
                f.write_all(b"partial")?;
                bail!("injected write fault")
            })
            .is_err()
        );
        assert_eq!(read(&path).unwrap(), b"original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
