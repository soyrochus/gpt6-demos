use crate::core::{Color, Rectangle, Size};
use crate::graphics::compositor::{self, Information};
use crate::graphics::damage;
use crate::graphics::error::{self, Error};
use crate::graphics::{self, Shell, Viewport};
use crate::{Layer, Renderer, Settings};

use std::collections::VecDeque;
use std::num::NonZeroU32;

mod backdrop;
use backdrop::Backdrop;

pub struct Compositor {
    context: softbuffer::Context<Box<dyn compositor::Display>>,
    settings: Settings,
}

pub struct Surface {
    window: softbuffer::Surface<
        Box<dyn compositor::Display>,
        Box<dyn compositor::Window>,
    >,
    clip_mask: tiny_skia::Mask,
    layer_stack: VecDeque<Vec<Layer>>,
    backdrop: Option<Backdrop>,
    background_color: Color,
    max_age: u8,
}

impl crate::graphics::Compositor for Compositor {
    type Renderer = Renderer;
    type Surface = Surface;

    async fn with_backend(
        settings: graphics::Settings,
        display: impl compositor::Display,
        _compatible_window: impl compositor::Window,
        _shell: Shell,
        backend: Option<&str>,
    ) -> Result<Self, Error> {
        match backend {
            None | Some("tiny-skia") | Some("tiny_skia") => {
                Ok(new(settings.into(), display))
            }
            Some(backend) => Err(Error::GraphicsAdapterNotFound {
                backend: "tiny-skia",
                reason: error::Reason::DidNotMatch {
                    preferred_backend: backend.to_owned(),
                },
            }),
        }
    }

    fn create_renderer(&self) -> Self::Renderer {
        Renderer::new(
            self.settings.default_font,
            self.settings.default_text_size,
        )
    }

    fn create_surface<W: compositor::Window + Clone>(
        &mut self,
        window: W,
        width: u32,
        height: u32,
    ) -> Self::Surface {
        let window = softbuffer::Surface::new(
            &self.context,
            Box::new(window.clone()) as _,
        )
        .expect("Create softbuffer surface for window");

        let mut surface = Surface {
            window,
            clip_mask: tiny_skia::Mask::new(1, 1).expect("Create clip mask"),
            layer_stack: VecDeque::new(),
            backdrop: None,
            background_color: Color::BLACK,
            max_age: 0,
        };

        if width > 0 && height > 0 {
            self.configure_surface(&mut surface, width, height);
        }

        surface
    }

    fn configure_surface(
        &mut self,
        surface: &mut Self::Surface,
        width: u32,
        height: u32,
    ) {
        surface
            .window
            .resize(
                NonZeroU32::new(width).expect("Non-zero width"),
                NonZeroU32::new(height).expect("Non-zero height"),
            )
            .expect("Resize surface");

        surface.clip_mask =
            tiny_skia::Mask::new(width, height).expect("Create clip mask");
        surface.layer_stack.clear();
        surface.backdrop = None;
    }

    fn information(&self) -> Information {
        Information {
            adapter: String::from("CPU"),
            backend: String::from("tiny-skia"),
        }
    }

    fn present(
        &mut self,
        renderer: &mut Self::Renderer,
        surface: &mut Self::Surface,
        viewport: &Viewport,
        background_color: Color,
        on_pre_present: impl FnOnce(),
    ) -> Result<(), compositor::SurfaceError> {
        present(
            renderer,
            surface,
            viewport,
            background_color,
            on_pre_present,
        )
    }

    fn screenshot(
        &mut self,
        renderer: &mut Self::Renderer,
        viewport: &Viewport,
        background_color: Color,
    ) -> Vec<u8> {
        screenshot(renderer, viewport, background_color)
    }
}

pub fn new(
    settings: Settings,
    display: impl compositor::Display,
) -> Compositor {
    #[allow(unsafe_code)]
    let context = softbuffer::Context::new(Box::new(display) as _)
        .expect("Create softbuffer context");

    Compositor { context, settings }
}

