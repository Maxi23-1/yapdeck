fn main() {
    println!("cargo:rerun-if-changed=src/shim.cpp");
    println!("cargo:rerun-if-changed=vendor");
    // It runs while music plays, so it is optimised even in debug builds.
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .opt_level(3)
        .define("NDEBUG", None)
        .define("_USE_MATH_DEFINES", None)
        .include("vendor")
        .warnings(false)
        .file("src/shim.cpp")
        .compile("yapdeck_stretch");
}
