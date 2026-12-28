use std::{
    env,
    ffi::c_void,
    fs::{self, File},
    io::Write,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, atomic::Ordering},
    thread,
};

use windows::{
    Win32::Networking::WinHttp::{
        URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD,
        WINHTTP_ADDREQ_FLAG_REPLACE, WINHTTP_DISABLE_REDIRECTS, WINHTTP_FLAG_SECURE,
        WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP, WINHTTP_QUERY_CONTENT_LENGTH,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
        WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
    },
    core::{PCWSTR, PWSTR, w},
};
use zgo_core::updater::{
    OtaStatus, build_direct_ota_status, is_allowed_ota_url, parse_github_release,
    parse_release_tag_from_url, parse_sha256sums, sha256_file_hex, verify_sha256_hex,
};
use zgo_ui::OtaSnapshot;

use crate::{
    diag,
    state::{SharedApp, WM_APP_QUIT, to_wide_null, wide_slice_to_string},
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_METADATA_BYTES: usize = 2 * 1024 * 1024;
const MAX_BINARY_BYTES: usize = 96 * 1024 * 1024;
const METADATA_TIMEOUT_MS: i32 = 15_000;
const DOWNLOAD_TIMEOUT_MS: i32 = 60_000;
const INTERNET_SCHEME_HTTPS: i32 = 2;

struct HInternetGuard(*mut c_void);

impl Drop for HInternetGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

struct ParsedUrl {
    host: String,
    port: u16,
    path_and_query: String,
}

fn target_asset_name() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "zgo-arm64.exe"
    } else {
        "zgo-x64.exe"
    }
}

fn updates_dir() -> Result<PathBuf, String> {
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| env::var_os("TEMP").map(PathBuf::from))
        .ok_or_else(|| "Không xác định được thư mục lưu bản cập nhật.".to_string())?;
    let dir = base.join("zGo").join("updates");
    fs::create_dir_all(&dir).map_err(|e| format!("Không tạo được thư mục cập nhật: {e}"))?;
    Ok(dir)
}

/// Removes stale `<exe>.bak` left behind after a previous self-update swap.
pub fn cleanup_old_bak() {
    let Ok(exe) = env::current_exe() else {
        return;
    };
    let bak = bak_path_for(&exe);
    if bak.exists() {
        let _ = fs::remove_file(&bak);
    }
}

fn bak_path_for(exe: &Path) -> PathBuf {
    let mut os = exe.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
}

fn parse_https_url(url: &str) -> Result<ParsedUrl, String> {
    let wide = to_wide_null(url);
    let mut host_buf = vec![0u16; 512];
    let mut path_buf = vec![0u16; 2048];
    let mut extra_buf = vec![0u16; 2048];

    let mut parts = URL_COMPONENTS {
        dwStructSize: size_of::<URL_COMPONENTS>() as u32,
        lpszHostName: PWSTR(host_buf.as_mut_ptr()),
        dwHostNameLength: host_buf.len() as u32,
        lpszUrlPath: PWSTR(path_buf.as_mut_ptr()),
        dwUrlPathLength: path_buf.len() as u32,
        lpszExtraInfo: PWSTR(extra_buf.as_mut_ptr()),
        dwExtraInfoLength: extra_buf.len() as u32,
        ..Default::default()
    };

    unsafe {
        WinHttpCrackUrl(&wide[..wide.len() - 1], 0, &mut parts)
            .map_err(|e| format!("Địa chỉ tải không hợp lệ: {e}"))?;
    }

    if parts.nScheme.0 != INTERNET_SCHEME_HTTPS {
        return Err("Chỉ chấp nhận kết nối HTTPS an toàn khi cập nhật.".to_string());
    }

    let host = wide_slice_to_string(&host_buf[..parts.dwHostNameLength as usize]);
    if host.is_empty() {
        return Err("Thiếu tên máy chủ trong địa chỉ cập nhật.".to_string());
    }
    let path = wide_slice_to_string(&path_buf[..parts.dwUrlPathLength as usize]);
    let extra = wide_slice_to_string(&extra_buf[..parts.dwExtraInfoLength as usize]);
    let mut path_and_query = String::with_capacity(path.len() + extra.len() + 1);
    if path.is_empty() {
        path_and_query.push('/');
    } else {
        path_and_query.push_str(&path);
    }
    path_and_query.push_str(&extra);

    Ok(ParsedUrl {
        host,
        port: parts.nPort,
        path_and_query,
    })
}

