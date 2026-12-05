use crate::Primitive;
use crate::core::renderer::Quad;
use crate::core::{
    self, Background, Color, Point, Rectangle, Svg, Transformation,
};
use crate::graphics::damage;
use crate::graphics::layer;
use crate::graphics::text::{Editor, Paragraph, Text};
use crate::graphics::{self, Image};

use std::sync::Arc;

pub type Stack = layer::Stack<Layer>;

#[derive(Debug, Clone)]
pub struct Layer {
    pub bounds: Rectangle,
    pub quads: Vec<(Quad, Background)>,
    pub primitives: Vec<Item<Primitive>>,
    pub images: Vec<Image>,
    pub text: Vec<Item<Text>>,
}

impl Layer {
    pub fn draw_quad(
        &mut self,
        mut quad: Quad,
        background: Background,
        transformation: Transformation,
    ) {
        quad.bounds = quad.bounds * transformation;
        self.quads.push((quad, background));
    }

    pub fn draw_paragraph(
        &mut self,
        paragraph: &Paragraph,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let paragraph = Text::Paragraph {
            paragraph: paragraph.downgrade(),
            position,
            color,
            clip_bounds,
            transformation,
        };

        self.text.push(Item::Live(paragraph));
    }

    pub fn draw_editor(
        &mut self,
        editor: &Editor,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let editor = Text::Editor {
            editor: editor.downgrade(),
            position,
            color,
            clip_bounds,
            transformation,
        };

        self.text.push(Item::Live(editor));
    }

    pub fn draw_text(
        &mut self,
        text: core::Text,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let text = Text::Cached {
            content: text.content,
            bounds: Rectangle::new(position, text.bounds) * transformation,
            color,
            size: text.size * transformation.scale_factor(),
            line_height: text.line_height.to_absolute(text.size)
                * transformation.scale_factor(),
            font: text.font,
            align_x: text.align_x,
            align_y: text.align_y,
            shaping: text.shaping,
            clip_bounds: clip_bounds * transformation,
        };

        self.text.push(Item::Live(text));
    }

    pub fn draw_text_raw(
        &mut self,
        raw: graphics::text::Raw,
        transformation: Transformation,
    ) {
        let raw = Text::Raw {
            raw,
            transformation,
        };

        self.text.push(Item::Live(raw));
    }

    pub fn draw_text_group(
        &mut self,
        text: Vec<Text>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        self.text.push(Item::Group(
            text,
            clip_bounds * transformation,
            transformation,
        ));
    }

    pub fn draw_text_cache(
        &mut self,
        text: Arc<[Text]>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        self.text.push(Item::Cached(
            text,
            clip_bounds * transformation,
            transformation,
        ));
    }

    pub fn draw_image(&mut self, image: Image, transformation: Transformation) {
        match image {
            Image::Raster {
                image,
                bounds,
                clip_bounds,
            } => {
                self.draw_raster(image, bounds, clip_bounds, transformation);
            }
            Image::Vector {
                svg,
                bounds,
                clip_bounds,
            } => {
                self.draw_svg(svg, bounds, clip_bounds, transformation);
            }
        }
    }

    pub fn draw_raster(
        &mut self,
        image: core::Image,
        bounds: Rectangle,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let image = Image::Raster {
            image: core::Image {
                border_radius: image.border_radius
                    * transformation.scale_factor(),
                ..image
            },
            bounds: bounds * transformation,
            clip_bounds: clip_bounds * transformation,
        };

        self.images.push(image);
    }

    pub fn draw_svg(
        &mut self,
        svg: Svg,
        bounds: Rectangle,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let svg = Image::Vector {
            svg,
            bounds: bounds * transformation,
            clip_bounds: clip_bounds * transformation,
        };

        self.images.push(svg);
    }

    pub fn draw_primitive_group(
        &mut self,
        primitives: Vec<Primitive>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        self.primitives.push(Item::Group(
            primitives,
            clip_bounds * transformation,
            transformation,
        ));
    }

    pub fn draw_primitive_cache(
        &mut self,
        primitives: Arc<[Primitive]>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        self.primitives.push(Item::Cached(
            primitives,
            clip_bounds * transformation,
            transformation,
        ));
    }

