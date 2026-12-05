use super::{Rectangle, repaint_bounds};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    Rectangle {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn empty_or_offscreen_damage_needs_no_paint() {
    let viewport = rect(0., 0., 1200., 800.);
    assert_eq!(repaint_bounds(vec![], viewport), None);
    assert_eq!(
        repaint_bounds(vec![rect(-40., 10., 20., 20.)], viewport),
        None
    );
}

#[test]
fn single_region_is_clipped_in_logical_coordinates() {
    let viewport = rect(0., 0., 1200., 800.);
    let single = rect(17.5, 26.25, 40., 50.);
    assert_eq!(repaint_bounds(vec![single], viewport), Some(single));
    assert_eq!(
        repaint_bounds(vec![rect(-5., 10., 30., 20.)], viewport),
        Some(rect(0., 10., 25., 20.))
    );
}

#[test]
fn overlapping_nested_and_distant_changes_share_one_paint() {
    let viewport = rect(0., 0., 1200., 800.);
    let outer = rect(10., 10., 100., 80.);
    let nested = rect(20., 20., 10., 10.);
    let overlap = rect(70., 50., 80., 75.);
    let distant = rect(1080., 740., 50., 30.);
    assert_eq!(repaint_bounds(vec![outer, nested], viewport), Some(outer));
    assert_eq!(
        repaint_bounds(vec![outer, overlap], viewport),
        Some(rect(10., 10., 140., 115.))
    );
    assert_eq!(
        repaint_bounds(vec![outer, distant], viewport),
        Some(rect(10., 10., 1120., 760.))
    );
}

#[test]
fn popup_backdrop_expires_when_the_covered_document_changes() {
    use super::{Backdrop, Layer};
    use crate::core::{
        Background, Color, Size, Transformation, renderer::Quad,
    };
    use crate::graphics::Viewport;
    let viewport = Viewport::with_physical_size(Size::new(100, 80), 1.25);
    let mut bitmap = tiny_skia::Pixmap::new(100, 80).unwrap();
    let mut base = Layer::default();
    base.draw_primitive_cache(
        [].into(),
        rect(0., 0., 80., 64.),
        Transformation::IDENTITY,
    );
    let mut popup = Layer::default();
    let quad = Quad {
        bounds: rect(8., 6., 30., 20.),
        ..Quad::default()
    };
    popup.draw_quad(
        quad,
        Background::Color(Color::WHITE),
        Transformation::IDENTITY,
    );
    let open = [base.clone(), popup.clone()];
    let mut cache = None;
    let plan = Backdrop::plan(
        &mut cache,
        std::slice::from_ref(&base),
        &open,
        &bitmap.as_mut(),
        &viewport,
    )
    .unwrap();
    assert!(plan.base.is_none());
    assert_eq!(plan.overlay, Some(quad.bounds.expand(1.)));
    let original = cache.as_ref().unwrap();
    bitmap.data_mut().fill(255);
    original.restore(&mut bitmap.as_mut(), rect(1., 2., 2., 2.));
    for (i, p) in bitmap.data().chunks_exact(4).enumerate() {
        let inside = (1..4).contains(&(i % 100)) && (2..5).contains(&(i / 100));
        assert_eq!(p, if inside { &[0; 4] } else { &[255; 4] });
    }
    let plan = Backdrop::plan(
        &mut cache,
        &open,
        std::slice::from_ref(&base),
        &bitmap.as_mut(),
        &viewport,
    )
    .unwrap();
    assert!(plan.base.is_none());
    assert_eq!(plan.overlay, Some(quad.bounds.expand(1.)));
    base.draw_quad(
        quad,
        Background::Color(Color::BLACK),
        Transformation::IDENTITY,
    );
    assert!(
        Backdrop::plan(&mut cache, &open, &[base], &bitmap.as_mut(), &viewport)
            .is_none()
    );
    assert!(cache.is_none());
}
