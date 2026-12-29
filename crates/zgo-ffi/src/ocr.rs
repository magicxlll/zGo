//! C ABI exports for `zgo-ocr` (CamScanner pure-Rust preprocessing, `DocumentIr`,
//! Searchable PDF/DOCX/MD/XLSX export, AI extraction planning/verification, and read-only CLI bridge).

use std::ffi::c_char;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::ptr;

use serde_json::{Value, json};
use zgo_ocr::{
    BBox, DocumentIr, OcrLayoutMode, OcrPageRaw, PageEditRecipe, PrivacyMode,
    checkpoint::{CheckpointEntry, JobCheckpoint},
    chunker::OpenTableState,
    cli_bridge::{list_installed_cli_agents, run_cli_extract},
    export_docx::export_docx,
    export_md::export_markdown,
    export_pdf::export_searchable_pdf_from_paths,
    export_xlsx::{ExtractionJobResult, export_extraction_xlsx_3sheet, export_table_xlsx},
    filters::apply_page_recipe_file,
    jdeskew::estimate_skew_deg,
    pdf_text::{extract_digital_pdf_pages, probe_pdf},
    providers::{
        MediaAttachment, ProviderConfig, plan_extract_request, plan_schema_request,
        unwrap_provider_text,
    },
    quad_detect::detect_quad,
    schema::{ExtractionSchema, compile_schema_offline, preset_schemas},
    spread_split::detect_spread_split,
    table_heuristic::build_page_ir,
    verify::verify_extraction_output,
};

use crate::{cstr_to_opt_str, into_c_string};

/// Opaque OCR / scanner studio session handle owned across the C ABI boundary.
pub struct ZgoOcrSession {
    jobs_dir: PathBuf,
    privacy_mode: PrivacyMode,
}

fn default_jobs_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(base) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(base).join("zGo").join("ocr_jobs");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("zGo")
                .join("ocr_jobs");
        }
    }
    std::env::temp_dir().join("zgo_ocr_jobs")
}

/// # Safety
/// `jobs_dir_utf8` may be null, or must point to a valid NUL-terminated UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_session_new(jobs_dir_utf8: *const c_char) -> *mut ZgoOcrSession {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `cstr_to_opt_str` checks for null and reads a valid NUL-terminated UTF-8 C string.
        let dir = unsafe { cstr_to_opt_str(jobs_dir_utf8) }
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(default_jobs_dir);
        let _ = std::fs::create_dir_all(&dir);
        Box::into_raw(Box::new(ZgoOcrSession {
            jobs_dir: dir,
            privacy_mode: PrivacyMode::LocalOnly,
        }))
    }))
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// `session` must be null or a pointer returned by `zgo_ocr_session_new` not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_session_free(session: *mut ZgoOcrSession) {
    if session.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `session` was allocated by `zgo_ocr_session_new` via `Box::into_raw`.
        unsafe { drop(Box::from_raw(session)) };
    }));
}

/// # Safety
/// `session` must be valid or null; `mode_utf8` must be a valid NUL-terminated UTF-8 C string or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_set_privacy_mode(
    session: *mut ZgoOcrSession,
    mode_utf8: *const c_char,
) -> bool {
    if session.is_null() {
        return false;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `mode_utf8` is validated by `cstr_to_opt_str`.
        let Ok(Some(mode_s)) = (unsafe { cstr_to_opt_str(mode_utf8) }) else {
            return false;
        };
        let mode = match mode_s {
            "local_only" => PrivacyMode::LocalOnly,
            "cloud_allowed" => PrivacyMode::CloudAllowed,
            _ => return false,
        };
        // SAFETY: `session` is non-null and exclusively borrowed inside this FFI call.
        unsafe { (*session).privacy_mode = mode };
        true
    }))
    .unwrap_or(false)
}

