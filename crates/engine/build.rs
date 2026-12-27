fn main() {
    println!("cargo::rerun-if-changed=native");
    // With mingw the C++ library goes into the program, so that no file has to lie beside it.
    let mingw = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu"); let mut b = cc::Build::new(); if mingw { b.cpp_link_stdlib(None); }
    b.cpp(true).std("c++17").file("native/stretch.cpp").include("native").opt_level(3).flag_if_supported("-ffast-math").warnings(false).compile("stretch");
    if mingw { let o = b.get_compiler().to_command().arg("-print-file-name=libstdc++.a").output().expect("the C++ compiler"); let p = std::path::PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()); println!("cargo::rustc-link-search=native={}", p.parent().unwrap().display()); println!("cargo::rustc-link-lib=static=stdc++"); }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        cc::Build::new().file("native/linux/pw.c").file("native/linux/alsa.c").file("native/linux/midi.c").include("native/linux/include").define("_GNU_SOURCE", None).define("_REENTRANT", None).opt_level(2).warnings(false).compile("linuxsound");
        println!("cargo::rustc-link-lib=dl");
        println!("cargo::rustc-link-lib=pthread");
    }
}
