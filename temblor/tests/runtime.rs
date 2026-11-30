// SPDX-License-Identifier: GPL-2.0-or-later
use glam::Vec3;
use temblor::{
    aas::Areas,
    bsp::Map,
    collision::{box_brush, Space, World},
    content::Vfs,
    game::{Game, Mode},
    material::Palette,
    movement::{Body, Cmd},
};
const BSP: &[u8] = include_bytes!("../assets/source/maps/oa_rpg3dm2.bsp");
const AAS: &[u8] = include_bytes!("../assets/source/maps/oa_rpg3dm2.aas");
#[test]
fn reference_commands() {
    let rows = include_str!("../evidence/reference-movement.csv");
    for case in 0..4 {
        let mut solids = vec![box_brush(
            Vec3::new(-4096., -4096., -512.),
            Vec3::new(4096., 4096., 0.),
            1,
        )];
        if case == 2 {
            solids.push(box_brush(
                Vec3::new(64., -256., 0.),
                Vec3::new(512., 256., 16.),
                1,
            ))
        }
        if case == 3 {
            solids.push(box_brush(
                Vec3::new(96., -2048., 0.),
                Vec3::new(128., 2048., 512.),
                1,
            ))
        }
        let world = World::new(solids);
        let space = Space {
            world: &world,
            movers: &[],
            other: None,
        };
        let mut b = Body::new(Vec3::Z * 24.125, 0.);
        let mut worst = 0f32;
        for step in 1..=128 {
            b.step(
                Cmd {
                    forward: if case == 1 || case == 0 && step > 48 {
                        0.
                    } else {
                        1.
                    },
                    side: if case == 3 { 1. } else { 0. },
                    jump: case == 1 && step == 1,
                    ..Cmd::default()
                },
                &space,
                false,
            );
            if let Some(line) = rows
                .lines()
                .skip(1)
                .find(|r| r.starts_with(&format!("{case},{},", step * 8)))
            {
                let v: Vec<f32> = line.split(',').map(|x| x.parse().unwrap()).collect();
                let expected = Vec3::new(v[2], v[3], v[4]);
                worst = worst.max((b.pos - expected).abs().max_element())
            }
        }
        println!("reference case {case} max coordinate error {worst}");
        assert!(worst <= 0.5, "case {case}: {worst} units");
    }
}
#[test]
fn real_map_and_materials() {
    let mut fs = Vfs::default();
    fs.mount("arena.pk3", include_bytes!("../assets/arena.pk3").to_vec())
        .unwrap();
    let m = Map::parse(&fs.read("maps/oa_rpg3dm2.bsp").unwrap()).unwrap();
    assert_eq!(
        m.entities
            .iter()
            .filter(|e| e["classname"] == "info_player_deathmatch")
            .count(),
        4
    );
    let mut p = Palette::load(&m, &mut fs).unwrap();
    for (name, dimensions) in [
        ("textures/base_wall/concrete_dark.jpg", (512, 512)),
        ("textures/base_wall/bluemetalsupport2e.jpg", (256, 128)),
        ("textures/base_floor/metfloor1.jpg", (128, 128)),
    ] {
        let layer = p.layers.iter().find(|l| l.name == name).unwrap();
        assert_eq!(layer.image.dimensions(), dimensions);
    }
    let mut actors = Vfs::default();
    actors
        .mount(
            "actors.pk3",
            include_bytes!("../assets/actors.pk3").to_vec(),
        )
        .unwrap();
    temblor::models::Actors::load(&mut actors, &mut p).unwrap();
    assert!(p.layers.len() > 25);
    assert!(p.warnings.is_empty(), "{:?}", p.warnings);
    assert!(fs.origin("maps/oa_rpg3dm2.aas").is_some());
}
#[test]
fn rejects_invalid_inputs() {
    for b in [&b""[..], &BSP[..120]] {
        assert!(Map::parse(b).is_err())
    }
    let mut b = BSP.to_vec();
    b[4] = 47;
    assert!(Map::parse(&b).err().unwrap().contains("version"));
    b[4] = 46;
    b[8..12].fill(255);
    assert!(Map::parse(&b).is_err());
    assert!(temblor::content::path("../x").is_err());
    assert!(Vfs::default().mount("bad.pk3", vec![1]).is_err());
}
#[test]
fn seeded_bot_five_frags_and_rematch() {
    let m = Map::parse(BSP).unwrap();
    let mut g = Game::new(&m, 1813).unwrap();
    g.areas = Some(Areas::parse(AAS).unwrap());
    let initial = g.snapshot();
    let mut frags = 0;
    let mut pickups = 0;
    for _ in 0..37500 {
        g.tick(Cmd::default());
        for e in g.events.drain(..) {
            match e["kind"].as_str() {
                Some("frag") => frags += 1,
                Some("pickup") => pickups += 1,
                _ => {}
            }
        }
        if g.winner.is_some() {
            break;
        }
    }
    assert_eq!(g.winner, Some(1));
    assert!(frags >= 5 && pickups > 0);
    let frozen = g.snapshot();
    for _ in 0..20 {
        g.tick(Cmd {
            fire: true,
            ..Cmd::default()
        })
    }
    assert_eq!(frozen, g.snapshot());
    g.reset();
    assert_eq!(initial, g.snapshot());
    assert!(g.items.iter().all(|i| i.next == 0) && g.missiles.is_empty());
}

