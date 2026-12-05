use crate::{
    output_format,
    scene::{self, Positions, View},
    workspace::{Mode, Saved, Workspace},
};
use anyhow::{Context, Result, bail, ensure};
use constellation_core::{Document, Edge, Edit, Graph, Node, Props, analysis::Network};
use constellation_formats::{self as fmt, Fingerprint, Format};
use iced::{Task, Theme, window};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use uuid::Uuid;
const PROPERTY_TYPES: &[&str] = &[
    "string",
    "i64",
    "f64",
    "bool",
    "null",
    "date",
    "timestamp",
    "vector",
    "list",
    "map",
];
mod assistant;
pub mod desktop;
mod dialogs;
mod menus;
mod preferences;
mod source;
mod style;
mod ui;
#[derive(Clone, Debug)]
pub enum Op {
    New,
    Demo,
    Open,
    SaveAs,
    Export(bool),
    ExportNative,
    ExportResult,
    ExportView,
    Append,
    Workspace,
    #[cfg(feature = "database")]
    CreateDb,
    OpenWrite,
    Import,
}
#[cfg(feature = "database")]
type JobResult = (String, Graph, Option<Graph>, Option<Arc<serde_json::Value>>);
#[derive(Clone, Debug)]
pub enum Msg {
    Assistant(assistant::Action),
    File(Op),
    Choose(Op),
    Selected(Op, PathBuf),
    EnableEditing,
    NewWindow,
    FocusWindow(window::Id),
    CloseCurrent,
    SearchFocus,
    Inspector,
    AnalysisTools,
    ManageViews,
    Help,

