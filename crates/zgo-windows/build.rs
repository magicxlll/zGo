use std::{
    env, fs,
    path::{Path, PathBuf},
};

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_MANIFEST: u16 = 24;

const IDI_APP: u16 = 1;
const IDI_TRAY_V: u16 = 2;
const IDI_TRAY_E: u16 = 3;

const MANIFEST_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="0.0.18.0" processorArchitecture="*" name="zGo.Vietnamese.IME" type="win32"/>
  <description>zGo - Bộ gõ tiếng Việt thế hệ mới</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"/>
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
      <supportedOS Id="{1f676c76-80e1-4239-95bb-83d0f6d0da78}"/>
    </application>
  </compatibility>
</assembly>
"#;

fn write_u16_le(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn write_u32_le(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn push_res_entry(
    res: &mut Vec<u8>,
    res_type: u16,
    res_id: u16,
    memory_flags: u16,
    language_id: u16,
    data: &[u8],
) {
    write_u32_le(res, data.len() as u32); // DataSize
    write_u32_le(res, 32); // HeaderSize
    write_u16_le(res, 0xFFFF); // Ordinal marker for Type
    write_u16_le(res, res_type);
    write_u16_le(res, 0xFFFF); // Ordinal marker for Name
    write_u16_le(res, res_id);
    write_u32_le(res, 0); // DataVersion
    write_u16_le(res, memory_flags);
    write_u16_le(res, language_id);
    write_u32_le(res, 0); // Version
    write_u32_le(res, 0); // Characteristics
    res.extend_from_slice(data);
    while !res.len().is_multiple_of(4) {
        res.push(0);
    }
}

/// Generates a minimal valid 16x16 32-bpp BMP `.ico` byte vector as an early-dev fallback
/// when an icon asset file has not been generated yet.
fn make_fallback_ico(r: u8, g: u8, b: u8) -> Vec<u8> {
    const W: usize = 16;
    const H: usize = 16;
    let xor_len = W * H * 4;
    let and_stride = 4; // 16 bits padded to 32-bit DWORD
    let and_len = H * and_stride;
    let dib_len = 40 + xor_len + and_len;

    let mut ico = Vec::with_capacity(6 + 16 + dib_len);
    // ICONDIR
    write_u16_le(&mut ico, 0); // reserved
    write_u16_le(&mut ico, 1); // type = icon
    write_u16_le(&mut ico, 1); // count = 1
    // ICONDIRENTRY
    ico.push(W as u8);
    ico.push(H as u8);
    ico.push(0); // color count
    ico.push(0); // reserved
    write_u16_le(&mut ico, 1); // planes
    write_u16_le(&mut ico, 32); // bit count
    write_u32_le(&mut ico, dib_len as u32);
    write_u32_le(&mut ico, 6 + 16); // image offset
    // BITMAPINFOHEADER
    write_u32_le(&mut ico, 40); // biSize
    write_u32_le(&mut ico, W as u32); // biWidth
    write_u32_le(&mut ico, (H * 2) as u32); // biHeight (XOR + AND)
    write_u16_le(&mut ico, 1); // biPlanes
    write_u16_le(&mut ico, 32); // biBitCount
    write_u32_le(&mut ico, 0); // biCompression = BI_RGB
    write_u32_le(&mut ico, (xor_len + and_len) as u32); // biSizeImage
    write_u32_le(&mut ico, 0); // biXPelsPerMeter
    write_u32_le(&mut ico, 0); // biYPelsPerMeter
    write_u32_le(&mut ico, 0); // biClrUsed
    write_u32_le(&mut ico, 0); // biClrImportant
    // BGRA pixels (bottom-up), rounded square badge
    for y in 0..H {
        for x in 0..W {
            let corner = (x == 0 || x == W - 1) && (y == 0 || y == H - 1);
            if corner {
                ico.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                ico.extend_from_slice(&[b, g, r, 255]);
            }
        }
    }
    // AND mask (all 0 = use alpha channel)
    ico.resize(ico.len() + and_len, 0);
    ico
}

fn load_ico_or_fallback(path: &Path, r: u8, g: u8, b: u8) -> Vec<u8> {
    match fs::read(path) {
        Ok(bytes) if is_valid_ico(&bytes) => bytes,
        _ => make_fallback_ico(r, g, b),
    }
}

fn is_valid_ico(bytes: &[u8]) -> bool {
    if bytes.len() < 6 {
        return false;
    }
    let reserved = read_u16_le(bytes, 0).unwrap_or(1);
    let icon_type = read_u16_le(bytes, 2).unwrap_or(0);
    let count = read_u16_le(bytes, 4).unwrap_or(0) as usize;
    if reserved != 0 || icon_type != 1 || count == 0 {
        return false;
    }
    let dir_end = 6 + count * 16;
    if bytes.len() < dir_end {
        return false;
    }
    for i in 0..count {
        let base = 6 + i * 16;
        let size = read_u32_le(bytes, base + 8).unwrap_or(0) as usize;
        let offset = read_u32_le(bytes, base + 12).unwrap_or(0) as usize;
        if size == 0 || offset.checked_add(size).is_none_or(|end| end > bytes.len()) {
            return false;
        }
    }
    true
}

fn append_ico_group(res: &mut Vec<u8>, group_id: u16, ico_bytes: &[u8], next_icon_id: &mut u16) {
    let count = read_u16_le(ico_bytes, 4).expect("validated ico count");
    let mut grp = Vec::with_capacity(6 + (count as usize) * 14);
    write_u16_le(&mut grp, 0); // reserved
    write_u16_le(&mut grp, 1); // type = icon
    write_u16_le(&mut grp, count);

    for i in 0..(count as usize) {
        let base = 6 + i * 16;
        let width = ico_bytes[base];
        let height = ico_bytes[base + 1];
        let color_count = ico_bytes[base + 2];
        let reserved = ico_bytes[base + 3];
        let planes = read_u16_le(ico_bytes, base + 4).unwrap_or(1);
        let bit_count = read_u16_le(ico_bytes, base + 6).unwrap_or(32);
        let size = read_u32_le(ico_bytes, base + 8).expect("validated ico size");
        let offset = read_u32_le(ico_bytes, base + 12).expect("validated ico offset") as usize;
        let image_data = &ico_bytes[offset..offset + size as usize];

        let icon_id = *next_icon_id;
        *next_icon_id = next_icon_id
            .checked_add(1)
            .expect("icon resource id overflow");

        push_res_entry(res, RT_ICON, icon_id, 0x1010, 0x0409, image_data);

        grp.push(width);
        grp.push(height);
        grp.push(color_count);
        grp.push(reserved);
        write_u16_le(&mut grp, planes);
        write_u16_le(&mut grp, bit_count);
        write_u32_le(&mut grp, size);
        write_u16_le(&mut grp, icon_id);
    }

    push_res_entry(res, RT_GROUP_ICON, group_id, 0x0030, 0x0409, &grp);
}

fn build_res(app_ico: &[u8], tray_v_ico: &[u8], tray_e_ico: &[u8]) -> Vec<u8> {
    let mut res = Vec::with_capacity(
        MANIFEST_XML.len() + app_ico.len() + tray_v_ico.len() + tray_e_ico.len() + 512,
    );

    // 1. Standard empty resource header (32 bytes)
    write_u32_le(&mut res, 0);
    write_u32_le(&mut res, 32);
    write_u16_le(&mut res, 0xFFFF);
    write_u16_le(&mut res, 0);
    write_u16_le(&mut res, 0xFFFF);
    write_u16_le(&mut res, 0);
    write_u32_le(&mut res, 0);
    write_u16_le(&mut res, 0);
    write_u16_le(&mut res, 0);
    write_u32_le(&mut res, 0);
    write_u32_le(&mut res, 0);

    // 2. Icons (RT_ICON + RT_GROUP_ICON)
    let mut next_icon_id = 1u16;
    append_ico_group(&mut res, IDI_APP, app_ico, &mut next_icon_id);
    append_ico_group(&mut res, IDI_TRAY_V, tray_v_ico, &mut next_icon_id);
    append_ico_group(&mut res, IDI_TRAY_E, tray_e_ico, &mut next_icon_id);

    // 3. Manifest (RT_MANIFEST ID 1)
    push_res_entry(
        &mut res,
        RT_MANIFEST,
        1,
        0x0030,
        0x0409,
        MANIFEST_XML.as_bytes(),
    );

    res
}

fn main() {
    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR set"));
    let icons_dir = manifest_dir
        .join("..")
        .join("..")
        .join("assets")
        .join("icons");
    let app_ico_path = icons_dir.join("zgo.ico");
    let tray_v_path = icons_dir.join("tray-v.ico");
    let tray_e_path = icons_dir.join("tray-e.ico");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", app_ico_path.display());
    println!("cargo:rerun-if-changed={}", tray_v_path.display());
    println!("cargo:rerun-if-changed={}", tray_e_path.display());

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "windows" {
        let app_ico = load_ico_or_fallback(&app_ico_path, 0x0A, 0x6E, 0xFF);
        let tray_v_ico = load_ico_or_fallback(&tray_v_path, 0xD9, 0x2D, 0x20);
        let tray_e_ico = load_ico_or_fallback(&tray_e_path, 0x47, 0x54, 0x67);

        let res_bytes = build_res(&app_ico, &tray_v_ico, &tray_e_ico);
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR set"));
        let res_path = out_dir.join("zgo.res");
        fs::write(&res_path, res_bytes).expect("write zgo.res");
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
    }
}