fn http_get_https<F>(
    url: &str,
    accept: &str,
    timeout_ms: i32,
    max_bytes: usize,
    mut on_progress: F,
) -> Result<Vec<u8>, String>
where
    F: FnMut(usize, Option<usize>),
{
    let parsed = parse_https_url(url)?;
    if !is_allowed_ota_url(url) {
        return Err("Tên miền cập nhật không nằm trong danh sách cho phép.".to_string());
    }
    let user_agent = to_wide_null(&format!("zGo/{}", env!("CARGO_PKG_VERSION")));
    let session_ptr = unsafe {
        WinHttpOpen(
            PCWSTR(user_agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            None,
            None,
            0,
        )
    };
    if session_ptr.is_null() {
        return Err("Không khởi tạo được kết nối mạng hệ thống.".to_string());
    }
    let session = HInternetGuard(session_ptr);

    unsafe {
        let _ = WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
    }

    let host_w = to_wide_null(&parsed.host);
    let connect_ptr = unsafe { WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), parsed.port, 0) };
    if connect_ptr.is_null() {
        return Err("Không kết nối được tới máy chủ cập nhật.".to_string());
    }
    let connect = HInternetGuard(connect_ptr);

    let path_w = to_wide_null(&parsed.path_and_query);
    let accept_w = to_wide_null(accept);
    let accept_types = [PCWSTR(accept_w.as_ptr()), PCWSTR::null()];
    let request_ptr = unsafe {
        WinHttpOpenRequest(
            connect.0,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            None,
            None,
            accept_types.as_ptr(),
            WINHTTP_FLAG_SECURE,
        )
    };
    if request_ptr.is_null() {
        return Err("Không tạo được yêu cầu tải bản cập nhật.".to_string());
    }
    let request = HInternetGuard(request_ptr);

    // Prevent silent HTTPS -> HTTP redirect downgrades.
    let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
    unsafe {
        let _ = WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&policy.to_ne_bytes()),
        );
    }

    if parsed.host.eq_ignore_ascii_case("api.github.com") {
        let api_hdr = to_wide_null("X-GitHub-Api-Version: 2022-11-28\r\n");
        unsafe {
            let _ = WinHttpAddRequestHeaders(
                request.0,
                &api_hdr[..api_hdr.len() - 1],
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            );
        }
    }

    unsafe {
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)
            .map_err(|e| format!("Gửi yêu cầu cập nhật thất bại: {e}"))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|e| format!("Không nhận được phản hồi từ máy chủ: {e}"))?;
    }

    let mut status_code: u32 = 0;
    let mut status_size: u32 = size_of::<u32>() as u32;
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some((&raw mut status_code).cast()),
            &mut status_size,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("Không đọc được mã trạng thái HTTP: {e}"))?;
    }
    if status_code != 200 {
        return Err(match status_code {
            404 => "Chưa có bản phát hành nào trên máy chủ cập nhật.".to_string(),
            403 | 429 => {
                "Đang vượt giới hạn truy vấn GitHub, vui lòng thử lại sau ít phút.".to_string()
            }
            _ => format!("Máy chủ cập nhật trả về mã HTTP {status_code}."),
        });
    }

    let mut content_len: u32 = 0;
    let mut cl_size: u32 = size_of::<u32>() as u32;
    let total_opt = if unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some((&raw mut content_len).cast()),
            &mut cl_size,
            std::ptr::null_mut(),
        )
    }
    .is_ok()
        && content_len > 0
    {
        Some(content_len as usize)
    } else {
        None
    };

    if let Some(total) = total_opt
        && total > max_bytes
    {
        return Err("Dung lượng tệp cập nhật vượt quá giới hạn an toàn.".to_string());
    }

    let mut out = Vec::with_capacity(total_opt.unwrap_or(0).min(max_bytes));
    loop {
        let mut available: u32 = 0;
        unsafe {
            WinHttpQueryDataAvailable(request.0, &mut available)
                .map_err(|e| format!("Lỗi đọc luồng dữ liệu cập nhật: {e}"))?;
        }
        if available == 0 {
            break;
        }
        let chunk_len = (available as usize).min(64 * 1024);
        if out.len().saturating_add(chunk_len) > max_bytes {
            return Err("Dữ liệu cập nhật vượt quá giới hạn an toàn.".to_string());
        }
        let mut chunk = vec![0u8; chunk_len];
        let mut read: u32 = 0;
        unsafe {
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk_len as u32,
                &mut read,
            )
            .map_err(|e| format!("Lỗi tải dữ liệu cập nhật: {e}"))?;
        }
        if read == 0 {
            break;
        }
        out.extend_from_slice(&chunk[..read as usize]);
        on_progress(out.len(), total_opt);
    }

    Ok(out)
}

