use constellation_core::{Edit::*, *};
use constellation_formats::decode;
use constellation_grafeo::Database;
fn fixture() -> Graph {
    decode(include_bytes!("../../../fixtures/architecture.graphjson"))
        .unwrap()
        .0
}
#[test]
fn import_create_edit_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("commerce.grafeo");
    let db = Database::open(&path, true, true).unwrap();
    let map = db.import(&fixture()).unwrap();
    assert_eq!(map.len(), 20);
    let mut g = db.sample().unwrap();
    assert_eq!((g.nodes.len(), g.edges.len()), (20, 23));
    let id = format!("g:n:{}", map["order-api"].0);
    let mut item = g.node(&id).unwrap().clone();
    item.labels.push("Edited".into());
    item.properties.insert("criticality".into(), Value::I64(7));
    db.edit(&SetNode(item), &g).unwrap();
    for cypher in [false, true] {
        let (table, _) = db
            .query(
                "MATCH (a)-[r]->(b) RETURN a, r, b LIMIT 1",
                cypher,
                Props::new(),
            )
            .unwrap();
        assert!(table.contains("_id"));
        let (_, entities) = db
            .query(
                "MATCH p=(a)-[r]->(b) RETURN p LIMIT 1",
                cypher,
                Props::new(),
            )
            .unwrap();
        let returned = entities.expect("typed entity results");
        assert_eq!((returned.nodes.len(), returned.edges.len()), (2, 1));
        assert!(
            db.query("RETURN 1", cypher, Props::new())
                .unwrap()
                .1
                .is_none()
        );
    }
    assert!(db.edit(&RemoveNode(id.clone()), &g).is_err());
    g.edges[0].directed = false;
    assert!(db.import(&g).is_err());
    assert_eq!(db.export().unwrap().nodes.len(), 20);
    db.close().unwrap();
    drop(db);
    let db = Database::open(&path, false, false).unwrap();
    let snapshot = db.export().unwrap();
    let item = snapshot.node(&id).unwrap();
    assert!(item.labels.contains(&"Edited".into()));
    assert_eq!(item.properties["criticality"], Value::I64(7));
    assert!(db.import(&fixture()).is_err());
}
#[test]
fn refuse_legacy_or_unknown_writes() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("old.grafeo");
    std::fs::write(&p, b"GRAF\x01\x00\x00\x00").unwrap();
    assert!(Database::open(&p, false, true).is_err());
    assert_eq!(std::fs::read(&p).unwrap(), b"GRAF\x01\x00\x00\x00");
    assert!(Database::open(&p, true, true).is_err());
}

#[test]
fn checked_cascade_uses_authoritative_incident_edges() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(&dir.path().join("cascade.grafeo"), true, true).unwrap();
    let map = db.import(&fixture()).unwrap();
    let id = format!("g:n:{}", map["order-api"].0);
    let edges = db.incident_ids(&id).unwrap();
    assert!(!edges.is_empty());
    assert_eq!(db.neighborhood(&id).unwrap().edges.len(), edges.len());
    assert!(db.delete_confirmed(&id, &[]).is_err());
    assert_eq!(db.export().unwrap().nodes.len(), 20);
    db.delete_confirmed(&id, &edges).unwrap();
    let g = db.export().unwrap();
    assert_eq!((g.nodes.len(), g.edges.len()), (19, 23 - edges.len()));
}

#[test]
fn typed_query_table_is_exportable() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(&dir.path().join("query.grafeo"), true, true).unwrap();
    let q = db
        .query_result(
            "RETURN $n AS amount",
            true,
            Props::from([("n".into(), Value::I64(i64::MAX))]),
        )
        .unwrap();
    assert_eq!(q.table["columns"][0], "amount");
    assert_eq!(q.table["rows"][0][0]["type"], "i64");
    assert_eq!(q.table["rows"][0][0]["value"], i64::MAX.to_string());
}
