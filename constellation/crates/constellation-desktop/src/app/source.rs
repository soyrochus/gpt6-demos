use super::*;
#[derive(Clone)]
pub struct Loaded {
    graph: Graph,
    read_only: bool,
    #[cfg(feature = "database")]
    keep_view: bool,
    notice: Option<String>,
    path: PathBuf,
    format: Format,
    fingerprint: Option<Fingerprint>,
    workspace: Option<(PathBuf, Fingerprint, Workspace)>,
    #[cfg(feature = "database")]
    database: Option<Arc<constellation_grafeo::Database>>,
}
impl std::fmt::Debug for Loaded {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("Loaded")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}
#[cfg(feature = "database")]
fn database_fingerprint(path: &Path) -> Result<Fingerprint> {
    use std::io::Read;
    let mut header = [0u8; 32];
    std::fs::File::open(path)?.read_exact(&mut header)?;
    ensure!(
        &header[..8] == b"GRAF\x03\0\0\0",
        "workspace requires a v3 database identity"
    );
    Ok(fmt::hash(&header[16..32]))
}
impl Loaded {
    fn read(path: &Path, writable: bool, create: bool) -> Result<Self> {
        let mut loaded = Self {
            graph: Graph::default(),
            read_only: !writable,
            #[cfg(feature = "database")]
            keep_view: false,
            notice: None,
            path: path.into(),
            format: Format::Native,
            fingerprint: None,
            workspace: None,
            #[cfg(feature = "database")]
            database: None,
        };
        if create
            || path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("grafeo"))
        {
            #[cfg(feature = "database")]
            {
                let db = constellation_grafeo::Database::open(path, create, writable)?;
                loaded.graph = db.sample()?;
                loaded.fingerprint = database_fingerprint(path).ok();
                loaded.database = Some(Arc::new(db));
                return Ok(loaded);
            }
            #[cfg(not(feature = "database"))]
            {
                let _ = writable;
                bail!("Grafeo is unavailable in this file-only build")
            }
        }
        let bytes = fmt::read(path)?;
        let bytes = if path.to_string_lossy().ends_with(".constellation.json") {
            let ws: Workspace = serde_json::from_value(fmt::strict(std::str::from_utf8(&bytes)?)?)?;
            ws.validate()?;
            loaded.path = path
                .parent()
                .unwrap_or(Path::new("."))
                .join(&ws.source.path);
            if ws.source.kind == "grafeo" {
                ensure!(
                    loaded
                        .path
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("grafeo")),
                    "expected a Grafeo database path"
                );
                #[cfg(feature = "database")]
                ensure!(
                    database_fingerprint(&loaded.path)? == ws.source.fingerprint,
                    "database identity changed"
                );
                let mut db = Self::read(&loaded.path, writable, false)?;
                ensure!(
                    db.fingerprint == Some(ws.source.fingerprint),
                    "database identity changed"
                );
                db.workspace = Some((path.into(), fmt::hash(&bytes), ws));
                return Ok(db);
            }
            let graph = fmt::read(&loaded.path)?;
            ensure!(
                fmt::hash(&graph) == ws.source.fingerprint,
                "workspace source changed; open graph directly to review"
            );
            loaded.workspace = Some((path.into(), fmt::hash(&bytes), ws));
            graph
        } else {
            bytes
        };
        loaded.fingerprint = Some(fmt::hash(&bytes));
        (loaded.graph, loaded.format) = fmt::decode(&bytes)?;
        if writable {
            check_file_write_access(&loaded.path)?;
        }
        Ok(loaded)
    }

    fn requested(path: &Path, writable: bool, create: bool) -> Result<Self> {
        match Self::read(path, writable, create) {
            Err(error) if writable && !create => {
                let mut loaded = Self::read(path, false, false)
                    .context(format!("Open for editing failed: {error:#}"))?;
                loaded.notice = Some(format!(
                    "Opened read-only. Could not enable editing: {error:#}"
                ));
                Ok(loaded)
            }
            result => result,
        }
    }
}

