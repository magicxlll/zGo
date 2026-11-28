use std::{env, fs, path::PathBuf};

fn write_u16_le(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn write_u32_le(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

/// Builds a minimal Win32 `.res` archive embedding `manifest_bytes` as `RT_MANIFEST` (24), ID `1`,
/// so both MSVC `link.exe` and cross-platform `lld-link` embed ComCtl32 v6 without requiring `mt.exe`.
fn build_manifest_res(manifest_bytes: &[u8]) -> Vec<u8> {
    let mut res = Vec::with_capacity(64 + manifest_bytes.len() + 4);

    // 1. Standard empty resource header (32 bytes)
    write_u32_le(&mut res, 0); // DataSize = 0
    write_u32_le(&mut res, 32); // HeaderSize = 32
    write_u16_le(&mut res, 0xFFFF);
    write_u16_le(&mut res, 0);
    write_u16_le(&mut res, 0xFFFF);
    write_u16_le(&mut res, 0);
    write_u32_le(&mut res, 0); // DataVersion
    write_u16_le(&mut res, 0); // MemoryFlags
    write_u16_le(&mut res, 0); // LanguageId
    write_u32_le(&mut res, 0); // Version
    write_u32_le(&mut res, 0); // Characteristics

    // 2. Resource entry header for RT_MANIFEST (24), ID 1 (CREATEPROCESS_MANIFEST_RESOURCE_ID)
    write_u32_le(&mut res, manifest_bytes.len() as u32);
    write_u32_le(&mut res, 32);
    write_u16_le(&mut res, 0xFFFF);
    write_u16_le(&mut res, 24); // RT_MANIFEST
    write_u16_le(&mut res, 0xFFFF);
    write_u16_le(&mut res, 1); // CREATEPROCESS_MANIFEST_RESOURCE_ID
    write_u32_le(&mut res, 0); // DataVersion
    write_u16_le(&mut res, 0x0030); // MOVEABLE | PURE
    write_u16_le(&mut res, 0x0409); // en-US
    write_u32_le(&mut res, 0); // Version
    write_u32_le(&mut res, 0); // Characteristics

    res.extend_from_slice(manifest_bytes);
    while res.len() % 4 != 0 {
        res.push(0);
    }
    res
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=zgo-host.exe.manifest");

    let target = env::var("TARGET").unwrap_or_default();
    if target.ends_with("windows-msvc") {
        let manifest = fs::read("zgo-host.exe.manifest")
            .expect("zgo-host.exe.manifest should exist next to Cargo.toml");
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR set by Cargo"));
        let res_path = out_dir.join("zgo_host_manifest.res");
        fs::write(&res_path, build_manifest_res(&manifest)).expect("write manifest .res");
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
    }
}
