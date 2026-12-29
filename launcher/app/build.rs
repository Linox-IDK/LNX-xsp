fn main() {
    // The program's own number, so that the launcher of a package says the same.
    let from = "../../crates/larp-gpu/src/overlay.rs";
    println!("cargo:rerun-if-changed={from}");
    let text = std::fs::read_to_string(from).expect("the overlay's source");
    let version = text.split_once("pub const LNX_VERSION: &str = \"").and_then(|(_, rest)| rest.split_once('"')).expect("LNX_VERSION").0;
    println!("cargo:rustc-env=LNX_VERSION={version}");
    tauri_build::build();
}
