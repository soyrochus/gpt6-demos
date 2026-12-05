use super::*;
fn send(app: &mut App, m: Msg) {
    let _ = app.handle(m).unwrap();
}
#[test]
fn document_edit_workspace_restore() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::boot(None, false);
    send(&mut app, Msg::File(Op::Demo));
    assert_eq!(app.visible.nodes.len(), 9);
    assert_eq!(app.selected.as_ref().unwrap().1, "order-api");
    send(&mut app, Msg::SwitchView(0));
    let n = app.visible.nodes.len();
    send(&mut app, Msg::NewNode);
    send(&mut app, Msg::Apply);
    assert_eq!(app.visible.nodes.len(), n + 1);
    let id = app.selected.clone().unwrap().1;
    send(&mut app, Msg::NewEdge);
    send(&mut app, Msg::Pick(false, "order-api".into()));
    send(&mut app, Msg::Pick(false, id.clone()));
    send(&mut app, Msg::Apply);
    assert_eq!(app.visible.edges.len(), 24);
    send(&mut app, Msg::History(false));
    assert_eq!(app.visible.edges.len(), 23);
    send(&mut app, Msg::History(true));
    send(&mut app, Msg::Pick(false, id.clone()));
    send(&mut app, Msg::Mode(Mode::Spatial));
    send(&mut app, Msg::Pin);
    assert!(app.camera().pins.contains(&id));
    assert!(!app.views[0].plan.pins.contains(&id));
    let p = dir.path().join("edited.graphjson");
    let save = app.save_graph(&p, Format::Native, true, false).unwrap();
    complete(&mut app, save);
    let w = dir.path().join("overview.constellation.json");
    app.save_ws(&w).unwrap();
    let mut other = App::boot(Some(&w), false);
    assert_eq!(other.doc.graph(), app.doc.graph());
    assert_eq!(other.views[0].mode, Mode::Spatial);
    assert!(other.camera().pins.contains(&id));
    send(&mut other, Msg::Pick(false, id));
    send(&mut other, Msg::Delete);
    send(&mut other, Msg::Cancel);
    assert_eq!(other.visible.nodes.len(), n + 1);
    std::fs::write(p, b"replaced").unwrap();
    assert!(other.open(&w, false, false).is_err());
    assert_eq!(other.visible.nodes.len(), n + 1);
}
#[test]
fn closure_and_stale_layout() {
    let mut app = App::boot(None, false);
    send(&mut app, Msg::File(Op::Demo));
    let old = app.generation;
    send(&mut app, Msg::Search("order".into()));
    assert!(app.visible.edges.iter().all(|e|app.visible.node(&e.source).is_some()&&app.visible.node(&e.target).is_some()));
    send(&mut app, Msg::Layout(old, Some(Positions::new())));
    assert!(!app.camera().positions.is_empty());
}