    /// Pixels to restore when a layer enters or leaves a frame. A stack's
    /// hit shield paints nothing and its popup can occupy a small part of
    /// the window-sized clip.
    pub fn painted_bounds(&self) -> Vec<Rectangle> {
        if !self.images.is_empty()
            || !self.primitives.is_empty()
            || self.quads.iter().any(|(q, _)| q.shadow.color.a > 0.0)
        {
            return vec![self.bounds];
        }
        self.quads
            .iter()
            .filter_map(|(q, _)| {
                q.bounds.expand(1.0).intersection(&self.bounds)
            })
            .chain(self.text.iter().flat_map(|item| {
                item.as_slice()
                    .iter()
                    .filter_map(|text| self.text_bounds(item, text))
            }))
            .collect()
    }

    fn text_bounds(&self, item: &Item<Text>, text: &Text) -> Option<Rectangle> {
        (crate::text::clip_bounds(text) * item.transformation())
            .intersection(&item.clip_bounds())?
            .intersection(&self.bounds)
    }

    pub fn damage(previous: &Self, current: &Self) -> Vec<Rectangle> {
        if previous.bounds != current.bounds {
            let mut damage = previous.painted_bounds();
            damage.extend(current.painted_bounds());
            return damage;
        }

        // Inserting the blinking caret shifts later quads by one slot. Their
        // unchanged suffix still composites identically on the damaged pixels.
        let suffix = if previous.quads.len() != current.quads.len() {
            previous
                .quads
                .iter()
                .rev()
                .zip(current.quads.iter().rev())
                .take_while(|(a, b)| a == b)
                .count()
        } else {
            0
        };
        let mut damage = damage::list(
            &previous.quads[..previous.quads.len() - suffix],
            &current.quads[..current.quads.len() - suffix],
            |(quad, _)| {
                quad.bounds
                    .expand(1.0)
                    .intersection(&current.bounds)
                    .into_iter()
                    .collect()
            },
            |(quad_a, background_a), (quad_b, background_b)| {
                quad_a == quad_b && background_a == background_b
            },
        );

        let group_bounds = |item: &Item<Text>| -> Vec<Rectangle> {
            item.as_slice()
                .iter()
                .filter_map(|t| current.text_bounds(item, t))
                .collect()
        };
        let text = damage::diff(
            &previous.text,
            &current.text,
            group_bounds,
            |old, new| {
                if old.transformation() != new.transformation()
                    || old.clip_bounds() != new.clip_bounds()
                {
                    return group_bounds(old)
                        .into_iter()
                        .chain(group_bounds(new))
                        .collect();
                }
                if let (Item::Cached(a, ..), Item::Cached(b, ..)) = (old, new)
                    && Arc::ptr_eq(a, b)
                {
                    return Vec::new();
                }
                damage::list(
                    old.as_slice(),
                    new.as_slice(),
                    |t| current.text_bounds(new, t).into_iter().collect(),
                    Text::eq,
                )
            },
        );

        let primitives = damage::list(
            &previous.primitives,
            &current.primitives,
            |item| match item {
                Item::Live(primitive) => vec![primitive.visible_bounds()],
                Item::Group(primitives, group_bounds, transformation) => {
                    primitives
                        .as_slice()
                        .iter()
                        .map(Primitive::visible_bounds)
                        .map(|bounds| bounds * *transformation)
                        .filter_map(|bounds| bounds.intersection(group_bounds))
                        .collect()
                }
                Item::Cached(_primitives, bounds, _transformation) => {
                    vec![*bounds]
                }
            },
            |primitive_a, primitive_b| match (primitive_a, primitive_b) {
                (
                    Item::Cached(cache_a, bounds_a, transformation_a),
                    Item::Cached(cache_b, bounds_b, transformation_b),
                ) => {
                    Arc::ptr_eq(cache_a, cache_b)
                        && bounds_a == bounds_b
                        && transformation_a == transformation_b
                }
                _ => false,
            },
        );

        let images = damage::list(
            &previous.images,
            &current.images,
            |image| vec![image.bounds().expand(1.0)],
            Image::eq,
        );

        damage.extend(text);
        damage.extend(primitives);
        damage.extend(images);
        damage
    }
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            bounds: Rectangle::INFINITE,
            quads: Vec::new(),
            primitives: Vec::new(),
            text: Vec::new(),
            images: Vec::new(),
        }
    }
}

