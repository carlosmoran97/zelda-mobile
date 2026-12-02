//! Portable parts of the 3DS host, including recoverable SD saves.
use crate::storage::{RecordStore, decode_record};
use std::{cell::RefCell, fs, io::Write, path::PathBuf};

/// FAT/3DS rename does not replace an existing file. Keep the last complete
/// record until its replacement is flushed, closed, and installed.
pub struct SdRecords {
    root: PathBuf,
    error: RefCell<Option<String>>,
}

impl SdRecords {
    pub fn new(root: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&root).map_err(|e| format!("Create save folder: {e}"))?;
        let store = Self {
            root,
            error: RefCell::new(None),
        };
        // Fail visibly before starting a game on a missing/read-only SD card.
        let probe = store.root.join("write-test.tmp");
        let mut file =
            fs::File::create(&probe).map_err(|e| format!("SD card is not writable: {e}"))?;
        file.write_all(b"Zelda Mobile").map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| format!("Flush SD card: {e}"))?;
        drop(file);
        fs::remove_file(probe).map_err(|e| e.to_string())?;
        Ok(store)
    }

    pub fn take_error(&self) -> Option<String> {
        self.error.borrow_mut().take()
    }

    fn checked<T>(&self, result: Result<T, String>) -> Result<T, String> {
        if let Err(error) = &result {
            *self.error.borrow_mut() = Some(error.clone());
        }
        result
    }

    fn path(&self, name: &str, suffix: &str) -> Result<PathBuf, String> {
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("Invalid save record name".into());
        }
        Ok(self.root.join(format!("{name}.rms{suffix}")))
    }

    fn read_valid(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let mut failure = None;
        for suffix in ["", ".bak"] {
            match fs::read(self.path(name, suffix)?) {
                Ok(bytes) => match decode_record(&bytes) {
                    Ok(_) => return Ok(Some(bytes)),
                    Err(e) => failure = Some(e),
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => failure = Some(e.to_string()),
            }
        }
        match failure {
            Some(e) => Err(e),
            None => Ok(None),
        }
    }

    fn replace(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        decode_record(bytes)?;
        let path = self.path(name, "")?;
        let backup = self.path(name, ".bak")?;
        let pending = self.path(name, ".tmp")?;
        let mut file = fs::File::create(&pending).map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        // Only rotate a valid primary. A recovered backup must survive a
        // subsequent interrupted save when the primary is absent or damaged.
        if fs::read(&path)
            .ok()
            .is_some_and(|b| decode_record(&b).is_ok())
        {
            remove_if_present(&backup)?;
            fs::rename(&path, &backup).map_err(|e| e.to_string())?;
        } else {
            remove_if_present(&path)?;
        }
        fs::rename(&pending, &path).map_err(|e| e.to_string())?;
        if fs::read(&path).map_err(|e| e.to_string())? != bytes {
            return Err("SD save verification failed".into());
        }
        Ok(())
    }
}

fn remove_if_present(path: &std::path::Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

impl RecordStore for SdRecords {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        self.checked(self.read_valid(name))
    }
    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.checked(self.replace(name, bytes))
    }
    fn delete(&self, name: &str) -> Result<(), String> {
        self.checked((|| {
            // Delete backup first, so an interrupted delete cannot resurrect it.
            for suffix in [".bak", ".tmp", ""] {
                remove_if_present(&self.path(name, suffix)?)?;
            }
            Ok(())
        })())
    }
    fn list(&self) -> Result<Vec<String>, String> {
        self.checked((|| {
            let mut names = Vec::new();
            for entry in fs::read_dir(&self.root).map_err(|e| e.to_string())? {
                let filename = entry.map_err(|e| e.to_string())?.file_name();
                let filename = filename.to_string_lossy();
                if let Some(name) = filename
                    .strip_suffix(".rms")
                    .or_else(|| filename.strip_suffix(".rms.bak"))
                {
                    if !names.iter().any(|s| s == name) {
                        names.push(name.to_owned());
                    }
                }
            }
            names.sort();
            Ok(names)
        })())
    }
}

// The original room is 176 pixels tall beneath a 32-pixel HUD. Rendering the
// game at this height also positions menus and dialogue inside the visible area.
pub const GAME_VIEWPORT: (i32, i32) = (240, 208);

#[derive(Clone, Copy, Default)]
pub enum ScreenFit {
    #[default]
    Fill,
    Aspect,
}

impl ScreenFit {
    pub fn toggle(&mut self) {
        *self = match self {
            Self::Fill => Self::Aspect,
            Self::Aspect => Self::Fill,
        };
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Fill => "Full screen",
            Self::Aspect => "Original proportions",
        }
    }
}

