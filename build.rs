fn main() {
    println!("cargo:rerun-if-changed=assets/openperiph.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/openperiph.ico")
            .set("ProductName", "OpenPeriph")
            .set("FileDescription", "OpenPeriph")
            .set("LegalCopyright", "GPL-3.0-or-later")
            .set_language(0x0C0C)
            .set_manifest(include_str!("assets/openperiph.manifest"));
        if std::fs::metadata("assets/openperiph.ico").map_or(0, |m| m.len()) == 0 { return; }
        r.compile().expect("ressources Windows");
    }
}
