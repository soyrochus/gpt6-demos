use super::*;
#[derive(Clone)]
pub struct Loaded {
    graph: Graph,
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
                let mut db = Self::read(&loaded.path, false, false)?;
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
        Ok(loaded)
    }
}
impl App {
    pub(super) fn open(&mut self, path: &Path, writable: bool, create: bool) -> Result<()> {
        self.accept(Loaded::read(path, writable, create)?)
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
        #[cfg(not(feature = "database"))]
        let reopen = false;
        #[cfg(feature = "database")]
        if reopen && let Some(db) = self.db.take() {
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
                let loaded = Loaded::read(&path, writable, create).or_else(|e| {
                    if reopen && writable {
                        let mut db = Loaded::read(&path, false, false).context(format!(
                            "Writable reopen failed: {e:#}. Read-only reopen also failed"
                        ))?;
                        db.notice = Some(format!(
                            "Writable reopen failed: {e:#}. Database reopened read-only."
                        ));
                        Ok(db)
                    } else {
                        Err(e)
                    }
                });
                loaded.map(Arc::new).map_err(|e| format!("{e:#}"))
            },
            Msg::Loaded,
        )
    }
    pub(super) fn accept(&mut self, loaded: Loaded) -> Result<()> {
        self.reset(
            Document::new(loaded.graph)?,
            Some(loaded.path),
            loaded.format,
            loaded.fingerprint,
        )?;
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