fn http_get_redirect_location(url: &str, timeout_ms: i32) -> Result<String, String> {
    let parsed = parse_https_url(url)?;
    if !is_allowed_ota_url(url) {
        return Err("Tên miền cập nhật không nằm trong danh sách cho phép.".to_string());
    }
    let user_agent = to_wide_null(&format!("zGo/{}", env!("CARGO_PKG_VERSION")));
    let session_ptr = unsafe {
        WinHttpOpen(
            PCWSTR(user_agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            None,
            None,
            0,
        )
    };
    if session_ptr.is_null() {
        return Err("Không khởi tạo được kết nối mạng hệ thống.".to_string());
    }
    let session = HInternetGuard(session_ptr);
    unsafe {
        let _ = WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
    }

    let host_w = to_wide_null(&parsed.host);
    let connect_ptr = unsafe { WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), parsed.port, 0) };
    if connect_ptr.is_null() {
        return Err("Không kết nối được tới máy chủ cập nhật.".to_string());
    }
    let connect = HInternetGuard(connect_ptr);

    let path_w = to_wide_null(&parsed.path_and_query);
    let request_ptr = unsafe {
        WinHttpOpenRequest(
            connect.0,
            w!("HEAD"),
            PCWSTR(path_w.as_ptr()),
            None,
            None,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    if request_ptr.is_null() {
        return Err("Không tạo được yêu cầu kiểm tra bản cập nhật.".to_string());
    }
    let request = HInternetGuard(request_ptr);

    let disable = WINHTTP_DISABLE_REDIRECTS;
    unsafe {
        let _ = WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&disable.to_ne_bytes()),
        );
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)
            .map_err(|e| format!("Gửi yêu cầu kiểm tra thất bại: {e}"))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|e| format!("Không nhận được phản hồi từ máy chủ: {e}"))?;
    }

    let mut status_code: u32 = 0;
    let mut status_size: u32 = size_of::<u32>() as u32;
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some((&raw mut status_code).cast()),
            &mut status_size,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("Không đọc được mã trạng thái HTTP: {e}"))?;
    }
    if !(300..400).contains(&status_code) {
        return Err(format!(
            "Máy chủ phát hành không chuyển hướng (HTTP {status_code})."
        ));
    }

    let mut buf = vec![0u16; 1024];
    let mut byte_len = (buf.len() * size_of::<u16>()) as u32;
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_LOCATION,
            None,
            Some(buf.as_mut_ptr().cast()),
            &mut byte_len,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("Không đọc được đường dẫn chuyển hướng: {e}"))?;
    }
    let units = (byte_len as usize) / size_of::<u16>();
    let location = wide_slice_to_string(&buf[..units.min(buf.len())]);
    if location.is_empty() {
        return Err("Thiếu đường dẫn chuyển hướng bản phát hành.".to_string());
    }
    Ok(location)
}

fn fetch_latest_release_via_redirect(repo: &str) -> Result<OtaStatus, String> {
    let latest_url = format!("https://github.com/{repo}/releases/latest");
    let location = http_get_redirect_location(&latest_url, METADATA_TIMEOUT_MS)?;
    let tag = parse_release_tag_from_url(&location, repo)
        .ok_or_else(|| "Không xác định được phiên bản từ chuyển hướng GitHub.".to_string())?;
    let status =
        build_direct_ota_status(repo, &tag, env!("CARGO_PKG_VERSION"), target_asset_name());
    if let OtaStatus::UpdateAvailable { ref release, .. } = status
        && let Some(ref sums_url) = release.sha256sums_url
    {
        let sums_bytes = http_get_https(
            sums_url,
            "text/plain",
            METADATA_TIMEOUT_MS,
            MAX_METADATA_BYTES,
            |_, _| {},
        )?;
        let sums_text = String::from_utf8(sums_bytes)
            .map_err(|_| "Tệp SHA256SUMS.txt không đúng định dạng UTF-8.".to_string())?;
        if parse_sha256sums(&sums_text, target_asset_name()).is_none() {
            return Err(format!(
                "Bản phát hành {tag} không chứa tệp {} tương thích.",
                target_asset_name()
            ));
        }
    }
    Ok(status)
}

