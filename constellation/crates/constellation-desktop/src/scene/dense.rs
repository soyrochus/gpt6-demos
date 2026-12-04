//! Dense scenes use a single CPU image for ordinary geometry. This avoids
//! thousands of per-shape compositing operations on the Tiny-Skia backend.
use iced::{Color, Point, Size, widget::image::Handle};

pub struct Raster {
    width: i32,
    height: i32,
    pixels: Vec<u8>,
}
impl Raster {
    pub fn new(size: Size, background: Color) -> Option<Self> {
        let w = size.width.ceil() as i32;
        let h = size.height.ceil() as i32;
        if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
            return None;
        }
        Some(Self {
            width: w,
            height: h,
            pixels: background.into_rgba8().repeat((w * h) as usize),
        })
    }
    fn pixel(&mut self, x: i32, y: i32, rgba: [u8; 4]) {
        let i = ((y * self.width + x) * 4) as usize;
        self.pixels[i..i + 4].copy_from_slice(&rgba)
    }
    pub fn line(&mut self, start: Point, end: Point, color: Color) {
        let v = end - start;
        let mut lo = 0.0_f32;
        let mut hi = 1.0_f32;
        for (dir, offset) in [
            (-v.x, start.x),
            (v.x, (self.width - 1) as f32 - start.x),
            (-v.y, start.y),
            (v.y, (self.height - 1) as f32 - start.y),
        ] {
            if dir == 0. {
                if offset < 0. {
                    return;
                }
            } else if dir < 0. {
                lo = lo.max(offset / dir)
            } else {
                hi = hi.min(offset / dir)
            }
        }
        if lo > hi {
            return;
        }
        let a = start + v * lo;
        let b = start + v * hi;
        let clipped = |p: Point| {
            (
                (p.x.round() as i32).clamp(0, self.width - 1),
                (p.y.round() as i32).clamp(0, self.height - 1),
            )
        };
        let (mut x, mut y) = clipped(a);
        let (end_x, end_y) = clipped(b);
        let dx = (end_x - x).abs();
        let dy = -(end_y - y).abs();
        let sx = (end_x - x).signum();
        let sy = (end_y - y).signum();
        let mut error = dx + dy;
        let rgba = color.into_rgba8();
        loop {
            if (0..self.width).contains(&x) && (0..self.height).contains(&y) {
                self.pixel(x, y, rgba)
            }
            if x == end_x && y == end_y {
                break;
            }
            let twice = 2 * error;
            if twice >= dy {
                error += dy;
                x += sx
            }
            if twice <= dx {
                error += dx;
                y += sy
            }
        }
    }
    pub fn disc(&mut self, center: Point, r: f32, color: Color) {
        if center.x < -r
            || center.y < -r
            || center.x > self.width as f32 + r
            || center.y > self.height as f32 + r
        {
            return;
        }
        let (x, y) = (center.x.round() as i32, center.y.round() as i32);
        let r = r.round() as i32;
        let rgba = color.into_rgba8();
        for row in (y - r).max(0)..=(y + r).min(self.height - 1) {
            let dx = ((r * r - (row - y) * (row - y)) as f32).sqrt() as i32;
            for col in (x - dx).max(0)..=(x + dx).min(self.width - 1) {
                self.pixel(col, row, rgba)
            }
        }
    }
    pub fn image(self) -> Handle {
        Handle::from_rgba(self.width as u32, self.height as u32, self.pixels)
    }
}
