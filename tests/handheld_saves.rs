use std::{fs, path::PathBuf, rc::Rc};
use zelda_mobile::{
    assets::FileAssets,
    engine::Game,
    handheld::{GAME_VIEWPORT, SdRecords},
    input::Action,
    runtime::V,
};

fn enter(game: &mut Game, slot: usize) {
    game.advance(140).unwrap();
    game.action(Action::Primary, true).unwrap();
    game.action(Action::Primary, false).unwrap();
    game.advance(280).unwrap();
    assert_eq!(game.state(), 30);
    for _ in 0..slot {
        game.action(Action::Down, true).unwrap();
        game.action(Action::Down, false).unwrap();
    }
    game.action(Action::Primary, true).unwrap();
    game.action(Action::Primary, false).unwrap();
    game.advance(560).unwrap();
    assert_eq!(game.state(), 1);
}

#[test]
fn checkpoint_reloads_each_adventure_after_restarting_the_game() {
    let root = std::env::temp_dir().join(format!("zelda-3ds-game-saves-{}", std::process::id()));
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    for slot in 0..3 {
        let records = Rc::new(SdRecords::new(root.clone()).unwrap());
        let mut game = Game::with_viewport(
            Rc::new(FileAssets(assets.clone())),
            records.clone(),
            GAME_VIEWPORT,
            false,
        )
        .unwrap();
        enter(&mut game, slot);
        let player = game.runtime.field(game.canvas, "e", "Lh;").r();
        game.runtime.put(player, "J", "I", V::I(23 + slot as i32));
        game.checkpoint().unwrap();
        assert!(records.take_error().is_none());
    }
    for slot in 0..3 {
        let records = Rc::new(SdRecords::new(root.clone()).unwrap());
        let mut game = Game::with_viewport(
            Rc::new(FileAssets(assets.clone())),
            records.clone(),
            GAME_VIEWPORT,
            false,
        )
        .unwrap();
        enter(&mut game, slot);
        let player = game.runtime.field(game.canvas, "e", "Lh;").r();
        assert_eq!(game.runtime.field(player, "J", "I").i(), 23 + slot as i32);
        assert!(records.take_error().is_none());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn compact_canvas_lays_out_the_game_before_rendering_without_clipping_the_bottom() {
    let root =
        std::env::temp_dir().join(format!("zelda-3ds-compact-layout-{}", std::process::id()));
    let records = Rc::new(SdRecords::new(root.clone()).unwrap());
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    let mut game =
        Game::with_viewport(Rc::new(FileAssets(assets)), records, GAME_VIEWPORT, false).unwrap();
    assert_eq!(
        (game.screen.borrow().w, game.screen.borrow().h),
        GAME_VIEWPORT
    );
    enter(&mut game, 0);
    assert_eq!(game.runtime.field(game.canvas, "M", "I").i(), 208);
    let gameplay = game.screen.borrow().pixels.clone();
    // The room extends right down to the last row of the compact canvas.
    assert!(
        gameplay[207 * 240..]
            .iter()
            .filter(|p| **p & 0x00ffffff != 0)
            .count()
            > 120
    );
    game.action(Action::Menu, true).unwrap();
    game.action(Action::Menu, false).unwrap();
    game.advance(700).unwrap();
    assert_ne!(game.screen.borrow().pixels, gameplay);
    assert_eq!(
        (game.screen.borrow().w, game.screen.borrow().h),
        GAME_VIEWPORT
    );
    fs::remove_dir_all(root).unwrap();
}
