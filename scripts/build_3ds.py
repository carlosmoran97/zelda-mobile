#!/usr/bin/env python3
"""Build the ARM executable, Homebrew Launcher file, and installable CIA."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
TARGET = "armv6k-nintendo-3ds"
TOOLCHAIN = "nightly-2025-07-25"


def run(args, **kwargs):
    print("+", " ".join(map(str, args)), flush=True)
    subprocess.run(list(map(str, args)), cwd=ROOT, check=True, **kwargs)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--container", help="Name of a running container built from platform/3ds/Dockerfile")
    parser.add_argument("--makerom", default=os.environ.get("MAKEROM", "makerom"))
    parser.add_argument("--bannertool", default=os.environ.get("BANNERTOOL", "bannertool"))
    parser.add_argument("--skip-compile", action="store_true", help="Repackage an existing ARM build")
    args = parser.parse_args()
    romfs = ROOT / "target/3ds-romfs"
    meta = ROOT / "target/3ds-meta"
    dist = ROOT / "dist/3ds"
    dist.mkdir(parents=True, exist_ok=True)
    # Include every original resource except the desktop soundfont. The
    # pre-renderer replaces the original effects WAV with a 22050Hz PCM version.
    for name in ("Images", "Maps", "Sound", "fonts"):
        shutil.copytree(ROOT / "assets" / name, romfs / name, dirs_exist_ok=True)
    run(["cargo", "run", "--release", "--locked", "--example", "render_3ds_audio"])
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(ROOT / "target/3ds-build")
    env["CARGO_PROFILE_RELEASE_DEBUG"] = "0"
    env["CARGO_PROFILE_RELEASE_OPT_LEVEL"] = "3"
    build = ["cargo", f"+{TOOLCHAIN}", "build", "-Z", "build-std=std,panic_abort",
             "--target", TARGET, "--release", "--locked", "--features", "3ds", "--bin", "zelda-3ds"]
    elf = ROOT / "target/3ds-build" / TARGET / "release/zelda-3ds.elf"
    if args.container:
        # Mount the checkout at /project when creating the build container.
        mount = "/project"
        info = subprocess.check_output(["docker", "inspect", "--format", "{{json .Mounts}}", args.container], text=True)
        for item in json.loads(info):
            source = Path(item["Source"])
            try:
                relative = ROOT.relative_to(source)
            except ValueError:
                continue
            mount = str(Path(item["Destination"]) / relative)
            break
        docker = ["docker", "exec", "-w", mount, "-e", "CMAKE=/usr/bin/cmake",
                  "-e", "PATH=/root/.cargo/bin:/opt/devkitpro/devkitARM/bin:/opt/devkitpro/tools/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
                  "-e", f"CARGO_TARGET_DIR={mount}/target/3ds-build",
                  "-e", "CARGO_PROFILE_RELEASE_DEBUG=0", "-e", "CARGO_PROFILE_RELEASE_OPT_LEVEL=3",
                  "-e", "RUSTFLAGS=-L /opt/devkitpro/libctru/lib -lctru", args.container]
        if not args.skip_compile:
            run(docker + ["/root/.cargo/bin/" + build[0]] + build[1:])
        def sdk(command):
            converted = [str(v).replace(str(ROOT), mount) for v in command]
            run(docker + converted)
    else:
        devkitpro = Path(os.environ.get("DEVKITPRO", "/opt/devkitpro"))
        env["RUSTFLAGS"] = f"-L {devkitpro}/libctru/lib -lctru"
        env["PATH"] = f"{devkitpro}/tools/bin:{devkitpro}/devkitARM/bin:" + env["PATH"]
        if not args.skip_compile:
            run(build, env=env)
        def sdk(command):
            run(command, env=env)
    if not elf.exists():
        raise SystemExit(f"ARM executable not found: {elf}")
    smdh = meta / "icon.smdh"
    banner = meta / "banner.bnr"
    run([args.bannertool, "makesmdh", "-s", "Zelda beta 4", "-l", "Zelda beta 4",
         "-p", "Gorthwogh / Rust port", "-i", meta / "icon.png", "-o", smdh])
    run([args.bannertool, "makebanner", "-i", meta / "banner.png", "-a", meta / "banner.wav", "-o", banner])
    sdk(["3dsxtool", elf, dist / "Zelda-Mobile.3dsx", f"--smdh={smdh}", f"--romfs={romfs}"])
    run([args.makerom, "-f", "cia", "-o", dist / "Zelda-Mobile.cia", "-elf", elf,
         "-rsf", ROOT / "platform/3ds/zelda.rsf", "-icon", smdh, "-banner", banner,
         "-DAPP_ROMFS=" + str(romfs), "-target", "t"])
    shutil.copy2(smdh, dist / "Zelda-Mobile.smdh")
    shutil.copy2(ROOT / "docs/NINTENDO_3DS.md", dist / "README.txt")
    shutil.copy2(ROOT / "THIRD_PARTY.md", dist / "CREDITS.txt")
    shutil.copytree(ROOT / "platform/3ds/licenses", dist / "Licenses/3ds-gpu", dirs_exist_ok=True)
    shutil.copy2(ROOT / "assets/audio/LICENSE-GeneralUser-GS.txt", dist / "LICENSE-GeneralUser-GS.txt")
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET,
    ], cwd=ROOT))
    for package in metadata["packages"]:
        if not package["source"]:
            continue
        source = Path(package["manifest_path"]).parent
        notices = list(source.iterdir())
        if (source.parent / "LICENSE").is_file():
            notices.append(source.parent / "LICENSE")
        for notice in notices:
            if notice.is_file() and notice.name.upper().startswith(("LICENSE", "COPYING", "NOTICE")):
                destination = dist / "Licenses" / (package["name"] + "-" + package["version"])
                destination.mkdir(parents=True, exist_ok=True)
                shutil.copy2(notice, destination / notice.name)
    print(f"\nBuilt: {dist / 'Zelda-Mobile.cia'}")


if __name__ == "__main__":
    main()
