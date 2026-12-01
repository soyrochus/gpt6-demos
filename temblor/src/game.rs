// SPDX-License-Identifier: GPL-2.0-or-later
//! Local FFA, using id's base-game item and weapon tables.
use crate::{
    bot::{choose_weapon, pickup_goal, Skill, Tracking},
    bsp::{origin, Brush, Map},
    collision::{box_brush, clip, Hit, Space, World, HULL, PLAYER, SHOT},
    movement::{direction, Body, Cmd, DT},
    nav::Nav,
};
use glam::Vec3;
use serde_json::{json, Value};
pub const NAMES: [&str; 10] = [
    "",
    "Gauntlet",
    "Machinegun",
    "Shotgun",
    "Grenade launcher",
    "Rocket launcher",
    "Lightning gun",
    "Railgun",
    "Plasma gun",
    "BFG",
];
pub const WEAPONS: [&str; 10] = [
    "",
    "gauntlet",
    "machinegun",
    "shotgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
    "railgun",
    "plasmagun",
    "bfg",
];
const AMMO: [&str; 10] = [
    "",
    "",
    "bullets",
    "shells",
    "grenades",
    "rockets",
    "lightning",
    "slugs",
    "cells",
    "bfg",
];
const SUPPLY: [i32; 10] = [0, 0, 40, 10, 5, 5, 60, 10, 30, 15];
const PACK: [i32; 10] = [0, 0, 50, 10, 5, 5, 60, 10, 30, 15];
const INTERVAL: [u32; 10] = [0, 400, 100, 1000, 800, 800, 50, 1500, 100, 200];
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Actor {
    pub cut: u32,
    pub waiting: bool,
    pub body: Body,
    pub previous: Vec3,
    pub hp: i32,
    pub armor: i32,
    pub ammo: [i32; 10],
    pub owned: [bool; 10],
    pub gun: usize,
    pub score: i32,
    pub ready: u32,
    pub respawn: u32,
    pub shot: u32,
    pub shot_gun: usize,
    pub spawned: u32,
    pub pain: u32,
    pub pad: u32,
}
impl Actor {
    fn spawn(pos: Vec3, yaw: f32, score: i32) -> Self {
        let mut actor = Self::walker(pos, yaw);
        actor.score = score;
        actor.gun = 2;
        actor.owned[1] = true;
        actor.owned[2] = true;
        actor.ammo[2] = 100;
        actor
    }
    pub(crate) fn walker(pos: Vec3, yaw: f32) -> Self {
        Self {
            cut: 0,
            waiting: false,
            body: Body::new(pos, yaw),
            previous: pos,
            hp: 125,
            armor: 0,
            ammo: [0; 10],
            owned: [false; 10],
            gun: 0,
            score: 0,
            ready: 0,
            respawn: 0,
            shot: 0,
            shot_gun: 0,
            spawned: 0,
            pain: 0,
            pad: 0,
        }
    }
}
pub struct Item {
    pub class: String,
    pub pos: Vec3,
    pub next: u32,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Missile {
    pub pos: Vec3,
    pub vel: Vec3,
    #[serde(skip)]
    pub owner: usize,
    pub gun: usize,
    pub end: u32,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Effect {
    #[serde(skip)]
    pub owner: usize,
    pub a: Vec3,
    pub b: Vec3,
    pub end: u32,
    pub gun: usize,
}
#[derive(Clone)]
struct Trigger {
    brushes: Vec<Brush>,
    target: Vec3,
    kind: String,
    damage: i32,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Mode {
    #[default]
    Duel,
    Wander,
    DuelTogether,
}

pub struct Game {
    pub(crate) external_movers: bool,
    pub(crate) walker_cut: u32,
    pub mode: Mode,
    pub online: crate::duel::Prediction,
    pub world: World,
    pub nav: Nav,
    pub areas: Option<crate::aas::Areas>,
    last_plan_pos: Vec3,
    stuck: u32,
    recovery: Vec3,
    recover_until: u32,
    pub actors: Vec<Actor>,
    pub items: Vec<Item>,
    pub missiles: Vec<Missile>,
    pub effects: Vec<Effect>,
    pub time: u32,
    pub winner: Option<usize>,
    pub events: Vec<Value>,
    spawns: Vec<(Vec3, f32)>,
    triggers: Vec<Trigger>,
    rng: u32,
    seed: u32,
    bot_level: u8,
    tracking: Tracking,
    route: Vec<Vec3>,
    plan_at: u32,
    seen: u32,
    goal_item: Option<usize>,
    dead_z: f32,
    pub movers: Vec<Brush>,
    moving: Vec<crate::mover::Mover>,
    fixed: Vec<Brush>,
    pub offsets: Vec<[f32; 4]>,
}
fn clear_spawn(space: &Space<'_>, pos: Vec3) -> bool {
    let center = pos + Vec3::Z * 4.;
    !space.trace(center, center, HULL).inside
}

pub(crate) fn weapon(s: &str) -> Option<usize> {
    WEAPONS
        .iter()
        .position(|w| Some(*w) == s.strip_prefix("weapon_"))
}
impl Game {
    pub fn new(map: &Map, seed: u32) -> Result<Self, String> {
        Self::with_mode(map, seed, Mode::Duel)
    }
    pub fn with_mode(map: &Map, seed: u32, mode: Mode) -> Result<Self, String> {
        let world = World::from_map(map);
        let nav = match mode {
            Mode::Duel => Nav::generate(map, &world)?,
            Mode::Wander | Mode::DuelTogether => Nav::default(),
        };
        let mut spawns = Vec::new();
        let mut items = Vec::new();
        let mut triggers = Vec::new();
        let mut movers = Vec::new();
        let mut moving = Vec::new();
        for e in &map.entities {
            let c = &e["classname"];
            if e.get("notfree").is_some_and(|x| x == "1") {
                continue;
            }
            let pos = origin(e);
            if c == "info_player_deathmatch" || c == "info_player_start" {
                if let Some(p) = world.floor(pos + Vec3::Z * 12., 2048.) {
                    spawns.push((
                        p,
                        e.get("angle")
                            .and_then(|s| s.parse::<f32>().ok())
                            .unwrap_or(0.)
                            .to_radians(),
                    ))
                }
            }
            if mode != Mode::Wander
                && (weapon(c).is_some() || c.starts_with("ammo_") || c.starts_with("item_"))
            {
                let hit = world.trace(
                    pos + Vec3::Z,
                    pos - Vec3::Z * 1024.,
                    Vec3::splat(8.),
                    PLAYER,
                );
                let z = if hit.inside || hit.fraction >= 1. {
                    pos.z
                } else {
                    pos.z + 1. - 1025. * hit.fraction
                };
                items.push(Item {
                    class: c.clone(),
                    pos: Vec3::new(pos.x, pos.y, z + 8.),
                    next: 0,
                })
            }
            if let Some(i) = e
                .get("model")
                .and_then(|s| s.strip_prefix('*'))
                .and_then(|s| s.parse::<usize>().ok())
            {
                let brushes = map.brushes[map.models[i].brushes.clone()].to_vec();
                if c.starts_with("trigger_") {
                    if mode == Mode::Wander
                        && !matches!(c.as_str(), "trigger_push" | "trigger_teleport")
                    {
                        continue;
                    }
                    let dest = map
                        .entities
                        .iter()
                        .find(|t| {
                            e.get("target").is_some() && t.get("targetname") == e.get("target")
                        })
                        .map(origin)
                        .unwrap_or(pos);
                    triggers.push(Trigger {
                        brushes,
                        target: dest,
                        kind: c.clone(),
                        damage: e.get("dmg").and_then(|x| x.parse().ok()).unwrap_or(5),
                    })
                } else if matches!(c.as_str(), "func_door" | "func_plat") {
                    moving.push(crate::mover::Mover::new(i, &map.models[i], e, brushes))
                } else if c.starts_with("func_") {
                    movers.extend(brushes)
                }
            }
        }
        if mode == Mode::Duel && spawns.len() < 2 {
            return Err("Map needs at least two clear deathmatch spawns".into());
        }
        let mut g = Self {
            external_movers: false,
            walker_cut: 0,
            world,
            nav,
            areas: None,
            last_plan_pos: Vec3::ZERO,
            stuck: 0,
            recovery: Vec3::ZERO,
            recover_until: 0,
            mode,
            online: Default::default(),
            actors: Vec::new(),
            items,
            missiles: vec![],
            effects: vec![],
            time: 0,
            winner: None,
            events: vec![],
            spawns,
            triggers,
            rng: seed,
            seed,
            bot_level: 3,
            tracking: Tracking::default(),
            route: vec![],
            plan_at: 0,
            seen: 0,
            goal_item: None,
            dead_z: map.models[0].min.z - 128.,
            fixed: movers.clone(),
            movers,
            moving,
            offsets: vec![[0.; 4]; map.models.len()],
        };
        if mode != Mode::Duel {
            g.sync_movers();
            let space = Space {
                world: &g.world,
                movers: &g.movers,
                other: &[],
            };
            g.spawns.retain(|(pos, _)| clear_spawn(&space, *pos));
            if g.spawns.is_empty() {
                return Err("Arena needs one clear player spawn".into());
            }
        }
        g.reset();
        Ok(g)
    }
    fn random(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / 16777216.
    }
    /// Apply one 8 ms input sample from either host. Mouse motion is relative.
    pub fn input(&mut self, forward: f32, side: f32, dx: f32, dy: f32, buttons: u8, weapon: usize) {
        let b = self.actors[0].body;
        self.tick(Cmd {
            forward,
            side,
            yaw: b.yaw + dx,
            pitch: b.pitch + dy,
            jump: buttons & 1 != 0,
            crouch: buttons & 2 != 0,
            fire: buttons & 4 != 0,
            weapon,
        })
    }

    pub fn release_controls(&mut self) {
        let player = &mut self.actors[0];
        if player.body.grounded && player.hp > 0 {
            player.body.vel.x = 0.;
            player.body.vel.y = 0.;
            player.previous = player.body.pos;
        }
        player.body.held_jump = false;
    }
    pub fn set_bot_level(&mut self, level: u8) {
        let level = level.min(5);
        if self.bot_level != level {
            self.bot_level = level;
            self.seen = 0;
            self.tracking = Tracking::default();
            self.plan_at = 0;
            self.route.clear();
            self.goal_item = None;
            self.recover_until = 0;
            self.stuck = 0;
        }
    }
    pub fn reset(&mut self) {
        self.tracking = Tracking::default();
        self.time = 0;
        self.reset_movers();
        self.rng = self.seed.max(1);
        self.winner = None;
        self.missiles.clear();
        self.effects.clear();
        self.events.clear();
        self.route.clear();
        self.plan_at = 0;
        self.seen = 0;
        self.goal_item = None;
        self.stuck = 0;
        self.recover_until = 0;
        self.last_plan_pos = Vec3::ZERO;
        for i in &mut self.items {
            i.next = 0
        }
        let n = self.spawns.len();
        self.actors.clear();
        let a = (self.random() * n as f32) as usize;
        if self.mode != Mode::Duel {
            let (p, yaw) = self.spawns[a];
            self.actors.push(Actor::walker(p, yaw));
            return;
        }
        let b = (a + 1 + (self.random() * (n - 1) as f32) as usize) % n;
        for (i, s) in [a, b].into_iter().enumerate() {
            let (p, y) = self.spawns[s];
            self.actors.push(Actor::spawn(p, y, 0));
            self.event("respawn", i, p, "")
        }
    }
    fn event(&mut self, k: &str, i: usize, p: Vec3, label: &str) {
        self.events
            .push(json!({"ms":self.time,"kind":k,"actor":i,"pos":p.to_array(),"detail":label}));
    }
    fn respawn(&mut self, i: usize) {
        let other = self.actors[1 - i].body.pos;
        let mut choices = self.spawns.clone();
        choices.sort_by(|a, b| {
            b.0.distance_squared(other)
                .total_cmp(&a.0.distance_squared(other))
        });
        let ix = (self.random() * (choices.len() / 2).max(1) as f32) as usize;
        let (p, y) = choices[ix];
        self.actors[i] = Actor::spawn(p, y, self.actors[i].score);
        self.actors[i].spawned = self.time;
        self.tracking = Tracking::default();
        if i == 1 {
            self.route.clear();
            self.plan_at = 0;
            self.seen = 0
        }
        self.event("respawn", i, p, "")
    }
    pub fn sight(&self, p: Vec3, q: Vec3) -> bool {
        let mut hit = self.world.trace(p, q, Vec3::ZERO, SHOT);
        for b in &self.movers {
            clip(b, p, q, Vec3::ZERO, &mut hit)
        }
        hit.fraction == 1.
    }
    fn bot(&mut self) -> Cmd {
        let bot = &self.actors[1];
        let b = bot.body;
        let human = &self.actors[0];
        let level = self.bot_level;
        let skill = Skill::for_level(level);
        let live = human.hp > 0;
        let delta = human.body.eye() - b.eye();
        let dist = delta.length();
        let visible = live && self.sight(b.eye(), human.body.eye());
        let known_range = if level >= 4 && !visible {
            self.tracking
                .last_eye
                .map_or(600., |eye| eye.distance(b.eye()))
        } else {
            dist
        };
        let best = choose_weapon(bot, known_range, level);
        let mut target_delta = delta;
        if skill.sample_ms != 0 {
            if visible {
                self.tracking
                    .observe(self.time, human.body.eye(), skill.sample_ms);
                target_delta = self.tracking.aim(b.eye(), best, level, self.time);
            } else {
                self.tracking.lose_sight();
            }
        }
        const PATROL_MS: u32 = 14_000;
        let since_contact = self.time - self.tracking.last_seen_ms;
        let dest = if level >= 4 && !visible {
            // Search the last sighting briefly, then sweep known arena starts.
            let patrol =
                (self.time / PATROL_MS).wrapping_add(self.seed) as usize % self.spawns.len();
            self.tracking
                .last_eye
                .filter(|_| since_contact < 3600)
                .map(|eye| eye - Vec3::Z * 26.)
                .unwrap_or(self.spawns[patrol].0)
        } else {
            human.body.pos
        };
        if !visible {
            self.seen = 0
        } else if self.seen == 0 {
            self.seen = self.time
        }
        if self.time >= self.plan_at {
            self.plan_at = self.time + skill.plan_ms;
            if b.pos.distance(self.last_plan_pos) < 24. && !visible {
                self.stuck += 1
            } else {
                self.stuck = 0
            }
            self.last_plan_pos = b.pos;
            if self.stuck >= 2 && !self.nav.points.is_empty() {
                let k = (self.rng as usize ^ (self.time as usize).wrapping_mul(17))
                    % self.nav.points.len();
                self.recovery = self.nav.points[k];
                self.recover_until = self.time + 2800;
                self.stuck = 0;
            }
            self.goal_item = if level >= 4 {
                // Commit to the search long enough to leave a repeating pickup circuit.
                if !visible && since_contact > 3600 && self.time % PATROL_MS > 3000 {
                    None
                } else {
                    pickup_goal(bot, &self.items, self.time, visible, level)
                }
            } else {
                let need = self
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, i)| {
                        i.next <= self.time
                            && ((weapon(&i.class).is_some_and(|w| !bot.owned[w]))
                                || (bot.hp < 90 && i.class.starts_with("item_health"))
                                || (bot.armor < 40 && i.class.starts_with("item_armor")))
                    })
                    .min_by(|(_, a), (_, c)| {
                        a.pos
                            .distance_squared(b.pos)
                            .total_cmp(&c.pos.distance_squared(b.pos))
                    });
                need.filter(|(_, it)| it.pos.distance(b.pos) < if visible { 210. } else { 560. })
                    .map(|(i, _)| i)
            };
            let mut firing = dest;
            if !visible && self.goal_item.is_none() {
                let mut choices: Vec<_> = self
                    .nav
                    .points
                    .iter()
                    .filter(|p| p.distance_squared(dest) < 720. * 720.)
                    .collect();
                choices.sort_by(|p, q| {
                    p.distance_squared(b.pos)
                        .total_cmp(&q.distance_squared(b.pos))
                });
                if let Some(p) = choices.into_iter().find(|p| {
                    self.sight(
                        **p + Vec3::Z * 26.,
                        if level >= 4 {
                            dest + Vec3::Z * 26.
                        } else {
                            human.body.eye()
                        },
                    )
                }) {
                    firing = *p
                }
            }
            let goal = if self.time < self.recover_until {
                self.recovery
            } else {
                self.goal_item.map(|i| self.items[i].pos).unwrap_or(firing)
            };
            if self.stuck > 0 || self.route.last().is_none_or(|p| p.distance(goal) > 64.) {
                self.route = self
                    .areas
                    .as_ref()
                    .and_then(|a| a.path(b.pos, goal))
                    .unwrap_or_else(|| self.nav.path(b.pos, goal, &self.world))
            }
        }
        while self.route.first().is_some_and(|p| {
            (p.truncate() - b.pos.truncate()).length() < 22. && (p.z - b.pos.z).abs() < 55.
        }) {
            self.route.remove(0);
        }
        let fallback = if level >= 4 {
            self.goal_item.map(|i| self.items[i].pos).unwrap_or(dest)
        } else {
            dest
        };
        let next = self.route.first().copied().unwrap_or(fallback);
        let close_for_gauntlet = level >= 4 && best == 1 && visible && self.goal_item.is_none();
        let travel = if close_for_gauntlet { dest } else { next } - b.pos;
        let t = self.time as f32 * 0.001;
        let strafing = visible && dist < 560. && self.goal_item.is_none() && !close_for_gauntlet;
        let target = if visible { target_delta } else { travel };
        let aim = target.y.atan2(target.x)
            + if visible {
                skill.sway * (t * 2.7).sin()
            } else {
                0.
            };
        let yaw = b.yaw + angle(aim - b.yaw).clamp(-skill.turn, skill.turn);
        let tilt = if visible {
            target_delta.z.atan2(target_delta.truncate().length())
                + skill.pitch_sway * (t * 3.1).sin()
        } else {
            0.
        };
        let pitch = b.pitch + (tilt - b.pitch).clamp(-skill.pitch_step, skill.pitch_step);
        let front = direction(yaw, 0.);
        let right = front.cross(Vec3::Z);
        let walk = if strafing {
            let dodge = if level >= 4 {
                (t * 2.6 + (t * 1.45 + self.seed as f32).sin() * 1.8).sin()
            } else {
                (t * 1.9).sin()
            };
            right * dodge * if level >= 4 { 1.0 } else { 0.7 }
                + front
                    * if dist > 380. {
                        0.4
                    } else if dist < 125. {
                        -0.6
                    } else {
                        0.
                    }
        } else {
            travel.truncate().extend(0.).normalize_or_zero()
        };
        let burst_time = if level == 3 {
            t
        } else {
            (self.time - self.seen).saturating_sub(skill.reaction_ms) as f32 * 0.001
        };
        Cmd {
            yaw,
            pitch,
            forward: walk.dot(front),
            side: walk.dot(right),
            jump: !strafing
                && travel.z > 14.
                && ((b.grounded && !b.held_jump)
                    || self.world.trace(b.pos, b.pos, Vec3::ZERO, 32).inside),
            fire: level != 0
                && visible
                && self.time - self.seen > skill.reaction_ms
                && angle(aim - yaw).abs() < 0.15
                && burst_time % skill.cycle < skill.burst,
            weapon: best,
            ..Cmd::default()
        }
    }
    fn reset_movers(&mut self) {
        for m in &mut self.moving {
            m.frac = 0.;
            m.wait_until = 0;
        }
        self.sync_movers();
    }
    fn recover_walker(&mut self) {
        let spawn = self.clear_walker_spawn(0);
        let (pos, yaw) = match spawn {
            Some(spawn) => spawn,
            // Hold at the recovery boundary until a shared spawn clears.
            None if self.external_movers => {
                let body = &mut self.actors[0].body;
                body.pos.z = self.dead_z - 1.;
                body.vel = Vec3::ZERO;
                return;
            }
            None => {
                self.reset_movers();
                self.spawns[0]
            }
        };
        self.actors[0] = Actor::walker(pos, yaw);
        self.walker_cut = self.walker_cut.wrapping_add(1);
    }
    fn sync_movers(&mut self) {
        if self.moving.is_empty() {
            return;
        }
        self.movers.clone_from(&self.fixed);
        for m in &self.moving {
            m.append(&mut self.movers);
            self.offsets[m.model] = m.offset().extend(0.).to_array()
        }
    }
    pub fn clear_walker_spawn(&self, ordinal: usize) -> Option<(Vec3, f32)> {
        let space = Space {
            world: &self.world,
            movers: &self.movers,
            other: &[],
        };
        (0..self.spawns.len())
            .map(|i| self.spawns[(ordinal % self.spawns.len() + i) % self.spawns.len()])
            .find(|(pos, _)| clear_spawn(&space, *pos))
    }

    pub fn advance_shared_movers(&mut self, time: u64, positions: &[Vec3]) {
        let mut changed = false;
        for mover in &mut self.moving {
            changed |= mover.advance(time, positions.iter().copied()) != Vec3::ZERO;
        }
        if changed {
            self.sync_movers();
        }
    }

    pub fn spawn_walker(&mut self, pose: &crate::walker::Pose) {
        let local = &mut self.actors[0];
        local.body = pose.body();
        local.previous = local.body.pos;
        self.walker_cut = pose.cut;
    }

    pub fn remote_walkers(&mut self, poses: impl IntoIterator<Item = crate::walker::Pose>) {
        if self.mode == Mode::DuelTogether {
            for (a, pose) in self.actors.iter_mut().skip(1).zip(poses) {
                a.body = pose.body();
                a.previous = a.body.pos;
            }
            return;
        }
        self.actors.truncate(1);
        for pose in poses {
            let body = pose.body();
            let mut actor = Actor::walker(body.pos, body.yaw);
            actor.body = body;
            self.actors.push(actor);
        }
    }

    pub fn walker_pose(&self) -> crate::walker::Pose {
        let body = &self.actors[0].body;
        let mut pose = crate::walker::Pose::from_body(body, self.walker_cut);
        if body.grounded {
            pose.support = self
                .moving
                .iter()
                .enumerate()
                .find(|(_, mover)| mover.ride(body.pos, mover.offset()))
                .map(|(index, mover)| (index, mover.frac));
        }
        pose
    }

    /// Align a delayed rider report with the mover at the snapshot's tick.
    pub fn walker_position(&self, pose: &crate::walker::Pose) -> Vec3 {
        let pos = Vec3::from(pose.pos);
        if let Some((index, fraction)) = pose.support {
            if let Some(mover) = self.moving.get(index) {
                let previous = mover.start + mover.travel * fraction;
                if pose.grounded && mover.ride(pos, previous) {
                    return pos + (mover.offset() - previous);
                }
            }
        }
        pos
    }

    pub fn mover_fractions(&self) -> Vec<f32> {
        self.moving.iter().map(|m| m.frac).collect()
    }

    /// Install absolute server transforms. A rider receives only the delta
    /// since the last installed transform, also when the menu is open.
    pub fn apply_shared_movers(&mut self, fractions: &[f32], carry: bool) -> Result<(), String> {
        if fractions.len() != self.moving.len()
            || !fractions.iter().all(|v| (0.0..=1.0).contains(v))
        {
            return Err("Incompatible mover snapshot".into());
        }
        let walker = &mut self.actors[0];
        let mut carried = false;
        let mut changed = false;
        for (m, &frac) in self.moving.iter_mut().zip(fractions) {
            if frac == m.frac {
                continue;
            }
            let old = m.offset();
            m.frac = frac;
            changed = true;
            if carry && !carried && m.ride(walker.body.pos, old) {
                let delta = m.offset() - old;
                walker.body.pos += delta;
                walker.previous += delta;
                carried = true;
            }
        }
        if changed {
            self.sync_movers();
        }
        Ok(())
    }

    fn move_platforms(&mut self) {
        if self.moving.is_empty() {
            return;
        }
        let points: Vec<_> = self
            .actors
            .iter()
            .filter(|a| a.hp > 0)
            .map(|a| a.body.pos)
            .collect();
        let mut changed = false;
        for m in &mut self.moving {
            let old = m.offset();
            let d = m.advance(u64::from(self.time), points.iter().copied());
            if d != Vec3::ZERO {
                changed = true;
                for a in &mut self.actors {
                    if m.ride(a.body.pos, old) {
                        a.body.pos += d
                    }
                }
            }
        }
        if changed {
            self.sync_movers()
        }
    }
    pub fn tick(&mut self, input: Cmd) {
        if self.mode == Mode::DuelTogether {
            self.predict_input(input);
            return;
        }
        if self.winner.is_some() {
            return;
        }
        self.time += 8;
        if !self.external_movers {
            self.move_platforms();
        }
        if self.mode == Mode::Wander {
            self.move_actor(0, input, &[]);
            if self.actors[0].body.pos.z < self.dead_z {
                self.recover_walker();
            } else {
                self.touch_triggers(0);
            }
            return;
        }
        let bot = self.bot();
        self.combat_step(&[input, bot]);
    }
    pub fn server_step(&mut self, commands: &[Cmd]) {
        if self.winner.is_some() {
            return;
        }
        self.time += 8;
        self.move_platforms();
        self.combat_step(commands);
    }
    fn combat_step(&mut self, commands: &[Cmd]) {
        for (i, &c) in commands.iter().enumerate() {
            if self.actors[i].hp <= 0 {
                if self.time >= self.actors[i].respawn {
                    if self.mode == Mode::DuelTogether {
                        self.try_server_spawn(i);
                    } else {
                        self.respawn(i);
                    }
                }
                continue;
            }
            self.move_solid_actor(i, c);
            let a = &mut self.actors[i];
            if c.weapon > 0
                && c.weapon < 10
                && c.weapon != a.gun
                && a.owned[c.weapon]
                && a.ready <= self.time
            {
                a.gun = c.weapon;
                a.ready = self.time + 250;
            }
            self.environment(i);
            if self.winner.is_some() {
                return;
            }
            if self.actors[i].hp <= 0 {
                continue;
            }
            self.collect(i);
            if c.fire {
                self.shoot(i)
            }
            if self.winner.is_some() {
                return;
            }
            if self.time.is_multiple_of(1000) {
                let a = &mut self.actors[i];
                if a.hp > 100 {
                    a.hp -= 1
                }
                if a.armor > 100 {
                    a.armor -= 1
                }
            }
        }
        self.advance_missiles();
        self.effects.retain(|e| e.end > self.time)
    }
    pub(crate) fn move_solid_actor(&mut self, i: usize, c: Cmd) {
        let others: Vec<_> = self
            .actors
            .iter()
            .enumerate()
            .filter(|(j, a)| *j != i && a.hp > 0)
            .map(|(_, a)| {
                let (min, max) = a.body.bounds();
                box_brush(min, max, PLAYER)
            })
            .collect();
        self.move_actor(i, c, &others);
    }
    pub fn add_server_player(&mut self) {
        let (p, yaw) = self.spawns[0];
        let mut actor = Actor::walker(p, yaw);
        actor.waiting = true;
        actor.hp = 0;
        self.actors.push(actor);
        if self.winner.is_none() {
            self.try_server_spawn(self.actors.len() - 1);
        }
    }
    fn try_server_spawn(&mut self, index: usize) {
        let space = Space {
            world: &self.world,
            movers: &self.movers,
            other: &[],
        };
        let spawn = (0..self.spawns.len())
            .map(|n| self.spawns[(n + index) % self.spawns.len()])
            .find(|(p, _)| {
                clear_spawn(&space, *p)
                    && self.actors.iter().all(|a| {
                        let d = (a.body.pos - *p).abs();
                        a.hp <= 0 || d.x >= 30. || d.y >= 30. || d.z >= 56.
                    })
            });
        if let Some((p, yaw)) = spawn {
            let previous = &self.actors[index];
            let mut actor = Actor::spawn(p, yaw, previous.score);
            actor.cut = previous.cut.wrapping_add(1);
            actor.spawned = self.time;
            self.actors[index] = actor;
            self.event("respawn", index, p, "");
        } else {
            self.actors[index].waiting = true;
        }
    }
    pub fn remove_server_player(&mut self, index: usize) {
        self.actors.remove(index);
        self.missiles.retain_mut(|m| {
            if m.owner == index {
                return false;
            }
            if m.owner > index {
                m.owner -= 1;
            }
            true
        });
        self.effects.retain_mut(|e| {
            if e.owner == index {
                return false;
            }
            if e.owner > index {
                e.owner -= 1;
            }
            true
        });
    }
    fn move_actor(&mut self, i: usize, c: Cmd, other: &[Brush]) {
        let space = Space {
            world: &self.world,
            movers: &self.movers,
            other,
        };
        let a = &mut self.actors[i];
        a.previous = a.body.pos;
        let liquid = self
            .world
            .trace(a.body.pos, a.body.pos, Vec3::ZERO, 32)
            .inside;
        a.body.step(c, &space, liquid);
    }
    fn environment(&mut self, i: usize) {
        let p = self.actors[i].body.pos;
        if p.z < self.dead_z {
            self.hurt(i, i, 10000, Vec3::ZERO);
            return;
        }
        if self.time.is_multiple_of(304) && self.world.trace(p, p, Vec3::ZERO, 8 | 16).inside {
            self.hurt(i, i, 30, Vec3::ZERO)
        }
        self.touch_triggers(i);
    }
    fn touch_triggers(&mut self, i: usize) {
        let p = self.actors[i].body.pos;
        if self.time < self.actors[i].pad {
            return;
        }
        for trigger in &self.triggers {
            if !trigger.brushes.iter().any(|b| {
                let mut h = Hit::default();
                clip(b, p, p, Vec3::new(15., 15., 24.), &mut h);
                h.inside
            }) {
                continue;
            }
            let a = &mut self.actors[i];
            a.pad = self.time + 304;
            match trigger.kind.as_str() {
                "trigger_push" => {
                    let d = trigger.target - p;
                    let t = (2. * d.z.max(8.) / 800.).sqrt();
                    a.body.vel = Vec3::new(d.x / t, d.y / t, 800. * t);
                    self.event("jump pad", i, p, "")
                }
                "trigger_teleport" => {
                    a.body.pos = trigger.target + Vec3::Z * 1.;
                    a.previous = a.body.pos;
                    a.cut = a.cut.wrapping_add(1);
                    a.body.vel = Vec3::ZERO;
                    self.walker_cut = self.walker_cut.wrapping_add(1);
                    self.event("teleport", i, p, "")
                }
                "trigger_hurt" => {
                    let d = trigger.damage;
                    self.hurt(i, i, d, Vec3::ZERO)
                }
                _ => {}
            }
            break;
        }
    }
    fn collect(&mut self, i: usize) {
        let a = &mut self.actors[i];
        for it in &mut self.items {
            if it.next > self.time {
                continue;
            }
            let d = (it.pos - a.body.pos).abs();
            if d.x > 40. || d.y > 36. || d.z > 42. {
                continue;
            }
            let c = it.class.as_str();
            let seconds = if let Some(w) = weapon(c) {
                a.owned[w] = true;
                a.ammo[w] = (a.ammo[w] + (SUPPLY[w] - a.ammo[w]).max(1)).min(200);
                if w > a.gun {
                    a.gun = w;
                    a.ready = self.time + 250
                }
                5
            } else if let Some(w) = AMMO
                .iter()
                .position(|v| Some(*v) == c.strip_prefix("ammo_"))
            {
                if a.ammo[w] >= 200 {
                    continue;
                }
                a.ammo[w] = (a.ammo[w] + PACK[w]).min(200);
                40
            } else if c.starts_with("item_health") {
                let (n, cap) = match c {
                    "item_health_small" => (5, 200),
                    "item_health_large" => (50, 100),
                    "item_health_mega" => (100, 200),
                    _ => (25, 100),
                };
                if a.hp >= cap {
                    continue;
                }
                a.hp = (a.hp + n).min(cap);
                35
            } else if c.starts_with("item_armor") {
                if a.armor >= 200 {
                    continue;
                }
                a.armor = (a.armor
                    + match c {
                        "item_armor_shard" => 5,
                        "item_armor_body" => 100,
                        _ => 50,
                    })
                .min(200);
                25
            } else {
                continue;
            };
            it.next = self.time + seconds * 1000;
            self.events.push(json!({"ms":self.time,"kind":"pickup","actor":i,"pos":it.pos.to_array(),"detail":c}))
        }
    }
    fn ray(&self, owner: usize, p: Vec3, q: Vec3, h: Vec3) -> (Option<usize>, Hit) {
        let mut result = self.world.trace(p, q, h, SHOT);
        for b in &self.movers {
            clip(b, p, q, h, &mut result)
        }
        let mut actor = None;
        for (target, a) in self.actors.iter().enumerate() {
            if target == owner || a.hp <= 0 {
                continue;
            }
            let (min, max) = a.body.bounds();
            let mut ah = Hit::default();
            clip(&box_brush(min, max, SHOT), p, q, h, &mut ah);
            if ah.fraction < result.fraction {
                actor = Some(target);
                result = ah
            }
        }
        (actor, result)
    }
    fn shoot(&mut self, i: usize) {
        let a = &mut self.actors[i];
        if a.ready > self.time || a.hp <= 0 {
            return;
        }
        let g = a.gun;
        if g != 1 && a.ammo[g] <= 0 {
            return;
        }
        let b = a.body;
        let dir = direction(b.yaw, b.pitch);
        let p = b.eye() + dir * 14.;
        if g != 1 {
            a.ammo[g] -= 1
        }
        a.ready = self.time + INTERVAL[g];
        a.shot = self.time;
        a.shot_gun = g;
        self.event("shot", i, p, NAMES[g]);
        if matches!(g, 4 | 5 | 8 | 9) {
            self.missiles.push(Missile {
                pos: p,
                vel: dir
                    * match g {
                        4 => 700.,
                        5 => 900.,
                        8 => 2000.,
                        _ => 2000.,
                    }
                    + if g == 4 { Vec3::Z * 140. } else { Vec3::ZERO },
                owner: i,
                gun: g,
                end: self.time + if g == 4 { 2500 } else { 10000 },
            });
            return;
        }
        let right = dir.cross(Vec3::Z).normalize_or_zero();
        let up = right.cross(dir);
        let range = match g {
            1 => 48.,
            6 => 768.,
            _ => 8192.,
        };
        for _ in 0..if g == 3 { 11 } else { 1 } {
            let spread = match g {
                2 => 200. / 8192.,
                3 => 0.085,
                _ => 0.,
            };
            let theta = self.random() * std::f32::consts::TAU;
            let spread_dir = right * theta.cos() * (self.random() * 2. - 1.)
                + up * theta.sin() * (self.random() * 2. - 1.);
            let q = p + (dir + spread_dir * spread) * range;
            let (v, h) = self.ray(i, p, q, Vec3::ZERO);
            let end = p.lerp(q, h.fraction);
            self.effects.push(Effect {
                owner: i,
                a: p,
                b: end,
                end: self.time + 64,
                gun: g,
            });
            if h.fraction < 1. {
                self.event("impact", i, end, NAMES[g])
            }
            if let Some(j) = v {
                self.hurt(
                    j,
                    i,
                    match g {
                        1 => 50,
                        2 => 7,
                        3 => 10,
                        6 => 8,
                        7 => 100,
                        _ => 10,
                    },
                    dir,
                );
                if self.winner.is_some() {
                    return;
                }
            }
        }
    }
    fn hurt(&mut self, victim: usize, attacker: usize, damage: i32, dir: Vec3) {
        if self.winner.is_some() || self.actors[victim].hp <= 0 {
            return;
        }
        let a = &mut self.actors[victim];
        let p = a.body.pos;
        a.body.vel += dir.normalize_or_zero() * (damage.min(200) * 5) as f32;
        let damage = if victim == attacker && damage < 1000 {
            (damage / 2).max(1)
        } else {
            damage
        };
        let save = ((damage as f32 * 0.66).ceil() as i32).min(a.armor);
        a.armor -= save;
        a.hp -= damage - save;
        a.pain = self.time;
        self.event("pain", victim, p, "");
        if self.actors[victim].hp <= 0 {
            self.actors[victim].respawn = self.time + 1700;
            self.actors[attacker].score += if attacker == victim { -1 } else { 1 };
            self.event("death", victim, p, "");
            self.event(
                if victim == attacker {
                    "suicide"
                } else {
                    "frag"
                },
                attacker,
                p,
                "",
            );
            if let Some(event) = self.events.last_mut() {
                event["victim"] = json!(victim);
            }
            if self.actors[attacker].score >= 5 {
                self.winner = Some(attacker);
                self.event("intermission", attacker, p, "")
            }
        }
    }
    fn advance_missiles(&mut self) {
        for mut m in std::mem::take(&mut self.missiles) {
            if self.winner.is_some() {
                break;
            }
            if m.gun == 4 {
                m.vel.z -= 800. * DT
            }
            let q = m.pos + m.vel * DT;
            let (v, h) = self.ray(m.owner, m.pos, q, Vec3::ZERO);
            let p = m.pos.lerp(q, h.fraction);
            if h.fraction >= 1. && m.end > self.time {
                m.pos = q;
                self.missiles.push(m);
                continue;
            }
            if m.gun == 4 && v.is_none() && m.end > self.time {
                m.vel = (m.vel - 2. * m.vel.dot(h.normal) * h.normal) * 0.65;
                m.pos = p + h.normal * 0.3;
                self.missiles.push(m);
                continue;
            }
            let damage = if m.gun == 8 { 20 } else { 100 };
            if let Some(j) = v {
                self.hurt(j, m.owner, damage, m.vel)
            }
            let radius = if m.gun == 8 { 20. } else { 120. };
            for j in 0..self.actors.len() {
                if Some(j) == v {
                    continue;
                }
                let a = &self.actors[j];
                let (min, max) = a.body.bounds();
                let dist = p.distance(p.clamp(min, max));
                let d = a.body.pos - p;
                if dist < radius && self.sight(p + h.normal * 0.5, a.body.pos) {
                    self.hurt(
                        j,
                        m.owner,
                        ((1. - dist / radius) * damage as f32) as i32,
                        d + Vec3::Z * 24.,
                    )
                }
            }
            self.effects.push(Effect {
                owner: m.owner,
                a: p,
                b: p,
                end: self.time + 180,
                gun: m.gun,
            });
            self.event("impact", m.owner, p, NAMES[m.gun]);
        }
    }
    pub fn route_debug(&self) -> (Option<usize>, Option<&Vec3>, usize) {
        (self.goal_item, self.route.first(), self.route.len())
    }
    pub fn snapshot(&self) -> Value {
        let a = &self.actors[0];
        if self.mode == Mode::DuelTogether {
            return json!(&self.online.hud);
        }
        if self.mode == Mode::Wander {
            return json!({"mode":"wander", "ms":self.time, "pos":a.body.pos.to_array(), "yaw":a.body.yaw, "pitch":a.body.pitch});
        }
        json!({"botLevel": self.bot_level, "ms":self.time,"health":a.hp.max(0),"armor":a.armor,"ammo":a.ammo[a.gun],"gun":a.gun,"weapon":NAMES[a.gun],"owned":a.owned,"scores":[a.score,self.actors[1].score],"winner":self.winner,"pos":a.body.pos.to_array(),"yaw":a.body.yaw,"pitch":a.body.pitch,"bot":self.actors[1].body.pos.to_array(),"botHealth":self.actors[1].hp.max(0),"pain":a.pain,"visible":self.sight(a.body.eye(),self.actors[1].body.eye())})
    }
}
pub fn angle(v: f32) -> f32 {
    (v + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

#[cfg(test)]
mod rules_tests {
    use super::*;
    fn duel() -> Game {
        let map = Map::parse(include_bytes!("../assets/source/maps/oa_rpg3dm2.bsp")).unwrap();
        let mut g = Game::new(&map, 413).unwrap();
        g.world = World::new(vec![box_brush(
            Vec3::new(-2000., -2000., -64.),
            Vec3::new(2000., 2000., 0.),
            1,
        )]);
        g.actors = vec![
            Actor::spawn(Vec3::new(0., 0., 24.125), 0., 0),
            Actor::spawn(Vec3::new(180., 0., 24.125), 0., 0),
        ];
        g.items.clear();
        g.events.clear();
        g
    }
    #[test]
    fn three_humans_share_traces_splash_pickups_and_respawn() {
        let mut g = duel();
        g.mode = Mode::DuelTogether;
        g.actors
            .push(Actor::spawn(Vec3::new(75., 0., 24.125), 0., 0));
        g.movers.push(box_brush(
            Vec3::new(36., -40., 0.),
            Vec3::new(40., 40., 110.),
            1,
        ));
        g.shoot(0);
        assert!(g.actors.iter().all(|a| a.hp == 125));
        g.movers.clear();
        g.time = 104;
        g.shoot(0);
        assert_eq!((g.actors[1].hp, g.actors[2].hp), (125, 118));

        g.actors[1].body.pos = Vec3::new(90., 35., 24.125);
        g.actors[0].gun = 5;
        g.actors[0].ammo[5] = 2;
        g.time = 1000;
        g.shoot(0);
        for _ in 0..15 {
            g.time += 8;
            g.advance_missiles();
        }
        assert!(g.actors[1].hp < 125 && g.actors[2].hp < 118);
        g.items.push(Item {
            class: "item_armor_body".into(),
            pos: g.actors[2].body.pos,
            next: 0,
        });
        g.collect(1);
        g.collect(2);
        assert_eq!((g.actors[1].armor, g.actors[2].armor), (100, 0));
        assert!(g.items[0].next > g.time);

        g.hurt(2, 0, 1000, Vec3::ZERO);
        g.hurt(2, 0, 1000, Vec3::ZERO);
        assert_eq!(g.actors[0].score, 1);
        g.hurt(1, 1, 10000, Vec3::ZERO);
        assert_eq!(g.actors[1].score, -1);
        g.spawns = vec![(g.actors[0].body.pos, 0.)];
        g.time = g.actors[2].respawn;
        g.try_server_spawn(2);
        assert!(g.actors[2].hp <= 0);
        g.actors[0].body.pos.y += 80.;
        g.try_server_spawn(2);
        assert_eq!(
            (g.actors[2].hp, g.actors[2].cut, g.actors[2].ammo[2]),
            (125, 1, 100)
        );
    }

    #[test]
    fn blocked_shots_misses_empty_and_armor() {
        let mut g = duel();
        g.movers.push(box_brush(
            Vec3::new(70., -40., 0.),
            Vec3::new(80., 40., 128.),
            1,
        ));
        g.shoot(0);
        assert_eq!(g.actors[1].hp, 125);
        assert_eq!(g.actors[0].ammo[2], 99);
        g.movers.clear();
        g.time = 104;
        g.actors[0].body.yaw = 1.6;
        g.shoot(0);
        assert_eq!(g.actors[0].ammo[2], 98);
        assert_eq!(g.actors[1].hp, 125);
        g.time = 208;
        g.actors[0].body.yaw = 0.;
        g.actors[1].armor = 50;
        g.shoot(0);
        assert_eq!((g.actors[1].armor, g.actors[1].hp), (45, 123));
        g.actors[0].ammo[2] = 0;
        g.time = 312;
        g.events.clear();
        g.shoot(0);
        assert!(g.events.is_empty());
    }
    #[test]
    fn rocket_travel_splash_and_suicide() {
        let mut g = duel();
        g.actors[0].gun = 5;
        g.actors[0].ammo[5] = 1;
        g.actors[0].hp = 10;
        g.movers.push(box_brush(
            Vec3::new(55., -40., 0.),
            Vec3::new(65., 40., 128.),
            1,
        ));
        g.actors[1].body.pos.x = 85.;
        g.shoot(0);
        assert_eq!(g.missiles.len(), 1);
        g.advance_missiles();
        assert_eq!(g.actors[0].hp, 10);
        for _ in 0..15 {
            g.time += 8;
            g.advance_missiles()
        }
        assert!(g.missiles.is_empty());
        assert_eq!(g.actors[1].hp, 125);
        assert_eq!(g.actors[0].score, -1);
        assert_eq!(
            g.events.iter().filter(|e| e["kind"] == "suicide").count(),
            1
        );
    }
    #[test]
    fn pickup_returns_and_dead_actor_cannot_shoot() {
        let mut g = duel();
        g.items.push(Item {
            class: "weapon_rocketlauncher".into(),
            pos: g.actors[0].body.pos,
            next: 0,
        });
        g.collect(0);
        assert!(g.actors[0].owned[5]);
        assert_eq!(g.actors[0].ammo[5], 5);
        g.actors[0].ammo[5] = 0;
        g.time = 4992;
        g.collect(0);
        assert_eq!(g.actors[0].ammo[5], 0);
        g.time = 5000;
        g.collect(0);
        assert_eq!(g.actors[0].ammo[5], 5);
        g.actors[0].body.pos.z = g.dead_z - 1.;
        g.environment(0);
        assert!(g.actors[0].hp <= 0);
        g.events.clear();
        g.shoot(0);
        assert!(g.events.is_empty());
    }
    #[test]
    fn explore_is_passive_through_respawn_and_level_changes() {
        let mut g = duel();
        g.spawns = vec![
            (Vec3::new(0., 0., 24.125), 0.),
            (Vec3::new(45., 0., 24.125), std::f32::consts::PI),
        ];
        g.nav.points.clear();
        g.set_bot_level(5);
        for _ in 0..100 {
            g.tick(Cmd::default());
        }
        assert!(g
            .events
            .iter()
            .any(|e| e["actor"] == 1 && e["kind"] == "shot"));
        g.set_bot_level(0);
        g.events.clear();
        g.actors[1].ammo[2] = 0; // Force gauntlet in touching range.
        let mut bot_moved = false;
        let start = g.actors[1].body.pos;
        for _ in 0..15000 {
            let d = g.actors[1].body.eye() - g.actors[0].body.eye();
            g.tick(Cmd {
                yaw: d.y.atan2(d.x),
                pitch: d.z.atan2(d.truncate().length()),
                forward: if d.length() > 70. { 1. } else { 0. },
                fire: true,
                weapon: if d.length() < 42. || g.actors[0].ammo[2] == 0 {
                    1
                } else {
                    2
                },
                ..Cmd::default()
            });
            bot_moved |= g.actors[1].body.pos.distance(start) > 12.;
            if g.winner.is_some() {
                break;
            }
        }
        assert!(bot_moved);
        assert_eq!(g.winner, Some(0));
        assert_eq!(g.actors[0].score, 5);
        assert!(g
            .events
            .iter()
            .any(|e| e["actor"] == 0 && e["kind"] == "shot"));
        assert!(g
            .events
            .iter()
            .all(|e| e["actor"] != 1 || e["kind"] != "shot"));
        g.reset();
        assert_eq!(g.bot_level, 0);
    }

    #[test]
    fn crossing_cover_and_pickup_contest_by_level() {
        let mut first_shots = Vec::new();
        let mut hits = Vec::new();
        for level in 1..=5 {
            let mut g = duel();
            g.nav.points.clear();
            g.set_bot_level(level);
            g.actors[1].body.pos.x = 360.;
            g.actors[1].body.yaw = std::f32::consts::PI;
            // Strafe back and forth across a corridor for two seconds.
            for n in 0..250 {
                g.tick(Cmd {
                    side: if (n / 60) % 2 == 0 { 1. } else { -1. },
                    ..Cmd::default()
                });
            }
            let first = g
                .events
                .iter()
                .find(|e| e["kind"] == "shot" && e["actor"] == 1)
                .unwrap()["ms"]
                .as_u64()
                .unwrap();
            let damage = g
                .events
                .iter()
                .filter(|e| e["kind"] == "pain" && e["actor"] == 0)
                .count();
            first_shots.push(first);
            hits.push(damage);

            // Start behind a pillar, then strafe past it and measure reacquisition.
            let mut cover = duel();
            cover.nav.points.clear();
            cover.set_bot_level(level);
            cover.actors[1].body.pos.x = 360.;
            cover.actors[1].body.yaw = std::f32::consts::PI;
            cover.world = World::new(vec![
                box_brush(
                    Vec3::new(-2000., -2000., -64.),
                    Vec3::new(2000., 2000., 0.),
                    1,
                ),
                box_brush(Vec3::new(140., -90., 0.), Vec3::new(205., 90., 200.), 1),
            ]);
            for _ in 0..60 {
                cover.tick(Cmd::default());
            }
            assert!(cover.events.iter().all(|e| e["kind"] != "shot"));
            let mut reveal = None;
            for _ in 0..600 {
                let visible = cover.sight(cover.actors[1].body.eye(), cover.actors[0].body.eye());
                if visible && reveal.is_none() {
                    reveal = Some(cover.time);
                }
                cover.tick(Cmd {
                    side: if cover.actors[0].body.pos.y > -290. {
                        1.
                    } else {
                        0.
                    },
                    ..Cmd::default()
                });
                if cover.events.iter().any(|e| e["kind"] == "shot") {
                    break;
                }
            }
            let reacquire = cover.time - reveal.expect("player passed the pillar");
            assert!(cover.events.iter().any(|e| e["kind"] == "shot"));
            assert!(reacquire >= Skill::for_level(level).reaction_ms);

            let mut race = duel();
            race.nav.points.clear();
            race.set_bot_level(level);
            race.actors[1].body.pos.x = 510.;
            race.actors[1].body.yaw = std::f32::consts::PI;
            race.items.push(Item {
                class: "weapon_rocketlauncher".into(),
                pos: Vec3::new(275., 60., 24.),
                next: 0,
            });
            for _ in 0..400 {
                let d = race.items[0].pos - race.actors[0].body.pos;
                race.tick(Cmd {
                    forward: 1.,
                    yaw: d.y.atan2(d.x),
                    ..Cmd::default()
                });
                if race.items[0].next > 0 {
                    break;
                }
            }
            let picked = race.events.iter().find(|e| e["kind"] == "pickup").unwrap();
            println!("level {level}: first shot {first} ms, {damage} hits, cover {reacquire} ms, rocket actor {} at {} ms",picked["actor"],picked["ms"]);
            assert_eq!(picked["actor"], if level >= 4 { 1 } else { 0 });
        }
        assert!(
            first_shots.windows(2).all(|v| v[0] > v[1]),
            "{first_shots:?}"
        );
        assert!(hits.windows(2).all(|v| v[0] < v[1]), "{hits:?}");
    }

    #[test]
    fn rockets_lead_a_steady_strafe_and_can_be_dodged() {
        for level in [4, 5] {
            let encounter = |reverse: bool| {
                let mut g = duel();
                g.nav.points.clear();
                g.set_bot_level(level);
                g.actors[0].body.pos = Vec3::new(420., -48., 24.125);
                g.actors[1].body = Body::new(Vec3::new(0., 0., 24.125), 0.);
                g.actors[1].owned[5] = true;
                g.actors[1].ammo[5] = 1;
                g.actors[1].gun = 5;
                let mut shot = None;
                for _ in 0..220 {
                    g.tick(Cmd {
                        side: if reverse && shot.is_some() { 1. } else { -1. },
                        ..Cmd::default()
                    });
                    if shot.is_none() && !g.missiles.is_empty() {
                        let rocket = &g.missiles[0];
                        let target = g.actors[0].body.eye() - rocket.pos;
                        let lead =
                            angle(rocket.vel.y.atan2(rocket.vel.x) - target.y.atan2(target.x));
                        assert!(lead > 0.12, "level {level}, lead {lead}");
                        shot = Some(g.time);
                        g.actors[1].ammo.fill(0); // Measure only this rocket.
                    }
                    if shot.is_some_and(|t| g.time - t > 850) {
                        break;
                    }
                }
                assert!(shot.is_some());
                g.actors[0].hp
            };
            let steady = encounter(false);
            let dodge = encounter(true);
            println!(
                "level {level}: target health after one rocket, steady {steady}, dodge {dodge}"
            );
            assert!(steady < 100 && dodge >= 120);
        }
    }
}
