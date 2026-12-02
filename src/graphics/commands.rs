//! Ordered drawing commands shared by the 3DS GPU and the software oracle.
use super::{Bitmap, Graphics, Rect, Surface};
use std::{
    cell::RefCell,
    ops::{Deref, DerefMut},
    rc::{Rc, Weak},
};

/// Copy-on-write pixels let queued draws keep the exact image version they saw.
/// A weak texture-cache reference also invalidates when pixels are modified.
#[derive(Clone, PartialEq, Debug)]
pub struct Pixels(Rc<Vec<u32>>);
impl Pixels {
    pub fn identity(&self) -> usize {
        Rc::as_ptr(&self.0) as usize
    }
    pub fn downgrade(&self) -> Weak<Vec<u32>> {
        Rc::downgrade(&self.0)
    }
}
impl From<Vec<u32>> for Pixels {
    fn from(pixels: Vec<u32>) -> Self {
        Self(Rc::new(pixels))
    }
}
impl FromIterator<u32> for Pixels {
    fn from_iter<T: IntoIterator<Item = u32>>(iter: T) -> Self {
        Vec::from_iter(iter).into()
    }
}
impl Deref for Pixels {
    type Target = Vec<u32>;
    fn deref(&self) -> &Vec<u32> {
        &self.0
    }
}
impl DerefMut for Pixels {
    fn deref_mut(&mut self) -> &mut Vec<u32> {
        Rc::make_mut(&mut self.0)
    }
}
impl<'a> IntoIterator for &'a Pixels {
    type Item = &'a u32;
    type IntoIter = std::slice::Iter<'a, u32>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

pub enum DrawCommand {
    Fill {
        rect: Rect,
        color: u32,
    },
    Image {
        source: Bitmap,
        region: Rect,
        transform: i32,
        dest: Rect,
        tint: Option<u32>,
    },
}
#[derive(Clone, Default)]
pub struct DrawList(Rc<RefCell<Vec<DrawCommand>>>);
impl DrawList {
    pub(super) fn push(&self, command: DrawCommand) {
        self.0.borrow_mut().push(command);
    }
    /// Drain only new drawing: the GPU canvas retains untouched pixels.
    pub fn take(&self) -> Vec<DrawCommand> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

/// Clip in logical pixel coordinates before submitting to the GPU. This avoids
/// rotated-screen scissor differences and preserves all eight MIDP transforms.
pub(super) fn clipped_source(r: Rect, t: i32, u: i32, v: i32, w: i32, h: i32) -> Rect {
    let (x, y, w, h) = match t {
        0 => (u, v, w, h),
        1 => (u, r.h - v - h, w, h),
        2 => (r.w - u - w, v, w, h),
        3 => (r.w - u - w, r.h - v - h, w, h),
        4 => (v, u, h, w),
        5 => (v, r.h - u - w, h, w),
        6 => (r.w - v - h, u, h, w),
        7 => (r.w - v - h, r.h - u - w, h, w),
        _ => unreachable!("validated transform"),
    };
    Rect {
        x: r.x + x,
        y: r.y + y,
        w,
        h,
    }
}

/// Software replay is used to compare the exact commands sent to the GPU with
/// the established renderer, including source mutation between queued draws.
pub fn replay(commands: &[DrawCommand], target: Surface) -> Result<(), String> {
    let mut g = Graphics::new(target);
    for command in commands {
        match command {
            DrawCommand::Fill { rect, color } => {
                g.color = *color;
                g.fill_rect(rect.x, rect.y, rect.w, rect.h);
            }
            DrawCommand::Image {
                source,
                region,
                transform,
                dest,
                tint,
            } => {
                g.blit_tinted(
                    &Rc::new(RefCell::new(source.clone())),
                    *region,
                    *transform,
                    dest.x,
                    dest.y,
                    0,
                    *tint,
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn surface(w: i32, h: i32) -> Surface {
        Rc::new(RefCell::new(Bitmap::new(w, h)))
    }

    #[test]
    fn recorded_transforms_clips_and_anchors_match_software() {
        let source = surface(7, 5);
        source.borrow_mut().pixels = (0..35).map(|n| 0xff000000 | (n * 731)).collect();
        for transform in 0..8 {
            for anchor in [0, 1 | 2, 8 | 32] {
                for clip in [
                    Rect {
                        x: 0,
                        y: 0,
                        w: 10,
                        h: 10,
                    },
                    Rect {
                        x: 3,
                        y: 2,
                        w: 2,
                        h: 4,
                    },
                ] {
                    let cpu = surface(10, 10);
                    let recorded = surface(10, 10);
                    let result = surface(10, 10);
                    let mut direct = Graphics::new(cpu.clone());
                    let mut queued = Graphics::new(recorded);
                    let list = queued.record();
                    for g in [&mut direct, &mut queued] {
                        g.tx = 1;
                        g.ty = -1;
                        g.set_clip(clip.x, clip.y, clip.w, clip.h);
                        g.blit(
                            &source,
                            Rect {
                                x: 1,
                                y: 1,
                                w: 5,
                                h: 3,
                            },
                            transform,
                            4,
                            4,
                            anchor,
                        )
                        .unwrap();
                    }
                    replay(&list.take(), result.clone()).unwrap();
                    assert_eq!(
                        cpu.borrow().pixels,
                        result.borrow().pixels,
                        "transform {transform}, anchor {anchor}"
                    );
                }
            }
        }
    }

    #[test]
    fn queued_sources_are_snapshots_and_mutations_invalidate_weak_cache_keys() {
        let source = surface(2, 2);
        let mut image = Graphics::new(source.clone());
        image.color(0xff0000);
        image.fill_rect(0, 0, 2, 2);
        let old = source.borrow().pixels.downgrade();
        let result = surface(4, 2);
        let mut g = Graphics::new(surface(4, 2));
        let list = g.record();
        let r = Rect {
            x: 0,
            y: 0,
            w: 2,
            h: 2,
        };
        g.blit(&source, r, 0, 0, 0, 0).unwrap();
        image.color(0x0000ff);
        image.fill_rect(0, 0, 2, 2);
        g.blit(&source, r, 0, 2, 0, 0).unwrap();
        let commands = list.take();
        replay(&commands, result.clone()).unwrap();
        assert_eq!(
            &result.borrow().pixels[..4],
            &[0xff0000ff, 0xff0000ff, 0xffff0000, 0xffff0000]
        );
        drop(commands);
        assert!(old.upgrade().is_none());
        let weak = source.borrow().pixels.downgrade();
        source.borrow_mut().pixels[0] = 0;
        assert!(
            weak.upgrade().is_none(),
            "even an otherwise unshared image invalidates its GPU cache entry"
        );
        assert!(
            list.take().is_empty(),
            "draining does not replay old translucent draws"
        );
    }

    #[test]
    fn recorded_shapes_preserve_integer_coverage_and_draw_order() {
        let cpu = surface(32, 24);
        let result = surface(32, 24);
        let mut direct = Graphics::new(cpu.clone());
        let mut queued = Graphics::new(surface(32, 24));
        let list = queued.record();
        for g in [&mut direct, &mut queued] {
            g.tx = 2;
            g.ty = 1;
            g.set_clip(1, 1, 26, 20);
            g.color(0x203040);
            g.fill_rect(-10, -10, 80, 80);
            g.color(0xff0000);
            g.draw_line(-2, 1, 30, 19);
            g.draw_rect(4, 2, 12, 9);
            g.color(0x00ff00);
            g.triangle(&[1, 2, 26, 7, 8, 22]);
            g.color(0x0000ff);
            g.round_rect(8, 4, 20, 14, 10, 8);
        }
        replay(&list.take(), result.clone()).unwrap();
        assert_eq!(cpu.borrow().pixels, result.borrow().pixels);
    }
}
