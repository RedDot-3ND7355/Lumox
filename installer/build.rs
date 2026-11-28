//! Packs lumox.exe into the installer. Set LUMOX_PAYLOAD to the built
//! lumox.exe (CI does); without it the installer is built empty and says so.

use std::io::Write;

fn main() {
    println!("cargo:rerun-if-env-changed=LUMOX_PAYLOAD");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("payload.deflate");
    let (bytes, size) = match std::env::var("LUMOX_PAYLOAD") {
        Ok(path) if !path.is_empty() => {
            println!("cargo:rerun-if-changed={path}");
            let raw = std::fs::read(&path).expect("LUMOX_PAYLOAD should point at lumox.exe");
            let mut enc =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
            enc.write_all(&raw).unwrap();
            (enc.finish().unwrap(), raw.len())
        }
        _ => (Vec::new(), 0),
    };
    std::fs::write(&out, bytes).unwrap();
    println!("cargo:rustc-env=LUMOX_PAYLOAD_SIZE={size}");

    // The Lumox icon on LumoxSetup.exe.
    println!("cargo:rerun-if-changed=../assets/lumox.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("../assets/lumox.ico", "1");
        res.set("ProductName", "Lumox");
        res.set("FileDescription", "Lumox Setup");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Couldn't embed the Lumox icon: {e}");
        }
    }
}