pub fn present(
    renderer: &mut Renderer,
    surface: &mut Surface,
    viewport: &Viewport,
    background_color: Color,
    on_pre_present: impl FnOnce(),
) -> Result<(), compositor::SurfaceError> {
    let physical_size = viewport.physical_size();

    let mut buffer = surface
        .window
        .buffer_mut()
        .map_err(|_| compositor::SurfaceError::Lost)?;

    if surface.background_color != background_color {
        surface.layer_stack.clear();
        surface.backdrop = None;
        surface.background_color = background_color;
    }
    let last_layers = {
        let age = buffer.age();

        surface.max_age = surface.max_age.max(age);
        surface.layer_stack.truncate(surface.max_age as usize);

        if age > 0 {
            surface.layer_stack.get(age as usize - 1)
        } else {
            None
        }
    };

    let bounds = Rectangle::with_size(viewport.logical_size());
    let current = renderer.layers();
    let layer_count = current.len();
    let mut pixels = tiny_skia::PixmapMut::from_bytes(
        bytemuck::cast_slice_mut(&mut buffer),
        physical_size.width,
        physical_size.height,
    )
    .expect("Create pixel map");

    let plan = last_layers.and_then(|previous| {
        Backdrop::plan(
            &mut surface.backdrop,
            previous,
            current,
            &pixels,
            viewport,
        )
    });
    let repaint = match (&plan, last_layers) {
        (Some(plan), _) => plan.base,
        (None, Some(previous)) => {
            repaint_bounds(layer_damage(previous, current), bounds)
        }
        (None, None) => Some(bounds),
    };
    let repaint = repaint.map(|r| include_vector_scenes(r, current, bounds));
    surface.layer_stack.push_front(current.to_vec());

    if repaint.is_some() {
        renderer.draw(
            &mut pixels,
            &mut surface.clip_mask,
            viewport,
            repaint.as_slice(),
            background_color,
        );
    }
    if let (Some(plan), Some(backdrop)) = (plan, &surface.backdrop)
        && let Some(region) = plan.overlay
    {
        backdrop.restore(&mut pixels, region);
        renderer.draw_layers(
            &mut pixels,
            &mut surface.clip_mask,
            viewport,
            &[region],
            backdrop.layers.len(),
            None,
        );
    }
    if surface
        .backdrop
        .as_ref()
        .is_some_and(|b| layer_count <= b.layers.len())
    {
        surface.backdrop = None;
    }

    on_pre_present();
    buffer.present().map_err(|_| compositor::SurfaceError::Lost)
}

fn layer_damage(old: &[Layer], new: &[Layer]) -> Vec<Rectangle> {
    damage::diff(old, new, Layer::painted_bounds, Layer::damage)
}

// A partially masked Tiny-Skia path can differ by one color level from its
// unmasked antialiased edge. When a snapshot is unavailable, redraw any
// intersecting cached vector scene with its original clip. Menu-only paints
// restore the graph pixels verbatim and bypass this path.
fn include_vector_scenes(
    mut area: Rectangle,
    layers: &[Layer],
    viewport: Rectangle,
) -> Rectangle {
    loop {
        let before = area;
        for layer in layers {
            for item in &layer.primitives {
                if let crate::layer::Item::Cached(_, bounds, _) = item
                    && let Some(scene) = bounds
                        .intersection(&layer.bounds)
                        .and_then(|r| r.intersection(&viewport))
                    && area.intersects(&scene)
                    && !scene.is_within(&area)
                {
                    area = area.union(&scene);
                }
            }
        }
        if area == before {
            return area;
        }
    }
}

fn repaint_bounds(
    damage: Vec<Rectangle>,
    viewport: Rectangle,
) -> Option<Rectangle> {
    // Each region traverses intersecting layers again, including the canvas gradient.
    damage::group(damage, viewport)
        .into_iter()
        .reduce(|a, b| a.union(&b))
}

pub fn screenshot(
    renderer: &mut Renderer,
    viewport: &Viewport,
    background_color: Color,
) -> Vec<u8> {
    let size = viewport.physical_size();

    let mut offscreen_buffer: Vec<u32> =
        vec![0; size.width as usize * size.height as usize];

    let mut clip_mask = tiny_skia::Mask::new(size.width, size.height)
        .expect("Create clip mask");

    renderer.draw(
        &mut tiny_skia::PixmapMut::from_bytes(
            bytemuck::cast_slice_mut(&mut offscreen_buffer),
            size.width,
            size.height,
        )
        .expect("Create offscreen pixel map"),
        &mut clip_mask,
        viewport,
        &[Rectangle::with_size(Size::new(
            size.width as f32,
            size.height as f32,
        ))],
        background_color,
    );

    offscreen_buffer.iter().fold(
        Vec::with_capacity(offscreen_buffer.len() * 4),
        |mut acc, pixel| {
            const A_MASK: u32 = 0xFF_00_00_00;
            const R_MASK: u32 = 0x00_FF_00_00;
            const G_MASK: u32 = 0x00_00_FF_00;
            const B_MASK: u32 = 0x00_00_00_FF;

            let a = ((A_MASK & pixel) >> 24) as u8;
            let r = ((R_MASK & pixel) >> 16) as u8;
            let g = ((G_MASK & pixel) >> 8) as u8;
            let b = (B_MASK & pixel) as u8;

            acc.extend([r, g, b, a]);
            acc
        },
    )
}

#[cfg(test)]
mod repaint_tests;
