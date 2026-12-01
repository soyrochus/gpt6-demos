// SPDX-License-Identifier: GPL-2.0-or-later
use axum::body::Bytes;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use temblor::{
    bsp::Map,
    content::Vfs,
    game::{Game, Mode},
    material::Palette,
    models::Actors,
};

#[derive(Deserialize)]
struct Entry {
    sha256: String,
    bytes: usize,
}
#[derive(Deserialize)]
struct Manifest {
    files: BTreeMap<String, Entry>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Selection {
    pub protocol: u32,
    pub map: String,
    pub model: String,
    pub arena_hash: String,
    pub model_hash: String,
}

pub struct Assets {
    pub files: BTreeMap<String, Bytes>,
    pub selection: Selection,
    pub title: String,
}

pub struct Config {
    pub bind: String,
    pub map: String,
    pub model: String,
    pub capacity: usize,
    pub release: PathBuf,
    pub arena: Option<PathBuf>,
}

pub const USAGE: &str = "temblor-server [--bind ADDRESS:PORT] [--map maps/NAME.bsp] [--model major] [--max-players 1..64] [--assets RELEASE_DIR] [--arena FILE.pk3]";
impl Config {
    pub fn parse(args: impl Iterator<Item = String>) -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut config = Self {
            bind: "127.0.0.1:3015".into(),
            map: "maps/oa_rpg3dm2.bsp".into(),
            model: "major".into(),
            capacity: 4,
            release: exe
                .parent()
                .ok_or("Missing executable directory")?
                .join("release"),
            arena: None,
        };
        let mut args = args;
        while let Some(key) = args.next() {
            let value = args
                .next()
                .ok_or_else(|| format!("Missing value for {key}"))?;
            match key.as_str() {
                "--bind" => config.bind = value,
                "--map" => config.map = value,
                "--model" => config.model = value,
                "--max-players" => {
                    config.capacity = value
                        .parse()
                        .ok()
                        .filter(|n| (1..=64).contains(n))
                        .ok_or("--max-players must be 1..64")?
                }
                "--assets" => config.release = PathBuf::from(value),
                "--arena" => config.arena = Some(PathBuf::from(value)),
                _ => return Err(format!("Unknown option {key}")),
            }
        }
        if config.model != "major" {
            return Err(format!("Unknown model {} (installed: major)", config.model));
        }
        Ok(config)
    }
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}
impl Assets {
    pub fn load(config: &Config) -> Result<(Self, Game), String> {
        let manifest: Manifest = serde_json::from_slice(&read(&config.release.join("build.json"))?)
            .map_err(|e| e.to_string())?;
        let mut files = BTreeMap::new();
        for (name, entry) in manifest.files {
            if Path::new(&name)
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
            {
                return Err(format!("Invalid release path {name}"));
            }
            let bytes = read(&config.release.join(&name))?;
            if bytes.len() != entry.bytes || hash(&bytes) != entry.sha256 {
                return Err(format!("Release asset mismatch: {name}"));
            }
            files.insert(name, Bytes::from(bytes));
        }
        for name in [
            "together.html",
            "together.js",
            "arena.css",
            "audio.js",
            "pkg/temblor.js",
            "pkg/temblor_bg.wasm",
            "arena.pk3",
            "actors.pk3",
            "notices.html",
        ] {
            if !files.contains_key(name) {
                return Err(format!("Required release asset missing: {name}"));
            }
        }
        if let Some(path) = &config.arena {
            files.insert("arena.pk3".into(), Bytes::from(read(path)?));
        }
        let mount = |name: &str| -> Result<Vfs, String> {
            let mut vfs = Vfs::default();
            vfs.mount(name, files[name].to_vec())?;
            Ok(vfs)
        };
        let mut arena = mount("arena.pk3")?;
        if !arena.maps().contains(&config.map.as_str()) {
            return Err(format!(
                "Map {} unavailable; installed maps: {}",
                config.map,
                arena.maps().join(", ")
            ));
        }
        let map = Map::parse(&arena.read(&config.map)?)?;
        for speaker in temblor::speakers::map_speakers(&arena, &map)? {
            arena.read(&speaker.file)?;
        }
        let mut palette = Palette::load(&map, &mut arena)?;
        Actors::unarmed(&mut mount("actors.pk3")?, &mut palette)?;
        let mut world = Game::with_mode(&map, 1, Mode::Wander)?;
        world.actors.clear();
        let selection = Selection {
            protocol: 1,
            map: config.map.clone(),
            model: config.model.clone(),
            arena_hash: hash(&files["arena.pk3"]),
            model_hash: hash(&files["actors.pk3"]),
        };
        let title = map
            .entities
            .iter()
            .find(|e| e["classname"] == "worldspawn")
            .and_then(|e| e.get("message"))
            .filter(|v| !v.is_empty())
            .unwrap_or(&config.map)
            .to_string();
        Ok((
            Self {
                files,
                selection,
                title,
            },
            world,
        ))
    }
}
