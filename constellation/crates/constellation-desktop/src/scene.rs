mod dense;
use crate::app::Msg;
use constellation_core::Graph;
pub use constellation_core::layout::{Positions, layout, seed};
use iced::{
    Color, Event, Point, Rectangle, Renderer, Theme, mouse,
    widget::{
        Action,
        canvas::{self, Frame, Geometry, Path, Stroke},
    },
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct View {
    pub positions: Positions,
    pub pins: BTreeSet<String>,
    pub target: [f64; 3],
    pub zoom: f64,
    pub offset: [f64; 2],
    pub yaw: f64,
    pub pitch: f64,
}
impl Default for View {
    fn default() -> Self {
        Self {
            positions: Positions::new(),
            pins: BTreeSet::new(),
            target: [0.; 3],
            zoom: 1.,
            offset: [0.; 2],
            yaw: 0.35,
            pitch: 0.2,
        }
    }
}
pub struct Scene<'a> {
    pub graph: &'a Graph,
    pub view: &'a View,
    pub spatial: bool,
    pub selected: Option<&'a (bool, String)>,
    pub multi: &'a BTreeSet<String>,
    pub path: &'a BTreeSet<String>,
    pub path_nodes: &'a BTreeSet<String>,
    pub metrics: &'a crate::app::Metrics,
    pub component_style: bool,
    pub light: bool,
    pub labels: bool,
    pub edges: bool,
}
impl Scene<'_> {
    fn camera_space(&self, point: [f64; 3]) -> [f64; 3] {
        let v = self.view;
        let [x, y, z] = std::array::from_fn(|i| point[i] - v.target[i]);
        if !self.spatial {
            return [x, y, z];
        }
        let (sy, cy) = v.yaw.sin_cos();
        let (sp, cp) = v.pitch.sin_cos();
        let rotated_z = cy * z - sy * x;
        [
            cy * x + sy * z,
            cp * y - sp * rotated_z,
            sp * y + cp * rotated_z,
        ]
    }
    fn to_screen(&self, [x, y, z]: [f64; 3], b: Rectangle) -> Option<(Point, f32)> {
        let v = self.view;
        let scale = if self.spatial {
            3.0 / (3.0 / v.zoom - z)
        } else {
            v.zoom
        };
        let unit = 0.45 * f64::from(b.width.min(b.height));
        let p = Point::new(
            b.width * 0.5 + ((x * scale + v.offset[0]) * unit) as f32,
            b.height * 0.5 + ((-y * scale + v.offset[1]) * unit) as f32,
        );
        (p.x.is_finite() && p.y.is_finite() && z.is_finite()).then_some((p, z as f32))
    }
    fn project(&self, p: [f64; 3], b: Rectangle) -> Option<(Point, f32)> {
        let p = self.camera_space(p);
        if self.spatial && !(0.03..=1e10).contains(&(3. / self.view.zoom - p[2])) {
            return None;
        }
        self.to_screen(p, b)
    }
    fn endpoints(
        &self,
        points: &BTreeMap<&str, (Point, f32)>,
        source: &str,
        target: &str,
        b: Rectangle,
    ) -> Option<(Point, Point)> {
        if let (Some(a), Some(z)) = (points.get(source), points.get(target)) {
            return Some((a.0, z.0));
        }
        if !self.spatial {
            return None;
        }
        let a = self.camera_space(*self.view.positions.get(source)?);
        let z = self.camera_space(*self.view.positions.get(target)?);
        let depth = 3. / self.view.zoom - a[2];
        let delta = a[2] - z[2];
        if delta == 0. {
            return None;
        }
        let t1 = (0.03 - depth) / delta;
        let t2 = (1e10 - depth) / delta;
        let lo = t1.min(t2).max(0.);
        let hi = t1.max(t2).min(1.);
        if lo > hi {
            return None;
        }
        let at = |t: f64| {
            self.to_screen(std::array::from_fn(|i| a[i] + t * (z[i] - a[i])), b)
                .map(|p| p.0)
        };
        Some((at(lo)?, at(hi)?))
    }
    fn drawn_edges(&self) -> impl Iterator<Item = &constellation_core::Edge> {
        let stride = self.graph.edges.len().div_ceil(6000).max(1);
        self.graph
            .edges
            .iter()
            .enumerate()
            .filter(move |(i, e)| {
                i % stride == 0
                    || self.path.contains(&e.id)
                    || self.selected.is_some_and(|(edge, id)| *edge && id == &e.id)
            })
            .map(|(_, e)| e)
    }
    fn points(&self, b: Rectangle) -> BTreeMap<&str, (Point, f32)> {
        self.graph
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                self.project(
                    self.view
                        .positions
                        .get(&n.id)
                        .copied()
                        .unwrap_or_else(|| seed(i, self.graph.nodes.len(), self.spatial)),
                    b,
                )
                .map(|p| (n.id.as_str(), p))
            })
            .collect()
    }
}
fn bend_point(a: Point, b: Point, lane: usize) -> Point {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len = dx.hypot(dy).max(1.);
    let bend = lane as f32 * 12.;
    Point::new(
        (a.x + b.x) * 0.5 - dy / len * bend,
        (a.y + b.y) * 0.5 + dx / len * bend,
    )
}
fn segment_distance(p: Point, a: Point, b: Point) -> f32 {
    let v = b - a;
    let u = p - a;
    let t = ((u.x * v.x + u.y * v.y) / (v.x * v.x + v.y * v.y).max(1e-8)).clamp(0., 1.);
    p.distance(a + v * t)
}
#[derive(Default)]
pub struct Gesture {
    down: Option<(Point, Point, Option<String>, bool)>,
    marquee: Option<(Point, Point)>,
    shift: bool,
    command: bool,
    last_click: Option<(String, iced::time::Instant)>,
}
impl canvas::Program<Msg> for Scene<'_> {
    type State = Gesture;
    fn update(
        &self,
        s: &mut Gesture,
        e: &Event,
        b: Rectangle,
        c: mouse::Cursor,
    ) -> Option<Action<Msg>> {
        let pt = c.position_in(b);
        match e {
            Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m)) => {
                s.shift = m.shift();
                s.command = m.command();
                None
            }
            Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                ..
            }) => {
                s.down = None;
                s.marquee = None;
                Some(Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(_)) if s.marquee.is_some() => {
                let (a, z) = s.marquee.take()?;
                let selected = self
                    .points(b)
                    .into_iter()
                    .filter(|(_, (p, _))| {
                        p.x >= a.x.min(z.x)
                            && p.x <= a.x.max(z.x)
                            && p.y >= a.y.min(z.y)
                            && p.y <= a.y.max(z.y)
                    })
                    .map(|(id, _)| id.to_owned())
                    .collect();
                Some(Action::publish(Msg::Multi(selected)))
            }
            Event::Mouse(mouse::Event::ButtonReleased(_)) => {
                s.down = None;
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(btn)) => {
                let p = pt?;
                if !self.spatial && (s.shift || *btn == mouse::Button::Right) {
                    s.marquee = Some((p, p));
                    return Some(Action::request_redraw());
                }
                if *btn == mouse::Button::Middle {
                    s.down = Some((p, p, None, true));
                    return Some(Action::request_redraw());
                }
                let hit = self
                    .points(b)
                    .into_iter()
                    .filter(|(_, v)| v.0.distance(p) < 14.)
                    .min_by(|a, b| {
                        let depth = if self.spatial {
                            b.1.1.total_cmp(&a.1.1)
                        } else {
                            std::cmp::Ordering::Equal
                        };
                        depth.then_with(|| a.1.0.distance(p).total_cmp(&b.1.0.distance(p)))
                    })
                    .map(|(id, _)| id.to_owned());
                s.down = Some((p, p, hit.clone(), *btn == mouse::Button::Middle));
                if let Some(id) = hit {
                    if s.command {
                        let mut ids = self.multi.clone();
                        if let Some((false, single)) = self.selected {
                            ids.insert(single.clone());
                        }
                        if !ids.remove(&id) {
                            ids.insert(id);
                        }
                        return Some(Action::publish(Msg::Multi(ids)));
                    }
                    let now = iced::time::Instant::now();
                    let double = s.last_click.as_ref().is_some_and(|(key, time)| {
                        key == &id && now.saturating_duration_since(*time).as_millis() < 350
                    });
                    s.last_click = Some((id.clone(), now));
                    if double {
                        return Some(Action::publish(Msg::FocusNode(id)));
                    }
                    if self.multi.contains(&id) {
                        return Some(Action::request_redraw());
                    }
                    return Some(Action::publish(Msg::Pick(false, id)));
                }
                if self.edges {
                    let pts = self.points(b);
                    let mut lanes = BTreeMap::new();
                    let mut nearest = None;
                    let mut best = 6.;
                    for e in self.drawn_edges() {
                        let Some((a, b)) = self.endpoints(&pts, &e.source, &e.target, b) else {
                            continue;
                        };
                        let lane = lanes
                            .entry(if e.source <= e.target {
                                (&e.source, &e.target)
                            } else {
                                (&e.target, &e.source)
                            })
                            .or_insert(0usize);
                        let d = if e.source == e.target {
                            let rad = 13. + *lane as f32 * 6.;
                            (Point::new(a.x, a.y - rad).distance(p) - rad).abs()
                        } else {
                            let mid = bend_point(a, b, *lane);
                            segment_distance(p, a, mid).min(segment_distance(p, mid, b))
                        };
                        *lane += 1;
                        if d < best {
                            best = d;
                            nearest = Some(e.id.clone())
                        }
                    }
                    if let Some(id) = nearest {
                        return Some(Action::publish(Msg::Pick(true, id)));
                    }
                }
                None
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let p = pt?;
                if let Some((_, end)) = s.marquee.as_mut() {
                    *end = p;
                    return Some(Action::request_redraw());
                }
                let (start, last, id, middle) = s.down.as_mut()?;
                if start.distance(p) < 4. {
                    return None;
                }
                let d = p - *last;
                *last = p;
                let scale = 0.45 * b.width.min(b.height).max(1.) as f64;
                Some(Action::publish(Msg::Drag {
                    node: id.clone(),
                    dx: d.x as f64 / scale,
                    dy: d.y as f64 / scale,
                    orbit: self.spatial && !*middle,
                }))
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let p = pt?;
                let y = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / 40.,
                };
                let scale = 0.45 * b.width.min(b.height).max(1.) as f64;
                Some(Action::publish(Msg::Zoom(
                    (y * 0.13).exp() as f64,
                    [
                        (p.x - b.width * 0.5) as f64 / scale,
                        (p.y - b.height * 0.5) as f64 / scale,
                    ],
                )))
            }
            _ => None,
        }
    }
    fn draw(
        &self,
        gesture: &Gesture,
        r: &Renderer,
        _: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut f = Frame::new(r, b.size());
        let ink = if self.light {
            Color::from_rgb8(24, 43, 61)
        } else {
            Color::from_rgb8(214, 228, 237)
        };
        let background = if self.light {
            Color::from_rgb8(236, 243, 246)
        } else {
            Color::from_rgb8(14, 24, 36)
        };
        let mut raster = if self.graph.nodes.len() >= 250 {
            dense::Raster::new(b.size(), background)
        } else {
            None
        };
        if raster.is_none() {
            f.fill_rectangle(Point::ORIGIN, b.size(), background);
        }
        let p = self.points(b);
        let mut lanes = BTreeMap::new();
        for e in self.drawn_edges().filter(|_| self.edges) {
            let Some((a, b)) = self.endpoints(&p, &e.source, &e.target, b) else {
                continue;
            };
            let hi = self.path.contains(&e.id)
                || self.selected.is_some_and(|(edge, id)| *edge && id == &e.id);
            let color = if hi {
                Color::from_rgb8(255, 182, 89)
            } else {
                Color::from_rgb8(88, 119, 145)
            };
            let stroke = Stroke::default()
                .with_width(if hi { 3. } else { 1.4 })
                .with_color(color);
            let lane = lanes
                .entry(if e.source <= e.target {
                    (&e.source, &e.target)
                } else {
                    (&e.target, &e.source)
                })
                .or_insert(0usize);
            if e.source == e.target {
                let rad = 13. + *lane as f32 * 6.;
                f.stroke(&Path::circle(Point::new(a.x, a.y - rad), rad), stroke)
            } else {
                let mid = bend_point(a, b, *lane);
                if let Some(bitmap) = raster.as_mut()
                    && !hi
                {
                    bitmap.line(a, mid, color);
                    bitmap.line(mid, b, color);
                    *lane += 1;
                    continue;
                }
                f.stroke(
                    &Path::new(|p| {
                        p.move_to(a);
                        p.line_to(mid);
                        p.line_to(b)
                    }),
                    stroke,
                );
                if e.directed {
                    let angle = (b.y - mid.y).atan2(b.x - mid.x);
                    let tip = Point::new(b.x - 9. * angle.cos(), b.y - 9. * angle.sin());
                    f.fill(
                        &Path::new(|p| {
                            p.move_to(tip);
                            for d in [-0.48, 0.48] {
                                p.line_to(Point::new(
                                    tip.x - 8. * (angle + d).cos(),
                                    tip.y - 8. * (angle + d).sin(),
                                ))
                            }
                            p.close()
                        }),
                        color,
                    )
                }
            }
            *lane += 1;
        }
        let mut nodes: Vec<_> = self
            .graph
            .nodes
            .iter()
            .filter_map(|n| Some((n, *p.get(n.id.as_str())?)))
            .collect();
        nodes.sort_by(|a, b| a.1.1.total_cmp(&b.1.1));
        for (n, (p, _)) in nodes {
            let selected = self
                .selected
                .is_some_and(|(edge, id)| !*edge && id == &n.id)
                || self.multi.contains(&n.id);
            let color = match n.labels.first().map(String::as_str) {
                Some("Domain") => Color::from_rgb8(241, 179, 93),
                Some("Event") => Color::from_rgb8(195, 153, 232),
                Some("Service") => Color::from_rgb8(91, 204, 182),
                _ => Color::from_rgb8(120, 174, 225),
            };
            let color = if self.component_style {
                self.metrics
                    .components
                    .get(&n.id)
                    .map(|id| {
                        let h = id
                            .bytes()
                            .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
                        Color::from_rgb8(
                            94 + (h % 132) as u8,
                            95 + ((h / 137) % 132) as u8,
                            98 + ((h / 19661) % 132) as u8,
                        )
                    })
                    .unwrap_or(color)
            } else {
                color
            };
            let color = if self.path_nodes.contains(&n.id) {
                Color::from_rgb8(255, 182, 89)
            } else {
                color
            };
            let radius = self
                .metrics
                .ranks
                .get(&n.id)
                .map(|x| 4. + ((*x * self.graph.nodes.len() as f64).sqrt() as f32 * 4.).min(16.))
                .unwrap_or(7.);
            if let Some(bitmap) = raster.as_mut()
                && !selected
            {
                bitmap.disc(p, radius.min(5.), color)
            } else {
                f.fill(&Path::circle(p, radius), color)
            }
            if selected {
                f.stroke(
                    &Path::circle(p, 11.),
                    Stroke::default().with_color(ink).with_width(2.),
                )
            }
            if self.labels && (self.graph.nodes.len() < 90 || selected) {
                f.fill_text(canvas::Text {
                    content: n.caption().chars().take(40).collect(),
                    position: Point::new(p.x + 11., p.y - 9.),
                    color: ink,
                    size: 12.into(),
                    ..Default::default()
                })
            }
        }
        if self.spatial {
            let origin = Point::new(37., b.height - 39.);
            let center = self.view.target;
            for (axis, label, color) in [
                (0, "X", Color::from_rgb8(241, 143, 119)),
                (1, "Y", Color::from_rgb8(107, 201, 163)),
                (2, "Z", Color::from_rgb8(117, 165, 232)),
            ] {
                let mut end = center;
                end[axis] += 1.;
                let xyz = self.camera_space(end);
                let tip = Point::new(
                    origin.x + xyz[0] as f32 * 22.,
                    origin.y - xyz[1] as f32 * 22.,
                );
                f.stroke(
                    &Path::line(origin, tip),
                    Stroke::default().with_color(color).with_width(2.),
                );
                f.fill_text(canvas::Text {
                    content: label.into(),
                    position: tip,
                    color,
                    size: 10.into(),
                    ..Default::default()
                });
            }
        }
        if let Some((a, z)) = gesture.marquee {
            let origin = Point::new(a.x.min(z.x), a.y.min(z.y));
            let size = iced::Size::new((a.x - z.x).abs(), (a.y - z.y).abs());
            f.stroke(
                &Path::rectangle(origin, size),
                Stroke::default().with_color(ink),
            );
        }
        if let Some(bitmap) = raster {
            let mut base = Frame::new(r, b.size());
            let image = bitmap.image();
            base.draw_image(Rectangle::with_size(b.size()), &image);
            vec![base.into_geometry(), f.into_geometry()]
        } else {
            vec![f.into_geometry()]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn perspective_rotation_and_clipped_edge() {
        let graph = Graph::default();
        let mut v = View {
            pitch: 0.,
            yaw: 0.,
            ..View::default()
        };
        v.positions.insert("a".into(), [0., 0., 0.]);
        v.positions.insert("b".into(), [0.01, 0.01, 4.]);
        let empty = BTreeSet::new();
        let metrics = Default::default();
        let scene = |view| Scene {
            graph: &graph,
            view,
            spatial: true,
            selected: None,
            multi: &empty,
            path: &empty,
            path_nodes: &empty,
            metrics: &metrics,
            component_style: false,
            light: false,
            labels: true,
            edges: true,
        };
        let bounds = Rectangle::with_size(iced::Size::new(1., 5000.));
        let s = scene(&v);
        assert!(s.project(v.positions["b"], bounds).is_none());
        let (a, b) = s.endpoints(&BTreeMap::new(), "a", "b", bounds).unwrap();
        assert!(a.x.is_finite() && b.y.is_finite() && a != b);
        let mut rotated = v.clone();
        rotated.yaw = std::f64::consts::FRAC_PI_2;
        let p = [0., 0., 1.];
        assert_ne!(s.project(p, bounds), scene(&rotated).project(p, bounds));
    }
}
