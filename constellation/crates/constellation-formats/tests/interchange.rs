use constellation_core::{analysis::Network, *};
use constellation_formats::*;
use std::fs;
const DEMO: &[u8] = include_bytes!("../../../fixtures/architecture.graphjson");
const MIX: &[u8] = include_bytes!("../../../fixtures/mixed-values.graphjson");
#[test]
fn round_trips() {
    for bytes in [DEMO, MIX] {
        let (g, _) = decode(bytes).unwrap();
        for f in [Format::Extended, Format::Native] {
            let bytes = encode(&g, f).unwrap();
            let (restored, format) = decode(&bytes).unwrap();
            assert_eq!(f, format);
            assert_eq!(g, restored);
            if let Some(Value::F64(z)) = restored.properties.get("zero") {
                assert!(z.is_sign_negative())
            }
        }
        assert!(encode(&g, Format::Portable).is_err());
    }
}
#[test]
fn ordinary_keys_and_direction() {
    let (g, f) = decode(include_bytes!("../../../fixtures/mixed.graphml")).unwrap();
    assert_eq!(f, Format::Portable);
    assert_eq!(g.edges.len(), 2);
    assert!(g.edges[0].directed);
    assert!(!g.edges[1].directed);
    assert_eq!(g.edges[1].properties["weight"], Value::F64(1.));
    let xml = encode(&g, Format::Portable).unwrap();
    assert_eq!(decode(&xml).unwrap().0, g);
}
#[test]
fn hostile_and_malformed_inputs() {
    for b in [br#"{"nodes":[],"nodes":[],"edges":[]}"#.as_slice(),br#"{"nodes":[{"id":"a"},{"id":"a"}],"edges":[]}"#,br#"{"nodes":[{"id":"a","labels":["X","X"]}],"edges":[]}"#,br#"{"nodes":[],"edges":[{"source":"missing","target":"none"}]}"#,br#"{"nodes":[],"edges":[],"properties":{"x":9999999999999999999999999999999999}}"#,b"<!DOCTYPE graphml><graphml/>",b"<graphml/>",b"\xff",br#"{"format":"constellation.graphjson","version":2,"graph":{"properties":{},"nodes":[],"edges":[]}}"#]{assert!(decode(b).is_err(),"{b:?}");}
}
#[test]
fn plain_id_and_property_rules() {
    let (g,f)=decode(br#"{"nodes":[{"id":1,"label":"A","properties":{"x":-3}}],"edges":[{"id":"e:1","source":"1","target":1},{"source":1,"target":1}]}"#).unwrap();
    assert_eq!(f, Format::Plain);
    assert_eq!(g.edges[1].id, "e:2");
    assert_eq!(g.nodes[0].properties["x"], Value::I64(-3));
    assert!(decode(br#"{"nodes":[{"id":1},{"id":"1"}],"edges":[]}"#).is_err())
}
#[test]
fn saves_detect_changes_and_refuse_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("graph");
    let h = save(&p, DEMO, None).unwrap();
    assert!(save(&p, MIX, None).is_err());
    fs::write(&p, b"external").unwrap();
    assert!(save(&p, MIX, Some(h)).is_err());
    assert_eq!(read(&p).unwrap(), b"external");
    #[cfg(unix)]
    {
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&p, &link).unwrap();
        assert!(save(&link, MIX, Some(hash(b"external"))).is_err())
    }
}
#[test]
fn transaction_checkpoint_cascade() {
    let (g, _) = decode(MIX).unwrap();
    let n = g.nodes[0].clone();
    let mut d = Document::new(g.clone()).unwrap();
    assert!(
        d.apply(vec![
            Edit::RemoveNode(n.id.clone()),
            Edit::RemoveEdge("missing".into())
        ])
        .is_err()
    );
    assert_eq!(d.graph(), &g);
    assert!(!d.dirty());
    d.apply(vec![Edit::RemoveNode(n.id.clone())]).unwrap();
    assert!(d.dirty());
    assert!(d.graph().edges.is_empty());
    d.history(false).unwrap();
    assert_eq!(d.graph(), &g);
    assert!(!d.dirty());
    d.history(true).unwrap();
    d.mark_saved();
    d.history(false).unwrap();
    assert!(d.dirty());
    d.apply(vec![Edit::SetNode(n)]).unwrap();
    assert!(d.history(true).is_err());
}
#[test]
fn commerce_analysis() {
    let (g, _) = decode(DEMO).unwrap();
    let net = Network::new(&g).unwrap();
    assert_eq!(net.components(), (1, 20));
    let (cost, path) = net.path("order-api", "bank", Some("weight")).unwrap();
    assert_eq!(cost, 2.5);
    assert_eq!(path, ["e12", "e16"]);
    assert!((net.ranks().iter().map(|(_, r)| r).sum::<f64>() - 1.).abs() < 1e-8);
}
#[test]
fn strict_xml_structure() {
    let prefix =
        "<graphml xmlns='http://graphml.graphdrawing.org/xmlns'><graph edgedefault='directed'>";
    for child in [
        "<port/>",
        "<hyperedge/>",
        "<node id='a'><graph edgedefault='directed'/></node>",
        "<edge source='a' target='a' sourceport='one'/>",
        "<unknown/>",
    ] {
        assert!(decode(format!("{prefix}{child}</graph></graphml>").as_bytes()).is_err())
    }
}

#[test]
fn float_bits_survive_native_and_extended() {
    let mut state = 1u64;
    for _ in 0..250 {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let x = f64::from_bits(state);
        if !x.is_finite() {
            continue;
        }
        let g = Graph {
            properties: Props::from([("f".into(), Value::F64(x))]),
            ..Default::default()
        };
        for mode in [Format::Extended, Format::Native] {
            let bytes = encode(&g, mode).unwrap();
            let (back, _) = decode(&bytes).unwrap();
            let Value::F64(v) = back.properties["f"] else {
                panic!("lost float")
            };
            assert_eq!(v.to_bits(), state);
        }
    }
}
#[test]
fn reject_invalid_native_typed_values() {
    for val in [
        r#"{"type":"null"}"#,
        r#"{"type":"i64","value":"+1"}"#,
        r#"{"type":"mystery","value":false}"#,
        r#"{"type":"date","value":"2025-02-29"}"#,
        r#"{"type":"timestamp","value":"2025-01-01T10:00:00.1234567Z"}"#,
        r#"{"type":"vector","value":[1e99]}"#,
    ] {
        let mut v = serde_json::json!({"format":"constellation.graphjson","version":1,"graph":{"properties":{},"nodes":[],"edges":[]}});
        v["graph"]["properties"]["bad"] = serde_json::from_str(val).unwrap();
        assert!(
            decode(&serde_json::to_vec(&v).unwrap()).is_err(),
            "accepted {val}"
        );
    }
}

#[test]
fn append_is_atomic_and_reversible() {
    use constellation_core::{Document, Edit};
    let (a, _) = decode(DEMO).unwrap();
    let (b, _) = decode(include_bytes!("../../../fixtures/mixed-values.graphjson")).unwrap();
    let mut doc = Document::new(a.clone()).unwrap();
    doc.apply(vec![Edit::Append(b.clone())]).unwrap();
    let merged = doc.graph().clone();
    assert_eq!(merged.nodes.len(), a.nodes.len() + b.nodes.len());
    assert!(doc.apply(vec![Edit::Append(b)]).is_err());
    assert_eq!(doc.graph(), &merged);
    doc.history(false).unwrap();
    assert_eq!(doc.graph(), &a);
    doc.history(true).unwrap();
    assert_eq!(doc.graph(), &merged);
}
#[test]
fn incident_index_matches_graph_after_edit_batches() {
    use constellation_core::{Document, Edit};
    let (graph, _) = decode(DEMO).unwrap();
    let mut store = Document::new(graph).unwrap();
    let mut seed = 0x65ef2721_u64;
    for _ in 0..120 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let before = store.graph().clone();
        let node = before.nodes[seed as usize % before.nodes.len()].id.clone();
        store.apply(vec![Edit::RemoveNode(node)]).unwrap();
        for n in &before.nodes {
            let expected: Vec<_> = store
                .graph()
                .edges
                .iter()
                .filter(|e| e.source == n.id || e.target == n.id)
                .collect();
            assert_eq!(store.incident_edges(&n.id).collect::<Vec<_>>(), expected);
        }
        store.history(false).unwrap();
        assert_eq!(store.graph(), &before);
    }
}

#[test]
fn parallel_zero_weight_direction_and_undirected_loop() {
    let (graph,_)=decode(br#"{"nodes":[{"id":"a"},{"id":"b"},{"id":"c"}],"edges":[{"id":"a1","source":"a","target":"b","directed":true,"properties":{"w":3}},{"id":"a2","source":"a","target":"b","directed":true,"properties":{"w":0}},{"id":"loop","source":"a","target":"a","directed":false,"properties":{"w":1}}]}"#).unwrap();
    let net = Network::new(&graph).unwrap();
    assert_eq!(net.degree_by_direction("a"), [0, 2, 2]);
    assert_eq!(
        net.path("a", "b", Some("w")).unwrap(),
        (0., vec!["a2".into()])
    );
    assert_eq!(net.path("a", "b", None).unwrap(), (1., vec!["a1".into()]));
    assert!(net.path("b", "a", None).is_err());
    assert_eq!(net.path("c", "c", None).unwrap(), (0., vec![]));
    assert_eq!(net.components(), (2, 3));
    let (ranks, _, converged) = net.pagerank();
    assert!(converged);
    assert!((1. - ranks.iter().map(|(_, r)| r).sum::<f64>()).abs() < 1e-6);
}