#[test]
fn veteran_and_expert_find_an_idle_opponent_after_respawn() {
    let m = Map::parse(BSP).unwrap();
    for level in [4, 5] {
        let mut g = Game::new(&m, 1813).unwrap();
        g.areas = Some(Areas::parse(AAS).unwrap());
        g.set_bot_level(level);
        for _ in 0..75000 {
            g.tick(Cmd::default());
            if g.winner.is_some() {
                break;
            }
        }
        assert_eq!(g.winner, Some(1), "level {level}: {}", g.snapshot());
    }
}

#[test]
fn low_ceiling_blocks_jump_and_standing_up() {
    let floor = box_brush(Vec3::new(-600., -200., -60.), Vec3::new(600., 200., 0.), 1);
    let ceiling = box_brush(Vec3::new(90., -160., 43.), Vec3::new(240., 160., 100.), 1);
    let world = World::new(vec![floor, ceiling]);
    let space = Space {
        world: &world,
        movers: &[],
        other: None,
    };
    let mut a = Body::new(Vec3::new(0., 0., 24.125), 0.);
    for _ in 0..100 {
        a.step(
            Cmd {
                forward: 1.,
                ..Cmd::default()
            },
            &space,
            false,
        );
    }
    assert!(a.pos.x < 76.);
    for _ in 0..125 {
        a.step(
            Cmd {
                forward: 1.,
                crouch: true,
                ..Cmd::default()
            },
            &space,
            false,
        );
    }
    assert!(a.pos.x > 100. && a.pos.x < 235.);
    for _ in 0..16 {
        a.step(
            Cmd {
                jump: true,
                ..Cmd::default()
            },
            &space,
            false,
        );
    }
    assert!(a.crouch && a.pos.z < 25.);
}

#[test]
fn real_jump_pad_launches_through_touch_volume() {
    let map = Map::parse(BSP).unwrap();
    for mode in [Mode::Duel, Mode::Wander] {
        let mut game = Game::with_mode(&map, 1813, mode).unwrap();
        let trigger = map
            .entities
            .iter()
            .find(|e| e["classname"] == "trigger_push")
            .unwrap();
        let index = trigger["model"][1..].parse::<usize>().unwrap();
        let model = &map.models[index];
        let xy = (model.min + model.max) * 0.5;
        let stand = game
            .world
            .floor(Vec3::new(xy.x, xy.y, model.max.z + 40.), 90.)
            .unwrap();
        game.actors[0].body = Body::new(stand, 0.);
        game.tick(Cmd::default());
        assert!(game
            .events
            .iter()
            .any(|e| e["kind"] == "jump pad" && e["actor"] == 0));
        let mut apex = stand.z;
        for _ in 0..120 {
            game.tick(Cmd::default());
            apex = apex.max(game.actors[0].body.pos.z)
        }
        assert!(apex > stand.z + 50.);
    }
}

#[test]
fn jump_crosses_gap_and_oblique_wall_slides() {
    use temblor::bsp::Plane;
    let platform = |lo, hi| box_brush(Vec3::new(lo, -256., -64.), Vec3::new(hi, 256., 0.), 1);
    let world = World::new(vec![platform(-500., 0.), platform(90., 700.)]);
    let space = Space {
        world: &world,
        movers: &[],
        other: None,
    };
    let mut body = Body::new(Vec3::new(-160., 0., 24.125), 0.);
    let mut jumped = false;
    for _ in 0..180 {
        let jump = !jumped && body.pos.x > -23.;
        jumped |= jump;
        body.step(
            Cmd {
                forward: 1.,
                jump,
                ..Cmd::default()
            },
            &space,
            false,
        );
    }
    assert!(jumped && body.grounded && body.pos.x > 140. && body.pos.z >= 24.);
    let n = Vec3::new(-0.8, -0.6, 0.);
    let mut wedge = box_brush(Vec3::new(-200., -400., 0.), Vec3::new(600., 400., 300.), 1);
    wedge.planes.push(Plane { n, d: -64. });
    let world = World::new(vec![platform(-600., 900.), wedge]);
    let space = Space {
        world: &world,
        movers: &[],
        other: None,
    };
    let mut body = Body::new(Vec3::Z * 24.125, 0.);
    for _ in 0..100 {
        body.step(
            Cmd {
                forward: 1.,
                ..Cmd::default()
            },
            &space,
            false,
        );
    }
    assert!(body.pos.y < -40. && body.pos.dot(n) > -64. + 20.);
}

