//! Tells the programs that use the crate where the logo is as a compiled Windows resource, so
//! their build scripts can link it as the icon of the .exe (DEP_PROCERION_UI_RES). Made by
//! scripts/brand-assets.mjs, so no resource compiler is needed.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/procerion.res");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");
    if msvc {
        let folder = std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo");
        println!("cargo:res={folder}\\assets\\procerion.res");
    }
}
