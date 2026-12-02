#[path = "audio.rs"]
mod audio;

use ctru::{
    prelude::*,
    services::gfx::{Flush, Screen, Swap},
};
use std::{
    cell::{Cell, RefCell},
    io::Write,
    rc::Rc,
    time::Instant,
};
use zelda_mobile::{
    assets::FileAssets,
    engine::Game,
    handheld::{GAME_VIEWPORT, ScreenFit, SdRecords, top_frame},
    input::Action,
};

struct Session {
    game: RefCell<Game>,
    records: Rc<SdRecords>,
    status: RefCell<String>,
    resumed: Cell<bool>,
    audio_ready: Cell<bool>,
}

impl Session {
    fn save(&self) -> bool {
        self.records.take_error();
        let result = self.game.borrow_mut().checkpoint();
        let error = result.err().or_else(|| self.records.take_error());
        *self.status.borrow_mut() = match error {
            Some(e) => format!("SAVE FAILED: {e}"),
            None => "Progress saved to SD card.".to_owned(),
        };
        !self.status.borrow().starts_with("SAVE FAILED")
    }
}

// libctru invokes these hooks synchronously from aptMainLoop, while no game
// borrow is held. The Box keeps user_data stable until the hook is unregistered.
unsafe extern "C" fn app_hook(kind: ctru_sys::APT_HookType, user_data: *mut std::ffi::c_void) {
    let session = unsafe { &*(user_data as *const Session) };
    if matches!(
        kind,
        ctru_sys::APTHOOK_ONSUSPEND | ctru_sys::APTHOOK_ONSLEEP | ctru_sys::APTHOOK_ONEXIT
    ) {
        session.save();
        if session.audio_ready.get() {
            unsafe {
                ctru_sys::ndspSetMasterVol(0.0);
            }
        }
    }
    if matches!(
        kind,
        ctru_sys::APTHOOK_ONRESTORE | ctru_sys::APTHOOK_ONWAKEUP
    ) {
        session.resumed.set(true);
        if session.audio_ready.get() {
            unsafe {
                ctru_sys::ndspSetMasterVol(1.0);
            }
        }
    }
}

struct Hook(ctru_sys::aptHookCookie);
impl Drop for Hook {
    fn drop(&mut self) {
        unsafe {
            ctru_sys::aptUnhook(&mut self.0);
        }
    }
}

pub fn main() {
    let gfx = Gfx::new().expect("3DS graphics");
    ctru::set_panic_hook(true);
    let apt = Apt::new().expect("3DS applet service");
    let mut hid = Hid::new().expect("3DS input");
    let console = Console::new(gfx.bottom_screen.borrow_mut());
    println!("Zelda Mobile beta 4\n\nLoading...");
    if let Err(error) = run(&gfx, &apt, &mut hid) {
        console.clear();
        println!("Zelda Mobile\n\n{error}\n\nPress START to exit.");
        while apt.main_loop() {
            hid.scan_input();
            if hid.keys_down().contains(KeyPad::START) {
                break;
            }
            gfx.wait_for_vblank();
        }
    }
}

