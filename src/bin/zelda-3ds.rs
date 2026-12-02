#![cfg_attr(target_os = "horizon", feature(allocator_api))]

#[cfg(target_os = "horizon")]
#[path = "zelda-3ds/host.rs"]
mod host;

#[cfg(target_os = "horizon")]
fn main() {
    host::main();
}

#[cfg(not(target_os = "horizon"))]
fn main() {
    eprintln!("Build this executable with scripts/build_3ds.py");
}
