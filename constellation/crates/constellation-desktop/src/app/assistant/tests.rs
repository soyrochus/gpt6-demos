use super::*;
use iced::futures::{StreamExt, executor::block_on};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

fn complete(app: &mut App, task: Task<Msg>) {
    if let Some(mut stream) = iced_runtime::task::into_stream(task) {
        while let Some(event) = block_on(stream.next()) {
            if let iced_runtime::Action::Output(msg) = event {
                let next = app.update(msg);
                complete(app, next);
            }
        }
    }
}
const DEMOS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../demos");
fn load(path: &str) -> App {
    let mut app = App::boot(true);
    app.open(&Path::new(DEMOS).join(path), false, false)
        .unwrap();
    app
}
fn event(data: Value) -> String {
    format!(
        "event: {}\ndata: {}\n\n",
        data["type"].as_str().unwrap(),
        data
    )
}
fn completed(output: Value) -> String {
    event(json!({"type":"response.completed","response":{"status":"completed","output":output}}))
}
fn answer_stream(text: &str) -> String {
    let delta = event(
        json!({"type":"response.output_text.delta","item_id":"msg_1","output_index":0,"content_index":0,"delta":text}),
    );
    delta
        + &completed(
            json!([{"type":"message","id":"msg_1","role":"assistant","status":"completed","content":[{"type":"output_text","text":text,"annotations":[]}]}]),
        )
}
fn call(id: &str, name: &str, args: Value) -> Value {
    json!({"type":"function_call","id":format!("fc_{id}"),"call_id":id,"name":name,"arguments":args.to_string(),"status":"completed"})
}
const TEST_KEY: &str = "mock-private-key";
fn server(responses: Vec<(u16, String)>) -> (String, thread::JoinHandle<Vec<Value>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let mut requests = vec![];
        for (status, body) in responses {
            let (mut conn, _) = listener.accept().unwrap();
            conn.set_read_timeout(Some(std::time::Duration::from_secs(10)))
                .unwrap();
            let mut input = BufReader::new(&conn);
            let mut head = String::new();
            loop {
                let mut line = String::new();
                assert!(input.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            let length: usize = head
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|s| s.trim().parse().unwrap())
                })
                .unwrap();
            assert!(head.starts_with("POST /v1/responses "));
            assert!(
                head.to_ascii_lowercase()
                    .contains(&format!("authorization: bearer {TEST_KEY}"))
            );
            let mut data = vec![0; length];
            input.read_exact(&mut data).unwrap();
            requests.push(serde_json::from_slice(&data).unwrap());
            let mime = if status == 200 {
                "text/event-stream"
            } else {
                "application/json"
            };
            write!(conn,"HTTP/1.1 {status} {}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",if status==200{"OK"}else{"Error"},body.len()).unwrap();
        }
        requests
    });
    (endpoint, handle)
}
fn query(api: &graph::GraphApi, name: &str, args: Value) -> graph::Reply {
    api.query(graph::parse(name, args).unwrap()).unwrap()
}