#[test]
fn wander_loads_one_spawn_and_ignores_combat() {
    let mut map = Map::parse(BSP).unwrap();
    let mut seen = false;
    map.entities.retain(|e| {
        if e["classname"] == "info_player_deathmatch" {
            return !std::mem::replace(&mut seen, true);
        }
        true
    });
    // With no floor faces a navigation graph cannot be generated. The solid
    // floor brushes still provide everything the walker needs.
    map.models[0].faces = 0..0;
    let mut game = Game::with_mode(&map, 1813, Mode::Wander).unwrap();
    let spawn = game.actors[0].body.pos;
    for i in 0..250 {
        game.input(1., 0., 0.001, 0., 4 | u8::from(i == 5), (i % 9) + 1);
    }
    assert_eq!(game.time, 2000);
    assert_eq!(game.actors.len(), 1);
    let player = &game.actors[0];
    assert!(player.body.pos.distance(spawn) > 1.);
    assert_eq!((player.gun, player.score, player.hp), (0, 0, 125));
    assert!(!player.owned.contains(&true) && player.ammo == [0; 10]);
    assert!(game.nav.points.is_empty() && game.items.is_empty());
    assert!(game.effects.is_empty() && game.missiles.is_empty() && game.winner.is_none());
    assert!(game
        .events
        .iter()
        .all(|e| matches!(e["kind"].as_str(), Some("jump pad" | "teleport"))));
    game.actors[0].body.pos.z = map.models[0].min.z - 1024.;
    game.tick(Cmd::default());
    assert_eq!(game.actors[0].previous, spawn);
    assert_eq!(game.actors[0].body.pos, spawn);
    assert_eq!(game.actors[0].body.vel, Vec3::ZERO);
    map.entities
        .retain(|e| e["classname"] != "info_player_deathmatch");
    assert!(Game::with_mode(&map, 1, Mode::Wander)
        .err()
        .unwrap()
        .contains("one clear player spawn"));
}

#[test]
fn wander_shares_movers_and_teleports_and_ignores_damage() {
    use temblor::bsp::{Entity, Model};
    fn entity(props: &[(&str, &str)]) -> Entity {
        props
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }
    let mut map = Map::parse(BSP).unwrap();
    map.brushes.clear();
    map.models.clear();
    let floor_min = Vec3::new(-512., -256., -64.);
    let floor_max = Vec3::new(512., 256., 0.);
    map.brushes.push(box_brush(floor_min, floor_max, 1));
    for contents in [8, 16] {
        map.brushes
            .push(box_brush(Vec3::splat(-512.), Vec3::splat(512.), contents));
    }
    map.models.push(Model {
        min: floor_min,
        max: floor_max,
        brushes: 0..3,
        faces: 0..0,
    });
    // A lift resting flush with the floor, a horizontal door, and a trigger
    // volume shared by the teleporter and a damage trigger.
    for (lo, hi, contents) in [
        ([-32., -32., 48.], [32., 32., 64.], 1),
        ([150., -24., 0.], [180., 24., 100.], 1),
        ([210., -24., 0.], [270., 24., 80.], 0),
    ] {
        let (min, max) = (Vec3::from(lo), Vec3::from(hi));
        let i = map.brushes.len();
        map.brushes.push(box_brush(min, max, contents));
        map.models.push(Model {
            min,
            max,
            brushes: i..i + 1,
            faces: 0..0,
        });
    }
    map.entities = vec![
        entity(&[("classname", "info_player_start"), ("origin", "0 0 30")]),
        entity(&[
            ("classname", "func_plat"),
            ("model", "*1"),
            ("height", "64"),
        ]),
        entity(&[("classname", "func_door"), ("model", "*2"), ("angle", "90")]),
        entity(&[("classname", "trigger_hurt"), ("model", "*3")]),
        entity(&[
            ("classname", "trigger_teleport"),
            ("model", "*3"),
            ("target", "dest"),
        ]),
        entity(&[
            ("classname", "target_position"),
            ("targetname", "dest"),
            ("origin", "360 0 32"),
        ]),
    ];
    let mut game = Game::with_mode(&map, 1, Mode::Wander).unwrap();
    let initial = game.actors[0].body.pos;
    for _ in 0..125 {
        game.tick(Cmd::default());
    }
    assert!(game.actors[0].body.pos.z > initial.z + 60.);
    game.actors[0].body = Body::new(Vec3::new(120., 0., 24.125), 0.);
    for _ in 0..40 {
        game.tick(Cmd::default());
    }
    assert!(game.offsets[2][1] > 20.);
    game.actors[0].body = Body::new(Vec3::new(240., 0., 24.125), 0.);
    game.tick(Cmd::default());
    let a = &game.actors[0];
    assert_eq!(a.body.pos, Vec3::new(360., 0., 33.));
    assert_eq!(a.previous, a.body.pos);
    assert_eq!(a.body.vel, Vec3::ZERO);
    assert_eq!(a.hp, 125);
    assert_eq!(game.events.len(), 1);
    assert_eq!(game.events[0]["kind"], "teleport");
}