fn fetch_latest_release(repo: &str) -> Result<OtaStatus, String> {
    let repo = repo.trim().trim_matches('/');
    if repo.is_empty() || !repo.contains('/') {
        return Err("Chưa cấu hình kho phát hành cập nhật hợp lệ.".to_string());
    }
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=15");
    match http_get_https(
        &url,
        "application/vnd.github+json",
        METADATA_TIMEOUT_MS,
        MAX_METADATA_BYTES,
        |_, _| {},
    ) {
        Ok(bytes) => {
            let body = String::from_utf8(bytes)
                .map_err(|_| "Phản hồi thông tin phiên bản không hợp lệ.".to_string())?;
            Ok(parse_github_release(
                &body,
                env!("CARGO_PKG_VERSION"),
                target_asset_name(),
            ))
        }
        Err(api_err) => {
            if api_err.contains("giới hạn truy vấn GitHub") {
                diag::log(&format!(
                    "ota API rate limited for repo={repo}; trying releases/latest fallback"
                ));
                match fetch_latest_release_via_redirect(repo) {
                    Ok(status) => Ok(status),
                    Err(fb_err) => {
                        diag::log(&format!("ota redirect fallback failed: {fb_err}"));
                        Err(api_err)
                    }
                }
            } else {
                Err(api_err)
            }
        }
    }
}

fn make_snapshot(
    state: &str,
    latest_version: String,
    update_available: bool,
    message: String,
    progress_percent: u8,
) -> OtaSnapshot {
    OtaSnapshot {
        state: state.to_string(),
        current_version: env!("CARGO_PKG_VERSION").to_string(),
        latest_version,
        update_available,
        message,
        progress_percent,
    }
}

