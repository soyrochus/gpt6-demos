// SPDX-License-Identifier: GPL-2.0-or-later
use crate::movement::Body;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// A discontinuity number survives dropped snapshots between teleports.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pose {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub crouch: bool,
    pub grounded: bool,
    pub cut: u32,
    /// Mover index and fraction under the feet when this pose was sampled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support: Option<(usize, f32)>,
}

impl Pose {
    pub fn from_body(b: &Body, cut: u32) -> Self {
        Self {
            pos: b.pos.to_array(),
            vel: b.vel.to_array(),
            yaw: b.yaw,
            pitch: b.pitch,
            crouch: b.crouch,
            grounded: b.grounded,
            cut,
            support: None,
        }
    }

    pub fn valid(&self) -> bool {
        // Keep vector arithmetic in the finite range even for untrusted input.
        self.pos
            .iter()
            .chain(&self.vel)
            .all(|x| x.is_finite() && x.abs() <= 1.0e7)
            && self.support.is_none_or(|(_, f)| (0.0..=1.0).contains(&f))
            && self.yaw.is_finite()
            && self.yaw.abs() <= 1.0e7
            && self.pitch.is_finite()
            && self.pitch.abs() <= 1.55
    }

    pub fn body(&self) -> Body {
        let mut b = Body::new(Vec3::from(self.pos), self.yaw);
        b.vel = Vec3::from(self.vel);
        b.pitch = self.pitch;
        b.crouch = self.crouch;
        b.grounded = self.grounded;
        b
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Selection {
    pub protocol: u32,
    #[serde(default = "default_mode")]
    pub mode: String,
    pub map: String,
    pub model: String,
    pub arena_hash: String,
    pub model_hash: String,
}

fn default_mode() -> String {
    "wander-together".into()
}
