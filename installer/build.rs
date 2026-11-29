//! Packs Lumox into the installer. Set LUMOX_PAYLOAD to the folder with
//! lumox.exe and the GStreamer DLLs it needs (CI does), or to lumox.exe
//! alone; without it the installer is built empty and says so.
//!
//! The payload is one deflate stream of entries: name length (u16 LE), name
//! (UTF-8), data length (u64 LE), data.

use std::io::Write;

fn main() {
    println!("cargo:rerun-if-env-changed=LUMOX_PAYLOAD");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("payload.deflate");
    let (bytes, size) = match std::env::var("LUMOX_PAYLOAD") {
        Ok(path) if !path.is_empty() => {
            println!("cargo:rerun-if-changed={path}");
            let path = std::path::PathBuf::from(path);
            let mut files: Vec<std::path::PathBuf> = if path.is_dir() {
                std::fs::read_dir(&path)
                    .expect("LUMOX_PAYLOAD folder should be readable")
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.is_file())
                    .collect()
            } else {
                vec![path]
            };
            files.sort();
            assert!(
                files
                    .iter()
                    .any(|f| f.file_name().is_some_and(|n| n == "lumox.exe")),
                "LUMOX_PAYLOAD should contain lumox.exe"
            );
            let mut enc =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
            let mut total = 0usize;
            for file in &files {
                let name = file.file_name().unwrap().to_string_lossy().to_string();
                let raw = std::fs::read(file).expect("payload file should be readable");
                enc.write_all(&(name.len() as u16).to_le_bytes()).unwrap();
                enc.write_all(name.as_bytes()).unwrap();
                enc.write_all(&(raw.len() as u64).to_le_bytes()).unwrap();
                enc.write_all(&raw).unwrap();
                total += raw.len();
            }
            (enc.finish().unwrap(), total)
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
