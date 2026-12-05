use super::*;
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    version: u8,
    light: bool,
    left: u16,
    right: u16,
    page_size: u16,
    recent: Vec<PathBuf>,
}
pub(super) fn location() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base =
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base.map(|p| p.join("constellation/preferences.json"))
}
impl App {
    pub fn load_preferences(&mut self) {
        let Some(path) = location() else { return };
        let load = || -> Result<Option<(Settings, Fingerprint)>> {
            if !path.try_exists()? {
                return Ok(None);
            }
            let file = fmt::read(&path)?;
            ensure!(file.len() <= 65536, "preferences exceed size limit");
            let s: Settings = serde_json::from_slice(&file)?;
            ensure!(s.version == 1, "unsupported preferences");
            Ok(Some((s, fmt::hash(&file))))
        };
        match load() {
            Ok(Some((s, h))) => {
                self.light = s.light;
                self.left_width = s.left.clamp(150, 340);
                self.right_width = s.right.clamp(150, 340);
                self.page_size = s.page_size.clamp(25, 500);
                self.recent = s.recent.into_iter().take(10).collect();
                self.pref_hash = Some(h);
            }
            Ok(None) => {}
            Err(e) => self.status = format!("Preferences could not be loaded: {e:#}"),
        }
        let current = self
            .ws
            .as_ref()
            .map(|(p, _)| p.clone())
            .or_else(|| self.path.clone());
        if let Some(p) = current {
            self.remember(&p);
        }
    }
    pub(super) fn save_preferences(&mut self) -> Result<()> {
        let path = location().context("configuration directory unavailable")?;
        std::fs::create_dir_all(path.parent().context("missing preferences directory")?)?;
        let s = Settings {
            version: 1,
            light: self.light,
            left: self.left_width,
            right: self.right_width,
            page_size: self.page_size,
            recent: self.recent.clone(),
        };
        self.pref_hash = Some(fmt::save(
            &path,
            &serde_json::to_vec_pretty(&s)?,
            self.pref_hash,
        )?);
        Ok(())
    }
    pub(super) fn remember(&mut self, path: &Path) {
        if let Ok(path) = path.canonicalize() {
            self.recent.retain(|p| p != &path);
            self.recent.insert(0, path);
            self.recent.truncate(10);
        }
    }
}