pub fn spawn_check_update(shared: Arc<SharedApp>) {
    if shared.ota_busy.swap(true, Ordering::AcqRel) {
        return;
    }

    let _ = thread::Builder::new()
        .name("zgo-ota-check".to_string())
        .spawn(move || {
            let repo = shared
                .engine
                .lock()
                .map(|s| s.config.ota_repo.clone())
                .unwrap_or_default();

            shared.set_ota_snapshot(make_snapshot(
                "checking",
                String::new(),
                false,
                "Đang kiểm tra bản cập nhật mới...".to_string(),
                0,
            ));

            let current = env!("CARGO_PKG_VERSION");
            diag::log(&format!("ota check started repo={repo} current={current}"));
            match fetch_latest_release(&repo) {
                Ok(OtaStatus::UpdateAvailable { release, .. }) => {
                    if release.asset.is_some() {
                        diag::log(&format!("ota update available version={}", release.version));
                        shared.set_ota_snapshot(make_snapshot(
                            "available",
                            release.version.clone(),
                            true,
                            format!("Đã có phiên bản mới v{}.", release.version),
                            0,
                        ));
                    } else {
                        let msg =
                            format!("Phát hiện bản mới nhưng thiếu tệp {}.", target_asset_name());
                        diag::log(&format!("ota check missing asset: {msg}"));
                        shared.set_ota_snapshot(make_snapshot(
                            "error",
                            release.version,
                            false,
                            msg,
                            0,
                        ));
                    }
                }
                Ok(OtaStatus::UpToDate { .. }) => {
                    diag::log(&format!("ota up to date current={current}"));
                    shared.set_ota_snapshot(make_snapshot(
                        "up_to_date",
                        current.to_string(),
                        false,
                        format!("Bạn đang dùng phiên bản mới nhất (v{current})."),
                        0,
                    ));
                }
                Ok(OtaStatus::Error { message }) => {
                    diag::log(&format!("ota check parse error: {message}"));
                    shared.set_ota_snapshot(make_snapshot(
                        "error",
                        String::new(),
                        false,
                        message,
                        0,
                    ));
                }
                Err(err) => {
                    diag::log(&format!("ota check failed: {err}"));
                    shared.set_ota_snapshot(make_snapshot("error", String::new(), false, err, 0));
                }
            }

            shared.ota_busy.store(false, Ordering::Release);
        });
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn write_apply_script(
    script_path: &Path,
    pid: u32,
    new_exe: &Path,
    target_exe: &Path,
    bak_exe: &Path,
    sums_path: &Path,
) -> Result<(), String> {
    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
$targetPid = {pid}
$newExe = {new_exe}
$targetExe = {target_exe}
$bakExe = {bak_exe}
$sumsFile = {sums_file}

try {{
    Wait-Process -Id $targetPid -Timeout 15 -ErrorAction SilentlyContinue
}} catch {{}}

Start-Sleep -Milliseconds 250

$replaced = $false
for ($i = 0; $i -lt 20; $i++) {{
    try {{
        if (Test-Path -LiteralPath $bakExe) {{
            Remove-Item -LiteralPath $bakExe -Force -ErrorAction SilentlyContinue
        }}
        if (Test-Path -LiteralPath $targetExe) {{
            Move-Item -LiteralPath $targetExe -Destination $bakExe -Force
        }}
        Copy-Item -LiteralPath $newExe -Destination $targetExe -Force
        $replaced = $true
        break
    }} catch {{
        Start-Sleep -Milliseconds 250
    }}
}}

if ($replaced) {{
    Start-Process -FilePath $targetExe
    Remove-Item -LiteralPath $newExe -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $sumsFile -Force -ErrorAction SilentlyContinue
}} else {{
    if ((Test-Path -LiteralPath $bakExe) -and -not (Test-Path -LiteralPath $targetExe)) {{
        Move-Item -LiteralPath $bakExe -Destination $targetExe -Force -ErrorAction SilentlyContinue
    }}
    if (Test-Path -LiteralPath $targetExe) {{
        Start-Process -FilePath $targetExe
    }}
}}
"#,
        pid = pid,
        new_exe = ps_quote(&new_exe.display().to_string()),
        target_exe = ps_quote(&target_exe.display().to_string()),
        bak_exe = ps_quote(&bak_exe.display().to_string()),
        sums_file = ps_quote(&sums_path.display().to_string()),
    );

    let script_crlf = script.replace("\r\n", "\n").replace('\n', "\r\n");
    let mut file = File::create(script_path)
        .map_err(|e| format!("Không tạo được tệp kịch bản cập nhật: {e}"))?;
    // UTF-8 BOM guarantees Windows PowerShell 5.1 preserves Unicode paths.
    file.write_all(&[0xEF, 0xBB, 0xBF])
        .map_err(|e| format!("Không ghi được tệp kịch bản cập nhật: {e}"))?;
    file.write_all(script_crlf.as_bytes())
        .map_err(|e| format!("Không ghi được tệp kịch bản cập nhật: {e}"))?;
    let _ = file.sync_all();
    Ok(())
}

