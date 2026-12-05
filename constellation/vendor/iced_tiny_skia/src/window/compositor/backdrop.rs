use super::{Layer, Rectangle, Viewport, layer_damage, repaint_bounds};
use crate::core::Background;

/// A snapshot of the last composited document before a popup covered it.
/// Each surface retains at most one, for the lifetime of the overlay.
pub(super) struct Backdrop {
    pub layers: Vec<Layer>,
    pixels: Vec<u8>,
    scale: f32,
}

pub(super) struct Plan {
    pub base: Option<Rectangle>,
    pub overlay: Option<Rectangle>,
}

impl Backdrop {
    pub fn plan(
        cache: &mut Option<Self>,
        previous: &[Layer],
        current: &[Layer],
        pixels: &tiny_skia::PixmapMut<'_>,
        viewport: &Viewport,
    ) -> Option<Plan> {
        let bounds = Rectangle::with_size(viewport.logical_size());
        let scale = viewport.scale_factor();
        let split = cache.as_ref().map_or(previous.len(), |b| b.layers.len());
        if previous.len() < split
            || current.len() < split
            || cache.as_ref().is_some_and(|b| b.scale != scale)
        {
            *cache = None;
            return None;
        }
        let (old_base, old_overlay) = previous.split_at(split);
        let (new_base, new_overlay) = current.split_at(split);
        if cache.is_none() {
            // Only retain a bitmap for an appended popup above expensive artwork.
            let artwork =
                |l: &Layer| !l.primitives.is_empty() || !l.images.is_empty();
            if new_overlay.is_empty()
                || new_overlay.iter().any(artwork)
                || !old_base.iter().any(artwork)
            {
                return None;
            }
            if !new_overlay.iter().flat_map(|l| &l.quads)
                .any(|(_, background)| matches!(background, Background::Color(c) if c.a == 1.0))
            {
                return None;
            }
        }
        let overlay =
            repaint_bounds(layer_damage(old_overlay, new_overlay), bounds);
        if let Some(area) = overlay {
            let saved = cache.as_ref().map_or(old_base, |b| &b.layers);
            // Restoring rounded physical pixels is safe only where the document
            // still matches the captured frame, including its antialiased edges.
            let restored = area.expand(1.0 / scale);
            if layer_damage(saved, new_base)
                .iter()
                .any(|r| restored.intersects(r))
            {
                *cache = None;
                return None;
            }
        }
        if cache.is_none() {
            let mut copy = Vec::new();
            let bytes = pixels.as_ref().data();
            copy.try_reserve_exact(bytes.len()).ok()?;
            copy.extend_from_slice(bytes);
            *cache = Some(Self {
                layers: old_base.to_vec(),
                pixels: copy,
                scale,
            });
        }
        Some(Plan {
            base: repaint_bounds(layer_damage(old_base, new_base), bounds),
            overlay,
        })
    }

    pub fn restore(
        &self,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        region: Rectangle,
    ) {
        let r = region * self.scale;
        let stride = pixels.width() as usize * 4;
        let left = (r.x.floor() as usize * 4).min(stride);
        let right = ((r.x + r.width).ceil() as usize * 4).min(stride);
        let bottom =
            ((r.y + r.height).ceil() as usize).min(pixels.height() as usize);
        for y in r.y.floor() as usize..bottom {
            let span = y * stride + left..y * stride + right;
            pixels.data_mut()[span.clone()].copy_from_slice(&self.pixels[span]);
        }
    }
}