#[unsafe(no_mangle)]
pub extern "C" fn zgo_ocr_list_cli_agents_json() -> *mut c_char {
    catch_unwind(|| {
        let agents = list_installed_cli_agents();
        serde_json::to_string(&agents)
            .map(into_c_string)
            .unwrap_or(ptr::null_mut())
    })
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// `path_utf8` must be null or a valid NUL-terminated UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_probe_pdf_json(path_utf8: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `path_utf8` validated by `cstr_to_opt_str`.
        let Ok(Some(path_s)) = (unsafe { cstr_to_opt_str(path_utf8) }) else {
            return ptr::null_mut();
        };
        let val = match probe_pdf(Path::new(path_s)) {
            Ok(p) => json!({ "ok": true, "probe": p }),
            Err(e) => json!({ "ok": false, "error": e }),
        };
        into_c_string(val.to_string())
    }))
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// Pointer arguments must be null or valid NUL-terminated UTF-8 C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_extract_digital_pdf_json(
    path_utf8: *const c_char,
    pages_json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: C string args validated by `cstr_to_opt_str`.
        let Ok(Some(path_s)) = (unsafe { cstr_to_opt_str(path_utf8) }) else {
            return ptr::null_mut();
        };
        // SAFETY: Optional JSON array validated by `cstr_to_opt_str`.
        let page_filter: Option<Vec<u32>> = unsafe { cstr_to_opt_str(pages_json) }
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| serde_json::from_str(s).ok());
        let val = match extract_digital_pdf_pages(Path::new(path_s), page_filter.as_deref()) {
            Ok(pages) => json!({ "ok": true, "pages": pages }),
            Err(e) => json!({ "ok": false, "error": e }),
        };
        into_c_string(val.to_string())
    }))
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// `rgba` must be null or point to at least `w * h * 4` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_detect_quad_json(rgba: *const u8, w: u32, h: u32) -> *mut c_char {
    if rgba.is_null() || w == 0 || h == 0 {
        return ptr::null_mut();
    }
    catch_unwind(AssertUnwindSafe(|| {
        let len = (w as usize).saturating_mul(h as usize).saturating_mul(4);
        // SAFETY: Caller passes a readable RGBA buffer of `w * h * 4` bytes.
        let slice = unsafe { std::slice::from_raw_parts(rgba, len) };
        let quad = detect_quad(slice, w, h);
        into_c_string(json!({ "quad": quad }).to_string())
    }))
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// `rgba` must be null or point to at least `w * h * 4` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_estimate_skew_deg(rgba: *const u8, w: u32, h: u32) -> f32 {
    if rgba.is_null() || w == 0 || h == 0 {
        return 0.0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let len = (w as usize).saturating_mul(h as usize).saturating_mul(4);
        // SAFETY: Caller passes a readable RGBA buffer of `w * h * 4` bytes.
        let slice = unsafe { std::slice::from_raw_parts(rgba, len) };
        estimate_skew_deg(slice, w, h)
    }))
    .unwrap_or(0.0)
}

/// # Safety
/// `rgba` must be null or point to at least `w * h * 4` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_detect_spread_split(rgba: *const u8, w: u32, h: u32) -> i32 {
    if rgba.is_null() || w == 0 || h == 0 {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let len = (w as usize).saturating_mul(h as usize).saturating_mul(4);
        // SAFETY: Caller passes a readable RGBA buffer of `w * h * 4` bytes.
        let slice = unsafe { std::slice::from_raw_parts(rgba, len) };
        match detect_spread_split(slice, w, h) {
            Some(ratio) => (ratio * 1000.0).round() as i32,
            None => -1,
        }
    }))
    .unwrap_or(-1)
}