    Loaded(std::result::Result<Arc<source::Loaded>, String>),
    AppendReady(std::result::Result<Arc<Graph>, String>),
    Save,
    Saved(
        u64,
        std::result::Result<(PathBuf, Format, Fingerprint, bool), Arc<anyhow::Error>>,
    ),
    Close(window::Id),
    Confirm,
    Cancel,
    ConfirmSave,
    Pick(bool, String),
    Multi(BTreeSet<String>),
    SelectAll,
    NewNode,
    NewEdge,
    Edit,
    Delete,
    Apply,
    Field(usize, String),
    Directed(bool),
    PropertyKey(String),
    PropertyType(&'static str),
    PropertyValue(String),
    LoadProperty(String),
    StoreProperty,
    DropProperty,
    History(bool),
    Mode(Mode),
    Search(String),
    Filter(bool, String),
    Labels,
    Edges,
    DataPage(i32),
    PageSize(u16),
    Fit,
    Focus,
    FocusNode(String),
    ResetCamera,
    Pin,
    Frame(iced::time::Instant),
    Force,
    Circular,
    Drag {
        node: Option<String>,
        dx: f64,
        dy: f64,
        orbit: bool,
    },
    Zoom(f64, [f64; 2]),
    Layout(u64, Option<Positions>),
    Stop,
    Metrics(bool),
    MetricDone(u64, Arc<Metrics>),
    ComponentStyle,
    IgnoreDirection(bool),
    WeightKey(String),
    PathStart,
    PathEnd(bool),
    Neighborhood,
    Clear,
    Theme,
    Panels,
    Settings,
    SavePreferences,
    Recent(PathBuf),
    PanelWidth(bool, u16),
    ViewLimit(u16),
    SaveView,
    RenameView,
    DeleteView,
    Iteration(u16),
    Spacing(f32),
    SwitchView(usize),
    ViewName(String),
    Query(iced::widget::text_editor::Action),
    QueryText(String),
    CopyResults,
    DiscardResult,
    Params(String),
    Run(bool),
    #[cfg(feature = "database")]
    QueryDone(u64, std::result::Result<JobResult, String>),
    #[cfg(feature = "database")]
    ImportChecked(std::result::Result<Arc<Graph>, Arc<anyhow::Error>>),
    #[cfg(feature = "database")]
    Edited(
        u64,
        bool,
        std::result::Result<(String, std::result::Result<Graph, String>), String>,
    ),
    #[cfg(feature = "database")]
    Refresh,
    ShowQuery,
    ToggleConsole,
}
impl Msg {
    fn completes_operation(&self) -> bool {
        match self {
            Msg::Loaded(_) | Msg::AppendReady(_) | Msg::Saved(..) => true,
            #[cfg(feature = "database")]
            Msg::ImportChecked(_) | Msg::Edited(..) | Msg::QueryDone(..) => true,
            _ => false,
        }
    }
    fn is_worker_event(&self) -> bool {
        self.completes_operation()
            || matches!(
                self,
                Msg::Assistant(assistant::Action::Event(..))
                    | Msg::Layout(..)
                    | Msg::Frame(_)
                    | Msg::MetricDone(..)
            )
    }
}
#[derive(Clone)]
enum Pending {
    #[cfg(feature = "database")]
    DeleteNative(String, Vec<u64>),
    Rebind(Vec<Saved>),
    DeleteView,
    #[cfg(feature = "database")]
    Import(Arc<Graph>),
    Close(window::Id),
    Delete,
    Query(bool),
}
#[derive(Clone)]
struct Form {
    edge: bool,
    existing: bool,
    id: String,
    fields: [String; 4],
    property_key: String,
    property_type: &'static str,
    property_value: String,
    original_key: Option<String>,
    directed: bool,
}
#[derive(Debug, Default)]
pub struct Metrics {
    pub ranks: std::collections::BTreeMap<String, f64>,
    pub components: std::collections::BTreeMap<String, String>,
    report: String,
    table: Option<Arc<serde_json::Value>>,
}
pub struct App {
    assistant: assistant::Assistant,
    preview: Option<assistant::Preview>,
    doc: Document,
    visible: Graph,
    scene_cache: scene::SceneCache,
    label_counts: std::collections::BTreeMap<String, usize>,
    type_counts: std::collections::BTreeMap<String, usize>,
    format: Format,
    path: Option<PathBuf>,
    fingerprint: Option<Fingerprint>,
    source_id: String,
    untitled_name: &'static str,
    welcome: bool,
    read_only: bool,
    data_page: usize,
    page_size: u16,
    pub startup: Option<(iced::time::Instant, bool)>,
    benchmark: Option<(Option<iced::time::Instant>, Vec<f64>)>,
    views: Vec<Saved>,
    active: usize,
    ws: Option<(PathBuf, Fingerprint)>,
    ws_dirty: bool,
    view_name: String,
    iterations: u16,
    spacing: f32,
    history: Vec<String>,
    selected: Option<(bool, String)>,
    multi: BTreeSet<String>,
    form: Option<Form>,
    inspector: bool,
    analysis_tools: bool,
    manage_views: bool,
    help: bool,
    closing_after_save: Option<window::Id>,
    pending: Option<(String, Pending)>,
    status: String,
    result: String,
    result_table: Option<Arc<serde_json::Value>>,
    overlay: Arc<Metrics>,
    component_style: bool,
    analysis_gen: u64,
    ignore_direction: bool,
    weight_key: String,
    unsupported: String,
    query_graph: Option<Graph>,
    highlight: BTreeSet<String>,
    path_nodes: BTreeSet<String>,
    start: Option<String>,
    neighbors: Option<BTreeSet<String>>,
    cancel: Option<Arc<AtomicBool>>,
    generation: u64,
    session: u64,
    light: bool,
    panels: bool,
    settings: bool,
    recent: Vec<PathBuf>,
    pref_hash: Option<Fingerprint>,
    left_width: u16,
    right_width: u16,
    edge_source: Option<String>,
    edge_mode: bool,
    console: bool,
    query: iced::widget::text_editor::Content,
    discard_result: bool,
    params: String,
    scope: &'static str,
    stale: bool,
    busy: bool,
    import_cancel: Option<Arc<AtomicBool>>,
    #[cfg(feature = "database")]
    db: Option<Arc<constellation_grafeo::Database>>,
}
impl App {
    pub fn boot(new: bool) -> Self {
        Self {
            assistant: Default::default(),
            preview: None,
            doc: Document::default(),
            visible: Graph::default(),
            scene_cache: Default::default(),
            label_counts: Default::default(),
            type_counts: Default::default(),
            format: Format::Native,
            path: None,
            fingerprint: None,
            source_id: Uuid::new_v4().to_string(),
            untitled_name: "Untitled graph",
            welcome: !new,
            read_only: false,
            data_page: 0,
            page_size: 100,
            startup: None,
            benchmark: None,
            views: vec![Saved {
                name: "Overview".into(),
                ..Default::default()
            }],
            active: 0,
            ws: None,
            ws_dirty: false,
            view_name: String::new(),
            iterations: 300,
            spacing: 1.,
            history: vec![],
            selected: None,
            multi: BTreeSet::new(),
            form: None,
            inspector: true,
            analysis_tools: false,
            manage_views: false,
            help: false,
            closing_after_save: None,
            pending: None,
            status: "Ready".into(),
            result: String::new(),
            result_table: None,
            overlay: Default::default(),
            component_style: false,
            analysis_gen: 0,
            ignore_direction: false,
            weight_key: "weight".into(),
            unsupported: String::new(),
            query_graph: None,
            highlight: BTreeSet::new(),
            path_nodes: BTreeSet::new(),
            start: None,
            neighbors: None,
            cancel: None,
            generation: 0,
            session: 0,
            light: false,
            panels: true,
            settings: false,
            recent: vec![],
            pref_hash: None,
            left_width: 200,
            right_width: 240,
            edge_source: None,
            edge_mode: false,
            console: false,
            query: iced::widget::text_editor::Content::with_text(
                "MATCH p=(a)-[r]->(b) RETURN p LIMIT 25",
            ),
            discard_result: false,
            params: "{}".into(),
            scope: "initial database sample",
            stale: false,
            busy: false,
            import_cancel: None,
            #[cfg(feature = "database")]
            db: None,
        }
    }
    pub fn open_at_startup(&mut self, path: &Path, writable: bool) {
        if let Err(e) = self.open(path, writable, false) {
            self.status = format!("{e:#}");
        }
    }
    fn database(&self) -> bool {
        #[cfg(feature = "database")]
        {
            self.db.is_some()
        }
        #[cfg(not(feature = "database"))]
        {
            false
        }
    }
    fn writable(&self) -> bool {
        !self.read_only && !self.stale
    }
    fn access_label(&self) -> &'static str {
        if self.read_only {
            "Read-only"
        } else if self.stale {
            "Editing paused"
        } else {
            "Writable"
        }
    }
    pub fn title(&self) -> String {
        format!(
            "{}{} · Constellation",
            self.name(),
            if self.dirty() { " *" } else { "" }
        )
    }
    fn name(&self) -> String {
        if self.welcome {
            return "Welcome".into();
        }
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.untitled_name.into())
    }
    pub fn theme(&self) -> Theme {
        if self.light {
            Theme::Light
        } else {
            style::dark_theme()
        }
    }
    pub fn benchmark(&mut self, spatial: bool) {
        self.views[self.active].node_limit = 5000;
        self.views[self.active].mode = if spatial { Mode::Spatial } else { Mode::Plan };
        self.rebuild();
        self.benchmark = Some((None, Vec::with_capacity(311)));
    }
    fn stop(&mut self) {
        if let Some(c) = self.cancel.take() {
            c.store(true, Ordering::Relaxed)
        }
        self.generation += 1
    }
    fn rebuild(&mut self) {
        self.assistant.jump = None;
        self.leave_assistant_preview();
        self.stop();
        self.analysis_gen += 1;
        self.overlay = Default::default();
        self.highlight.clear();
        self.path_nodes.clear();
        self.query_graph = None;
        self.unsupported.clear();
        self.result_table = None;
        self.result.clear();
        let graph = self.doc.graph();
        self.label_counts.clear();
        self.type_counts.clear();
        for n in &graph.nodes {
            for label in &n.labels {
                *self.label_counts.entry(label.clone()).or_default() += 1
            }
        }
        for e in &graph.edges {
            *self
                .type_counts
                .entry(e.relationship.clone().unwrap_or_default())
                .or_default() += 1
        }
        let search = self.views[self.active].search.to_lowercase();
        self.data_page = 0;
        let saved = &self.views[self.active];
        let nodes: Vec<_> = graph
            .nodes
            .iter()
            .filter(|n| {
                !n.labels
                    .iter()
                    .any(|label| saved.hidden_labels.contains(label))
                    && (search.is_empty()
                        || n.id.to_lowercase().contains(&search)
                        || n.caption().to_lowercase().contains(&search)
                        || n.labels.iter().any(|l| l.to_lowercase().contains(&search)))
                    && saved
                        .neighborhood
                        .as_ref()
                        .is_none_or(|ids| ids.contains(&n.id))
            })
            .take(saved.node_limit as usize)
            .cloned()
            .collect();
        let ids: BTreeSet<_> = nodes.iter().map(|n| &n.id).collect();
        let edges = graph
            .edges
            .iter()
            .filter(|e| {
                !saved
                    .hidden_types
                    .contains(e.relationship.as_deref().unwrap_or(""))
                    && ids.contains(&e.source)
                    && ids.contains(&e.target)
            })
            .take((saved.node_limit as usize * 20).min(20000))
            .cloned()
            .collect();
        // Repeated search edits can leave an empty projection on screen.
        if !self.visible.nodes.is_empty() || !nodes.is_empty() {
            self.scene_cache.clear();
        }
        self.visible = Graph {
            nodes,
            edges,
            properties: Props::new(),
        };
        let n = self.visible.nodes.len();
        for (i, node) in self.visible.nodes.iter().enumerate() {
            let v = &mut self.views[self.active];
            v.plan
                .positions
                .entry(node.id.clone())
                .or_insert_with(|| scene::seed(i, n, false));
            v.spatial
                .positions
                .entry(node.id.clone())
                .or_insert_with(|| scene::seed(i, n, true));
        }
    }
    fn reset(
        &mut self,
        doc: Document,
        path: Option<PathBuf>,
        f: Format,
        h: Option<Fingerprint>,
    ) -> Result<()> {
        self.assistant.stop("Document closed");
        #[cfg(feature = "database")]
        if let Some(db) = &self.db {
            db.close()?
        }
        let analysis_gen = self.analysis_gen + 1;
        let generation = self.generation + 1;
        let session = self.session + 1;
        let prefs = (
            self.light,
            self.left_width,
            self.right_width,
            self.page_size,
            self.pref_hash,
            std::mem::take(&mut self.recent),
        );
        self.stop();
        *self = Self::boot(true);
        self.session = session;
        self.analysis_gen = analysis_gen;
        self.generation = generation;
        (
            self.light,
            self.left_width,
            self.right_width,
            self.page_size,
            self.pref_hash,
            self.recent,
        ) = prefs;
        let graph = doc.graph();
        if graph.nodes.len() <= 1000 && graph.edges.len() <= 4000 {
            self.views[0].node_limit = 200.max(graph.nodes.len() as u16)
        }
        self.doc = doc;
        self.path = path;
        self.format = f;
        self.fingerprint = h;
        self.rebuild();
        Ok(())
    }
    fn save_graph(
        &mut self,
        path: &Path,
        f: Format,
        adopt: bool,
        subset: bool,
    ) -> Result<Task<Msg>> {
        let same = self.path.as_deref() == Some(path);
        ensure!(
            !(self.database() && adopt),
            "database commits immediately; use Export"
        );
        ensure!(
            !(same && self.read_only),
            "source opened read-only; use Save As"
        );
        ensure!(
            !(same && f != self.format),
            "choose a different path to change source dialect"
        );
        ensure!(
            !(same && self.format == Format::Plain),
            "choose a new path for imported plain JSON"
        );
        let graph = if subset {
            self.visible.clone()
        } else {
            self.doc.graph().clone()
        };
        let expected = if same && adopt {
            self.fingerprint
        } else {
            None
        };
        let path = path.to_owned();
        #[cfg(feature = "database")]
        let db = self.db.clone();
        let session = self.session;
        self.busy = true;
        self.status = "Writing graph…".into();
        Ok(Task::perform(
            async move {
                let save = || -> Result<_> {
                    #[cfg(feature = "database")]
                    let graph = if let Some(db) = db {
                        if subset {
                            db.export_projection(
                                graph.nodes.iter().map(|n| &n.id),
                                graph.edges.iter().map(|e| &e.id),
                            )?
                        } else {
                            db.export()?
                        }
                    } else {
                        graph
                    };
                    let hash = fmt::save(&path, &fmt::encode(&graph, f)?, expected)?;
                    Ok((path, f, hash, adopt))
                };
                save().map_err(Arc::new)
            },
            move |out| Msg::Saved(session, out),
        ))
    }
    fn save_ws(&mut self, p: &Path) -> Result<()> {
        ensure!(!self.doc.dirty(), "save the graph document first");
        let source = self
            .path
            .as_ref()
            .context("save graph first")?
            .canonicalize()?;
        let source = source
            .strip_prefix(p.parent().unwrap_or(Path::new(".")))
            .map(Path::to_owned)
            .unwrap_or(source);
        let ws = Workspace {
            format: "constellation.workspace".into(),
            version: 1,
            source: crate::workspace::Source {
                id: self.source_id.clone(),
                kind: if self.database() {
                    "grafeo".into()
                } else {
                    format!("{:?}", self.format).to_lowercase()
                },
                path: source,
                fingerprint: self
                    .fingerprint
                    .context("save graph or open a current v3 database first")?,
                graph_scope: "default".into(),
            },
            active_view: self.active,
            views: self.views.clone(),
            query_history: self.history.clone(),
        };
        ws.validate()?;
        let h = fmt::save(
            p,
            &serde_json::to_vec_pretty(&ws)?,
            self.ws
                .as_ref()
                .filter(|(path, _)| path == p)
                .map(|(_, h)| *h),
        )?;
        self.ws = Some((p.into(), h));
        self.ws_dirty = false;
        Ok(())
    }
    fn camera(&self) -> &View {
        if let Some(preview) = &self.preview {
            return &preview.camera;
        }
        let v = &self.views[self.active];
        if v.mode == Mode::Spatial {
            &v.spatial
        } else {
            &v.plan
        }
    }
    fn camera_mut(&mut self) -> &mut View {
        if let Some(preview) = &mut self.preview {
            return &mut preview.camera;
        }
        self.ws_dirty = true;
        let v = &mut self.views[self.active];
        if v.mode == Mode::Spatial {
            &mut v.spatial
        } else {
            &mut v.plan
        }
    }
    fn dirty(&self) -> bool {
        self.doc.dirty() || self.ws_dirty
    }
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        // Widget-local hover, scrolling and caret redraws can reuse the entire graph.
        // Invalidate conservatively for document commands, including worker completions.
        if !matches!(
            &msg,
            Msg::Assistant(_)
                | Msg::Inspector
                | Msg::Panels
                | Msg::PanelWidth(..)
                | Msg::SearchFocus
                | Msg::Search(_)
                | Msg::AnalysisTools
                | Msg::ManageViews
                | Msg::Settings
                | Msg::Help
                | Msg::Field(..)
                | Msg::PropertyKey(_)
                | Msg::PropertyType(_)
                | Msg::PropertyValue(_)
                | Msg::Query(_)
                | Msg::Params(_)
                | Msg::ViewName(_)
        ) {
            self.scene_cache.clear();
        }
        let revision = self.doc.revision;
        let stale = self.stale;
        let result = self.handle(msg);
        if self.doc.revision != revision || (self.stale && !stale) {
            self.assistant
                .stop("The graph changed. Send the question again to analyze its current state.");
        }
        match result {
            Ok(task) => task,
            Err(e) => {
                self.closing_after_save = None;
                if let Some(report) =
                    e.downcast_ref::<constellation_core::conversion::ConversionReport>()
                {
                    self.result = report.to_string();
                    self.result_table = Some(Arc::new(serde_json::json!(report)));
                    self.status = format!("Conversion stopped · {} issues", report.issues.len());
                } else {
                    self.status = format!("{e:#}");
                }
                Task::none()
            }
        }
    }
    fn begin_file_operation(&mut self, op: Op) -> Result<Task<Msg>> {
        match op {
            Op::New => self.reset(Document::default(), None, Format::Native, None)?,
            Op::Demo => {
                let (g, _) =
                    fmt::decode(include_bytes!("../../../fixtures/architecture.graphjson"))?;
                self.reset(Document::new(g)?, None, Format::Native, None)?;
                self.untitled_name = "Commerce architecture";
                self.views[0].name = "Full graph".into();
                let positions: Positions = [
                    ("ordering", [-0.74, 0.70, 0.08]),
                    ("inventory-service", [0.28, 0.74, -0.14]),
                    ("customer", [-1.02, -0.04, -0.10]),
                    ("order-api", [-0.21, 0.14, 0.28]),
                    ("bank", [1.02, 0.49, -0.2]),
                    ("payment-gateway", [0.53, 0.08, 0.14]),
                    ("invoice", [0.93, -0.53, -0.14]),
                    ("ordercreated", [0.12, -0.67, 0.09]),
                    ("order", [-0.65, -0.51, 0.20]),
                ]
                .into_iter()
                .map(|(id, p)| (id.to_owned(), p))
                .collect();
                self.views.push(Saved {
                    name: "Order flow".into(),
                    mode: Mode::Spatial,
                    neighborhood: Some(positions.keys().cloned().collect()),
                    plan: View {
                        positions: positions.clone(),
                        ..View::default()
                    },
                    spatial: View {
                        positions,
                        yaw: 0.05,
                        pitch: 0.08,
                        ..View::default()
                    },
                    ..Saved::default()
                });
                self.active = 1;
                self.rebuild();
                self.selected = Some((false, "order-api".into()));
            }
            op => return Ok(Task::done(Msg::Choose(op))),
        }
        Ok(Task::none())
    }
    fn replace_projection(&mut self, graph: Graph, scope: &'static str) -> Result<()> {
        let revision = self.doc.revision + 1;
        self.doc = Document::new(graph)?;
        self.doc.revision = revision;
        self.selected = None;
        self.multi.clear();
        self.stale = false;
        self.scope = scope;
        self.rebuild();
        Ok(())
    }
    #[cfg(feature = "database")]
    fn edit_task(
        &mut self,
        edge: bool,
        operation: impl FnOnce(&constellation_grafeo::Database, &Graph) -> Result<String>
        + Send
        + 'static,
    ) -> Result<Task<Msg>> {
        ensure!(self.writable(), "writable current database required");
        let db = self.db.as_ref().context("open a database")?.clone();
        let session = self.session;
        self.busy = true;
        let before = self.doc.graph().clone();
        self.status = "Committing database transaction…".into();
        Ok(Task::perform(
            async move {
                operation(&db, &before)
                    .map(|key| {
                        let graph = db
                            .refresh_projection(&before, Some(&key))
                            .map_err(|e| format!("{e:#}"));
                        (key, graph)
                    })
                    .map_err(|e| format!("{e:#}"))
            },
            move |out| Msg::Edited(session, edge, out),
        ))
    }
    fn commit(&mut self, edit: Edit) -> Result<Task<Msg>> {
        ensure!(self.writable(), "read-only session");
        #[cfg(feature = "database")]
        if self.db.is_some() {
            let edge = matches!(
                &edit,
                Edit::AddEdge(_) | Edit::SetEdge(_) | Edit::RemoveEdge(_)
            );
            return self.edit_task(edge, move |db, before| {
                let mut checked = Document::new(before.clone())?;
                checked.apply(vec![edit.clone()])?;
                db.edit(&edit, before)
            });
        }
        self.doc.apply(vec![edit])?;
        self.form = None;
        self.rebuild();
        self.status = "Edit applied".into();
        Ok(Task::none())
    }
    fn begin_form(&mut self, edge: bool, existing: bool) -> Result<()> {
        ensure!(self.writable(), "editing is unavailable");
        let id = if existing {
            self.selected
                .as_ref()
                .context("select an entity")?
                .1
                .clone()
        } else {
            format!("{}:{}", if edge { "e" } else { "n" }, Uuid::new_v4())
        };
        let mut f = Form {
            edge,
            existing,
            id: id.clone(),
            fields: Default::default(),
            property_key: String::new(),
            property_type: "string",
            property_value: String::new(),
            original_key: None,
            directed: true,
        };
        f.fields[1] = "{}".into();
        if existing && edge {
            let e = self
                .doc
                .graph()
                .edges
                .iter()
                .find(|e| e.id == id)
                .context("edge missing")?;
            f.fields = [
                e.relationship.clone().unwrap_or_default(),
                serde_json::to_string(&e.properties)?,
                e.source.clone(),
                e.target.clone(),
            ];
            f.directed = e.directed
        } else if existing {
            let n = self.doc.graph().node(&id).context("node missing")?;
            f.fields[0] = serde_json::to_string(&n.labels)?;
            f.fields[1] = serde_json::to_string(&n.properties)?
        } else if edge {
            f.fields[0] = "USES".into();
            f.fields[2] = self.edge_source.take().unwrap_or_default();
            f.fields[3] = self
                .selected
                .as_ref()
                .map(|(_, id)| id.clone())
                .unwrap_or_default()
        } else {
            f.fields[0] = "[\"Service\"]".into();
            f.fields[1] = "{\"name\":{\"type\":\"string\",\"value\":\"New service\"}}".into()
        }
        self.form = Some(f);
        Ok(())
    }
    fn handle(&mut self, msg: Msg) -> Result<Task<Msg>> {
        let mut task = Task::none();
        if self.pending.is_some()
            && !(matches!(self.pending, Some((_, Pending::Rebind(_))))
                && matches!(msg, Msg::EnableEditing))
            && !msg.is_worker_event()
            && !matches!(msg, Msg::Confirm | Msg::Cancel | Msg::ConfirmSave)
        {
            return Ok(task);
        }
        #[cfg(feature = "database")]
        if let Msg::ImportChecked(r) = msg {
            self.busy = false;
            let graph =
                r.map_err(|e| Arc::try_unwrap(e).unwrap_or_else(|e| anyhow::anyhow!("{e:#}")))?;
            self.pending = Some((
                format!(
                    "Import {} nodes and {} edges in one database transaction? Grafeo will allocate new IDs. Committed imports have no undo.",
                    graph.nodes.len(),
                    graph.edges.len()
                ),
                Pending::Import(graph),
            ));
            return Ok(task);
        }
        #[cfg(feature = "database")]
        if let Msg::Edited(session, edge, out) = msg {
            if session == self.session {
                self.busy = false;
                let (key, projection) = out.map_err(anyhow::Error::msg)?;
                self.form = None;
                self.stale = true;
                let graph = projection.map_err(|e| {
                    anyhow::anyhow!(
                        "Committed {key}. Refresh failed: {e}. Use Refresh before editing"
                    )
                })?;
                self.replace_projection(graph, self.scope)?;
                self.status = format!("Committed {key}");
                if (edge && self.visible.edges.iter().any(|e| e.id == key))
                    || (!edge && self.visible.node(&key).is_some())
                {
                    self.selected = Some((edge, key));
                } else if self.doc.graph().node(&key).is_some()
                    || self.doc.graph().edges.iter().any(|e| e.id == key)
                {
                    self.status
                        .push_str(" · Outside the current view filters or limit");
                }
            }
            return Ok(task);
        }
        if self.busy
            && !msg.completes_operation()
            && !matches!(
                msg,
                Msg::Assistant(assistant::Action::Event(..) | assistant::Action::Stop)
                    | Msg::Stop
                    | Msg::DiscardResult
                    | Msg::Zoom(..)
                    | Msg::Drag { .. }
                    | Msg::Pick(..)
            )
        {
            self.status = "Wait for the active operation".into();
            return Ok(task);
        }
        if matches!(
            msg,
            Msg::NewNode
                | Msg::NewEdge
                | Msg::Edit
                | Msg::Delete
                | Msg::History(_)
                | Msg::Apply
                | Msg::Selected(Op::Import | Op::Append, _)
        ) {
            ensure!(
                !self.read_only,
                "This source is read-only. Choose Enable editing."
            );
            ensure!(!self.stale, "Refresh the database before editing.");
        }
        match msg {
            Msg::EnableEditing => return self.enable_editing(),
            Msg::File(op) => return self.begin_file_operation(op),
            Msg::Choose(_)
            | Msg::Recent(_)
            | Msg::NewWindow
            | Msg::FocusWindow(_)
            | Msg::CloseCurrent => {
                unreachable!("window manager handles desktop commands")
            }
            Msg::SearchFocus => {
                self.panels = true;
                return Ok(iced::widget::operation::focus("explorer-search"));
            }
            Msg::Inspector => self.inspector = !self.inspector,
            Msg::AnalysisTools => {
                self.inspector = true;
                self.analysis_tools = !self.analysis_tools;
            }
            Msg::ManageViews => {
                self.panels = true;
                self.manage_views = !self.manage_views;
            }
            Msg::Help => self.help = !self.help,
            #[cfg(feature = "database")]
            Msg::ImportChecked(_) | Msg::Edited(..) => unreachable!(),
            Msg::AppendReady(result) => {
                self.busy = false;
                self.doc.apply(vec![Edit::Append(Arc::unwrap_or_clone(
                    result.map_err(anyhow::Error::msg)?,
                ))])?;
                self.rebuild();
                self.status = "Graph appended as one undoable edit".into();
            }
            Msg::Saved(session, result) => {
                if session == self.session {
                    self.busy = false;
                    let (p, f, h, adopt) = result.map_err(|e| {
                        Arc::try_unwrap(e).unwrap_or_else(|e| anyhow::anyhow!("{e:#}"))
                    })?;
                    if adopt {
                        self.read_only = false;
                        self.doc.mark_saved();
                        self.path = Some(p.clone());
                        self.fingerprint = Some(h);
                        self.format = f;
                        self.remember(&p);
                    }
                    self.status = format!("Graph written to {}", p.display());
                    if adopt && let Some(id) = self.closing_after_save.take() {
                        return self.handle(Msg::Close(id));
                    }
                }
            }
            Msg::Loaded(result) => {
                self.busy = false;
                self.accept(Arc::unwrap_or_clone(result.map_err(anyhow::Error::msg)?))?;
            }
            Msg::Selected(op, p) => {
                match op {
                    Op::Open | Op::OpenWrite => {
                        return Ok(self.load_task(p, matches!(op, Op::OpenWrite), false));
                    }
                    #[cfg(feature = "database")]
                    Op::CreateDb => return Ok(self.load_task(p, true, true)),
                    Op::SaveAs => {
                        return self.save_graph(&p, output_format(&p, false)?, true, false);
                    }
                    Op::Export(portable) => {
                        return self.save_graph(
                            &p,
                            if portable {
                                Format::Portable
                            } else {
                                Format::Extended
                            },
                            false,
                            false,
                        );
                    }
                    Op::ExportNative => return self.save_graph(&p, Format::Native, false, false),
                    Op::ExportResult => {
                        let table = self.result_table.as_deref().context("run a query first")?;
                        fmt::save(&p, &serde_json::to_vec_pretty(table)?, None)?;
                    }
                    Op::Append => {
                        ensure!(
                            !self.database() && self.writable(),
                            "writable document required"
                        );
                        self.busy = true;
                        return Ok(Task::perform(
                            async move {
                                fmt::read(&p)
                                    .and_then(|b| fmt::decode(&b))
                                    .map(|(g, _)| Arc::new(g))
                                    .map_err(|e| format!("{e:#}"))
                            },
                            Msg::AppendReady,
                        ));
                    }
                    Op::ExportView => {
                        return self.save_graph(&p, output_format(&p, false)?, false, true);
                    }
                    Op::Workspace => {
                        self.save_ws(&p)?;
                        if let Some(id) = self.closing_after_save.take() {
                            return self.close(id);
                        }
                    }
                    Op::Import => {
                        #[cfg(feature = "database")]
                        {
                            self.busy = true;
                            self.status = "Checking import compatibility…".into();
                            return Ok(Task::perform(
                                async move {
                                    let go = || -> Result<_> {
                                        let (g, _) = fmt::decode(&fmt::read(&p)?)?;
                                        constellation_grafeo::Database::preflight(&g)?;
                                        Ok(Arc::new(g))
                                    };
                                    go().map_err(Arc::new)
                                },
                                Msg::ImportChecked,
                            ));
                        }
                        #[cfg(not(feature = "database"))]
                        bail!("Grafeo unavailable");
                    }
                    _ => bail!("invalid operation"),
                }
                self.status = format!("{op:?} · {}", p.display());
            }
            Msg::Save if self.welcome || self.database() => (),
            Msg::Save => {
                if !self.read_only
                    && let Some(p) = self.path.clone()
                    && self.format != Format::Plain
                {
                    return self.save_graph(&p, self.format, true, false);
                } else {
                    return self.begin_file_operation(Op::SaveAs);
                }
            }
            Msg::Close(id) => {
                if self.dirty() {
                    self.pending = Some((
                        "Close and discard unsaved changes?".into(),
                        Pending::Close(id),
                    ))
                } else {
                    task = self.close(id)?
                }
            }
            Msg::ConfirmSave => {
                self.closing_after_save = match self.pending.take() {
                    Some((_, Pending::Close(id))) => Some(id),
                    _ => None,
                };
                if self.doc.dirty() {
                    return self.handle(Msg::Save);
                }
                return self.begin_file_operation(Op::Workspace);
            }
            Msg::Confirm => {
                if let Some((_, p)) = self.pending.take() {
                    match p {
                        Pending::DeleteView => {
                            self.views.remove(self.active);
                            self.active = 0;
                            self.rebuild();
                            self.ws_dirty = true
                        }
                        #[cfg(feature = "database")]
                        Pending::Import(g) => {
                            let db = self.db.as_ref().context("open a database")?.clone();
                            self.busy = true;
                            self.discard_result = false;
                            self.status = "Importing…".into();
                            let c = Arc::new(AtomicBool::new(false));
                            self.import_cancel = Some(c.clone());
                            let id = self.session;
                            return Ok(Task::perform(
                                async move {
                                    let go = || -> Result<_> {
                                        let map = db.import_cancellable(&g, &c)?;
                                        let sample = db
                                            .sample()
                                            .context("import committed; refresh failed")?;
                                        let mut text = format!(
                                            "Imported {} nodes and {} edges. Source → database IDs (first 100)\n",
                                            g.nodes.len(),
                                            g.edges.len()
                                        );
                                        let rows: Vec<_> = map
                                            .nodes
                                            .iter()
                                            .map(|(key, id)| ("node", key, format!("g:n:{}", id.0)))
                                            .chain(map.edges.iter().map(|(key, id)| {
                                                ("edge", key, format!("g:e:{}", id.0))
                                            }))
                                            .collect();
                                        for (kind, key, id) in rows.iter().take(100) {
                                            text += &format!("{kind} {key} → {id}\n");
                                        }
                                        let report = serde_json::json!({"columns":["entity","source_id","native_id"],"rows":rows,"truncated":false});
                                        Ok((text, sample, None, Some(Arc::new(report))))
                                    };
                                    go().map_err(|e| format!("{e:#}"))
                                },
                                move |r| Msg::QueryDone(id, r),
                            ));
                        }
                        Pending::Rebind(views) => {
                            self.views = views;
                            self.rebuild()
                        }
                        Pending::Close(id) => task = self.close(id)?,
                        #[cfg(feature = "database")]
                        Pending::DeleteNative(id, edges) => {
                            task = self.edit_task(false, move |db, _| {
                                db.delete_confirmed(&id, &edges)?;
                                Ok(id)
                            })?;
                        }
                        Pending::Delete => {
                            if !self.multi.is_empty() {
                                ensure!(
                                    !self.database() && self.writable(),
                                    "document is read-only"
                                );
                                let edits =
                                    self.multi.iter().cloned().map(Edit::RemoveNode).collect();
                                self.doc.apply(edits)?;
                                self.multi.clear();
                                self.rebuild();
                                return Ok(task);
                            }
                            let (edge, id) = self.selected.clone().context("select an entity")?;
                            task = self.commit(if edge {
                                Edit::RemoveEdge(id)
                            } else {
                                Edit::RemoveNode(id)
                            })?;
                            self.selected = None
                        }
                        Pending::Query(c) => task = self.run_query(c)?,
                    }
                }
            }
            Msg::Cancel if self.pending.take().is_some() => {
                self.closing_after_save = None;
            }
            Msg::Cancel => {
                self.help = false;
                self.closing_after_save = None;
                self.form = None;
                self.edge_mode = false;
                self.edge_source = None;
                self.stop()
            }
            Msg::SelectAll => {
                self.selected = None;
                self.multi = self.visible.nodes.iter().map(|n| n.id.clone()).collect();
            }
            Msg::Multi(ids) => {
                self.selected = None;
                self.multi = ids
            }
            Msg::Pick(edge, id) => {
                self.multi.clear();
                #[cfg(feature = "database")]
                if let Some(db) = &self.db {
                    self.unsupported = db.unsupported(edge, &id)?
                }
                self.selected = Some((edge, id.clone()));
                if self.edge_mode && !edge {
                    if self.edge_source.is_none() {
                        self.edge_source = Some(id);
                        self.status = "Select target node".into()
                    } else {
                        self.edge_mode = false;
                        self.begin_form(true, false)?
                    }
                }
            }
            Msg::NewNode => self.begin_form(false, false)?,
            Msg::NewEdge => {
                ensure!(!self.visible.nodes.is_empty(), "create a node first");
                self.edge_mode = true;
                self.edge_source = None;
                self.status = "Select source, then target node".into()
            }
            Msg::Edit => {
                self.begin_form(self.selected.as_ref().context("select an entity")?.0, true)?
            }
            Msg::Delete => {
                if !self.multi.is_empty() {
                    ensure!(
                        !self.database(),
                        "multi-node deletion is limited to documents"
                    );
                    let count = self
                        .doc
                        .graph()
                        .edges
                        .iter()
                        .filter(|e| {
                            self.multi.contains(&e.source) || self.multi.contains(&e.target)
                        })
                        .count();
                    self.pending = Some((
                        format!(
                            "Delete {} nodes and {count} incident relationships?",
                            self.multi.len()
                        ),
                        Pending::Delete,
                    ));
                    return Ok(task);
                }
                let (edge, id) = self.selected.as_ref().context("select an entity")?;
                #[cfg(feature = "database")]
                if !edge && let Some(db) = &self.db {
                    let edges = db.incident_ids(id)?;
                    self.pending = Some((
                        format!(
                            "Permanently delete {id} and all {} incident relationships, including hidden ones?",
                            edges.len()
                        ),
                        Pending::DeleteNative(id.clone(), edges),
                    ));
                    return Ok(task);
                }
                let count = self.doc.incident_edges(id).count();
                self.pending = Some((
                    if self.database() {
                        format!("Permanently delete relationship {id}?")
                    } else if *edge {
                        format!("Delete relationship {id}?")
                    } else {
                        format!("Delete node {id} and {count} incident relationships?")
                    },
                    Pending::Delete,
                ))
            }
            Msg::Field(i, x) => {
                if let Some(f) = &mut self.form {
                    f.fields[i] = x
                }
            }
            Msg::PropertyKey(s) => {
                if let Some(f) = &mut self.form {
                    f.property_key = s
                }
            }
            Msg::PropertyType(t) => {
                if let Some(f) = &mut self.form {
                    f.property_type = t
                }
            }
            Msg::PropertyValue(s) => {
                if let Some(f) = &mut self.form {
                    f.property_value = s
                }
            }
            Msg::LoadProperty(k) => {
                let f = self.form.as_mut().context("no editor")?;
                let props = fmt::strict(&f.fields[1])?;
                let item = props.get(&k).context("unknown property")?;
                f.property_key = k.clone();
                f.original_key = Some(k);
                f.property_type = *PROPERTY_TYPES
                    .iter()
                    .find(|t| Some(**t) == item["type"].as_str())
                    .context("unknown type")?;
                let v = &item["value"];
                f.property_value = v
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| v.to_string());
            }
            Msg::StoreProperty | Msg::DropProperty => {
                let f = self.form.as_mut().context("no editor")?;
                let mut props: Props = serde_json::from_value(fmt::strict(&f.fields[1])?)?;
                if matches!(msg, Msg::DropProperty) {
                    let key = f
                        .original_key
                        .as_ref()
                        .context("choose a property to remove")?;
                    props.remove(key);
                } else {
                    ensure!(!f.property_key.is_empty(), "enter a property name");
                    ensure!(
                        f.original_key.as_ref() == Some(&f.property_key)
                            || !props.contains_key(&f.property_key),
                        "property name already exists"
                    );
                    let v = match f.property_type {
                        "null" => serde_json::Value::Null,
                        "date" | "timestamp" | "i64" | "string" => f.property_value.clone().into(),
                        _ => fmt::strict(&f.property_value)?,
                    };
                    let typed = serde_json::from_value(
                        serde_json::json!({"type":f.property_type,"value":v}),
                    )?;
                    if let Some(old) = &f.original_key {
                        props.remove(old);
                    }
                    props.insert(f.property_key.clone(), typed);
                }
                let mut check = Graph {
                    properties: props,
                    ..Default::default()
                };
                check.validate()?;
                f.fields[1] = serde_json::to_string(&check.properties)?;
                f.original_key = None;
                f.property_key.clear();
                f.property_value.clear();
            }
            Msg::Directed(d) => {
                if let Some(f) = &mut self.form {
                    f.directed = d
                }
            }
            Msg::Apply => {
                let f = self.form.clone().context("no open editor")?;
                let p = serde_json::from_value(fmt::strict(&f.fields[1])?)?;
                let edit = if f.edge {
                    let e = Edge {
                        id: f.id.clone(),
                        relationship: (!f.fields[0].is_empty()).then(|| f.fields[0].clone()),
                        properties: p,
                        source: f.fields[2].clone(),
                        target: f.fields[3].clone(),
                        directed: f.directed,
                    };
                    if f.existing {
                        Edit::SetEdge(e)
                    } else {
                        Edit::AddEdge(e)
                    }
                } else {
                    let n = Node {
                        id: f.id.clone(),
                        labels: serde_json::from_value(fmt::strict(&f.fields[0])?)?,
                        properties: p,
                    };
                    if f.existing {
                        Edit::SetNode(n)
                    } else {
                        Edit::AddNode(n)
                    }
                };
                task = self.commit(edit)?;
                if !self.database() {
                    self.selected = Some((f.edge, f.id))
                }
            }
            Msg::History(redo) => {
                ensure!(!self.database(), "database commits have no undo");
                self.doc.history(redo)?;
                self.rebuild()
            }
            Msg::Mode(m) => {
                self.views[self.active].mode = m;
                self.ws_dirty = true;
                self.stop()
            }
            Msg::Search(s) => {
                self.views[self.active].search = s;
                self.ws_dirty = true;
                self.rebuild()
            }
            Msg::PageSize(n) => {
                self.page_size = n.clamp(25, 500);
                self.data_page = 0;
            }
            Msg::DataPage(delta) => {
                self.data_page = self.data_page.saturating_add_signed(delta as isize).min(
                    self.visible
                        .nodes
                        .len()
                        .div_ceil(self.page_size.into())
                        .max(self.visible.edges.len().div_ceil(self.page_size.into()))
                        .saturating_sub(1),
                )
            }
            Msg::Filter(edge, label) => {
                let v = &mut self.views[self.active];
                let items = if edge {
                    &mut v.hidden_types
                } else {
                    &mut v.hidden_labels
                };
                if !items.remove(&label) {
                    items.insert(label);
                }
                self.ws_dirty = true;
                self.rebuild()
            }
            Msg::Labels => {
                let v = &mut self.views[self.active];
                v.hide_labels = !v.hide_labels;
                self.ws_dirty = true
            }
            Msg::Edges => {
                let v = &mut self.views[self.active];
                v.hide_edges = !v.hide_edges;
                self.ws_dirty = true
            }
            Msg::Drag {
                node,
                dx,
                dy,
                orbit,
            } => {
                self.stop();
                let spatial = self.views[self.active].mode == Mode::Spatial;
                let moving = node.map(|id| {
                    if self.multi.contains(&id) {
                        self.multi.iter().cloned().collect::<Vec<_>>()
                    } else {
                        vec![id]
                    }
                });
                let v = self.camera_mut();
                if orbit {
                    v.yaw = (v.yaw + dx * 1.6).rem_euclid(std::f64::consts::TAU);
                    v.pitch = (v.pitch + dy * 1.6).clamp(-1.54, 1.54);
                } else if !spatial && let Some(ids) = moving {
                    for id in ids {
                        if let Some(p) = v.positions.get_mut(&id) {
                            p[0] += dx / v.zoom;
                            p[1] -= dy / v.zoom;
                            v.pins.insert(id);
                        }
                    }
                } else {
                    v.offset[0] += dx;
                    v.offset[1] += dy
                }
            }
            Msg::Zoom(f, anchor) => {
                let spatial = self.views[self.active].mode == Mode::Spatial;
                let v = self.camera_mut();
                let old = v.zoom;
                v.zoom = (v.zoom * f).clamp(0.03, 40.);
                if !spatial {
                    for (i, a) in anchor.iter().enumerate() {
                        v.offset[i] = a - (a - v.offset[i]) * v.zoom / old
                    }
                }
            }
            Msg::Fit => {
                let spatial = self.views[self.active].mode == Mode::Spatial;
                let mut center = [0.; 3];
                let mut count = 0.;
                for n in &self.visible.nodes {
                    if let Some(p) = self.camera().positions.get(&n.id) {
                        count += 1.;
                        for i in 0..3 {
                            center[i] += p[i];
                        }
                    }
                }
                if count > 0. {
                    for x in &mut center {
                        *x /= count;
                    }
                }
                let extent = self
                    .visible
                    .nodes
                    .iter()
                    .filter_map(|n| self.camera().positions.get(&n.id))
                    .map(|p| {
                        p.iter()
                            .zip(center)
                            .map(|(x, c)| (x - c) * (x - c))
                            .sum::<f64>()
                            .sqrt()
                    })
                    .fold(0., f64::max);
                let v = self.camera_mut();
                v.target = center;
                v.zoom = ((if spatial { 0.8 } else { 0.9 }) / extent.max(0.1)).clamp(0.03, 4.);
                v.offset = [0.; 2]
            }
            Msg::ResetCamera => {
                let v = self.camera_mut();
                v.yaw = View::default().yaw;
                v.pitch = View::default().pitch;
                return self.handle(Msg::Fit);
            }
            Msg::FocusNode(id) => {
                self.selected = Some((false, id));
                self.multi.clear();
                return self.handle(Msg::Focus);
            }
            Msg::Focus => {
                let (_, id) = self.selected.clone().context("select a node")?;
                let v = self.camera_mut();
                let p = v.positions.get(&id).context("select visible node")?;
                v.target = *p;
                v.offset = [0.; 2]
            }
            Msg::Pin => {
                let (edge, id) = self.selected.clone().context("select a node")?;
                ensure!(!edge, "select a node");
                let v = self.camera_mut();
                if !v.pins.remove(&id) {
                    v.pins.insert(id);
                }
                self.stop()
            }
            Msg::Circular => {
                self.stop();
                let spatial = self.views[self.active].mode == Mode::Spatial;
                let ids: Vec<_> = self.visible.nodes.iter().map(|n| n.id.clone()).collect();
                let n = ids.len();
                let v = self.camera_mut();
                for (i, id) in ids.into_iter().enumerate() {
                    if !v.pins.contains(&id) {
                        v.positions.insert(id, scene::seed(i, n, spatial));
                    }
                }
            }
            Msg::Frame(now) => {
                if let Some((started, drawn)) = &mut self.startup {
                    if *drawn {
                        println!(
                            "{} loaded nodes / {} edges, {} visible; second native frame after {:.3}s",
                            self.doc.graph().nodes.len(),
                            self.doc.graph().edges.len(),
                            self.visible.nodes.len(),
                            now.saturating_duration_since(*started).as_secs_f64()
                        );
                        #[cfg(target_os = "linux")]
                        if let Ok(status) = std::fs::read_to_string("/proc/self/status")
                            && let Some(rss) =
                                status.lines().find(|line| line.starts_with("VmRSS:"))
                        {
                            println!("{rss}");
                        }
                        return Ok(iced::exit());
                    }
                    *drawn = true;
                }
                if let Some((last, samples)) = &mut self.benchmark {
                    if let Some(prev) = last.replace(now) {
                        samples.push(now.saturating_duration_since(prev).as_secs_f64() * 1000.)
                    }
                    if samples.len() == 310 {
                        let samples = &mut samples[10..];
                        samples.sort_by(f64::total_cmp);
                        println!(
                            "{} nodes / {} edges · 300 native redraw intervals · p50 {:.2} ms · p95 {:.2} ms",
                            self.visible.nodes.len(),
                            self.visible.edges.len(),
                            samples[149],
                            samples[284]
                        );
                        return Ok(iced::exit());
                    }
                    let view = &mut self.views[self.active];
                    if view.mode == Mode::Spatial {
                        view.spatial.yaw += 0.012
                    } else {
                        view.plan.offset[0] = (samples.len() as f64 * 0.024).sin() * 0.22
                    }
                }
            }
            Msg::Force => {
                ensure!(
                    self.visible.nodes.len() <= 5000,
                    "force layout capped at 5000 visible nodes"
                );
                self.stop();
                let c = Arc::new(AtomicBool::new(false));
                self.cancel = Some(c.clone());
                let g = self.visible.clone();
                let p = self.camera().positions.clone();
                let pins = self.camera().pins.clone();
                let spatial = self.views[self.active].mode == Mode::Spatial;
                let generation = self.generation;
                let iterations = self.iterations as usize;
                let spacing = self.spacing as f64;
                task = Task::perform(
                    async move { scene::layout(g, p, pins, spatial, iterations, spacing, &c) },
                    move |p| Msg::Layout(generation, p),
                );
                self.status = "Computing layout…".into()
            }
            Msg::Stop => {
                if let Some(c) = &self.import_cancel {
                    c.store(true, Ordering::Relaxed);
                    self.status = "Cancellation requested; waiting for transaction outcome".into();
                    return Ok(task);
                }
                self.stop();
                self.status = "Layout cancelled".into()
            }
            Msg::Layout(g, p) => {
                if g == self.generation
                    && let Some(p) = p
                {
                    self.camera_mut().positions = p;
                    self.cancel = None;
                    self.status = "Layout complete".into()
                }
            }
            Msg::Metrics(whole) => {
                let g = if whole {
                    self.doc.graph()
                } else {
                    &self.visible
                };
                ensure!(
                    !whole || (g.nodes.len() <= 20000 && g.edges.len() <= 80000),
                    "whole graph analysis exceeds the snapshot limit"
                );
                let graph = g.clone();
                let scope = if whole {
                    "Whole graph"
                } else {
                    "Visible graph"
                };
                #[cfg(feature = "database")]
                let database = if whole { self.db.clone() } else { None };
                self.analysis_gen += 1;
                let generation = self.analysis_gen;
                self.status = "Computing visible graph metrics…".into();
                task = Task::perform(
                    async move {
                        let mut result = Metrics::default();
                        #[cfg(feature = "database")]
                        let graph = if let Some(db) = database {
                            match db.export() {
                                Ok(g) => g,
                                Err(e) => {
                                    result.report =
                                        format!("Whole graph analysis unavailable: {e:#}");
                                    return Arc::new(result);
                                }
                            }
                        } else {
                            graph
                        };
                        match Network::new(&graph) {
                            Ok(net) => {
                                let (w, s) = net.component_ids();
                                let (ranks, iterations, converged) = net.pagerank();
                                result.report = format!(
                                    "{scope} · {} nodes, {} edges · {} weak / {} strong components\nPageRank · {iterations} iterations · {}\nRank            In / Out / Undirected       Node     Strong component\n",
                                    graph.nodes.len(),
                                    graph.edges.len(),
                                    w.values().collect::<BTreeSet<_>>().len(),
                                    s.values().collect::<BTreeSet<_>>().len(),
                                    if converged {
                                        "converged"
                                    } else {
                                        "iteration limit"
                                    }
                                );
                                let mut rows = Vec::with_capacity(ranks.len());
                                for (id, rank) in &ranks {
                                    let [inc, out, und] = net.degree_by_direction(id);
                                    rows.push(serde_json::json!([
                                        id, rank, inc, out, und, w[id], s[id]
                                    ]));
                                    result.report += &format!(
                                        "{rank:.5}     {inc} / {out} / {und}       {id}     {}\n",
                                        s[id]
                                    );
                                }
                                result.table = Some(Arc::new(
                                    serde_json::json!({"scope":scope,"iterations":iterations,"converged":converged,"columns":["node","pagerank","in","out","undirected","weak_component","strong_component"],"rows":rows}),
                                ));
                                result.ranks = ranks.into_iter().collect();
                                result.components = w;
                            }
                            Err(e) => result.report = e.to_string(),
                        }
                        Arc::new(result)
                    },
                    move |r| Msg::MetricDone(generation, r),
                )
            }
            Msg::MetricDone(g, r) => {
                if g == self.analysis_gen {
                    self.result = r.report.clone();
                    self.result_table = r.table.clone();
                    self.overlay = r;
                    self.status = "Analysis complete · node radius shows relative PageRank".into()
                }
            }
            Msg::ComponentStyle => self.component_style = !self.component_style,
            Msg::IgnoreDirection(v) => self.ignore_direction = v,
            Msg::WeightKey(k) => self.weight_key = k,
            Msg::PathStart => {
                let (edge, id) = self.selected.clone().context("select a start node")?;
                ensure!(!edge, "select a node");
                self.start = Some(id);
                self.status = "Select a target node, then choose Path or Weighted".into()
            }
            Msg::PathEnd(weight) => {
                let start = self.start.as_deref().context("set a start node")?;
                let (_, end) = self.selected.as_ref().context("select a target")?;
                let mut graph = self.visible.clone();
                if self.ignore_direction {
                    for e in &mut graph.edges {
                        e.directed = false
                    }
                }
                let (cost, path) =
                    Network::new(&graph)?.path(start, end, weight.then_some(&self.weight_key))?;
                let mut at = start.to_owned();
                let mut steps = vec![at.clone()];
                let mut node_path = vec![at.clone()];
                for edge_id in &path {
                    let i = graph
                        .edges
                        .binary_search_by(|e| e.id.cmp(edge_id))
                        .map_err(|_| anyhow::anyhow!("path edge missing"))?;
                    let e = &graph.edges[i];
                    let reverse = at == e.target && at != e.source;
                    at = if reverse {
                        e.source.clone()
                    } else {
                        e.target.clone()
                    };
                    node_path.push(at.clone());
                    steps.push(format!(
                        "{}{} → {at}",
                        e.id,
                        if reverse { " (reverse traversal)" } else { "" }
                    ));
                }
                self.result = format!(
                    "Visible path {start} → {end} · {} hops · cost {cost}\n{}",
                    path.len(),
                    steps.join(" → ")
                );
                self.result_table = Some(Arc::new(
                    serde_json::json!({"source":start,"target":end,"cost":cost,"edges":path,"nodes":node_path,"traversal":steps}),
                ));
                self.highlight = path.into_iter().collect();
                self.path_nodes = node_path.into_iter().collect();
            }
            Msg::Neighborhood => {
                let (_, id) = self.selected.as_ref().context("select a node")?;
                #[cfg(feature = "database")]
                if let Some(db) = &self.db {
                    let graph = db.neighborhood(id)?;
                    self.views[self.active].neighborhood = None;
                    self.replace_projection(graph, "one-hop database neighborhood")?;
                    self.status="One-hop database neighborhood · bounded to 5,000 nodes and 20,000 relationships".into();
                    return Ok(task);
                }
                let mut ids = BTreeSet::from([id.clone()]);
                for e in self.doc.incident_edges(id) {
                    if e.source == *id {
                        ids.insert(e.target.clone());
                    }
                    if e.target == *id {
                        ids.insert(e.source.clone());
                    }
                }
                self.views[self.active].neighborhood = Some(ids);
                self.ws_dirty = true;
                self.rebuild()
            }
            Msg::Clear => {
                self.views[self.active].neighborhood = None;
                self.views[self.active].hidden_types.clear();
                self.views[self.active].hidden_labels.clear();
                self.views[self.active].search.clear();
                self.ws_dirty = true;
                self.rebuild()
            }
            Msg::Theme => self.light = !self.light,
            Msg::SavePreferences => {
                self.save_preferences()?;
                self.status = "Preferences saved".into();
            }

            Msg::Settings => self.settings = !self.settings,
            Msg::PanelWidth(left, w) => {
                if left {
                    self.left_width = w
                } else {
                    self.right_width = w
                }
            }
            Msg::ViewLimit(n) => {
                self.views[self.active].node_limit = n;
                self.ws_dirty = true;
                self.rebuild()
            }
            Msg::Panels => self.panels = !self.panels,
            Msg::ViewName(s) => self.view_name = s,
            Msg::RenameView => {
                ensure!(!self.view_name.trim().is_empty(), "enter a view name");
                self.views[self.active].name = std::mem::take(&mut self.view_name);
                self.ws_dirty = true
            }
            Msg::DeleteView => {
                ensure!(self.views.len() > 1, "keep at least one view");
                self.pending = Some((
                    format!("Delete saved view {}?", self.views[self.active].name),
                    Pending::DeleteView,
                ))
            }
            Msg::Iteration(n) => self.iterations = n,
            Msg::Spacing(v) => self.spacing = v,
            Msg::SaveView => {
                ensure!(
                    self.views.len() < 100 && !self.view_name.trim().is_empty(),
                    "enter a view name (limit 100)"
                );
                let mut v = self.views[self.active].clone();
                v.name = std::mem::take(&mut self.view_name);
                self.views.push(v);
                self.active = self.views.len() - 1;
                self.ws_dirty = true
            }
            Msg::SwitchView(i) => {
                self.active = i;
                self.neighbors = None;
                self.rebuild();
                self.ws_dirty = true
            }
            #[cfg(feature = "database")]
            Msg::Refresh => {
                let db = self.db.as_ref().context("open a database")?.clone();
                let id = self.session;
                self.busy = true;
                task = Task::perform(
                    async move {
                        db.sample()
                            .map(|g| ("Database projection refreshed".into(), g, None, None))
                            .map_err(|e| format!("Refresh failed: {e:#}"))
                    },
                    move |r| Msg::QueryDone(id, r),
                );
            }
            Msg::ShowQuery => {
                let g = self
                    .query_graph
                    .take()
                    .context("query has no typed entities")?;
                let output = std::mem::take(&mut self.result);
                self.replace_projection(g, "query entities and endpoints")?;
                self.neighbors = None;
                self.views[self.active].search.clear();
                self.selected = None;
                self.rebuild();
                self.result = output;
                self.status = "Scope: entities returned by query and edge endpoints".into()
            }
            Msg::Assistant(action) => return self.handle_assistant(action),
            Msg::ToggleConsole => {
                self.console = !self.console;
                self.assistant.open = false;
            }
            Msg::Query(q) => self.query.perform(q),
            Msg::QueryText(s) => self.query = iced::widget::text_editor::Content::with_text(&s),
            Msg::CopyResults => task = iced::clipboard::write(self.result.clone()),
            Msg::DiscardResult => {
                self.discard_result = true;
                self.status = "Result will be discarded; execution continues".into()
            }
            Msg::Params(p) => self.params = p,
            Msg::Run(c) => {
                if self.writable() {
                    self.pending=Some(("Execute arbitrary query on writable database? Changes may commit immediately.".into(),Pending::Query(c)))
                } else {
                    task = self.run_query(c)?
                }
            }
            #[cfg(feature = "database")]
            Msg::QueryDone(id, r) => {
                if id == self.session {
                    self.busy = false;
                    self.import_cancel = None;
                    match r {
                        Ok((out, g, entities, table)) => {
                            self.replace_projection(g, "initial database sample")?;
                            self.result = out;
                            self.result_table = if self.discard_result { None } else { table };
                            self.query_graph = entities;
                            if self.discard_result {
                                self.query_graph = None;
                                self.result.clear();
                            }
                            self.status = "Query complete".into()
                        }
                        Err(e) => {
                            self.stale = true;
                            self.query_graph = None;
                            self.result.clear();
                            self.status = format!(
                                "{e}. Projection may be stale. Use Refresh before editing."
                            );
                        }
                    }
                }
            }
        }
        Ok(task)
    }
    fn close(&mut self, id: window::Id) -> Result<Task<Msg>> {
        self.stop();
        self.assistant.stop("Document closed");
        #[cfg(feature = "database")]
        if let Some(db) = &self.db {
            db.close()?
        }
        Ok(window::close(id))
    }
    fn run_query(&mut self, cypher: bool) -> Result<Task<Msg>> {
        #[cfg(feature = "database")]
        {
            let db = self.db.as_ref().context("open a database")?.clone();
            let params: Props = serde_json::from_value(fmt::strict(&self.params)?)?;
            ensure!(
                !self.stale,
                "refresh the database projection before running another query"
            );
            let q = self.query.text();
            self.discard_result = false;
            self.history.push(q.clone());
            if self.history.len() > 100 {
                self.history.remove(0);
            }
            let id = self.session;
            self.busy = true;
            self.status = "Executing native query…".into();
            Ok(Task::perform(
                async move {
                    let go = || -> Result<_> {
                        let r = db.query_result(&q, cypher, params)?;
                        Ok((
                            r.display,
                            db.sample().context("query completed; refresh failed")?,
                            r.entities,
                            Some(Arc::new(r.table)),
                        ))
                    };
                    go().map_err(|e| format!("{e:#}"))
                },
                move |r| Msg::QueryDone(id, r),
            ))
        }
        #[cfg(not(feature = "database"))]
        {
            let _ = cypher;
            bail!("Grafeo unavailable")
        }
    }
}

#[cfg(test)]
mod tests;
