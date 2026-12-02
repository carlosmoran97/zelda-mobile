use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    ptr::NonNull,
    rc::Weak,
};
use zelda_mobile::{
    graphics::{Bitmap, commands::DrawCommand},
    handheld::ScreenFit,
};

unsafe extern "C" {
    fn zelda_gpu_init() -> bool;
    fn zelda_gpu_exit();
    fn zelda_gpu_begin() -> bool;
    fn zelda_gpu_end();
    fn zelda_gpu_texture(pixels: *const u32, width: i32, height: i32) -> *mut c_void;
    fn zelda_gpu_texture_delete(texture: *mut c_void);
    fn zelda_gpu_fill(x: i32, y: i32, w: i32, h: i32, color: u32) -> bool;
    fn zelda_gpu_image(
        texture: *mut c_void,
        sx: i32,
        sy: i32,
        w: i32,
        h: i32,
        transform: i32,
        x: i32,
        y: i32,
        tinted: bool,
        color: u32,
    ) -> bool;
    fn zelda_gpu_present(display_width: i32) -> bool;
}

struct Texture {
    handle: NonNull<c_void>,
    pixels: Weak<Vec<u32>>,
    bytes: usize,
    last_used: u64,
}
impl Drop for Texture {
    fn drop(&mut self) {
        unsafe {
            zelda_gpu_texture_delete(self.handle.as_ptr());
        }
    }
}

pub struct Gpu {
    textures: HashMap<usize, Texture>,
    frame: u64,
}
// Finish a submitted frame even if a draw or texture allocation fails.
struct Frame;
impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            zelda_gpu_end();
        }
    }
}
impl Gpu {
    pub fn new() -> Result<Self, String> {
        if !unsafe { zelda_gpu_init() } {
            return Err("Initialize 3DS GPU".into());
        }
        Ok(Self {
            textures: HashMap::new(),
            frame: 0,
        })
    }
    fn texture(&mut self, image: &Bitmap) -> Result<NonNull<c_void>, String> {
        let key = image.pixels.identity();
        if let Some(texture) = self.textures.get_mut(&key) {
            texture.last_used = self.frame;
            return Ok(texture.handle);
        }
        let handle =
            NonNull::new(unsafe { zelda_gpu_texture(image.pixels.as_ptr(), image.w, image.h) })
                .ok_or_else(|| format!("Upload {}x{} GPU texture", image.w, image.h))?;
        self.textures.insert(
            key,
            Texture {
                handle,
                pixels: image.pixels.downgrade(),
                last_used: self.frame,
                bytes: (image.w.max(8) as usize).next_power_of_two()
                    * (image.h.max(8) as usize).next_power_of_two()
                    * 4,
            },
        );
        Ok(handle)
    }
    pub fn present(&mut self, commands: &[DrawCommand], fit: ScreenFit) -> Result<(), String> {
        if commands.len() >= 8192 {
            return Err("GPU drawing command buffer exhausted".into());
        }
        if !unsafe { zelda_gpu_begin() } {
            return Err("Begin GPU frame".into());
        }
        let _frame = Frame;
        self.frame += 1;
        // begin waits for the previous GPU frame, so freeing its textures is safe.
        self.textures.retain(|_, t| t.pixels.strong_count() > 0);
        let needed: HashSet<usize> = commands
            .iter()
            .filter_map(|c| match c {
                DrawCommand::Image { source, .. } => Some(source.pixels.identity()),
                _ => None,
            })
            .collect();
        let mut bytes: usize = self.textures.values().map(|t| t.bytes).sum();
        let mut missing = HashSet::new();
        for command in commands {
            if let DrawCommand::Image { source, .. } = command {
                let key = source.pixels.identity();
                if !self.textures.contains_key(&key) && missing.insert(key) {
                    bytes += (source.w.max(8) as usize).next_power_of_two()
                        * (source.h.max(8) as usize).next_power_of_two()
                        * 4;
                }
            }
        }
        let mut old: Vec<_> = self
            .textures
            .iter()
            .filter(|(key, _)| !needed.contains(key))
            .map(|(&key, t)| (t.last_used, key, t.bytes))
            .collect();
        old.sort_unstable();
        for (_, key, size) in old {
            if bytes <= 12 * 1024 * 1024 {
                break;
            }
            self.textures.remove(&key);
            bytes -= size;
        }
        for command in commands {
            let drawn = match command {
                DrawCommand::Fill { rect, color } => unsafe {
                    zelda_gpu_fill(rect.x, rect.y, rect.w, rect.h, *color)
                },
                DrawCommand::Image {
                    source,
                    region,
                    transform,
                    dest,
                    tint,
                } => {
                    let texture = self.texture(source)?;
                    unsafe {
                        zelda_gpu_image(
                            texture.as_ptr(),
                            region.x,
                            region.y,
                            region.w,
                            region.h,
                            *transform,
                            dest.x,
                            dest.y,
                            tint.is_some(),
                            tint.unwrap_or(0),
                        )
                    }
                }
            };
            if !drawn {
                return Err("GPU drawing command buffer exhausted".into());
            }
        }
        let width = match fit {
            ScreenFit::Fill => 400,
            ScreenFit::Aspect => (240 * 240 + 104) / 208,
        };
        if !unsafe { zelda_gpu_present(width) } {
            return Err("Present GPU canvas".into());
        }
        Ok(())
    }
}
impl Drop for Gpu {
    fn drop(&mut self) {
        // Beginning an empty frame waits for all previous GPU reads. Free
        // textures while the graphics context and linear allocator still exist.
        unsafe {
            if zelda_gpu_begin() {
                self.textures.clear();
                zelda_gpu_end();
            }
            zelda_gpu_exit();
        }
    }
}
