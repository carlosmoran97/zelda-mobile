# Zelda beta 4 for Nintendo 3DS

Install `Zelda-Mobile.cia` using FBI on a 3DS or 2DS with custom firmware, then
launch Zelda beta 4 from the HOME Menu. The CIA contains the game assets and
music; no extra asset folders are needed on the SD card.

Alternatively, put `Zelda-Mobile.3dsx` in `/3ds/zelda-mobile/` on the SD card
and launch it from the Homebrew Launcher. Both editions share the same saves.

## Controls

| Action | Button |
| --- | --- |
| Move / navigate | D-pad or Circle Pad |
| Primary action / confirm | A |
| Secondary action / back | B |
| Inventory / game menu | START |
| Current left / right screen command | L / R |
| Save immediately | SELECT |
| Toggle full screen / original proportions | X |
| Save and exit | Hold SELECT, then press START |

The game uses a compact 240x208 canvas that removes the unused phone-screen
space below the play area and lays out menus and dialogue within that height.
By default, the complete canvas fills the 400x240 top screen. Press X for an
aspect-preserving view with small side borders. Both modes show the whole game,
including the HUD and minimap. The bottom screen shows controls, commands, and save status.
Tap the bottom-screen shortcuts for A, B, MENU, L, R, and SAVE.

The top screen uses the 3DS GPU through Citro2D. Cached map layers, sprites,
fog transparency, text, and shapes are drawn into a retained 240x208 canvas,
then scaled on the GPU with nearest-neighbor filtering. Offscreen map/image
caches are prepared in software when the game changes them. Gameplay and audio
remain on the CPU.

## Saves

Choose one of the three slots when starting. Use SELECT, the inventory's SAVE,
or Save & exit. There is no timed autosave during play. The game checkpoints
before HOME, sleep, and normal exit. Wait for the save message before turning
the console off.

Saves are ordinary files in `/3ds/zelda-mobile/saves/` on the SD card:

- `ZeldaSave.rms`, `ZeldaSave2.rms`, `ZeldaSave3.rms`: the three adventures.
- `ZeldaSettings.rms`: game settings.
- `.rms.bak` files: the previous complete saves, used if an interrupted write
  leaves a save missing or truncated.

Back up the entire folder to keep your progress. Reinstalling the CIA uses the
same folder. The format is compatible with the Mac Rust port: copy its `.rms`
files into this folder while the game is closed to transfer an adventure.
Copy `.rms.bak` backups too when moving a 3DS save folder.

Save failures appear on the bottom screen. Keep free space on the SD card.
The beta's original save behavior restores Link at the room's safe entry point.

## Audio

Audio requires `/3ds/dspfirm.cdc` on the SD card. If missing, use DSP1 on your
console to create it. The game remains playable and saves work without audio.
Music is rendered during the build and streamed in small buffers on the 3DS.
New Nintendo 3DS models may use their faster CPU; the build also targets the
original 3DS/2DS memory mode.

## Build again

The host needs the existing native Rust build prerequisites from DEVELOPMENT.md,
plus `makerom` and `bannertool` on PATH (or pass `--makerom` / `--bannertool`).
The packaging tools are available from Project_CTR and Steveice10/bannertool.

With devkitPRO's `3ds-dev` toolchain (including `citro2d` and `citro3d`) installed locally:

```sh
rustup toolchain install nightly-2025-07-25 --profile minimal --component rust-src
python3 scripts/build_3ds.py
```

Or build in the pinned devkitARM container:

```sh
docker build -t zelda-3ds-toolchain platform/3ds
docker run --name zelda-3ds-build -d -v "$PWD:/project" zelda-3ds-toolchain
python3 scripts/build_3ds.py --container zelda-3ds-build
```

Outputs are in `dist/3ds/`. The title ID is `000400000F7A4100` and product code
is `CTR-P-ZMOB`. Saves are stored on the SD card, independently of the title's
internal save archive.

Keep Cargo.lock: it pins Rust3DS to revision `618776d0`, compatible with the
nightly listed above. Newer Rust3DS revisions may require a different compiler.

`platform/3ds/gpu.c` provides a small C bridge compiled by `build.rs` only for
the 3DS target. `src/graphics/commands.rs` preserves drawing order, clipping,
transforms, and image versions for queued draws. The renderer keeps textures
between frames and retires expired versions after the GPU finishes using them.
Run `cargo test --locked --offline` for command/software comparisons, including
fog and dark-room filters. Actual GPU output and performance also need checking
in an emulator and on a console.

The optional `gpu_3ds_check` Cargo example exercises the actual GPU with
transformed sprites, font atlases, shapes, fog/dark filters, and a partial redraw.
Build it for the same 3DS target with `--features 3ds --example gpu_3ds_check`
and include the same RomFS when packaging. It compares a GPU canvas readback
against software and writes PNG pairs and `report.txt` to
`/3ds/zelda-gpu-check/` on the SD card. A one-level color rounding difference is
allowed by the diagnostic; the Azahar validation run produced zero differences.

Original game and assets: Gorthwogh. See THIRD_PARTY.md for credits and licenses.
