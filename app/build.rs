//! Gives the Windows program its icon, name and settings.
fn main() {
    println!("cargo::rerun-if-changed=win"); if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let mut r = winresource::WindowsResource::new(); r.set_icon("win/headroom.ico").set("ProductName", "Headroom").set("FileDescription", "Headroom").set("LegalCopyright", "GPL-3.0-or-later").set_manifest_file("win/headroom.manifest");
    r.compile().expect("the resources");
}