fn run(gfx: &Gfx, apt: &Apt, hid: &mut Hid) -> Result<(), String> {
    // The default libctru init mounts sdmc; assets are bundled in the CIA.
    let _romfs =
        ctru::services::romfs::RomFS::new().map_err(|e| format!("Open game assets: {e}"))?;
    let records = Rc::new(SdRecords::new("sdmc:/3ds/zelda-mobile/saves".into())?);
    let game = Game::with_viewport(
        Rc::new(FileAssets("romfs:/".into())),
        records.clone(),
        GAME_VIEWPORT,
        false,
    )?;
    let session = Box::new(Session {
        game: RefCell::new(game),
        records,
        status: RefCell::new("Choose one of the three save slots.".into()),
        resumed: Cell::new(false),
        audio_ready: Cell::new(false),
    });
    let mut cookie = Box::new(Hook(Default::default()));
    unsafe {
        ctru_sys::aptHook(
            &mut cookie.0,
            Some(app_hook),
            (&*session as *const Session).cast_mut().cast(),
        );
    }
    let mut audio = match audio::Audio::new() {
        Ok(audio) => {
            session.audio_ready.set(true);
            Some(audio)
        }
        Err(e) => {
            *session.status.borrow_mut() = e;
            None
        }
    };
    let mapping = [
        (KeyPad::DPAD_UP | KeyPad::CPAD_UP, Action::Up),
        (KeyPad::DPAD_DOWN | KeyPad::CPAD_DOWN, Action::Down),
        (KeyPad::DPAD_LEFT | KeyPad::CPAD_LEFT, Action::Left),
        (KeyPad::DPAD_RIGHT | KeyPad::CPAD_RIGHT, Action::Right),
        (KeyPad::A, Action::Primary),
        (KeyPad::B, Action::Secondary),
        (KeyPad::START, Action::Menu),
        (KeyPad::L, Action::SoftLeft),
        (KeyPad::R, Action::SoftRight),
    ];
    let mut previous = [false; 9];
    let mut now = 0u64;
    let mut last_tick = Instant::now();
    let mut previous_ui = String::new();
    let mut screen_fit = ScreenFit::default();
    loop {
        if !apt.main_loop() {
            break;
        }
        let resumed = session.resumed.replace(false);
        let tick = Instant::now();
        if !resumed {
            now += tick.duration_since(last_tick).as_millis().min(100) as u64;
        }
        last_tick = tick;
        hid.scan_input();
        let held = hid.keys_held();
        let down = hid.keys_down();
        if down.contains(KeyPad::X) {
            screen_fit.toggle();
        }
        let (touch_x, touch_y) = hid.touch_position();
        let touch_action = if held.contains(KeyPad::TOUCH) {
            match (touch_x, touch_y) {
                (0..=105, 184..=207) => Some(Action::Primary),
                (106..=212, 184..=207) => Some(Action::Secondary),
                (213..=319, 184..=207) => Some(Action::Menu),
                (0..=105, 216..=239) => Some(Action::SoftLeft),
                (106..=212, 216..=239) => Some(Action::SoftRight),
                _ => None,
            }
        } else {
            None
        };
        let touch_save = down.contains(KeyPad::TOUCH) && touch_x >= 213 && touch_y >= 216;
        let exit = held.contains(KeyPad::SELECT | KeyPad::START);
        if exit || down.contains(KeyPad::SELECT) || touch_save {
            let saved = session.save();
            if exit && saved {
                break;
            }
        }
        let mut game = session.game.borrow_mut();
        if resumed {
            for (i, (_, action)) in mapping.iter().enumerate() {
                if previous[i] {
                    game.action(*action, false)?;
                }
            }
            previous.fill(false);
        }
        for (i, (mask, action)) in mapping.iter().enumerate() {
            let pressed = (held.intersects(*mask) || touch_action == Some(*action))
                && !(exit && *action == Action::Menu);
            if pressed != previous[i] {
                game.action(*action, pressed)?;
                previous[i] = pressed;
            }
        }
        game.advance(now)?;
        if let Some(error) = session.records.take_error() {
            *session.status.borrow_mut() = format!("SAVE FAILED: {error}");
        }
        if let Some(output) = &mut audio {
            let result = (|| {
                for command in game.runtime.audio.drain(..) {
                    output.command(command)?;
                }
                output.update()
            })();
            if let Err(e) = result {
                *session.status.borrow_mut() = format!("Audio: {e}");
                session.audio_ready.set(false);
                audio = None;
            }
        } else {
            game.runtime.audio.clear();
        }
        if game.runtime.quit {
            break;
        }
        let commands = game.commands();
        let status: String = session.status.borrow().chars().take(120).collect();
        let ui = format!(
            "\x1b[2J\x1b[HZELDA MOBILE beta 4\n\nD-pad / Circle Pad: move\nA: confirm / primary action\nB: back / secondary action\nSTART: inventory / menu\nL / R: screen commands\nX: {}\nSELECT: save now\nSELECT + START: save and exit\nSave with SELECT or touch SAVE\n\nL: {}\nR: {}\n\n{}\x1b[21;1HSaves: /3ds/zelda-mobile/saves/\x1b[24;1H[A CONFIRM]\x1b[24;15H[B BACK]\x1b[24;29H[MENU]\x1b[28;1H[L COMMAND]\x1b[28;15H[R COMMAND]\x1b[28;29H[SAVE]",
            screen_fit.label(),
            commands.first().map_or("", |c| c.1.as_str()),
            commands.get(1).map_or("", |c| c.1.as_str()),
            status
        );
        if ui != previous_ui {
            print!("{ui}");
            std::io::stdout().flush().map_err(|e| e.to_string())?;
            previous_ui = ui;
        }
        let mut top = gfx.top_screen.borrow_mut();
        let framebuffer = top.raw_framebuffer();
        let output = unsafe { std::slice::from_raw_parts_mut(framebuffer.ptr, 400 * 240 * 3) };
        top_frame(&game.screen.borrow().pixels, output, screen_fit);
        top.flush_buffers();
        // Console owns the bottom-screen borrow. Flush both screen caches
        // through libctru so console text is also visible in installed titles.
        unsafe {
            ctru_sys::gfxFlushBuffers();
        }
        top.swap_buffers();
        drop(top);
        gfx.wait_for_vblank();
    }
    let saved = session.save();
    // Unregister before either Session or its audio state is destroyed.
    drop(cookie);
    session.audio_ready.set(false);
    drop(audio);
    if saved {
        Ok(())
    } else {
        Err(session.status.borrow().clone())
    }
}
