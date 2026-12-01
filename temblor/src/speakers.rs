// SPDX-License-Identifier: GPL-2.0-or-later
use crate::content::Vfs;

#[derive(serde::Serialize)]
pub struct Speaker {
    pub file: String,
    pub origin: String,
    pub pos: [f32; 3],
    pub flags: i32,
}

pub fn map_speakers(packs: &Vfs, m: &crate::bsp::Map) -> Result<Vec<Speaker>, String> {
    let mut sources = Vec::new();
    for e in &m.entities {
        if e["classname"] != "target_speaker" {
            continue;
        }
        let Some(name) = e.get("noise") else { continue };
        if name.starts_with('*') {
            continue;
        }
        let key = crate::content::path(name)?;
        let stem = key.trim_end_matches(".wav").trim_end_matches(".ogg");
        let path = [key.clone(), format!("{stem}.wav"), format!("{stem}.ogg")]
            .into_iter()
            .find(|p| packs.origin(p).is_some())
            .ok_or_else(|| format!("Missing map sound {name}"))?;
        sources.push(Speaker {
            origin: packs.origin(&path).unwrap().to_owned(),
            file: path,
            pos: crate::bsp::origin(e).to_array(),
            flags: e
                .get("spawnflags")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
        });
    }
    Ok(sources)
}
