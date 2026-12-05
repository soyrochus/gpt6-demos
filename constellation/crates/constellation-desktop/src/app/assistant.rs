use super::*;
use iced::futures::{SinkExt, channel::mpsc};
use iced::{
    Element, Fill,
    widget::{button, column, row, scrollable, text, text_input},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use tokio_util::sync::CancellationToken;
mod answer;
mod graph;
mod runtime;
mod settings;
use graph::Citation;
use settings::Settings;

struct Request {
    endpoint: String,
    settings: Settings,
    history: Vec<Value>,
    prompt: String,
}
enum Source {
    File(Arc<Graph>),
    #[cfg(feature = "database")]
    Database(Arc<constellation_grafeo::Database>),
}
impl Source {
    fn read(self, _token: &CancellationToken) -> Result<Arc<Graph>> {
        match self {
            Self::File(g) => Ok(g),
            #[cfg(feature = "database")]
            Self::Database(db) => Ok(db.analysis_snapshot(|| _token.is_cancelled())?.into()),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    Text(String),
    Working(String),
    Evidence(Vec<Citation>),
    Display(Arc<Graph>, Vec<Citation>),
    Finished(Option<String>),
}
#[derive(Clone, Debug)]
pub enum Action {
    Toggle,
    Input(String),
    Send,
    Stop,
    New,
    Reload,
    Copy(usize),
    ShowAnswer(usize),
    Projected(Uuid, u64, std::result::Result<Arc<Graph>, String>),
    Link(usize, String),
    Back,
    Event(Uuid, Event),
    Reveal(Citation),
    #[cfg(feature = "database")]
    Located(Uuid, u64, Citation, std::result::Result<Arc<Graph>, String>),
}
#[derive(Default)]
struct Turn {
    rendered: answer::Answer,
    display_references: Vec<String>,
    question: String,
    answer: String,
    evidence: BTreeMap<String, Citation>,
    notice: Option<String>,
    complete: bool,
}
struct Active {
    display: Option<Arc<Graph>>,
    id: Uuid,
    cancel: CancellationToken,
    status: String,
}
impl Drop for Active {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
#[derive(Default)]
pub(super) struct Assistant {
    pub open: bool,
    draft: String,
    turns: Vec<Turn>,
    active: Option<Active>,
    model: String,
    ready: bool,
    setup: Option<String>,
    pub(super) jump: Option<Uuid>,
}
impl Assistant {
    fn configure(&mut self) -> Option<Settings> {
        match Settings::load() {
            Ok(s) => {
                self.model = s.model.clone();
                self.ready = s.key.is_some();
                self.setup=(!self.ready).then(||"Set OPENAI_API_KEY in the environment, project .env or ai.json, then reload settings.".into());
                Some(s)
            }
            Err(e) => {
                self.model.clear();
                self.ready = false;
                self.setup = Some(e.to_string());
                None
            }
        }
    }
    pub fn stop(&mut self, reason: &str) {
        if self.active.take().is_some()
            && let Some(t) = self.turns.last_mut()
        {
            t.notice = Some(reason.into());
        }
    }
    fn history(&self) -> Vec<Value> {
        let mut recent = Vec::new();
        let mut bytes = 0;
        for t in self.turns.iter().rev().filter(|t| t.complete) {
            bytes += t.question.len() + t.answer.len();
            if bytes > 96 * 1024 || recent.len() == 10 {
                break;
            }
            recent.push(t);
        }
        recent
            .into_iter()
            .rev()
            .flat_map(|t| {
                [
                    json!({"role":"user","content":t.question}),
                    json!({"role":"assistant","content":t.answer}),
                ]
            })
            .collect()
    }
    fn receive(&mut self, id: Uuid, event: Event) -> Option<Arc<Graph>> {
        let active = self.active.as_mut()?;
        if active.id != id {
            return None;
        }
        let (t, previous) = self.turns.split_last_mut().expect("active assistant turn");
        match event {
            Event::Text(s) => {
                t.rendered.markdown.push_str(&s);
                t.answer.push_str(&s);
            }
            Event::Display(graph, entities) => {
                active.display = Some(graph);
                t.display_references = entities.iter().map(|c| c.reference.clone()).collect();
                for c in entities {
                    t.evidence.entry(c.reference.clone()).or_insert(c);
                }
            }
            Event::Working(status) => active.status = status,
            Event::Evidence(items) => {
                for c in items {
                    t.evidence.entry(c.reference.clone()).or_insert(c);
                }
            }
            Event::Finished(error) => {
                t.complete = error.is_none();
                t.notice = error;
                t.rendered.finish(&t.answer, |r| {
                    t.evidence
                        .get(r)
                        .or_else(|| previous.iter().rev().find_map(|turn| turn.evidence.get(r)))
                });
                let display = active.display.take().filter(|_| t.complete);
                self.active = None;
                return display;
            }
        }
        None
    }
}

// The assistant frames a temporary result in the active window. Saved cameras,
// filters and the writable graph are independent of this presentation.
pub(super) struct Preview {
    pub camera: View,
    document: Option<Document>,
    revision: u64,
    scope: &'static str,
    selection: Option<(bool, String)>,
    multi: BTreeSet<String>,
    visible: Graph,
    highlight: BTreeSet<String>,
    path_nodes: BTreeSet<String>,
    overlay: Arc<Metrics>,
    data_page: usize,
    unsupported: String,
    status: String,
}
// The tool handles display intent in any language. For an explicit English
// display request, citations also suffice when the model answers without using it.
fn requests_display(prompt: &str) -> bool {
    let prompt = prompt.trim_start().to_lowercase();
    let prompt = prompt.strip_prefix("please ").unwrap_or(&prompt);
    ["show ", "display ", "visualize ", "highlight ", "draw "]
        .iter()
        .any(|v| prompt.starts_with(v))
}
impl App {
    pub(super) fn leave_assistant_preview(&mut self) {
        let Some(previous) = self.preview.take() else {
            return;
        };
        if previous.revision == self.doc.revision {
            if let Some(document) = previous.document {
                self.doc = document;
                self.scope = previous.scope;
            }
            self.selected = previous.selection;
            self.multi = previous.multi;
            self.visible = previous.visible;
            self.highlight = previous.highlight;
            self.path_nodes = previous.path_nodes;
            self.overlay = previous.overlay;
            self.data_page = previous.data_page;
            self.unsupported = previous.unsupported;
            self.status = previous.status;
            self.scene_cache.clear();
        }
    }
    fn display_assistant_graph(&mut self, result: Arc<Graph>) -> Result<()> {
        ensure!(!result.nodes.is_empty(), "No graph entities to display");
        let replacement = if self.database() {
            Some(Document::new((*result).clone())?)
        } else {
            None
        };
        self.leave_assistant_preview();
        self.stop();
        self.analysis_gen += 1;
        let mut camera = View::default();
        let spatial = self.views[self.active].mode == Mode::Spatial;
        for (index, node) in result.nodes.iter().enumerate() {
            camera.positions.insert(
                node.id.clone(),
                scene::seed(index, result.nodes.len(), spatial),
            );
        }
        self.assistant.jump = None;
        let revision = self.doc.revision;
        let document = replacement.map(|mut doc| {
            doc.revision = revision;
            std::mem::replace(&mut self.doc, doc)
        });
        self.preview = Some(Preview {
            camera,
            document,
            revision,
            scope: self.scope,
            selection: self.selected.take(),
            multi: std::mem::take(&mut self.multi),
            visible: std::mem::replace(&mut self.visible, Arc::unwrap_or_clone(result)),
            highlight: std::mem::take(&mut self.highlight),
            path_nodes: std::mem::take(&mut self.path_nodes),
            overlay: std::mem::take(&mut self.overlay),
            data_page: std::mem::take(&mut self.data_page),
            unsupported: std::mem::take(&mut self.unsupported),
            status: std::mem::take(&mut self.status),
        });
        if self.database() {
            self.scope = "assistant result";
        }
        self.multi = self.visible.nodes.iter().map(|n| n.id.clone()).collect();
        if self.multi.len() == 1 {
            self.selected = self.multi.pop_first().map(|id| (false, id));
        }
        self.highlight = self.visible.edges.iter().map(|e| e.id.clone()).collect();
        self.scene_cache.clear();
        self.status = format!(
            "Showing {} nodes and {} relationships from the answer",
            self.visible.nodes.len(),
            self.visible.edges.len()
        );
        Ok(())
    }

    fn assistant_source(&self) -> Source {
        #[cfg(feature = "database")]
        if let Some(db) = &self.db {
            return Source::Database(db.clone());
        }
        Source::File(self.doc.snapshot())
    }
    fn show_answer(&mut self, index: usize) -> Task<Msg> {
        let Some(t) = self.assistant.turns.get(index) else {
            return Task::none();
        };
        let references = if t.complete && !t.display_references.is_empty() {
            t.display_references.clone()
        } else {
            t.rendered
                .links
                .iter()
                .map(|c| c.reference.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        };
        if references.is_empty() {
            return Task::none();
        }
        let source = self.assistant_source();
        let id = Uuid::new_v4();
        self.assistant.jump = Some(id);
        let revision = self.doc.revision;
        Task::perform(
            async move {
                let project = || -> Result<_> {
                    let token = CancellationToken::new();
                    let api =
                        graph::GraphApi::new(source.read(&token)?, String::new(), vec![], token)?;
                    api.projection(&references).map(Arc::new)
                };
                project().map_err(|e| e.to_string())
            },
            move |result| Msg::Assistant(Action::Projected(id, revision, result)),
        )
    }
    fn start_chat(&mut self) -> Result<Task<Msg>> {
        if self.assistant.active.is_some() || self.assistant.draft.trim().is_empty() {
            return Ok(Task::none());
        }
        let Some(settings) = self.assistant.configure() else {
            return Ok(Task::none());
        };
        self.send_with(settings, runtime::OPENAI)
    }
    fn send_with(&mut self, settings: Settings, endpoint: &str) -> Result<Task<Msg>> {
        let Some(key) = &settings.key else {
            return Ok(Task::none());
        };
        let prompt = self.assistant.draft.trim().replace(key, "[redacted]");
        ensure!(prompt.len() <= 16 * 1024, "Message exceeds 16 KiB");
        let history = self.assistant.history();
        let request = Request {
            endpoint: endpoint.into(),
            settings,
            history,
            prompt: prompt.clone(),
        };
        let scope = format!(
            "{} · {}",
            if self.database() {
                "complete Grafeo database"
            } else {
                "open graph document"
            },
            self.name()
        );
        let mut selection = self
            .multi
            .iter()
            .map(|id| format!("node/{id}"))
            .collect::<Vec<_>>();
        if let Some((edge, id)) = &self.selected {
            selection.push(format!("{}/{id}", if *edge { "edge" } else { "node" }));
        }
        self.assistant.jump = None;
        let source = self.assistant_source();
        let cancel = CancellationToken::new();
        let id = Uuid::new_v4();
        // Keep network I/O and graph tools on the turn’s own worker.
        let (out, events) = mpsc::channel(8);
        let worker_cancel = cancel.clone();
        std::thread::Builder::new()
            .name("graph-assistant".into())
            .spawn(move || {
                match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt.block_on(runtime::work(
                        source,
                        scope,
                        selection,
                        request,
                        worker_cancel,
                        out,
                    )),
                    Err(_) => {
                        let mut out = out;
                        let _ = iced::futures::executor::block_on(out.send(Event::Finished(Some(
                            "Could not start the graph assistant".into(),
                        ))));
                    }
                }
            })?;
        self.assistant.active = Some(Active {
            display: None,
            id,
            cancel: cancel.clone(),
            status: "Analyzing graph".into(),
        });
        self.assistant.turns.push(Turn {
            question: prompt,
            ..Turn::default()
        });
        self.assistant.draft.clear();
        Ok(Task::run(events, move |e| {
            Msg::Assistant(Action::Event(id, e))
        }))
    }
    pub(super) fn handle_assistant(&mut self, action: Action) -> Result<Task<Msg>> {
        match action {
            Action::Toggle => {
                self.assistant.open = !self.assistant.open;
                if self.assistant.open {
                    self.console = false;
                    self.assistant.configure();
                }
            }
            Action::Reload => {
                self.assistant.configure();
            }
            Action::New => {
                self.assistant = Assistant {
                    open: true,
                    ..Default::default()
                };
                self.assistant.configure();
            }
            Action::Input(v) => self.assistant.draft = v,
            Action::Send => return self.start_chat(),
            Action::Stop => self.assistant.stop("Stopped"),
            Action::Copy(index) => {
                if let Some(turn) = self.assistant.turns.get(index) {
                    return Ok(iced::clipboard::write(
                        turn.rendered.copy(&turn.answer).to_owned(),
                    ));
                }
            }
            Action::Link(index, uri) => {
                if let Some(c) = self
                    .assistant
                    .turns
                    .get(index)
                    .and_then(|t| t.rendered.citation(&uri))
                    .cloned()
                {
                    return self.handle_assistant(Action::Reveal(c));
                }
            }
            Action::ShowAnswer(index) => return Ok(self.show_answer(index)),
            Action::Projected(id, revision, result) => {
                if self.assistant.jump == Some(id) && self.doc.revision == revision {
                    self.assistant.jump = None;
                    self.display_assistant_graph(result.map_err(anyhow::Error::msg)?)?;
                }
            }
            Action::Back => {
                self.assistant.jump = None;
                self.stop();
                self.analysis_gen += 1;
                self.leave_assistant_preview();
            }
            Action::Event(id, e) => {
                let finished = matches!(e, Event::Finished(None))
                    && self.assistant.active.as_ref().is_some_and(|a| a.id == id);
                let display = self.assistant.receive(id, e);
                if self.pending.is_some() || self.form.is_some() || self.busy {
                    return Ok(Task::none());
                }
                if let Some(g) = display {
                    self.display_assistant_graph(g)?;
                } else if finished
                    && let Some(turn) = self.assistant.turns.last()
                    && requests_display(&turn.question)
                {
                    if !turn.rendered.links.is_empty() {
                        return Ok(self.show_answer(self.assistant.turns.len() - 1));
                    }
                    self.status =
                        "The answer did not identify any graph entities to display".into();
                }
            }
            Action::Reveal(c) => {
                if !self
                    .assistant
                    .turns
                    .iter()
                    .any(|t| t.evidence.contains_key(&c.reference))
                {
                    return Ok(Task::none());
                }
                let (edge, id) = c.entity();
                if self.preview.is_some()
                    && !(if edge {
                        self.visible.edges.iter().any(|e| e.id == id)
                    } else {
                        self.visible.node(id).is_some()
                    })
                {
                    self.rebuild();
                }
                #[cfg(feature = "database")]
                {
                    self.assistant.jump = None;
                    let (edge, id) = c.entity();
                    let graph = self.doc.graph();
                    if let Some(db) = self.db.clone()
                        && !(if edge {
                            graph.edges.iter().any(|e| e.id == id)
                        } else {
                            graph.node(id).is_some()
                        })
                    {
                        let jump = Uuid::new_v4();
                        self.assistant.jump = Some(jump);
                        let revision = self.doc.revision;
                        let key = id.to_string();
                        return Ok(Task::perform(
                            async move { db.cited_entity(edge, &key).map(Arc::new) },
                            move |r| {
                                Msg::Assistant(Action::Located(
                                    jump,
                                    revision,
                                    c.clone(),
                                    r.map_err(|e| e.to_string()),
                                ))
                            },
                        ));
                    }
                }
                self.show_citation(&c)?;
            }
            #[cfg(feature = "database")]
            Action::Located(jump, revision, c, result) => {
                if self.assistant.jump != Some(jump) || self.doc.revision != revision {
                    return Ok(Task::none());
                }
                self.assistant.jump = None;
                let g = result.map_err(anyhow::Error::msg)?;
                ensure!(!g.nodes.is_empty(), "Cited entity no longer exists");
                self.doc = Document::new(Arc::unwrap_or_clone(g))?;
                self.doc.revision = revision;
                self.scope = "cited database entity and endpoints";
                self.rebuild();
                self.show_citation(&c)?;
            }
        }
        Ok(Task::none())
    }
    fn show_citation(&mut self, c: &Citation) -> Result<()> {
        let (is_edge, id) = c.entity();
        let graph = self.doc.graph();
        let node_ids = if is_edge {
            let e = graph
                .edges
                .iter()
                .find(|e| e.id == id)
                .context("Cited relationship no longer exists")?;
            if !self.visible.edges.iter().any(|old| old.id == id) {
                self.visible.edges.push(e.clone());
            }
            vec![e.source.as_str(), e.target.as_str()]
        } else {
            vec![id]
        };
        for nid in &node_ids {
            let n = graph.node(nid).context("Cited node no longer exists")?;
            if let Err(pos) = self
                .visible
                .nodes
                .binary_search_by(|n| n.id.as_str().cmp(nid))
            {
                self.visible.nodes.insert(pos, n.clone());
                let view = &mut self.views[self.active];
                for (camera, spatial) in [(&mut view.plan, false), (&mut view.spatial, true)] {
                    camera
                        .positions
                        .entry(n.id.clone())
                        .or_insert_with(|| scene::seed(pos, self.visible.nodes.len(), spatial));
                }
            }
        }
        let camera = self.camera();
        let target = camera.positions.get(node_ids[0]).copied();
        if let Some(p) = target {
            let v = self.camera_mut();
            v.target = p;
            v.offset = [0.; 2];
        }
        self.selected = Some((is_edge, id.into()));
        self.multi.clear();
        self.unsupported.clear();
        self.inspector = true;
        self.panels = true;
        self.scene_cache.clear();
        Ok(())
    }

    pub(super) fn assistant_pane(&self) -> Element<'_, Msg> {
        let chat = &self.assistant;
        let act = |label: &'static str, a| {
            button(text(label).size(12))
                .style(style::pill)
                .padding([4, 10])
                .on_press(Msg::Assistant(a))
        };
        let mut log = column![].spacing(6);
        for (index, t) in chat.turns.iter().enumerate() {
            log = log.push(text(&t.question).size(14));
            if !t.answer.is_empty() {
                let body = t
                    .rendered
                    .view(&self.theme())
                    .map(move |uri| Msg::Assistant(Action::Link(index, uri)));
                let mut actions = row![act("Copy Markdown", Action::Copy(index))].spacing(4);
                if !t.rendered.links.is_empty() || (t.complete && !t.display_references.is_empty())
                {
                    actions = actions.push(act("Show on graph", Action::ShowAnswer(index)));
                }
                log = log.push(body).push(actions);
            }
            if let Some(n) = &t.notice {
                log = log.push(text(n).size(12));
            }
        }
        let mut chat_box = column![
            row![
                text(format!("{} · {}", self.name(), chat.model)).size(12),
                iced::widget::Space::new().width(Fill),
                act("New chat", Action::New),
                act("Reload settings", Action::Reload)
            ]
            .spacing(5)
        ]
        .spacing(4);
        if !chat.turns.is_empty() {
            chat_box = chat_box.push(scrollable(log).anchor_bottom().height(184));
        }
        if let Some(s) = &chat.setup {
            chat_box = chat_box.push(text(s).size(12));
        }
        if let Some(active) = &chat.active {
            chat_box = chat_box.push(text(&active.status).size(12));
        }
        let can_send = chat.ready && chat.active.is_none() && !chat.draft.trim().is_empty();
        let input = text_input("Ask about this graph…", &chat.draft)
            .on_input(|s| Msg::Assistant(Action::Input(s)))
            .on_submit_maybe(can_send.then_some(Msg::Assistant(Action::Send)));
        let command = if chat.active.is_some() {
            act("Stop", Action::Stop)
        } else {
            button(text("Send").size(12))
                .style(style::run)
                .padding([5, 12])
                .on_press_maybe(can_send.then_some(Msg::Assistant(Action::Send)))
        };
        chat_box.push(row![input, command].spacing(4)).into()
    }
}

#[cfg(test)]
mod tests;
