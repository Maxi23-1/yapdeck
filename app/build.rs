use std::{env, fmt::Write, fs, path::Path};

fn main() {
    tray_languages();
    tauri_build::build();
}

/// Embeds every `tray/<language>.json`, so adding a translation is only adding a file.
fn tray_languages() {
    println!("cargo:rerun-if-changed=tray");
    let folder = Path::new(&env::var("CARGO_MANIFEST_DIR").expect("set by cargo")).join("tray");
    let mut table = String::from("&[\n");
    for file in fs::read_dir(&folder).expect("the tray folder exists") {
        let path = file.expect("a readable folder").path();
        if path
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            let language = path.file_stem().unwrap_or_default().to_string_lossy();
            writeln!(table, "({language:?}, include_str!({path:?})),").expect("writing to memory");
        }
    }
    table.push(']');
    let out = env::var("OUT_DIR").expect("set by cargo");
    fs::write(Path::new(&out).join("tray_languages.rs"), table).expect("a writable build folder");
}
