use super::*;
fn send(app: &mut App, m: Msg) {
    let _ = app.handle(m).unwrap();
}
#[test]
fn document_edit_workspace_restore() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::boot(false);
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
    let mut other = App::boot(false);
    other.open_at_startup(&w, true);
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
    let mut app = App::boot(false);
    send(&mut app, Msg::File(Op::Demo));
    let old = app.generation;
    send(&mut app, Msg::Search("order".into()));
    assert!(app.visible.edges.iter().all(|e|app.visible.node(&e.source).is_some()&&app.visible.node(&e.target).is_some()));
    send(&mut app, Msg::Layout(old, Some(Positions::new())));
    assert!(!app.camera().positions.is_empty());
}

#[test]
fn zoom_anchor_drag_and_fit() {
    let mut app = App::boot(true);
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
    let mut a = App::boot(false);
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
    let mut a = App::boot(true);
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

fn run_message(app: &mut App, message: Msg) {
    let task = app.handle(message).unwrap();
    complete(app, task);
}

fn check_read_only(app: &mut App) {
    for mode in [Mode::Plan, Mode::Spatial, Mode::Data] {
        send(app, Msg::Mode(mode));
        assert_eq!(app.access_label(), "Read-only");
        let edit = app
            .menus(&[])
            .into_iter()
            .find(|m| m.title == "Edit")
            .unwrap();
        assert!(
            edit.items
                .iter()
                .any(|(_, m)| matches!(m, Msg::EnableEditing))
        );
        assert!(!edit.items.iter().any(|(_, m)| matches!(m, Msg::NewNode)));
        for message in [
            Msg::NewNode,
            Msg::NewEdge,
            Msg::Delete,
            Msg::Edit,
            Msg::History(false),
        ] {
            assert!(app.handle(message).is_err());
        }
        assert!(app.form.is_none() && app.pending.is_none() && !app.edge_mode);
    }
}

#[test]
fn document_and_workspace_access_agree_across_views() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("walkthrough.graphjson");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../demos/jsongraph/deprecated-constellation-graphjson/00-start-here.graphjson",
        ),
        &path,
    )
    .unwrap();
    let mut app = App::boot(false);
    app.open_at_startup(&path, false);
    check_read_only(&mut app);
    assert!(app.save_graph(&path, Format::Native, true, false).is_err());
    let id = app.visible.nodes[0].id.clone();
    send(&mut app, Msg::Pick(false, id.clone()));
    run_message(&mut app, Msg::EnableEditing);
    assert_eq!(app.access_label(), "Writable");
    assert_eq!(app.selected, Some((false, id)));
    for mode in [Mode::Plan, Mode::Spatial, Mode::Data] {
        send(&mut app, Msg::Mode(mode));
        send(&mut app, Msg::Edit);
        send(&mut app, Msg::Cancel);
        send(&mut app, Msg::NewNode);
        send(&mut app, Msg::Apply);
    }
    run_message(&mut app, Msg::Save);
    let ws = dir.path().join("views.constellation.json");
    app.save_ws(&ws).unwrap();
    for p in [path, ws] {
        for writable in [false, true] {
            run_message(
                &mut app,
                Msg::Selected(if writable { Op::OpenWrite } else { Op::Open }, p.clone()),
            );
            assert_eq!(app.writable(), writable);
            assert_eq!(app.doc.graph().nodes.len(), 21);
        }
    }
}

