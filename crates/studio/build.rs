//! LAME asks the processor what it can do through a function of the C compiler that Rust leaves out
//! when it links for Macs with an Intel processor.

use std::{env, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let is = |name: &str, value: &str| env::var(name).is_ok_and(|it| it == value);
    if !is("CARGO_CFG_TARGET_OS", "macos") || !is("CARGO_CFG_TARGET_ARCH", "x86_64") {
        return;
    }
    let answer = Command::new("cc").arg("-print-resource-dir").output();
    let folder = answer.map(|answer| String::from_utf8_lossy(&answer.stdout).trim().to_owned());
    match folder {
        Ok(folder) if !folder.is_empty() => {
            println!("cargo:rustc-link-search=native={folder}/lib/darwin");
            println!("cargo:rustc-link-lib=clang_rt.osx");
        }
        _ => println!("cargo:warning=the C compiler does not say where its own library is"),
    }
}