#[test]
fn assistant_tool_round_and_followup_use_configured_model_on_each_backend() {
    let file = "jsongraph/01-constellation.graphjson";
    let base = load(file);
    let local = |model: &str| {
        base.doc
            .graph()
            .nodes
            .iter()
            .find(|n| {
                n.properties.get("modelId")
                    == Some(&constellation_core::Value::String(model.into()))
            })
            .unwrap()
            .id
            .clone()
    };
    let start = format!("node/{}", local("click-import"));
    let end = format!("node/{}", local("fn-import"));
    let paths = [
        file,
        #[cfg(feature = "database")]
        "grafeo/01-constellation.grafeo",
    ];
    for path in paths {
        let mut app = load(path);
        let answer = format!("Confirm import [[{start}]] through [[{end}]].");
        let output = json!([
            {"type":"reasoning","id":"rs_1","summary":[],"encrypted_content":"opaque-reasoning-from-provider"},
            call("a","graph_summary",json!({})),
            call("b","find_path",json!({"start":start,"end":end}))
        ]);
        let (url, server) = server(vec![
            (200, completed(output.clone())),
            (200, answer_stream(&answer)),
            (200, answer_stream("Follow-up")),
        ]);
        app.assistant.draft = "What happens when I confirm an import?".into();
        let settings = || Settings {
            key: Some(TEST_KEY.into()),
            model: "gpt-6.2-sol".into(),
        };
        let task = app.send_with(settings(), &url).unwrap();
        complete(&mut app, task);
        let t = app.assistant.turns.last().unwrap();
        assert!(t.complete, "{:?}", t.notice);
        assert!(t.evidence.contains_key(&end));
        assert_eq!(t.answer, answer);
        let cited = t.evidence[&end].clone();
        let task = app.update(Msg::Assistant(Action::Reveal(cited)));
        complete(&mut app, task);
        assert_eq!(app.selected, Some((false, local("fn-import"))));
        app.assistant.draft = "Which command starts it?".into();
        let task = app.send_with(settings(), &url).unwrap();
        complete(&mut app, task);
        let requests = server.join().unwrap();
        for r in &requests {
            assert_eq!(r["model"], "gpt-6.2-sol");
            assert_eq!(r["store"], false);
            assert_eq!(r["stream"], true);
            assert_eq!(r["include"], json!(["reasoning.encrypted_content"]));
            assert!(r.get("reasoning_effort").is_none());
            let tools = r["tools"].as_array().unwrap();
            assert_eq!(tools.len(), 7);
            assert!(tools.iter().all(|t| t["type"] == "function"
                && t["name"].is_string()
                && t["parameters"]["type"] == "object"
                && t["strict"] == false));
        }
        let input = requests[1]["input"].as_array().unwrap();
        assert_eq!(input[0], requests[0]["input"][0]);
        assert_eq!(&input[1..4], output.as_array().unwrap());
        assert_eq!(input[4]["call_id"], "a");
        assert_eq!(input[5]["call_id"], "b");
        let results: Vec<Value> = input
            .iter()
            .filter(|i| i["type"] == "function_call_output")
            .map(|i| serde_json::from_str(i["output"].as_str().unwrap()).unwrap())
            .collect();
        assert_eq!(results[0]["nodes"], 599);
        assert_eq!(results[0]["relationships"], 834);
        let ids: Vec<_> = results[1]["items"]
            .as_array()
            .unwrap()
            .iter()
            .step_by(2)
            .map(|i| i["modelId"].as_str().unwrap())
            .collect();
        assert_eq!(
            ids,
            ["click-import", "cmd-import", "uc-import", "fn-import"]
        );
        assert!(
            requests[2]["input"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["role"] == "assistant" && m["content"] == answer)
        );
    }
}
#[test]
fn rejected_model_is_reported_and_key_is_redacted() {
    let mut app = App::boot(true);
    app.assistant.draft = "hello".into();
    let (url, server) = server(vec![(
        404,
        json!({"error":{"message":format!("Unknown model (credential {TEST_KEY})")}}).to_string(),
    )]);
    let task = app
        .send_with(
            Settings {
                key: Some(TEST_KEY.into()),
                model: "missing-model".into(),
            },
            &url,
        )
        .unwrap();
    complete(&mut app, task);
    let t = &app.assistant.turns[0];
    let notice = t.notice.as_deref().unwrap();
    assert!(notice.contains("missing-model") && notice.contains("Unknown model"));
    assert!(!notice.contains(TEST_KEY));
    assert_eq!(server.join().unwrap().len(), 1);
    let mut blank = App::boot(true);
    blank.assistant.draft = "Do not send".into();
    let _ = blank
        .send_with(
            Settings {
                key: None,
                model: "x".into(),
            },
            &url,
        )
        .unwrap();
    assert!(blank.assistant.turns.is_empty());
}
#[test]
fn isolated_view_and_unsaved_edits() {
    let app = load("jsongraph/deprecated-constellation-graphjson/00-start-here.graphjson");
    let api = graph::GraphApi::new(
        app.doc.snapshot(),
        "walkthrough".into(),
        vec![],
        CancellationToken::new(),
    )
    .unwrap();
    let sum = query(&api, "graph_summary", json!({}));
    assert_eq!(sum.data["nodes"], 18);
    assert_eq!(sum.data["scope"], "walkthrough");
    assert_eq!(
        query(&api, "get_selection", json!({})).data["items"],
        json!([])
    );
    let mut app = App::boot(true);
    app.doc
        .apply(vec![Edit::AddNode(Node {
            id: "draft".into(),
            labels: vec!["Unsaved".into()],
            properties: Props::default(),
        })])
        .unwrap();
    let api = graph::GraphApi::new(
        app.doc.snapshot(),
        "untitled".into(),
        vec!["node/draft".into()],
        CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(
        query(&api, "search_nodes", json!({"query":"Unsaved"})).citations[0].reference,
        "node/draft"
    );
    assert_eq!(
        query(&api, "get_selection", json!({})).citations[0].reference,
        "node/draft"
    );
}
#[cfg(feature = "database")]
#[test]
fn reveals_cited_relationship_outside_sample() {
    let mut app = load("grafeo/01-constellation.grafeo");
    let snapshot = app
        .db
        .as_ref()
        .unwrap()
        .analysis_snapshot(|| false)
        .unwrap();
    let e = snapshot
        .edges
        .iter()
        .find(|e| app.doc.graph().node(&e.source).is_none())
        .unwrap();
    let c = graph::Citation {
        reference: format!("edge/{}", e.id),
        caption: "evidence".into(),
    };
    app.assistant.turns.push(Turn {
        evidence: BTreeMap::from([(c.reference.clone(), c.clone())]),
        complete: true,
        ..Turn::default()
    });
    let task = app.update(Msg::Assistant(Action::Reveal(c)));
    complete(&mut app, task);
    assert_eq!(app.selected, Some((true, e.id.clone())));
    assert!(app.visible.edges.iter().any(|item| item.id == e.id));
    assert!(app.visible.node(&e.source).is_some() && app.visible.node(&e.target).is_some());
    assert!(app.read_only);
}

fn active(app: &mut App) -> (Uuid, CancellationToken) {
    let id = Uuid::new_v4();
    let cancel = CancellationToken::new();
    app.assistant.active = Some(Active {
        display: None,
        id,
        cancel: cancel.clone(),
        status: "Working".into(),
    });
    app.assistant.turns.push(Turn {
        question: "Question".into(),
        ..Turn::default()
    });
    (id, cancel)
}
#[test]
fn late_events_do_not_cross_runs_revisions_or_windows() {
    let mut app = App::boot(true);
    let (first, token) = active(&mut app);
    let _ = app.update(Msg::Assistant(Action::Stop));
    assert!(token.is_cancelled());
    let (second, second_token) = active(&mut app);
    let mut other = App::boot(true);
    active(&mut other);
    for target in [&mut app, &mut other] {
        let _ = target.update(Msg::Assistant(Action::Event(
            first,
            Event::Text("late".into()),
        )));
        assert!(target.assistant.turns.last().unwrap().answer.is_empty());
    }
    let _ = app.update(Msg::NewNode);
    let _ = app.update(Msg::Apply);
    assert!(second_token.is_cancelled());
    let _ = app.update(Msg::Assistant(Action::Event(
        second,
        Event::Evidence(vec![]),
    )));
    assert!(app.assistant.active.is_none());
    let (_, token) = active(&mut app);
    let _ = app.update(Msg::File(Op::New));
    assert!(token.is_cancelled());
    assert!(app.assistant.turns.is_empty());
    let (_, token) = active(&mut app);
    drop(app);
    assert!(token.is_cancelled());
}

#[test]
fn stop_interrupts_a_pending_http_read() {
    use std::{sync::mpsc as sync_channel, time::Duration};
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let (arrived, request) = sync_channel::channel();
    let (release, wait) = sync_channel::channel();
    let server = thread::spawn(move || {
        let (_connection, _) = listener.accept().unwrap();
        arrived.send(()).unwrap();
        // Keep the response open until the worker has already terminated.
        let _ = wait.recv_timeout(Duration::from_secs(10));
    });
    let mut app = App::boot(true);
    app.assistant.draft = "Inspect this document".into();
    let task = app
        .send_with(
            Settings {
                key: Some(TEST_KEY.into()),
                model: "test".into(),
            },
            &endpoint,
        )
        .unwrap();
    request.recv_timeout(Duration::from_secs(5)).unwrap();
    let _ = app.update(Msg::Assistant(Action::Stop));
    assert!(app.assistant.active.is_none());
    let (finished, observed) = sync_channel::channel();
    let drain = thread::spawn(move || {
        complete(&mut App::boot(true), task);
        let _ = finished.send(());
    });
    let result = observed.recv_timeout(Duration::from_secs(2));
    let _ = release.send(());
    server.join().unwrap();
    drain.join().unwrap();
    result.unwrap();
}

#[test]
fn default_model_is_sent_on_the_wire() {
    let mut app = App::boot(true);
    app.assistant.draft = "Hello".into();
    let (endpoint, server) = server(vec![(200, answer_stream("Hello"))]);
    let task = app
        .send_with(
            Settings {
                key: Some(TEST_KEY.into()),
                model: settings::DEFAULT_MODEL.into(),
            },
            &endpoint,
        )
        .unwrap();
    complete(&mut app, task);
    assert_eq!(server.join().unwrap()[0]["model"], "gpt-6-luna");
}

#[test]
fn long_typed_properties_can_be_read_without_splitting_unicode() {
    let value = constellation_core::Value::String("Résumé · 偏".repeat(600));
    let mut graph = Graph::default();
    graph.nodes.push(Node {
        id: "item".into(),
        labels: vec!["Record".into()],
        properties: Props::from([("notes".into(), value.clone())]),
    });
    let api = graph::GraphApi::new(
        graph.into(),
        "view".into(),
        vec![],
        CancellationToken::new(),
    )
    .unwrap();
    let result = query(&api, "inspect_entity", json!({"reference":"node/item"}));
    assert_eq!(result.data["items"][0]["label"], "Record");
    assert_eq!(
        result.data["items"][1]["value"]["continue_with"]["property"],
        "notes"
    );
    let mut offset = 0;
    let mut text = String::new();
    loop {
        let r = query(
            &api,
            "inspect_entity",
            json!({"reference":"node/item","property":"notes","offset":offset}),
        );
        text.push_str(r.data["typed_json_chunk"].as_str().unwrap());
        let Some(next) = r.data["next_offset"].as_u64() else {
            break;
        };
        assert!(next > offset);
        offset = next;
    }
    assert_eq!(
        serde_json::from_str::<constellation_core::Value>(&text).unwrap(),
        value
    );
}

#[test]
fn failed_or_interrupted_response_never_commits_a_successful_turn() {
    for (body, expected) in [
        (
            event(
                json!({"type":"response.failed","response":{"error":{"message":"declined by provider"}}}),
            ),
            "declined by provider",
        ),
        (
            event(
                json!({"type":"response.incomplete","response":{"incomplete_details":{"reason":"max_output_tokens"}}}),
            ),
            "max_output_tokens",
        ),
        (
            event(json!({"type":"response.output_text.delta","delta":"partial"})),
            "stream ended",
        ),
    ] {
        let mut app = App::boot(true);
        app.assistant.draft = "hello".into();
        let (url, server) = server(vec![(200, body)]);
        let task = app
            .send_with(
                Settings {
                    key: Some(TEST_KEY.into()),
                    model: "gpt-6.2-sol".into(),
                },
                &url,
            )
            .unwrap();
        complete(&mut app, task);
        let turn = &app.assistant.turns[0];
        assert!(!turn.complete);
        assert!(turn.notice.as_deref().unwrap().contains(expected));
        assert!(app.assistant.history().is_empty());
        server.join().unwrap();
    }
}

#[test]
fn show_journey_frames_steps_in_the_active_view_and_back_restores_it() {
    let base = load("jsongraph/01-constellation.graphjson");
    let id = |model: &str| {
        base.doc
            .graph()
            .nodes
            .iter()
            .find(|n| {
                n.properties.get("modelId")
                    == Some(&constellation_core::Value::String(model.into()))
            })
            .unwrap()
            .id
            .as_str()
    };
    let journey = id("journey-db");
    let step = base
        .doc
        .graph()
        .edges
        .iter()
        .find(|e| e.source == journey && e.relationship.as_deref() == Some("containsStep"))
        .unwrap();
    let reference = format!("node/{journey}");
    let step_ref = format!("edge/{}", step.id);
    let model = base.doc.graph();
    let journeys: Vec<_> = model
        .nodes
        .iter()
        .filter(|node| node.labels.iter().any(|label| label == "Journey"))
        .map(|node| node.id.as_str())
        .collect();
    let steps: Vec<_> = model
        .edges
        .iter()
        .filter(|e| {
            journeys.contains(&e.source.as_str())
                && e.relationship.as_deref() == Some("containsStep")
        })
        .collect();
    let mut references: Vec<_> = journeys.iter().map(|id| format!("node/{id}")).collect();
    references.extend(steps.iter().map(|edge| format!("edge/{}", edge.id)));
    let neighbors: Vec<_> = journeys
        .iter()
        .enumerate()
        .map(|(i, id)| {
            call(
                &format!("steps_{i}"),
                "neighbors",
                json!({"reference":format!("node/{id}"),"relationship":"containsStep"}),
            )
        })
        .collect();
    for source in [
        "jsongraph/01-constellation.graphjson",
        #[cfg(feature = "database")]
        "grafeo/01-constellation.grafeo",
    ] {
        let mut app = load(source);
        let old_highlight = app.visible.edges[0].id.clone();
        app.highlight.insert(old_highlight.clone());
        app.views[app.active].plan.zoom = 1.8;
        app.views[app.active].spatial.zoom = 1.8;
        let original = app.visible.clone();
        let old_doc = app.doc.snapshot();
        let view = app.active;
        let zoom = app.camera().zoom;
        let dirty = app.dirty();
        app.assistant.draft = "Show me the user journey dsfined in the model".into();
        let answer = format!(
            "## User journey\n\n1. Follow **this step** [[{reference}]].\n2. Inspect [[{step_ref}]]."
        );
        let (url, server) = server(vec![
            (
                200,
                completed(json!([call(
                    "find",
                    "search_nodes",
                    json!({"label":"Journey"})
                )])),
            ),
            (200, completed(json!(neighbors))),
            (
                200,
                completed(json!([call(
                    "view",
                    "show_in_view",
                    json!({"references":references})
                )])),
            ),
            (200, answer_stream(&answer)),
        ]);
        let task = app
            .send_with(
                Settings {
                    key: Some(TEST_KEY.into()),
                    model: "test".into(),
                },
                &url,
            )
            .unwrap();
        complete(&mut app, task);
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 4);
        let search_result: Value = serde_json::from_str(
            requests[1]["input"].as_array().unwrap().last().unwrap()["output"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(search_result["items"].as_array().unwrap().len(), 3);
        assert_eq!(search_result["truncated"], false);
        assert!(app.preview.is_some());
        assert_eq!(app.active, view);
        assert_eq!(app.visible.nodes.len(), 15);
        assert!(journeys.iter().all(|id| app.visible.node(id).is_some()));
        assert!(
            steps
                .iter()
                .all(|e| app.visible.node(&e.target).is_some() && app.highlight.contains(&e.id))
        );
        assert!(
            app.visible
                .edges
                .iter()
                .any(|e| e.relationship.as_deref() == Some("precedes"))
        );
        assert_eq!(app.dirty(), dirty);
        let reply = &app.assistant.turns[0];
        assert!(reply.complete);
        assert!(matches!(
            reply.rendered.markdown.items(),
            [
                iced::widget::markdown::Item::Heading(..),
                iced::widget::markdown::Item::List { .. }
            ]
        ));
        assert_eq!(
            reply
                .rendered
                .citation("constellation-citation:0")
                .unwrap()
                .reference,
            reference
        );
        assert!(
            reply
                .rendered
                .copy(&answer)
                .contains("Move a graph into Grafeo")
        );
        let task = app.update(Msg::Assistant(Action::Back));
        complete(&mut app, task);
        assert!(app.preview.is_none());
        assert_eq!(app.visible, original);
        assert_eq!(app.highlight, BTreeSet::from([old_highlight]));
        assert_eq!(app.camera().zoom, zoom);
        assert_eq!(app.doc.graph(), old_doc.as_ref());
        let task = app.update(Msg::Assistant(Action::ShowAnswer(0)));
        complete(&mut app, task);
        assert_eq!(app.visible.nodes.len(), 15);
    }
}

#[test]
fn citations_can_show_a_view_and_cancelled_results_never_replace_it() {
    let mut app = load("jsongraph/01-constellation.graphjson");
    let original = app.visible.clone();
    let (id, _) = active(&mut app);
    let c = graph::Citation {
        reference: "node/g:n:7".into(),
        caption: "Move a graph into Grafeo".into(),
    };
    app.assistant.turns.last_mut().unwrap().question = "Show me the user journey".into();
    for e in [
        Event::Evidence(vec![c.clone()]),
        Event::Text("Journey [[node/g:n:7]]".into()),
        Event::Finished(None),
    ] {
        let task = app.update(Msg::Assistant(Action::Event(id, e)));
        complete(&mut app, task);
    }
    assert_eq!(app.visible.nodes.len(), 1);
    assert_eq!(app.selected.as_ref().unwrap().1, "g:n:7");
    let task = app.update(Msg::Assistant(Action::Back));
    complete(&mut app, task);
    let (id, _) = active(&mut app);
    let task = app.update(Msg::Assistant(Action::Event(
        id,
        Event::Display(Arc::new(Graph::default()), vec![]),
    )));
    complete(&mut app, task);
    let _ = app.update(Msg::Assistant(Action::Stop));
    let _ = app.update(Msg::Assistant(Action::Event(id, Event::Finished(None))));
    assert_eq!(app.visible, original);
    assert!(app.preview.is_none());
}

#[test]
fn markdown_copy_action_preserves_format_and_citations_in_code() {
    let mut turn = Turn::default();
    let citation = graph::Citation {
        reference: "node/example".into(),
        caption: "A [step]".into(),
    };
    let raw = "## Journey\n\n- **Start** [[node/example]]\n\n`[[node/example]]`\n\n```txt\n[[node/example]]\n```\n\n[[node/unknown]]";
    turn.answer = raw.into();
    turn.rendered.markdown.push_str(raw);
    turn.rendered
        .finish(raw, |r| (r == citation.reference).then_some(&citation));
    assert_eq!(turn.rendered.links.len(), 1);
    let expected = raw.replacen("[[node/example]]", r"A \[step\]", 1);
    assert_eq!(turn.rendered.copy(raw), expected);
    let mut app = App::boot(true);
    app.assistant.turns.push(turn);
    let task = app.handle_assistant(Action::Copy(0)).unwrap();
    let mut stream = iced_runtime::task::into_stream(task).unwrap();
    let operation = block_on(stream.next()).unwrap();
    assert!(
        matches!(operation,iced_runtime::Action::Clipboard(iced_runtime::clipboard::Action::Write {contents,..}) if contents==expected)
    );
}

#[test]
fn dragging_over_rendered_markdown_copies_visible_text() {
    use iced::{Event, Font, Pixels, Point, Size, Theme, keyboard, mouse};
    use iced_runtime::{UserInterface, core::clipboard};

    #[derive(Default)]
    struct Clipboard(Option<String>);
    impl clipboard::Clipboard for Clipboard {
        fn read(&self, _: clipboard::Kind) -> Option<String> {
            self.0.clone()
        }
        fn write(&mut self, kind: clipboard::Kind, text: String) {
            assert_eq!(kind, clipboard::Kind::Standard);
            self.0 = Some(text);
        }
    }

    let mut answer = answer::Answer::default();
    answer
        .markdown
        .push_str("## Journey\n\nFollow **the steps**.");
    let theme = Theme::Dark;
    let mut renderer = iced::Renderer::new(Font::DEFAULT, Pixels(14.0));
    let mut ui = UserInterface::build(
        answer.view(&theme),
        Size::new(340., 160.),
        Default::default(),
        &mut renderer,
    );
    let start = Point::new(0.5, 8.);
    let end = Point::new(180., 8.);
    ui.draw(
        &mut renderer,
        &theme,
        &Default::default(),
        mouse::Cursor::Available(start),
    );
    let key = keyboard::Key::Character("c".into());
    let modifiers = keyboard::Modifiers::COMMAND;
    let copy = keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: keyboard::key::Physical::Code(keyboard::key::Code::KeyC),
        location: keyboard::Location::Standard,
        modifiers,
        text: None,
        repeat: false,
    };
    let mut clipboard = Clipboard::default();
    let mut messages = vec![];
    for (event, at) in [
        (
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            start,
        ),
        (
            Event::Mouse(mouse::Event::CursorMoved { position: end }),
            end,
        ),
        (
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            end,
        ),
        (
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)),
            end,
        ),
        (Event::Keyboard(copy), end),
    ] {
        let _ = ui.update(
            &[event],
            mouse::Cursor::Available(at),
            &mut renderer,
            &mut clipboard,
            &mut messages,
        );
    }
    assert_eq!(clipboard.0.as_deref(), Some("Journey"));
    assert!(messages.is_empty());
}
