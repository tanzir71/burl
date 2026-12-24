//! Embed the shipped skill sources. No runtime directory reads in burl-core.
use std::{env, fs, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-changed=../../skills");
    let mut paths = vec![PathBuf::from("../../skills/everyday.toml")];
    for entry in fs::read_dir("../../skills").unwrap() {
        let file = entry.unwrap().path().join("steps.toml");
        if file.is_file() {
            paths.push(file);
        }
    }
    paths.sort();
    let mut code = String::from("&[\n");
    for path in paths {
        let path = path.to_str().unwrap().replace('\\', "/");
        code.push_str(&format!(
            "include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/{path}\")),\n"
        ));
    }
    code.push(']');
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("catalog.rs"),
        code,
    )
    .unwrap();
}
