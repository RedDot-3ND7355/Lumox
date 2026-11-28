//! Embeds the Lumox icon (assets/lumox.ico, made by assets/make_icon.py)
//! and version info in lumox.exe, so Explorer, the taskbar and shortcuts show it.

fn main() {
    println!("cargo:rerun-if-changed=assets/lumox.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/lumox.ico", "1");
        res.set("ProductName", "Lumox");
        res.set("FileDescription", "Lumox");
        if let Err(e) = res.compile() {
            // Not fatal: Lumox still runs, just with the generic icon.
            println!("cargo:warning=Couldn't embed the Lumox icon: {e}");
        }
    }
}
