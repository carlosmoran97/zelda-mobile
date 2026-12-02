use std::{env, fs, path::Path, process::Command};

fn build_3ds_gpu() {
    println!("cargo:rerun-if-changed=platform/3ds/gpu.c");
    println!("cargo:rerun-if-env-changed=DEVKITPRO");
    let sdk = env::var("DEVKITPRO").unwrap_or_else(|_| "/opt/devkitpro".into());
    let out = env::var("OUT_DIR").unwrap();
    let object = Path::new(&out).join("gpu.o");
    let compiler = Path::new(&sdk).join("devkitARM/bin/arm-none-eabi-gcc");
    let status = Command::new(compiler)
        .args([
            "-c",
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-std=gnu11",
            "-DARM11",
            "-D__3DS__",
            "-march=armv6k",
            "-mtune=mpcore",
            "-mfloat-abi=hard",
            "-mfpu=vfp",
            "-mword-relocations",
            "-ffunction-sections",
            "-fdata-sections",
        ])
        .arg(format!("-I{sdk}/libctru/include"))
        .arg("platform/3ds/gpu.c")
        .arg("-o")
        .arg(&object)
        .status()
        .expect("3DS C compiler");
    assert!(status.success(), "compile 3DS GPU bridge");
    assert!(
        Command::new(Path::new(&sdk).join("devkitARM/bin/arm-none-eabi-ar"))
            .arg("crs")
            .arg(Path::new(&out).join("libzelda_gpu.a"))
            .arg(object)
            .status()
            .expect("3DS archiver")
            .success()
    );
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-search=native={sdk}/libctru/lib");
    for library in ["zelda_gpu", "citro2d", "citro3d", "ctru"] {
        println!("cargo:rustc-link-lib=static={library}");
    }
    println!("cargo:rustc-link-lib=m");
}

fn collect(root: &Path, dir: &Path, files: &mut Vec<String>) {
    for entry in fs::read_dir(dir).expect("asset directory") {
        let path = entry.expect("asset entry").path();
        if path.is_dir() {
            collect(root, &path, files);
        } else if path
            .extension()
            .is_some_and(|e| matches!(e.to_str(), Some("png" | "json" | "mid" | "wav" | "xmob")))
        {
            files.push(
                path.strip_prefix(root)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .replace('\\', "/"),
            );
        }
    }
}

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("horizon") {
        build_3ds_gpu();
    }
    println!("cargo:rerun-if-changed=assets");
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        return;
    }
    let root = Path::new("assets").canonicalize().unwrap();
    let mut files = Vec::new();
    collect(&root, &root, &mut files);
    files.sort();
    let mut source = String::from("pub static EMBEDDED: &[(&str, &[u8])] = &[\n");
    for name in files {
        source.push_str(&format!(
            "({name:?}, include_bytes!({:?})),\n",
            root.join(&name)
        ));
    }
    source.push_str("];\n");
    fs::write(
        Path::new(&env::var("OUT_DIR").unwrap()).join("assets.rs"),
        source,
    )
    .unwrap();
}
