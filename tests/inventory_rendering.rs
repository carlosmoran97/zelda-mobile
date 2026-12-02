use std::{path::PathBuf, rc::Rc};
use zelda_mobile::{assets::FileAssets, engine::Game, handheld::SdRecords, input::Action};

fn press(game: &mut Game, action: Action) {
    game.action(action, true).unwrap();
    game.action(action, false).unwrap();
}

#[test]
fn menu_button_renders_each_pages_own_background() {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    for height in [208, 320] {
        let saves =
            std::env::temp_dir().join(format!("zelda-menu-{}-{height}", std::process::id()));
        let mut game = Game::with_viewport(
            Rc::new(FileAssets(assets.clone())),
            Rc::new(SdRecords::new(saves.clone()).unwrap()),
            (240, height),
            false,
        )
        .unwrap();
        game.advance(140).unwrap();
        press(&mut game, Action::Primary);
        game.advance(280).unwrap();
        press(&mut game, Action::Primary);
        game.advance(560).unwrap();
        assert_eq!(game.state(), 1);

        for (step, page) in [1, 2, 0, 1, 2].into_iter().enumerate() {
            press(&mut game, Action::Menu);
            game.advance(700 + step as u64 * 140).unwrap();
            assert_eq!(game.runtime.field(game.canvas, "n", "I").i(), page);
            if page == 0 {
                continue;
            }
            let panel = image::open(assets.join(format!("Images/Menu0{page}.png")))
                .unwrap()
                .to_rgba8();
            // The status heading must replace the item panel's empty banner.
            // This area is opaque and contains no animated icons or cursor.
            let screen = game.screen.borrow();
            for y in 17..33 {
                for x in 30..115 {
                    let pixel = panel.get_pixel(x, y).0;
                    let expected = u32::from_le_bytes(pixel);
                    assert_eq!(
                        screen.pixels[(y as usize + 32) * 240 + x as usize + 48],
                        expected,
                        "wrong background on menu page {page}, canvas height {height}, at {x},{y}"
                    );
                }
            }
        }
        std::fs::remove_dir_all(saves).unwrap();
    }
}
