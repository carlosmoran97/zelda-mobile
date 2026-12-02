use std::{cell::RefCell, path::PathBuf, rc::Rc};
use zelda_mobile::{
    assets::FileAssets,
    engine::Game,
    graphics::{
        Bitmap, Surface,
        commands::{DrawCommand, DrawList, replay},
    },
    handheld::{GAME_VIEWPORT, SdRecords},
    input::Action,
    runtime::V,
};

fn game(label: &str) -> (Game, PathBuf) {
    let saves = std::env::temp_dir().join(format!("zelda-gpu-{}-{label}", std::process::id()));
    let game = Game::with_viewport(
        Rc::new(FileAssets(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets"),
        )),
        Rc::new(SdRecords::new(saves.clone()).unwrap()),
        GAME_VIEWPORT,
        false,
    )
    .unwrap();
    (game, saves)
}
fn compare(cpu: &Game, list: &DrawList, canvas: &Surface, label: &str) {
    let commands = list.take();
    assert!(commands.len() < 8192, "GPU capacity: {label}");
    for command in &commands {
        if let DrawCommand::Image { source, .. } = command {
            assert!(
                source.w <= 1024 && source.h <= 1024,
                "GPU texture dimensions: {label}"
            );
        }
    }
    replay(&commands, canvas.clone()).unwrap();
    let expected = cpu.screen.borrow();
    let actual = canvas.borrow();
    if let Some(index) = expected
        .pixels
        .iter()
        .zip(actual.pixels.iter())
        .position(|(a, b)| a != b)
    {
        panic!(
            "{label}: pixel {},{} expected {:08x}, got {:08x}",
            index % 240,
            index / 240,
            expected.pixels[index],
            actual.pixels[index]
        );
    }
}
fn press(game: &mut Game, action: Action) {
    game.action(action, true).unwrap();
    game.action(action, false).unwrap();
}
fn load(game: &mut Game, name: &str, map: i32, zone: i32) {
    let r = &mut game.runtime;
    let player = r.field(game.canvas, "e", "Lh;").r();
    let world = r.field(game.canvas, "d", "Lj;").r();
    let image = r
        .field(game.canvas, "R", "Ljavax/microedition/lcdui/Image;")
        .r();
    let graphics = r
        .call(
            image,
            "getGraphics",
            "()Ljavax/microedition/lcdui/Graphics;",
            &[],
        )
        .unwrap()
        .r();
    for (object, field, value) in [
        (player, "P", map),
        (player, "O", zone),
        (player, "H", 12),
        (player, "i", 75),
        (player, "j", 85),
        (game.canvas, "ay", map),
        (game.canvas, "az", zone),
        (game.canvas, "p", 1),
    ] {
        r.put(object, field, "I", V::I(value));
    }
    for (object, field, value) in [(player, "E", 0), (game.canvas, "m", 0)] {
        r.put(object, field, "Z", V::I(value));
    }
    let resource = r.text(format!("/Maps/{name}"));
    let loaded = r
        .call(
            world,
            "a",
            "(Ljava/lang/String;Ljavax/microedition/lcdui/Graphics;Lh;IIIIZ)Z",
            &[
                V::R(resource),
                V::R(graphics),
                V::R(player),
                V::I(map),
                V::I(zone),
                V::I(240),
                V::I(208),
                V::I(1),
            ],
        )
        .unwrap()
        .i();
    assert_eq!(loaded, 1, "load {name}");
    r.put(game.canvas, "f", "Z", V::I(1));
    r.put(game.canvas, "g", "Z", V::I(1));
    game.paint().unwrap();
}

#[test]
fn gpu_commands_match_real_title_gameplay_fog_and_menus() {
    let (mut cpu, cpu_saves) = game("cpu");
    let (mut gpu, gpu_saves) = game("gpu");
    let list = gpu.runtime.with_graphics(gpu.graphics, |g, _| g.record());
    let canvas = Rc::new(RefCell::new(Bitmap::new(240, 208)));
    compare(&cpu, &list, &canvas, "title");
    for (time, action) in [
        (140, None),
        (280, Some(Action::Primary)),
        (560, Some(Action::Primary)),
        (700, Some(Action::Right)),
        (840, Some(Action::Primary)),
    ] {
        for game in [&mut cpu, &mut gpu] {
            if let Some(action) = action {
                press(game, action);
            }
            game.advance(time).unwrap();
        }
        compare(&cpu, &list, &canvas, &format!("opening {time}"));
    }
    // Transparent overworld filters, interiors, dark rooms and the second world.
    for (map, zone) in [
        (12, 0),
        (81, 0),
        (58, 0),
        (68, 0),
        (120, 0),
        (1, 100),
        (3, 100),
        (6, 12),
    ] {
        let name = format!("Map{map}-{zone}.xmap.xmob");
        for game in [&mut cpu, &mut gpu] {
            load(game, &name, map, zone);
        }
        compare(&cpu, &list, &canvas, &name);
    }
    for i in 0..6 {
        for game in [&mut cpu, &mut gpu] {
            press(game, Action::Menu);
            game.advance(1000 + i * 140).unwrap();
        }
        compare(&cpu, &list, &canvas, &format!("menu {i}"));
    }
    std::fs::remove_dir_all(cpu_saves).unwrap();
    std::fs::remove_dir_all(gpu_saves).unwrap();
}
