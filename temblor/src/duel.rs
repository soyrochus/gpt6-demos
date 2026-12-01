// SPDX-License-Identifier: GPL-2.0-or-later
//! Authoritative Duel Together frames and local movement prediction shared by both clients.
use crate::{
    game::{Actor, Effect, Game, Missile},
    movement::Cmd,
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub seq: u64,
    pub cmd: Cmd,
}
impl Sample {
    pub fn valid(&self) -> bool {
        let c = &self.cmd;
        (-1.0..=1.).contains(&c.forward)
            && (-1.0..=1.).contains(&c.side)
            && c.yaw.is_finite()
            && c.yaw.abs() <= 1e7
            && (-1.55..=1.55).contains(&c.pitch)
            && c.weapon < 10
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Combatant {
    pub id: u64,
    pub ack: u64,
    pub actor: Actor,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Standing {
    pub id: u64,
    pub name: String,
    pub score: i32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CombatEvent {
    pub id: u64,
    pub player: u64,
    pub victim: Option<u64>,
    pub data: serde_json::Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Owned<T> {
    pub owner: u64,
    #[serde(flatten)]
    pub state: T,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Playing,
    Intermission,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Frame {
    pub phase: Phase,
    pub round: u64,
    pub time: u32,
    pub winner: Option<u64>,
    pub standings: Vec<Standing>,
    pub players: Vec<Combatant>,
    pub items: Vec<u32>,
    pub missiles: Vec<Owned<Missile>>,
    pub effects: Vec<Owned<Effect>>,
    pub events: Vec<CombatEvent>,
}
#[derive(Default, Clone, Serialize)]
pub struct Hud {
    pub round: u64,
    pub id: u64,
    pub winner: Option<u64>,
    pub standings: Vec<Standing>,
    pub feed: String,
    pub health: i32,
    pub armor: i32,
    pub gun: usize,
    pub ammo: i32,
    pub waiting: bool,
    pub owned: [bool; 10],
}
#[derive(Default)]
pub struct Prediction {
    pub hud: Hud,
    seq: u64,
    last_event: u64,
    pending: VecDeque<Sample>,
}
impl Prediction {
    pub fn input_message(&self) -> serde_json::Value {
        let commands = self
            .pending
            .iter()
            .skip(self.pending.len().saturating_sub(16))
            .collect::<Vec<_>>();
        serde_json::json!({"type":"input","round":self.hud.round,"commands":commands})
    }
}
impl Game {
    pub(crate) fn predict_input(&mut self, mut c: Cmd) {
        if self.online.hud.round == 0 || self.online.hud.winner.is_some() {
            return;
        }
        c.yaw = c.yaw.rem_euclid(std::f32::consts::TAU);
        c.pitch = c.pitch.clamp(-1.54, 1.54);
        self.online.seq += 1;
        if self.online.pending.len() >= 64 {
            self.online.pending.pop_front();
        }
        self.online.pending.push_back(Sample {
            seq: self.online.seq,
            cmd: c,
        });
        if self.actors[0].hp > 0 {
            self.move_solid_actor(0, c);
        }
    }
    /// The renderer expects the viewpoint at index zero. Wire owners use
    /// stable player IDs and are resolved against this frame alone.
    pub fn apply_duel_frame(&mut self, id: u64, frame: &Frame) -> Result<(), String> {
        let local = frame
            .players
            .iter()
            .position(|p| p.id == id)
            .ok_or("Missing Duel Together player")?;
        let ids: std::collections::BTreeMap<_, _> = frame
            .players
            .iter()
            .enumerate()
            .map(|(i, p)| {
                (
                    p.id,
                    if i == local {
                        0
                    } else if i < local {
                        i + 1
                    } else {
                        i
                    },
                )
            })
            .collect();
        if (frame.phase == Phase::Intermission) != frame.winner.is_some()
            || ids.len() != frame.players.len()
            || frame.players.len() > 64
            || frame.items.len() != self.items.len()
            || frame.players.iter().any(|p| {
                p.actor.gun >= 10
                    || !crate::walker::Pose::from_body(&p.actor.body, p.actor.cut).valid()
                    || !p.actor.previous.is_finite()
            })
            || frame
                .missiles
                .iter()
                .any(|m| !ids.contains_key(&m.owner) || m.state.gun >= 10)
            || frame
                .effects
                .iter()
                .any(|e| !ids.contains_key(&e.owner) || e.state.gun >= 10)
        {
            return Err("Invalid combat snapshot".into());
        }
        let player = &frame.players[local];
        let round_changed = self.online.hud.round != frame.round;
        if round_changed {
            self.online = Prediction::default();
        }
        if self
            .actors
            .first()
            .is_none_or(|a| a.cut != player.actor.cut)
        {
            self.online.pending.clear();
        }
        self.online.pending.retain(|s| s.seq > player.ack);
        self.actors.clear();
        self.actors.push(player.actor.clone());
        self.actors.extend(
            frame
                .players
                .iter()
                .filter(|p| p.id != id)
                .map(|p| p.actor.clone()),
        );
        self.time = frame.time;
        for (i, next) in self.items.iter_mut().zip(&frame.items) {
            i.next = *next;
        }
        self.missiles = frame
            .missiles
            .iter()
            .map(|m| Missile {
                owner: ids[&m.owner],
                ..m.state.clone()
            })
            .collect();
        self.effects = frame
            .effects
            .iter()
            .map(|e| Effect {
                owner: ids[&e.owner],
                ..e.state.clone()
            })
            .collect();
        if player.actor.hp > 0 && frame.winner.is_none() {
            for n in 0..self.online.pending.len() {
                self.move_solid_actor(0, self.online.pending[n].cmd);
            }
        }
        let mut feed = String::new();
        for e in &frame.events {
            let kind = e.data["kind"].as_str().unwrap_or("");
            if frame
                .time
                .saturating_sub(e.data["ms"].as_u64().unwrap_or(0) as u32)
                < 4000
            {
                if kind == "suicide" {
                    feed = format!("Player {} fell", e.player);
                }
                if let ("frag", Some(victim)) = (kind, e.victim) {
                    feed = format!("Player {} fragged Player {}", e.player, victim);
                }
            }
            if e.id > self.online.last_event {
                self.online.last_event = e.id;
                if !round_changed {
                    let mut data = e.data.clone();
                    data["actor"] = serde_json::json!(ids.get(&e.player));
                    self.events.push(data);
                }
            }
        }
        let a = &player.actor;
        self.online.hud = Hud {
            round: frame.round,
            id,
            winner: frame.winner,
            standings: frame.standings.clone(),
            feed,
            health: a.hp.max(0),
            armor: a.armor,
            gun: a.gun,
            ammo: a.ammo[a.gun],
            waiting: a.waiting,
            owned: a.owned,
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bsp::Map, game::Mode};
    #[test]
    fn predicts_only_movement_and_reconciles_across_a_respawn() {
        let map = Map::parse(include_bytes!("../assets/source/maps/oa_rpg3dm2.bsp")).unwrap();
        let mut game = Game::with_mode(&map, 1, Mode::DuelTogether).unwrap();
        game.actors.clear();
        game.add_server_player();
        let actor = game.actors[0].clone();
        let mut frame = Frame {
            phase: Phase::Playing,
            round: 1,
            time: 8,
            winner: None,
            standings: vec![],
            players: vec![Combatant {
                id: 7,
                ack: 0,
                actor: actor.clone(),
            }],
            items: vec![0; game.items.len()],
            missiles: vec![],
            effects: vec![],
            events: vec![],
        };
        game.apply_duel_frame(7, &frame).unwrap();
        for _ in 0..6 {
            game.input(1., 0., 0., 0., 4, 0);
        }
        let predicted = game.actors[0].body.pos;
        assert_ne!(predicted, actor.body.pos);
        assert_eq!(game.actors[0].ammo[2], 100);
        game.apply_duel_frame(7, &frame).unwrap();
        assert_eq!(game.actors[0].body.pos, predicted);
        frame.players[0].ack = 6;
        frame.players[0].actor.hp = 0;
        game.apply_duel_frame(7, &frame).unwrap();
        assert!(game.online.pending.is_empty());
        game.input(1., 0., 0., 0., 4, 0);
        frame.players[0].actor = actor.clone();
        frame.players[0].actor.cut += 1;
        game.apply_duel_frame(7, &frame).unwrap();
        assert_eq!(game.actors[0].body.pos, actor.body.pos);
        assert!(game.online.pending.is_empty());
    }
}