impl graphics::Layer for Layer {
    fn with_bounds(bounds: Rectangle) -> Self {
        Self {
            bounds,
            ..Self::default()
        }
    }

    fn bounds(&self) -> Rectangle {
        self.bounds
    }

    fn flush(&mut self) {}

    fn resize(&mut self, bounds: Rectangle) {
        self.bounds = bounds;
    }

    fn reset(&mut self) {
        self.bounds = Rectangle::INFINITE;

        self.quads.clear();
        self.primitives.clear();
        self.text.clear();
        self.images.clear();
    }

    fn start(&self) -> usize {
        if !self.quads.is_empty() {
            return 1;
        }

        if !self.primitives.is_empty() {
            return 2;
        }

        if !self.images.is_empty() {
            return 3;
        }

        if !self.text.is_empty() {
            return 4;
        }

        usize::MAX
    }

    fn end(&self) -> usize {
        if !self.text.is_empty() {
            return 4;
        }

        if !self.images.is_empty() {
            return 3;
        }

        if !self.primitives.is_empty() {
            return 2;
        }

        if !self.quads.is_empty() {
            return 1;
        }

        0
    }

    fn merge(&mut self, layer: &mut Self) {
        self.quads.append(&mut layer.quads);
        self.primitives.append(&mut layer.primitives);
        self.text.append(&mut layer.text);
        self.images.append(&mut layer.images);
    }
}

#[derive(Debug, Clone)]
pub enum Item<T> {
    Live(T),
    Group(Vec<T>, Rectangle, Transformation),
    Cached(Arc<[T]>, Rectangle, Transformation),
}

impl<T> Item<T> {
    pub fn transformation(&self) -> Transformation {
        match self {
            Item::Live(_) => Transformation::IDENTITY,
            Item::Group(_, _, transformation)
            | Item::Cached(_, _, transformation) => *transformation,
        }
    }

    pub fn clip_bounds(&self) -> Rectangle {
        match self {
            Item::Live(_) => Rectangle::INFINITE,
            Item::Group(_, clip_bounds, _)
            | Item::Cached(_, clip_bounds, _) => *clip_bounds,
        }
    }

    pub fn as_slice(&self) -> &[T] {
        match self {
            Item::Live(item) => std::slice::from_ref(item),
            Item::Group(group, _, _) => group.as_slice(),
            Item::Cached(cache, _, _) => cache,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_text_clip_follows_the_canvas_into_window_coordinates() {
        let canvas = Rectangle::with_size(crate::core::Size::new(640.0, 400.0));
        let transform = Transformation::translate(220.0, 128.0);
        let mut layer = Layer::default();
        layer.draw_text_group(Vec::new(), canvas, transform);
        layer.draw_text_cache(Arc::from([]), canvas, transform);
        for group in &layer.text {
            assert_eq!(group.clip_bounds(), canvas * transform);
        }
    }

    #[test]
    fn caret_visibility_only_damages_the_caret() {
        let mut initial = Layer::default();
        let add = |layer: &mut Layer, x: f32, width: f32| {
            layer.draw_quad(
                Quad {
                    bounds: Rectangle {
                        x,
                        y: 10.0,
                        width,
                        height: 18.0,
                    },
                    ..Default::default()
                },
                Background::Color(Color::WHITE),
                Transformation::IDENTITY,
            );
        };
        add(&mut initial, 10.0, 40.0);
        let mut focused = initial.clone();
        add(&mut focused, 22.0, 1.0);
        for layer in [&mut initial, &mut focused] {
            add(layer, 250.0, 600.0);
            add(layer, 900.0, 120.0);
        }
        let caret = Rectangle {
            x: 21.0,
            y: 9.0,
            width: 3.0,
            height: 20.0,
        };
        assert_eq!(Layer::damage(&initial, &focused), [caret]);
        assert_eq!(Layer::damage(&focused, &initial), [caret]);
        assert!(Layer::damage(&focused, &focused).is_empty());
    }
}
