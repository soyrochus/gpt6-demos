// SPDX-License-Identifier: GPL-2.0-or-later
use super::Room;
use std::collections::VecDeque;
use temblor::{
    duel::{CombatEvent, Combatant, Frame, Owned, Phase, Sample, Standing},
    game::Mode,
    movement::Cmd,
    walker::Pose,
};

#[derive(Default)]
pub(super) struct Round {
    pub number: u64,
    winner: Option<u64>,
    final_scores: Vec<Standing>,
    event_id: u64,
    events: VecDeque<CombatEvent>,
}
impl Round {
    pub fn first() -> Self {
        Self {
            number: 1,
            ..Default::default()
        }
    }
}
impl Room {
    pub fn fighting(&self) -> bool {
        self.world.mode == Mode::DuelTogether
    }
    fn standings(&self) -> Vec<Standing> {
        let mut rows: Vec<_> = self
            .players
            .values()
            .zip(&self.world.actors)
            .map(|(p, a)| Standing {
                id: p.id,
                name: p.name.clone(),
                score: a.score,
            })
            .collect();
        rows.sort_by(|a, b| b.score.cmp(&a.score).then(a.id.cmp(&b.id)));
        rows
    }
    pub fn combat_frame(&self) -> Frame {
        let ids: Vec<_> = self.players.keys().copied().collect();
        Frame {
            phase: if self.round.winner.is_some() {
                Phase::Intermission
            } else {
                Phase::Playing
            },
            round: self.round.number,
            time: self.world.time,
            winner: self.round.winner,
            standings: if self.round.winner.is_some() {
                self.round.final_scores.clone()
            } else {
                self.standings()
            },
            players: self
                .players
                .values()
                .zip(&self.world.actors)
                .map(|(p, a)| Combatant {
                    id: p.id,
                    ack: p.ack,
                    actor: a.clone(),
                })
                .collect(),
            items: self.world.items.iter().map(|i| i.next).collect(),
            missiles: self
                .world
                .missiles
                .iter()
                .map(|m| Owned {
                    owner: ids[m.owner],
                    state: m.clone(),
                })
                .collect(),
            effects: self
                .world
                .effects
                .iter()
                .map(|e| Owned {
                    owner: ids[e.owner],
                    state: e.clone(),
                })
                .collect(),
            events: self.round.events.iter().cloned().collect(),
        }
    }
    pub fn inputs(
        &mut self,
        id: u64,
        round: u64,
        commands: Vec<Sample>,
    ) -> Result<(), &'static str> {
        if !self.fighting() || commands.len() > 16 || commands.iter().any(|s| !s.valid()) {
            return Err("Invalid combat input");
        }
        if self.round.number != round || self.round.winner.is_some() {
            return Ok(());
        }
        let p = self.players.get_mut(&id).unwrap();
        for sample in commands {
            if sample.seq <= p.seq {
                continue;
            }
            p.seq = sample.seq;
            if p.queue.len() == 32 {
                p.queue.pop_front();
            }
            p.queue.push_back(sample);
        }
        Ok(())
    }
    pub fn step_fight(&mut self) {
        if self.players.is_empty() || self.round.winner.is_some() {
            return;
        }
        let cmds: Vec<_> = self
            .players
            .values_mut()
            .zip(&self.world.actors)
            .map(|(p, a)| {
                if let Some(sample) = p.queue.pop_front() {
                    p.ack = sample.seq;
                    sample.cmd
                } else {
                    Cmd {
                        yaw: a.body.yaw,
                        pitch: a.body.pitch,
                        ..Default::default()
                    }
                }
            })
            .collect();
        self.world.server_step(&cmds);
        let ids: Vec<_> = self.players.keys().copied().collect();
        self.record_events(&ids);
        for (p, a) in self.players.values_mut().zip(&self.world.actors) {
            p.pose = Pose::from_body(&a.body, a.cut);
        }
        if let Some(index) = self.world.winner {
            self.round.winner = Some(ids[index]);
            self.round.final_scores = self.standings();
        }
    }
    fn record_events(&mut self, ids: &[u64]) {
        for mut data in self.world.events.drain(..) {
            self.round.event_id += 1;
            let player = ids[data["actor"].as_u64().unwrap() as usize];
            let victim = data["victim"].as_u64().map(|i| ids[i as usize]);
            data["actor"] = serde_json::json!(player);
            if let Some(id) = victim {
                data["victim"] = serde_json::json!(id);
            }
            self.round.events.push_back(CombatEvent {
                id: self.round.event_id,
                player,
                victim,
                data,
            });
            if self.round.events.len() > 96 {
                self.round.events.pop_front();
            }
        }
    }
    pub fn record_spawns(&mut self) {
        if !self.world.events.is_empty() {
            let ids: Vec<_> = self.players.keys().copied().collect();
            self.record_events(&ids);
        }
    }
    pub fn new_round(&mut self) {
        self.round = Round {
            number: self.round.number + 1,
            ..Default::default()
        };
        self.world.reset();
        self.world.actors.clear();
        for p in self.players.values_mut() {
            self.world.add_server_player();
            let a = self.world.actors.last().unwrap();
            p.pose = Pose::from_body(&a.body, a.cut);
            p.queue.clear();
            p.seq = 0;
            p.ack = 0;
        }
        self.record_spawns();
    }
    pub fn rematch(&mut self, round: u64) -> Result<(), &'static str> {
        if !self.fighting() {
            return Err("Rematch requires Duel Together");
        }
        if self.round.number == round && self.round.winner.is_some() {
            self.new_round();
        }
        Ok(())
    }
    pub fn depart(&mut self, id: u64) {
        if self.fighting() {
            if let Some(slot) = self.players.keys().position(|p| *p == id) {
                self.world.remove_server_player(slot);
            }
        }
        self.players.remove(&id);
        if self.fighting() && self.players.is_empty() {
            self.new_round();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use temblor::{
        bsp::Map,
        game::{Game, Missile},
    };
    fn room() -> Room {
        let map = Map::parse(include_bytes!("../../assets/source/maps/oa_rpg3dm2.bsp")).unwrap();
        let mut world = Game::with_mode(&map, 1, Mode::DuelTogether).unwrap();
        world.actors.clear();
        Room {
            round: Round::first(),
            world,
            tick: 0,
            players: Default::default(),
            next_id: 1,
            capacity: 4,
        }
    }

    #[test]
    fn authoritative_sequence_attribution_and_round_boundary() {
        let mut room = room();
        let a = room.join("major").unwrap();
        let b = room.join("major").unwrap();
        let c = room.join("major").unwrap();
        let sample = |seq| Sample {
            seq,
            cmd: Cmd {
                fire: true,
                ..Default::default()
            },
        };
        room.inputs(a, 1, vec![sample(1), sample(2)]).unwrap();
        room.inputs(a, 1, vec![sample(1), sample(2)]).unwrap();
        room.step();
        assert_eq!(room.players[&a].ack, 1);
        room.step();
        assert_eq!(room.players[&a].ack, 2);
        for _ in 0..40 {
            room.step();
        }
        assert_eq!(
            room.round
                .events
                .iter()
                .filter(|e| e.player == a && e.data["kind"] == "shot")
                .count(),
            1
        );
        let rocket = Missile {
            pos: Default::default(),
            vel: Default::default(),
            owner: 1,
            gun: 5,
            end: 10000,
        };
        room.world
            .missiles
            .extend([rocket.clone(), Missile { owner: 2, ..rocket }]);
        room.depart(b);
        let frame = room.combat_frame();
        assert_eq!(frame.missiles.len(), 1);
        assert_eq!(frame.missiles[0].owner, c);
        let replacement = room.join("major").unwrap();
        assert!(replacement > c);
        // Place the connected players on a clear firing line and resolve the deciding shot.
        room.world.missiles.clear();
        let origin = room.world.actors[0].body.pos;
        room.world.actors[1].body.pos = {
            let mut p = origin;
            p.x += 64.;
            p
        };
        room.world.actors[1].hp = 1;
        room.world.actors[0].score = 4;
        room.world.actors[0].gun = 2;
        room.world.actors[2].body.pos = {
            let mut p = origin;
            p.y += 80.;
            p
        };
        room.inputs(a, 1, vec![sample(3)]).unwrap();
        room.step();
        assert_eq!(room.combat_frame().winner, Some(a));
        assert!(room
            .round
            .events
            .iter()
            .any(|e| e.player == a && e.victim == Some(c)));
        let final_board = serde_json::to_value(room.combat_frame().standings).unwrap();
        room.depart(a);
        let late = room.join("major").unwrap();
        assert!(room.world.actors.last().unwrap().waiting);
        assert_eq!(
            serde_json::to_value(room.combat_frame().standings).unwrap(),
            final_board
        );
        room.rematch(1).unwrap();
        room.rematch(1).unwrap();
        room.inputs(late, 1, vec![sample(99)]).unwrap();
        let fresh = room.combat_frame();
        assert_eq!(fresh.round, 2);
        assert!(fresh
            .players
            .iter()
            .all(|p| p.ack == 0 && p.actor.score == 0));
        assert!(fresh.winner.is_none() && fresh.missiles.is_empty() && fresh.effects.is_empty());
        assert!(fresh.items.iter().all(|t| *t == 0));
        for id in [late, c, replacement] {
            room.depart(id);
        }
        assert_eq!(room.round.number, 3);
    }
}
