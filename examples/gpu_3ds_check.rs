//! Run the actual 3DS GPU and compare readback against the software renderer.
#![cfg_attr(target_os = "horizon", feature(allocator_api))]
#[cfg(target_os = "horizon")]
#[path = "../src/bin/zelda-3ds/gpu.rs"]
mod gpu;

#[cfg(target_os = "horizon")]
fn main() {
    use ctru::prelude::*;
    use std::{cell::RefCell, io::Write, rc::Rc};
    use zelda_mobile::{
        graphics::{Bitmap, Fonts, Graphics, Rect, commands::replay},
        handheld::ScreenFit,
    };
    unsafe extern "C" {
        fn zelda_gpu_readback(pixels: *mut u32) -> bool;
    }
    let gfx = Gfx::new().unwrap();
    let apt = Apt::new().unwrap();
    let mut hid = Hid::new().unwrap();
    let _console = Console::new(gfx.bottom_screen.borrow_mut());
    let _romfs = ctru::services::romfs::RomFS::new().unwrap();
    let mut gpu = gpu::Gpu::new().unwrap();
    let dir = std::path::Path::new("sdmc:/3ds/zelda-gpu-check");
    std::fs::create_dir_all(dir).unwrap();
    let mut report = String::new();
    let canvas = Rc::new(RefCell::new(Bitmap::new(240, 208)));
    let expected = Rc::new(RefCell::new(Bitmap::new(240, 208)));
    let mut g = Graphics::new(canvas);
    let list = g.record();
    let mut fonts = Fonts::new(std::path::Path::new("romfs:/")).unwrap();
    let source = Rc::new(RefCell::new(Bitmap {
        w: 17,
        h: 13,
        pixels: (0..221)
            .map(|n| {
                u32::from_le_bytes([
                    (n % 17 * 15) as u8,
                    (n / 17 * 19) as u8,
                    (n * 53) as u8,
                    [0, 63, 128, 191, 255][n % 5],
                ])
            })
            .collect(),
    }));
    for (index, name) in [
        "transforms",
        "filter1.png",
        "Filter4.png",
        "Dark.png",
        "retained",
    ]
    .iter()
    .enumerate()
    {
        g.reset();
        if index != 4 {
            g.color(0x29475d);
            g.fill_rect(0, 0, 240, 208);
            g.color(0xe99820);
            g.round_rect(7, 3, 222, 198, 24, 18);
            g.color(0x38794a);
            g.triangle(&[5, 180, 231, 160, 88, 9]);
            g.color(0xff0000);
            g.fill_rect(0, 0, 9, 9);
            g.color(0x00ff00);
            g.fill_rect(231, 0, 9, 9);
            g.color(0x0000ff);
            g.fill_rect(0, 199, 9, 9);
            g.color(0xffffff);
            g.fill_rect(231, 199, 9, 9);
            for t in 0..8 {
                g.set_clip(t * 29 + 2, 38, 21, 29);
                g.blit(
                    &source,
                    Rect {
                        x: 1,
                        y: 2,
                        w: 15,
                        h: 10,
                    },
                    t,
                    t * 29 + 7,
                    44,
                    1 | 2,
                )
                .unwrap();
            }
            g.reset();
            g.color(0x70aaff);
            for (row, size) in [13, 15, 17].into_iter().enumerate() {
                fonts.draw(
                    &mut g,
                    "Zelda GPU check 0123",
                    120,
                    80 + row as i32 * 23,
                    1,
                    size,
                    row == 1,
                );
            }
            if index > 0 {
                let image = Rc::new(RefCell::new(
                    Bitmap::load(&std::path::Path::new("romfs:/Images").join(name)).unwrap(),
                ));
                g.blit(
                    &image,
                    Rect {
                        x: 0,
                        y: 0,
                        w: 256,
                        h: 176,
                    },
                    0,
                    -8,
                    32,
                    0,
                )
                .unwrap();
            }
        } else {
            // No full clear: untouched pixels must survive and prior alpha
            // overlays must not be replayed a second time.
            g.color(0xff80a0);
            g.fill_rect(112, 96, 16, 16);
        }
        let commands = list.take();
        replay(&commands, expected.clone()).unwrap();
        gpu.present(&commands, ScreenFit::Fill).unwrap();
        let mut actual = Bitmap::new(240, 208);
        assert!(unsafe { zelda_gpu_readback(actual.pixels.as_mut_ptr()) });
        let mut wrong = 0;
        let mut maximum = 0;
        for (&a, &b) in actual.pixels.iter().zip(expected.borrow().pixels.iter()) {
            let error = a
                .to_le_bytes()
                .iter()
                .zip(b.to_le_bytes())
                .map(|(&a, b)| a.abs_diff(b))
                .max()
                .unwrap();
            maximum = maximum.max(error);
            wrong += (error > 1) as usize;
        }
        let line = format!("{name}: {wrong} wrong pixels, max error {maximum}\n");
        print!("{line}");
        report.push_str(&line);
        actual
            .save(&dir.join(format!("{index}-actual.png")))
            .unwrap();
        expected
            .borrow()
            .save(&dir.join(format!("{index}-expected.png")))
            .unwrap();
        std::fs::write(dir.join("report.txt"), &report).unwrap();
    }
    println!("\nChecks complete. START exits.");
    std::io::stdout().flush().unwrap();
    while apt.main_loop() {
        hid.scan_input();
        if hid.keys_down().contains(KeyPad::START) {
            break;
        }
        unsafe {
            ctru_sys::gfxFlushBuffers();
        }
        gfx.wait_for_vblank();
    }
}

#[cfg(not(target_os = "horizon"))]
fn main() {
    eprintln!("Build this diagnostic example for armv6k-nintendo-3ds with --features 3ds");
}