pub fn spawn_install_update(shared: Arc<SharedApp>) {
    if shared.ota_busy.swap(true, Ordering::AcqRel) {
        return;
    }

    let _ = thread::Builder::new()
        .name("zgo-ota-install".to_string())
        .spawn(move || {
            let repo = shared
                .engine
                .lock()
                .map(|s| s.config.ota_repo.clone())
                .unwrap_or_default();

            let result: Result<String, String> = (|| {
                diag::log(&format!("ota install started repo={repo}"));
                shared.set_ota_snapshot(make_snapshot(
                    "downloading",
                    String::new(),
                    true,
                    "Đang lấy liên kết tải bản cập nhật...".to_string(),
                    0,
                ));

                let release = match fetch_latest_release(&repo)? {
                    OtaStatus::UpdateAvailable { release, .. } => release,
                    OtaStatus::UpToDate { current_version } => {
                        diag::log(&format!(
                            "ota install skipped; already up to date v{current_version}"
                        ));
                        return Ok(format!(
                            "Bạn đang dùng phiên bản mới nhất (v{current_version})."
                        ));
                    }
                    OtaStatus::Error { message } => return Err(message),
                };
                let latest = release.version;
                let asset_name = target_asset_name();
                let asset = release
                    .asset
                    .ok_or_else(|| format!("Bản phát hành v{latest} không có tệp {asset_name}."))?;
                let asset_url = asset.url;
                let sums_url = release.sha256sums_url.ok_or_else(|| {
                    "Bản phát hành thiếu tệp kiểm tra toàn vẹn SHA256SUMS.txt.".to_string()
                })?;

                diag::log(&format!("ota downloading v{latest} asset={asset_name}"));
                let dir = updates_dir()?;
                let new_exe_path = dir.join(format!("{asset_name}.new"));
                let sums_path = dir.join("SHA256SUMS.txt");

                let sums_bytes = http_get_https(
                    &sums_url,
                    "text/plain",
                    METADATA_TIMEOUT_MS,
                    MAX_METADATA_BYTES,
                    |_, _| {},
                )?;
                let sums_text = String::from_utf8(sums_bytes)
                    .map_err(|_| "Tệp SHA256SUMS.txt không đúng định dạng UTF-8.".to_string())?;
                let expected_hash = parse_sha256sums(&sums_text, asset_name)
                    .ok_or_else(|| format!("Không tìm thấy mã băm SHA-256 cho {asset_name}."))?;
                fs::write(&sums_path, sums_text.as_bytes())
                    .map_err(|e| format!("Không lưu được SHA256SUMS.txt: {e}"))?;

                let mut last_pct: u8 = 0;
                let latest_for_cb = latest.clone();
                let shared_for_cb = Arc::clone(&shared);
                let binary_bytes = http_get_https(
                    &asset_url,
                    "application/octet-stream",
                    DOWNLOAD_TIMEOUT_MS,
                    MAX_BINARY_BYTES,
                    move |received, total| {
                        if let Some(t) = total
                            && t > 0
                        {
                            let pct = ((received as u128 * 100) / t as u128).min(100) as u8;
                            if pct >= last_pct.saturating_add(4) || pct == 100 {
                                last_pct = pct;
                                shared_for_cb.set_ota_snapshot(make_snapshot(
                                    "downloading",
                                    latest_for_cb.clone(),
                                    true,
                                    format!("Đang tải v{latest_for_cb}... ({pct}%)"),
                                    pct,
                                ));
                            }
                        }
                    },
                )?;

                shared.set_ota_snapshot(make_snapshot(
                    "verifying",
                    latest.clone(),
                    true,
                    "Đang xác minh mã băm SHA-256...".to_string(),
                    100,
                ));

                fs::write(&new_exe_path, &binary_bytes)
                    .map_err(|e| format!("Không lưu được tệp bản cập nhật mới: {e}"))?;

                let actual_hash = sha256_file_hex(&new_exe_path)
                    .map_err(|e| format!("Không tính được mã băm SHA-256: {e}"))?;
                if !verify_sha256_hex(&actual_hash, &expected_hash) {
                    let _ = fs::remove_file(&new_exe_path);
                    diag::log(&format!("ota sha256 mismatch for v{latest}"));
                    return Err(
                        "Mã băm SHA-256 không khớp — đã hủy cập nhật vì lý do an toàn.".to_string(),
                    );
                }
                diag::log(&format!("ota sha256 verified for v{latest}"));

                let target_exe = env::current_exe()
                    .map_err(|e| format!("Không xác định được đường dẫn ứng dụng hiện tại: {e}"))?;
                let bak_exe = bak_path_for(&target_exe);
                let script_path = dir.join("apply-update.ps1");
                write_apply_script(
                    &script_path,
                    std::process::id(),
                    &new_exe_path,
                    &target_exe,
                    &bak_exe,
                    &sums_path,
                )?;

                shared.set_ota_snapshot(make_snapshot(
                    "installing",
                    latest.clone(),
                    true,
                    format!("Đang cài đặt v{latest} và khởi động lại..."),
                    100,
                ));

                Command::new("powershell.exe")
                    .args([
                        "-NoProfile",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-File",
                        &script_path.display().to_string(),
                    ])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                    .map_err(|e| format!("Không khởi chạy được trình cài đặt bản cập nhật: {e}"))?;

                diag::log(&format!(
                    "ota apply script launched for v{latest}; exiting for swap"
                ));
                shared.post_tray(WM_APP_QUIT);
                Ok(format!("Đang cập nhật lên v{latest}..."))
            })();

            if let Err(err) = result {
                diag::log(&format!("ota install failed: {err}"));
                shared.set_ota_snapshot(make_snapshot("error", String::new(), false, err, 0));
            }
            shared.ota_busy.store(false, Ordering::Release);
        });
}
