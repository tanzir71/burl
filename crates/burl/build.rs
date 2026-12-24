use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=windows.rc.in");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // Windows stores each numeric version component in a 16-bit word.
    let [major, minor, patch] = [
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
    ]
    .map(|part| part.parse::<u16>().expect("Windows version exceeds 65535"));
    let resource = include_str!("windows.rc.in")
        .replace("@numeric@", &format!("{major},{minor},{patch},0"))
        .replace("@version@", env!("CARGO_PKG_VERSION"));
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("burl-version.rc");
    fs::write(&path, resource).unwrap();
    embed_resource::compile_for(path, ["burl"], embed_resource::NONE)
        .manifest_required()
        .expect("Compile Burl's Windows version information");
}