/// # Safety
/// Pointer arguments must be null or valid NUL-terminated UTF-8 C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_apply_recipe_file_json(
    src_path: *const c_char,
    dst_path: *const c_char,
    recipe_json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Validate all three C strings.
        let (Ok(Some(src)), Ok(Some(dst)), Ok(Some(rj))) = (
            unsafe { cstr_to_opt_str(src_path) },
            unsafe { cstr_to_opt_str(dst_path) },
            unsafe { cstr_to_opt_str(recipe_json) },
        ) else {
            return ptr::null_mut();
        };
        let recipe: PageEditRecipe = serde_json::from_str(rj).unwrap_or_default();
        let val = match apply_page_recipe_file(Path::new(src), Path::new(dst), &recipe) {
            Ok((w, h, pages)) => json!({ "ok": true, "width": w, "height": h, "pages": pages }),
            Err(e) => json!({ "ok": false, "error": e }),
        };
        into_c_string(val.to_string())
    }))
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// Pointer arguments must be null or valid NUL-terminated UTF-8 C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_build_doc_ir_json(
    pages_json: *const c_char,
    mode_utf8: *const c_char,
    ignore_regions_json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Validate C strings.
        let Ok(Some(pj)) = (unsafe { cstr_to_opt_str(pages_json) }) else {
            return ptr::null_mut();
        };
        let Ok(raw_pages) = serde_json::from_str::<Vec<OcrPageRaw>>(pj) else {
            return ptr::null_mut();
        };
        // SAFETY: Optional mode C string.
        let mode_s = unsafe { cstr_to_opt_str(mode_utf8) }
            .ok()
            .flatten()
            .unwrap_or("natural");
        let mode = match mode_s {
            "single_line" => OcrLayoutMode::SingleLine,
            "code" => OcrLayoutMode::Code,
            "table" => OcrLayoutMode::Table,
            _ => OcrLayoutMode::Natural,
        };
        // SAFETY: Optional ignore regions JSON array.
        let ignore_regions: Vec<BBox> = unsafe { cstr_to_opt_str(ignore_regions_json) }
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        let pages: Vec<_> = raw_pages
            .into_iter()
            .map(|p| build_page_ir(p, mode, &ignore_regions))
            .collect();
        let ir = DocumentIr {
            doc_id: "doc".to_string(),
            source_path: String::new(),
            source_sha256: String::new(),
            source_kind: zgo_ocr::SourceKind::Image,
            has_digital_signature: false,
            pages,
        };
        serde_json::to_string(&ir)
            .map(into_c_string)
            .unwrap_or(ptr::null_mut())
    }))
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// Pointer arguments must be null or valid NUL-terminated UTF-8 C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_export_json(
    doc_ir_json: *const c_char,
    format_utf8: *const c_char,
    out_path_utf8: *const c_char,
    options_json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Validate C string pointers.
        let (Ok(Some(ir_s)), Ok(Some(fmt_s)), Ok(Some(out_s))) = (
            unsafe { cstr_to_opt_str(doc_ir_json) },
            unsafe { cstr_to_opt_str(format_utf8) },
            unsafe { cstr_to_opt_str(out_path_utf8) },
        ) else {
            return ptr::null_mut();
        };
        let Ok(doc_ir) = serde_json::from_str::<DocumentIr>(ir_s) else {
            return into_c_string(
                json!({ "ok": false, "error": "DocumentIr không hợp lệ." }).to_string(),
            );
        };
        // SAFETY: Optional options JSON.
        let opts: Value = unsafe { cstr_to_opt_str(options_json) }
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or(Value::Null);
        let out_path = Path::new(out_s);

        let res = match fmt_s {
            "pdf" | "searchable_pdf" => {
                let paths: Vec<String> = opts
                    .get("page_image_paths")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|p| p.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                let q = opts
                    .get("jpeg_quality")
                    .and_then(Value::as_u64)
                    .unwrap_or(86) as u8;
                export_searchable_pdf_from_paths(&doc_ir, &paths, out_path, q)
            }
            "docx" => export_docx(&doc_ir, out_path),
            "md" | "markdown" => export_markdown(&doc_ir, out_path),
            "xlsx" => export_table_xlsx(&doc_ir, out_path),
            other => Err(format!("Định dạng xuất chưa hỗ trợ: {other}")),
        };
        let val = match res {
            Ok(()) => json!({ "ok": true, "path": out_s }),
            Err(e) => json!({ "ok": false, "error": e }),
        };
        into_c_string(val.to_string())
    }))
    .unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn zgo_ocr_preset_schemas_json() -> *mut c_char {
    catch_unwind(|| {
        serde_json::to_string(&preset_schemas())
            .map(into_c_string)
            .unwrap_or(ptr::null_mut())
    })
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// `session` must be null or valid; string pointers must be null or valid UTF-8 C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_plan_schema_request_json(
    session: *const ZgoOcrSession,
    prompt_utf8: *const c_char,
    provider_json: *const c_char,
) -> *mut c_char {
    if session.is_null() {
        return ptr::null_mut();
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Validate `session` and C strings.
        let mode = unsafe { (*session).privacy_mode };
        let Ok(Some(prompt)) = (unsafe { cstr_to_opt_str(prompt_utf8) }) else {
            return ptr::null_mut();
        };
        let prov_s = unsafe { cstr_to_opt_str(provider_json) }
            .ok()
            .flatten()
            .unwrap_or("");
        if prov_s.trim().is_empty() {
            return into_c_string(
                json!({ "ok": true, "kind": "offline", "schema": compile_schema_offline(prompt) })
                    .to_string(),
            );
        }
        let Ok(provider) = serde_json::from_str::<ProviderConfig>(prov_s) else {
            return into_c_string(
                json!({ "ok": false, "error": "Cấu hình nhà cung cấp AI không hợp lệ." }).to_string(),
            );
        };
        let val = match plan_schema_request(mode, prompt, &provider) {
            Ok(req) => json!({ "ok": true, "kind": "http", "request": req }),
            Err(e) => json!({ "ok": false, "error": e, "fallback_schema": compile_schema_offline(prompt) }),
        };
        into_c_string(val.to_string())
    }))
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// `session` must be null or valid; string pointers must be null or valid UTF-8 C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_plan_extract_request_json(
    session: *const ZgoOcrSession,
    job_json: *const c_char,
    chunk_json: *const c_char,
    provider_json: *const c_char,
) -> *mut c_char {
    if session.is_null() {
        return ptr::null_mut();
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Validate `session` and C strings.
        let mode = unsafe { (*session).privacy_mode };
        let (Ok(Some(js)), Ok(Some(cs)), Ok(Some(ps))) = (
            unsafe { cstr_to_opt_str(job_json) },
            unsafe { cstr_to_opt_str(chunk_json) },
            unsafe { cstr_to_opt_str(provider_json) },
        ) else {
            return ptr::null_mut();
        };
        let Ok(job_val) = serde_json::from_str::<Value>(js) else {
            return ptr::null_mut();
        };
        let Ok(chunk_val) = serde_json::from_str::<Value>(cs) else {
            return ptr::null_mut();
        };
        let Ok(provider) = serde_json::from_str::<ProviderConfig>(ps) else {
            return ptr::null_mut();
        };
        let Ok(schema) = serde_json::from_value::<ExtractionSchema>(
            job_val.get("schema").cloned().unwrap_or(Value::Null),
        ) else {
            return into_c_string(
                json!({ "ok": false, "error": "Schema không hợp lệ." }).to_string(),
            );
        };
        let prompt = job_val
            .get("prompt")
            .and_then(Value::as_str)
            .unwrap_or("Trích xuất dữ liệu.");
        let carry_over: Option<OpenTableState> = chunk_val
            .get("carry_over")
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        let attachments: Vec<MediaAttachment> = chunk_val
            .get("attachments")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let val = match plan_extract_request(
            mode,
            prompt,
            &schema,
            &attachments,
            carry_over.as_ref(),
            &provider,
        ) {
            Ok(req) => json!({ "ok": true, "request": req }),
            Err(e) => json!({ "ok": false, "error": e }),
        };
        into_c_string(val.to_string())
    }))
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// `session` must be null or valid; string pointers must be null or valid UTF-8 C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_commit_extract_response_json(
    session: *const ZgoOcrSession,
    job_id: *const c_char,
    chunk_id: *const c_char,
    raw_body_utf8: *const c_char,
    schema_json: *const c_char,
    evidence_text_utf8: *const c_char,
) -> *mut c_char {
    if session.is_null() {
        return ptr::null_mut();
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Validate `session` and C strings.
        let jobs_dir = unsafe { (*session).jobs_dir.clone() };
        let (Ok(Some(jid)), Ok(Some(cid)), Ok(Some(body)), Ok(Some(sj))) = (
            unsafe { cstr_to_opt_str(job_id) },
            unsafe { cstr_to_opt_str(chunk_id) },
            unsafe { cstr_to_opt_str(raw_body_utf8) },
            unsafe { cstr_to_opt_str(schema_json) },
        ) else {
            return ptr::null_mut();
        };
        // SAFETY: Optional evidence text corpus.
        let evidence = unsafe { cstr_to_opt_str(evidence_text_utf8) }
            .ok()
            .flatten();
        let Ok(schema) = serde_json::from_str::<ExtractionSchema>(sj) else {
            return ptr::null_mut();
        };
        let unwrapped = unwrap_provider_text(body);
        let outcome = verify_extraction_output(&unwrapped, &schema, cid, evidence);
        if let Ok(mut cp) = JobCheckpoint::open(&jobs_dir, jid) {
            let _ = cp.record(CheckpointEntry {
                file_sha256: cid.to_string(),
                page_range: "all".to_string(),
                schema_hash: schema.hash_hex(),
                records: outcome.records.clone(),
            });
        }
        into_c_string(json!({ "ok": true, "outcome": outcome }).to_string())
    }))
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// `session` must be null or valid; string pointers must be null or valid UTF-8 C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_run_cli_extract_json(
    session: *const ZgoOcrSession,
    agent_id: *const c_char,
    staged_paths_json: *const c_char,
    prompt_utf8: *const c_char,
    schema_json: *const c_char,
    timeout_ms: u32,
) -> *mut c_char {
    if session.is_null() {
        return ptr::null_mut();
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Validate `session` and C strings.
        let mode = unsafe { (*session).privacy_mode };
        let (Ok(Some(aid)), Ok(Some(paths_s)), Ok(Some(prompt)), Ok(Some(schema_s))) = (
            unsafe { cstr_to_opt_str(agent_id) },
            unsafe { cstr_to_opt_str(staged_paths_json) },
            unsafe { cstr_to_opt_str(prompt_utf8) },
            unsafe { cstr_to_opt_str(schema_json) },
        ) else {
            return ptr::null_mut();
        };
        let paths: Vec<PathBuf> = serde_json::from_str::<Vec<String>>(paths_s)
            .unwrap_or_default()
            .into_iter()
            .map(PathBuf::from)
            .collect();
        let val = match run_cli_extract(mode, aid, &paths, prompt, schema_s, timeout_ms) {
            Ok(stdout) => json!({ "ok": true, "raw": stdout }),
            Err(e) => json!({ "ok": false, "error": e }),
        };
        into_c_string(val.to_string())
    }))
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// `session` must be null or valid; string pointers must be null or valid UTF-8 C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ocr_export_extract_xlsx_json(
    session: *const ZgoOcrSession,
    job_id: *const c_char,
    schema_json: *const c_char,
    out_path_utf8: *const c_char,
) -> *mut c_char {
    if session.is_null() {
        return ptr::null_mut();
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Validate `session` and C strings.
        let jobs_dir = unsafe { (*session).jobs_dir.clone() };
        let (Ok(Some(jid)), Ok(Some(sj)), Ok(Some(out_s))) = (
            unsafe { cstr_to_opt_str(job_id) },
            unsafe { cstr_to_opt_str(schema_json) },
            unsafe { cstr_to_opt_str(out_path_utf8) },
        ) else {
            return ptr::null_mut();
        };
        let Ok(schema) = serde_json::from_str::<ExtractionSchema>(sj) else {
            return ptr::null_mut();
        };
        let records = JobCheckpoint::open(&jobs_dir, jid)
            .map(|cp| cp.all_records())
            .unwrap_or_default();
        let job_res = ExtractionJobResult {
            job_id: jid.to_string(),
            records,
            audit_logs: Vec::new(),
        };
        let val = match export_extraction_xlsx_3sheet(&job_res, &schema, Path::new(out_s)) {
            Ok(()) => json!({ "ok": true, "path": out_s }),
            Err(e) => json!({ "ok": false, "error": e }),
        };
        into_c_string(val.to_string())
    }))
    .unwrap_or(ptr::null_mut())
}