/// Scale the entire compact canvas into the rotated 400x240 BGR framebuffer.
/// Fill uses every screen pixel; Aspect fits without cutting off any content.
pub fn top_frame(pixels: &[u32], output: &mut [u8], fit: ScreenFit) {
    let (width, height) = (GAME_VIEWPORT.0 as usize, GAME_VIEWPORT.1 as usize);
    let display_width = match fit {
        ScreenFit::Fill => 400,
        ScreenFit::Aspect => (width * 240 + height / 2) / height,
    };
    let left = (400 - display_width) / 2;
    output.fill(0);
    for x in 0..display_width {
        for y in 0..240 {
            let [r, g, b, _] =
                pixels[(y * height / 240) * width + x * width / display_width].to_le_bytes();
            let offset = ((x + left) * 240 + (239 - y)) * 3;
            output[offset..offset + 3].copy_from_slice(&[b, g, r]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::encode_record;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
    fn store() -> SdRecords {
        SdRecords::new(std::env::temp_dir().join(format!(
            "zelda-sd-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        )))
        .unwrap()
    }
    #[test]
    fn all_three_slots_survive_overwrite_and_reopen() {
        let store = store();
        for name in ["ZeldaSave", "ZeldaSave2", "ZeldaSave3"] {
            store.write(name, &encode_record(b"old")).unwrap();
            store.write(name, &encode_record(name.as_bytes())).unwrap();
        }
        let root = store.root.clone();
        drop(store);
        let store = SdRecords::new(root.clone()).unwrap();
        assert_eq!(store.list().unwrap().len(), 3);
        for name in store.list().unwrap() {
            assert_eq!(
                decode_record(&store.read(&name).unwrap().unwrap()).unwrap(),
                name.as_bytes()
            );
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn interrupted_and_damaged_replacements_recover_last_complete_save() {
        let store = store();
        store.write("ZeldaSave", &encode_record(b"old")).unwrap();
        store.write("ZeldaSave", &encode_record(b"new")).unwrap();
        fs::remove_file(store.path("ZeldaSave", "").unwrap()).unwrap();
        fs::write(store.path("ZeldaSave", ".tmp").unwrap(), b"unfinished").unwrap();
        assert_eq!(
            store.read("ZeldaSave").unwrap(),
            Some(encode_record(b"old"))
        );
        fs::write(store.path("ZeldaSave", "").unwrap(), b"broken").unwrap();
        assert_eq!(
            store.read("ZeldaSave").unwrap(),
            Some(encode_record(b"old"))
        );
        store
            .write("ZeldaSave", &encode_record(b"recovered"))
            .unwrap();
        assert_eq!(
            store.read("ZeldaSave").unwrap(),
            Some(encode_record(b"recovered"))
        );
        store.delete("ZeldaSave").unwrap();
        assert!(store.read("ZeldaSave").unwrap().is_none());
        fs::remove_dir_all(&store.root).unwrap();
    }
    #[test]
    fn write_failures_are_reported_even_when_legacy_game_catches_them() {
        let store = store();
        fs::create_dir(store.path("ZeldaSave", ".tmp").unwrap()).unwrap();
        assert!(
            store
                .write("ZeldaSave", &encode_record(b"progress"))
                .is_err()
        );
        assert!(store.take_error().is_some());
        assert!(store.take_error().is_none());
        fs::remove_dir_all(&store.root).unwrap();
    }
    #[test]
    fn fill_uses_the_whole_screen_and_preserves_all_four_canvas_corners() {
        let mut pixels = vec![u32::from_le_bytes([1, 2, 3, 255]); 240 * 208];
        pixels[0] = u32::from_le_bytes([10, 20, 30, 255]);
        pixels[239] = u32::from_le_bytes([40, 50, 60, 255]);
        pixels[207 * 240] = u32::from_le_bytes([70, 80, 90, 255]);
        pixels[208 * 240 - 1] = u32::from_le_bytes([100, 110, 120, 255]);
        let mut frame = vec![0; 400 * 240 * 3];
        top_frame(&pixels, &mut frame, ScreenFit::Fill);
        let pixel = |x: usize, y: usize| &frame[(x * 240 + 239 - y) * 3..][..3];
        assert_eq!(pixel(0, 0), &[30, 20, 10]);
        assert_eq!(pixel(399, 0), &[60, 50, 40]);
        assert_eq!(pixel(0, 239), &[90, 80, 70]);
        assert_eq!(pixel(399, 239), &[120, 110, 100]);
        assert!(frame.chunks_exact(3).all(|p| p != [0, 0, 0]));
    }
    #[test]
    fn aspect_mode_uses_the_full_height_with_small_centered_side_borders() {
        let pixels = vec![u32::from_le_bytes([1, 2, 3, 255]); 240 * 208];
        let mut frame = vec![255; 400 * 240 * 3];
        top_frame(&pixels, &mut frame, ScreenFit::Aspect);
        let pixel = |x: usize, y: usize| &frame[(x * 240 + 239 - y) * 3..][..3];
        assert_eq!(pixel(60, 0), &[0, 0, 0]);
        assert_eq!(pixel(61, 0), &[3, 2, 1]);
        assert_eq!(pixel(337, 239), &[3, 2, 1]);
        assert_eq!(pixel(338, 239), &[0, 0, 0]);
    }
}