#[cfg(feature = "database")]
#[test]
fn writable_workspace_and_edits_outside_the_initial_database_sample() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("demo.grafeo");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demos/grafeo/01-constellation.grafeo"),
        &path,
    )
    .unwrap();
    let ws = dir.path().join("views.constellation.json");
    let mut app = App::boot(false);
    run_message(&mut app, Msg::Selected(Op::Open, path.clone()));
    check_read_only(&mut app);
    let initial = app.visible.nodes[100].id.clone();
    send(&mut app, Msg::Pick(false, initial.clone()));
    app.save_ws(&ws).unwrap();
    run_message(&mut app, Msg::EnableEditing);
    assert_eq!(app.selected, Some((false, initial.clone())));
    assert_eq!(app.views[app.active].mode, Mode::Data);
    assert!(app.db.as_ref().unwrap().writable && app.writable());
    assert_eq!(app.ws.as_ref().unwrap().0, ws);
    drop(app);
    let mut app = App::boot(false);
    app.open_at_startup(&ws, true);
    assert_eq!(app.access_label(), "Writable");
    assert!(app.db.as_ref().unwrap().writable);
    send(&mut app, Msg::Confirm);
    send(&mut app, Msg::Mode(Mode::Plan));
    assert_eq!(app.visible.nodes.len(), 200);
    send(&mut app, Msg::NewNode);
    run_message(&mut app, Msg::Apply);
    let node = app.selected.clone().expect("new node stays selected").1;
    assert!(app.visible.node(&node).is_some());
    assert_eq!(app.visible.nodes.len(), 200);
    send(&mut app, Msg::Mode(Mode::Spatial));
    send(&mut app, Msg::Edit);
    send(&mut app, Msg::Field(0, r#"["AccessCheck"]"#.into()));
    run_message(&mut app, Msg::Apply);
    assert_eq!(app.visible.node(&node).unwrap().labels, ["AccessCheck"]);
    send(&mut app, Msg::NewNode);
    run_message(&mut app, Msg::Apply);
    assert!(app.visible.node(&node).is_some());
    send(&mut app, Msg::NewEdge);
    send(&mut app, Msg::Pick(false, initial));
    send(&mut app, Msg::Pick(false, node.clone()));
    run_message(&mut app, Msg::Apply);
    let (is_edge, edge) = app.selected.clone().expect("new edge stays selected");
    assert!(is_edge && app.visible.edges.iter().any(|e| e.id == edge));
    drop(app);
    let db = constellation_grafeo::Database::open(&path, false, false).unwrap();
    let persisted = db.export().unwrap();
    assert_eq!(persisted.nodes.len(), 601);
    assert_eq!(persisted.node(&node).unwrap().labels, ["AccessCheck"]);
    assert!(
        persisted
            .edges
            .iter()
            .any(|e| e.id == edge && e.target == node)
    );
}

#[cfg(unix)]
#[test]
fn denied_file_write_request_reports_the_reason_and_keeps_read_access() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    #[cfg(feature = "database")]
    {
        let db_path = dir.path().join("protected.grafeo");
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../demos/grafeo/01-constellation.grafeo"),
            &db_path,
        )
        .unwrap();
        std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o444)).unwrap();
        if std::fs::OpenOptions::new()
            .write(true)
            .open(&db_path)
            .is_err()
        {
            let mut app = App::boot(false);
            app.open_at_startup(&db_path, true);
            assert_eq!(app.access_label(), "Read-only", "{}", app.status);
            assert!(app.database() && !app.db.as_ref().unwrap().writable);
            assert!(app.status.contains("Could not enable editing"));
        }
    }
    let path = dir.path().join("protected.graphjson");
    std::fs::write(
        &path,
        include_bytes!("../../../../fixtures/architecture.graphjson"),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    if std::fs::OpenOptions::new().write(true).open(&path).is_ok() {
        return; // A privileged test process can still write this file.
    }
    let mut app = App::boot(false);
    run_message(&mut app, Msg::Selected(Op::OpenWrite, path.clone()));
    assert_eq!(app.access_label(), "Read-only");
    assert!(app.status.contains("Cannot open") && app.status.contains("protected.graphjson"));
    assert!(app.handle(Msg::EnableEditing).is_err());
    assert!(!app.writable());
    let copy = dir.path().join("copy.graphjson");
    run_message(&mut app, Msg::Selected(Op::SaveAs, copy.clone()));
    assert_eq!(app.access_label(), "Writable");
    assert_eq!(app.path, Some(copy));
}
