use anyhow::{Result, bail};
use serde::Deserialize;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const KEY: &str = "OPENAI_API_KEY";
const MODEL: &str = "OPENAI_MODEL";
pub const DEFAULT_MODEL: &str = "gpt-6-luna";

#[derive(Default, Deserialize)]
struct Values {
    #[serde(rename = "OPENAI_API_KEY")]
    key: Option<String>,
    #[serde(rename = "OPENAI_MODEL")]
    model: Option<String>,
}

pub struct Settings {
    pub key: Option<String>,
    pub model: String,
}

impl Values {
    fn normalized(mut self) -> Self {
        fn trimmed(value: Option<String>) -> Option<String> {
            value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
        }
        self.key = trimmed(self.key).filter(|s| {
            s != "example-only-replace-with-your-openai-api-key" && s != "replace-with-your-own-key"
        });
        self.model = trimmed(self.model);
        self
    }
    fn fill(self, lower: Self) -> Self {
        Self {
            key: self.key.or(lower.key),
            model: self.model.or(lower.model),
        }
    }
    fn complete(&self) -> bool {
        self.key.is_some() && self.model.is_some()
    }
    fn settings(self) -> Settings {
        Settings {
            key: self.key,
            model: self.model.unwrap_or_else(|| DEFAULT_MODEL.into()),
        }
    }
}

impl Settings {
    pub fn load() -> Result<Self> {
        let cwd = env::current_dir().ok();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2);
        let project = cwd
            .filter(|p| Some(p.as_path()) == root)
            .map(|p| p.join(".env"));
        let user = super::super::preferences::location().map(|p| p.with_file_name("ai.json"));
        Self::from_files(
            Values {
                key: env::var(KEY).ok(),
                model: env::var(MODEL).ok(),
            },
            project,
            user,
        )
    }

    fn from_files(env: Values, project: Option<PathBuf>, user: Option<PathBuf>) -> Result<Self> {
        let env = env.normalized();
        if env.complete() {
            return Ok(env.settings());
        }
        let mut dotenv = Values::default();
        if let Some(path) = project
            && let Some(file) = optional_file(&path)?
        {
            for entry in dotenvy::from_read_iter(file) {
                let (key, value) =
                    entry.map_err(|_| anyhow::anyhow!("Invalid syntax in the project .env"))?;
                match key.as_str() {
                    KEY => dotenv.key = Some(value),
                    MODEL => dotenv.model = Some(value),
                    _ => {}
                }
            }
        }
        let preferred = env.fill(dotenv.normalized());
        if preferred.complete() {
            return Ok(preferred.settings());
        }
        let user: Values = match user {
            Some(path) => optional_file(&path)?
                .map(serde_json::from_reader)
                .transpose()
                .map_err(|_| anyhow::anyhow!("Invalid configuration in ai.json"))?
                .unwrap_or_default(),
            None => Values::default(),
        };
        Ok(preferred.fill(user.normalized()).settings())
    }
}

fn optional_file(path: &Path) -> Result<Option<fs::File>> {
    match fs::File::open(path) {
        Ok(file) => Ok(Some(file)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => bail!(
            "Cannot read {}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_precedence_and_blank_values() {
        let dir = tempfile::tempdir().unwrap();
        let dotenv = dir.path().join(".env");
        let config = dir.path().join("ai.json");
        fs::write(
            &config,
            r#"{"OPENAI_API_KEY":"user-key","OPENAI_MODEL":"user-model"}"#,
        )
        .unwrap();
        fs::write(
            &dotenv,
            "OPENAI_API_KEY=' project-key '\nOPENAI_MODEL=project-model\n",
        )
        .unwrap();
        let load = |k: &str, m: &str| {
            Settings::from_files(
                Values {
                    key: Some(k.into()),
                    model: Some(m.into()),
                },
                Some(dotenv.clone()),
                Some(config.clone()),
            )
            .unwrap()
        };
        for (key, model, want_key, want_model) in [
            (" env-key ", "env-model", "env-key", "env-model"),
            ("env-key", " ", "env-key", "project-model"),
            (" ", "env-model", "project-key", "env-model"),
        ] {
            let settings = load(key, model);
            assert_eq!(settings.key.as_deref(), Some(want_key));
            assert_eq!(settings.model, want_model);
        }
        fs::write(&dotenv, "OPENAI_API_KEY='  '\nOPENAI_MODEL=\n").unwrap();
        let settings = load("", "");
        assert_eq!(settings.key.as_deref(), Some("user-key"));
        assert_eq!(settings.model, "user-model");
        fs::remove_file(config.clone()).unwrap();
        let settings = load("", "");
        assert!(settings.key.is_none());
        assert_eq!(settings.model, "gpt-6-luna");
    }
}