fn check_file_write_access(path: &Path) -> Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .with_context(|| format!("Cannot open {} for writing", path.display()))?;
    Ok(())
}
impl App {
    pub(super) fn open(&mut self, path: &Path, writable: bool, create: bool) -> Result<()> {
        self.accept(Loaded::requested(path, writable, create)?)
    }
    pub(super) fn enable_editing(&mut self) -> Result<Task<Msg>> {
        ensure!(!self.welcome, "Open a source first");
        if !self.read_only {
            return Ok(Task::none());
        }
        let path = self.path.clone().context("No source is open")?;
        #[cfg(feature = "database")]
        if self.database() {
            let identity =
                database_fingerprint(&path).context("Editing requires a v3 Grafeo database")?;
            ensure!(
                self.fingerprint == Some(identity),
                "Database identity changed. Reopen the source before editing."
            );
            return Ok(self.load_task(path, true, false));
        }
        check_file_write_access(&path)?;
        self.read_only = false;
        self.status = "Editing enabled".into();
        Ok(Task::none())
    }
    pub(super) fn load_task(&mut self, path: PathBuf, writable: bool, create: bool) -> Task<Msg> {
        #[cfg(feature = "database")]
        let reopen = !create
            && self.db.is_some()
            && path
                .canonicalize()
                .ok()
                .zip(self.path.as_ref().and_then(|p| p.canonicalize().ok()))
                .is_some_and(|(new, old)| new == old);
        #[cfg(feature = "database")]
        let prior = (reopen && self.read_only && writable)
            .then(|| (self.fingerprint, self.doc.graph().clone()));
        #[cfg(feature = "database")]
        if reopen && let Some(db) = self.db.take() {
            self.assistant.stop("Reopening the database");
            if let Err(e) = db.close() {
                self.db = Some(db);
                self.status = format!("Closing database failed: {e:#}");
                return Task::none();
            }
            self.stop();
            self.welcome = true;
            self.read_only = true;
        }
        self.busy = true;
        self.status = "Opening source…".into();
        Task::perform(
            async move {
                let loaded = Loaded::requested(&path, writable, create);
                #[cfg(feature = "database")]
                let loaded = loaded.and_then(|mut source| {
                    if let Some((identity, graph)) = prior
                        && identity.is_some()
                        && identity == source.fingerprint
                        && let Some(db) = &source.database
                    {
                        source.graph = db.refresh_projection(&graph, None)?;
                        source.keep_view = true;
                    }
                    Ok(source)
                });
                loaded.map(Arc::new).map_err(|e| format!("{e:#}"))
            },
            Msg::Loaded,
        )
    }
    pub(super) fn accept(&mut self, loaded: Loaded) -> Result<()> {
        #[cfg(feature = "database")]
        if loaded.keep_view {
            self.db = loaded.database;
            self.read_only = loaded.read_only;
            self.welcome = false;
            self.stale = false;
            if self.doc.graph() != &loaded.graph {
                let selection = self.selected.take();
                self.replace_projection(loaded.graph, self.scope)?;
                self.selected = selection.filter(|(edge, id)| {
                    if *edge {
                        self.visible.edges.iter().any(|e| &e.id == id)
                    } else {
                        self.visible.node(id).is_some()
                    }
                });
            }
            self.status = loaded.notice.unwrap_or_else(|| "Editing enabled".into());
            return Ok(());
        }
        self.reset(
            Document::new(loaded.graph)?,
            Some(loaded.path),
            loaded.format,
            loaded.fingerprint,
        )?;
        self.read_only = loaded.read_only;
        #[cfg(feature = "database")]
        {
            self.db = loaded.database;
            self.console = self.db.is_some();
        }
        if let Some(notice) = loaded.notice {
            self.status = notice;
        }
        if let Some((path, h, ws)) = loaded.workspace {
            self.source_id = ws.source.id;
            self.views = ws.views;
            if self.database() {
                self.pending=Some(("Rebind saved positions and pins to current native database IDs? Cancel to keep camera settings only.".into(),Pending::Rebind(self.views.clone())));
                for v in &mut self.views {
                    v.plan.positions.clear();
                    v.spatial.positions.clear();
                    v.plan.pins.clear();
                    v.spatial.pins.clear();
                    v.neighborhood = None;
                }
            }
            self.active = ws.active_view;
            self.history = ws.query_history;
            self.ws = Some((path, h));
            self.rebuild();
        }
        if let Some(p) = self
            .ws
            .as_ref()
            .map(|(p, _)| p.clone())
            .or_else(|| self.path.clone())
        {
            self.remember(&p);
        }
        Ok(())
    }
}