#[test]
fn zoom_anchor_drag_and_fit() {
    let mut app = App::boot(None, true);
    send(&mut app, Msg::Fit);
    assert!(app.camera().zoom.is_finite());
    let _ = app.begin_file_operation(Op::Demo).unwrap();
    send(&mut app, Msg::SwitchView(0));
    let anchor = [0.35, -0.28];
    let world = |v: &View| {
        [
            (anchor[0] - v.offset[0]) / v.zoom,
            (anchor[1] - v.offset[1]) / v.zoom,
        ]
    };
    let a = world(app.camera());
    send(&mut app, Msg::Zoom(1.7, anchor));
    let b = world(app.camera());
    assert!((a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12);
    let old = app.camera().positions["bank"];
    send(
        &mut app,
        Msg::Drag {
            node: Some("bank".into()),
            dx: 0.2,
            dy: 0.4,
            orbit: false,
        },
    );
    assert!(app.camera().pins.contains("bank"));
    assert!(app.camera().positions["bank"][0] > old[0]);
    assert!(app.camera().positions["bank"][1] < old[1]);
}

#[cfg(feature = "database")]
#[test]
fn commerce_demo_through_workers_and_native_database() {
    fn run(a: &mut App, m: Msg) {
        let task = a.handle(m).unwrap();
        complete(a, task);
    }
    fn file(a: &mut App, op: Op, p: &Path) {
        run(a, Msg::Selected(op, p.to_owned()));
    }
    let dir = tempfile::tempdir().unwrap();
    let mut a = App::boot(None, false);
    run(&mut a, Msg::File(Op::Demo));
    run(&mut a, Msg::SwitchView(0));
    run(&mut a, Msg::Fit);
    run(&mut a, Msg::Mode(Mode::Spatial));
    run(&mut a, Msg::Force);
    run(&mut a, Msg::Pick(false, "order-api".into()));
    run(&mut a, Msg::Focus);
    run(&mut a, Msg::Mode(Mode::Plan));
    run(&mut a, Msg::PathStart);
    run(&mut a, Msg::Pick(false, "bank".into()));
    run(&mut a, Msg::PathEnd(true));
    assert!(a.result.contains("2.5"));
    run(&mut a, Msg::Metrics(false));
    assert!(a.result.contains("20 strong"));
    let p = dir.path().join("commerce.graphjson");
    file(&mut a, Op::SaveAs, &p);
    let w = dir.path().join("commerce.constellation.json");
    file(&mut a, Op::Workspace, &w);
    file(&mut a, Op::Open, &w);
    let x = dir.path().join("exchange.graphml");
    file(&mut a, Op::Export(false), &x);
    file(&mut a, Op::Open, &x);
    assert_eq!(a.visible.nodes.len(), 20);
    let db = dir.path().join("commerce.grafeo");
    file(&mut a, Op::CreateDb, &db);
    file(&mut a, Op::Import, &p);
    run(&mut a, Msg::Confirm);
    assert_eq!(a.doc.graph().edges.len(), 23);
    assert_eq!(
        a.result_table.as_ref().unwrap()["rows"]
            .as_array()
            .unwrap()
            .len(),
        43
    );
    for cypher in [false, true] {
        run(
            &mut a,
            Msg::QueryText("MATCH p=(a)-[r]->(b) RETURN p LIMIT 1".into()),
        );
        run(&mut a, Msg::Run(cypher));
        run(&mut a, Msg::Confirm);
        run(&mut a, Msg::ShowQuery);
        assert_eq!(a.visible.edges.len(), 1);
        run(&mut a, Msg::Refresh);
    }
    let id = a.visible.nodes[0].id.clone();
    run(&mut a, Msg::Pick(false, id.clone()));
    run(&mut a, Msg::Edit);
    run(&mut a, Msg::PropertyKey("verification".into()));
    run(&mut a, Msg::PropertyType("i64"));
    run(&mut a, Msg::PropertyValue("42".into()));
    run(&mut a, Msg::StoreProperty);
    run(&mut a, Msg::Apply);
    file(&mut a, Op::Open, &db);
    assert!(!a.writable());
    assert_eq!(
        a.doc.graph().node(&id).unwrap().properties["verification"],
        constellation_core::Value::I64(42)
    );
    file(&mut a, Op::OpenWrite, &db);
    assert!(a.writable());
}

fn complete(a: &mut App, t: Task<Msg>) {
    use iced::futures::{StreamExt, executor::block_on};
    if let Some(mut actions) = iced_runtime::task::into_stream(t) {
        while let Some(action) = block_on(actions.next()) {
            if let iced_runtime::Action::Output(m) = action {
                let task = a.handle(m).unwrap();
                complete(a, task);
            }
        }
    }
}

#[cfg(feature = "database")]
#[test]
fn postcommit_refresh_failure_blocks_edits_and_late_completion_is_discarded() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = App::boot(None, true);
    a.open(&dir.path().join("stale.grafeo"), true, true)
        .unwrap();
    let id = a.session;
    let _ = a.update(Msg::Edited(
        id,
        false,
        Ok(("g:n:0".into(), Err("injected snapshot failure".into()))),
    ));
    assert!(a.stale && !a.writable());
    assert!(a.status.contains("Committed g:n:0"));
    let refresh = a.handle(Msg::Refresh).unwrap();
    complete(&mut a, refresh);
    assert!(!a.stale && a.writable());
    let revision = a.doc.revision;
    let _ = a.update(Msg::Edited(
        id.wrapping_sub(1),
        false,
        Ok(("obsolete".into(), Err("late".into()))),
    ));
    assert_eq!(a.doc.revision, revision);
    assert!(!a.stale);
}
