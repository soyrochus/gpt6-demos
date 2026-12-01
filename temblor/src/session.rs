// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{
    bsp::Map,
    content::Vfs,
    game::{Game, Mode},
    material::Palette,
    renderer::{Renderer, Scene},
};
use serde_json::Value;

pub struct Session {
    pub scene: Scene,
    pub game: Game,
    pub info: Value,
}
impl Session {
    /// Load a duel with the supplied character and weapon pack.
    pub fn load(
        gpu: &Renderer,
        packs: &mut Vfs,
        actors: &mut Vfs,
        name: &str,
        seed: u32,
    ) -> Result<Self, String> {
        Self::create(gpu, packs, name, seed, Mode::Duel, Some(actors))
    }

    pub fn wander(gpu: &Renderer, packs: &mut Vfs, name: &str, seed: u32) -> Result<Self, String> {
        Self::create(gpu, packs, name, seed, Mode::Wander, None)
    }

    pub fn together(
        gpu: &Renderer,
        packs: &mut Vfs,
        actors: &mut Vfs,
        name: &str,
    ) -> Result<Self, String> {
        let mut session = Self::create(gpu, packs, name, 1, Mode::Wander, Some(actors))?;
        session.game.external_movers = true;
        Ok(session)
    }

    pub fn duel_together(
        gpu: &Renderer,
        packs: &mut Vfs,
        actors: &mut Vfs,
        name: &str,
    ) -> Result<Self, String> {
        let mut s = Self::create(gpu, packs, name, 1, Mode::DuelTogether, Some(actors))?;
        s.game.external_movers = true;
        Ok(s)
    }
    fn create(
        gpu: &Renderer,
        packs: &mut Vfs,
        name: &str,
        seed: u32,
        mode: Mode,
        actors: Option<&mut Vfs>,
    ) -> Result<Self, String> {
        let m = Map::parse(&packs.read(name)?)?;
        let mut palette = Palette::load(&m, packs)?;
        let mut game = Game::with_mode(&m, seed, mode)?;
        let aas = name.trim_end_matches(".bsp").to_owned() + ".aas";
        if mode == Mode::Duel && packs.origin(&aas).is_some() {
            game.areas = Some(crate::aas::Areas::parse(&packs.read(&aas)?)?);
        }
        let assets = actors
            .map(|pack| match mode {
                Mode::Duel | Mode::DuelTogether => crate::models::Actors::load(pack, &mut palette),
                Mode::Wander => crate::models::Actors::unarmed(pack, &mut palette),
            })
            .transpose()?;
        let scene = gpu.upload(&m, &palette, assets)?;
        let mut info = crate::inventory::report(&m, &palette, packs, name);
        info["textureSizes"] = palette
            .layers
            .iter()
            .map(|l| (l.name.clone(), serde_json::json!(l.image.dimensions())))
            .collect::<serde_json::Map<String, _>>()
            .into();
        info["nodes"] = game.nav.points.len().into();
        Ok(Self { scene, game, info })
    }
}

pub use crate::speakers::Speaker;
pub fn speakers(packs: &mut Vfs, map: &str) -> Result<Vec<Speaker>, String> {
    let m = Map::parse(&packs.read(map)?)?;
    crate::speakers::map_speakers(packs, &m)
}
