//! Windows backend service for `scanner.html`: PDF rendering (`Windows.Data.Pdf`),
//! structured WinRT OCR, pure-Rust CamScanner edits, AI extraction -> 3-sheet Excel,
//! native file dialogs (`IFileOpenDialog`/`IFileSaveDialog`), and safe `zgo-local` preview map.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde_json::{Value, json};
use windows::{
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Storage::{FileAccessMode, StorageFile, Streams::InMemoryRandomAccessStream},
    Win32::{
        Foundation::HWND,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        UI::Shell::{
            Common::COMDLG_FILTERSPEC, FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM,
            FOS_OVERWRITEPROMPT, FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog,
            SIGDN_FILESYSPATH,
        },
    },
    core::HSTRING,
};
use zgo_ocr::{
    BBox, DocumentIr, OcrLayoutMode, OcrPageRaw, PageEditRecipe, PrivacyMode, SourceKind,
    checkpoint::{CheckpointEntry, JobCheckpoint},
    chunker::{
        DEFAULT_CHUNK_PAGES, DEFAULT_NATIVE_PDF_LIMIT, OpenTableState, estimate_batch_cost,
        plan_chunks, slice_pdf_pages,
    },
    cli_bridge::{list_installed_cli_agents, run_cli_extract},
    export_docx::export_docx,
    export_md::export_markdown,
    export_pdf::export_searchable_pdf,
    export_xlsx::{
        AuditLogEntry, ExtractionJobResult, export_extraction_xlsx_3sheet, export_table_xlsx,
    },
    filters::apply_page_recipe_file,
    jdeskew::estimate_skew_deg,
    pdf_text::{extract_digital_pdf_pages, probe_pdf, sha256_file_hex},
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

use crate::{
    ocr,
    state::{SharedApp, to_wide_null},
    translate_service,
};

fn jobs_root() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("TEMP").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("zGo").join("ocr_jobs")
}

fn preview_cache_dir() -> PathBuf {
    let dir = jobs_root().join("previews");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Default)]
pub struct ScannerService {
    privacy_mode: Mutex<PrivacyMode>,
    preview_tokens: Mutex<HashMap<String, PathBuf>>,
    last_ir: Mutex<Option<DocumentIr>>,
    jobs: Mutex<HashMap<String, ExtractionJobResult>>,
}

impl ScannerService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_privacy_mode(&self, mode: &str) -> PrivacyMode {
        let m = match mode {
            "cloud_allowed" => PrivacyMode::CloudAllowed,
            _ => PrivacyMode::LocalOnly,
        };
        if let Ok(mut guard) = self.privacy_mode.lock() {
            *guard = m;
        }
        m
    }

    pub fn privacy_mode(&self) -> PrivacyMode {
        self.privacy_mode
            .lock()
            .map(|g| *g)
            .unwrap_or(PrivacyMode::LocalOnly)
    }

    pub fn register_preview(&self, path: PathBuf) -> String {
        let token = format!(
            "p{}_{}",
            now_ms(),
            self.preview_tokens.lock().map(|m| m.len()).unwrap_or(0)
        );
        if let Ok(mut map) = self.preview_tokens.lock() {
            map.insert(token.clone(), path);
        }
        format!("http://zgo-local.localhost/preview/{token}")
    }

    pub fn resolve_preview_token(&self, token: &str) -> Option<(Vec<u8>, &'static str)> {
        let clean = token.trim().split('?').next().unwrap_or("");
        if clean.is_empty() || clean.contains('/') || clean.contains('\\') || clean.contains("..") {
            return None;
        }
        let path = self.preview_tokens.lock().ok()?.get(clean).cloned()?;
        let bytes = fs::read(&path).ok()?;
        let mime = match path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref()
        {
            Some("jpg") | Some("jpeg") => "image/jpeg",
            Some("webp") => "image/webp",
            _ => "image/png",
        };
        Some((bytes, mime))
    }

    pub fn status_payload(&self) -> Value {
        json!({
            "privacy_mode": self.privacy_mode(),
            "vi_ocr_pack": ocr::check_vi_ocr_pack_installed(),
            "cli_agents": list_installed_cli_agents(),
            "presets": preset_schemas(),
            "platform": "windows",
        })
    }

    /// Probes dropped/selected PDF & image paths and renders thumbnail/preview assets.
    pub fn ingest_paths(&self, paths: &[PathBuf]) -> Vec<Value> {
        let mut docs = Vec::new();
        for path in paths {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            if ext == "pdf" {
                match probe_pdf(path) {
                    Ok(probe) => {
                        let doc_id = format!("doc_{}", &probe.sha256[..probe.sha256.len().min(12)]);
                        let mut pages_meta = Vec::new();
                        let max_thumb = probe.page_count.min(40);
                        for p in 0..max_thumb {
                            let thumb_url = render_pdf_page_to_file(path, p, 240)
                                .ok()
                                .map(|fp| self.register_preview(fp))
                                .unwrap_or_default();
                            let prev_url = if p == 0 {
                                render_pdf_page_to_file(path, p, 1400)
                                    .ok()
                                    .map(|fp| self.register_preview(fp))
                                    .unwrap_or_default()
                            } else {
                                String::new()
                            };
                            pages_meta.push(json!({
                                "page_index": p,
                                "is_digital": probe.digital_pages.contains(&p),
                                "thumb_url": thumb_url,
                                "preview_url": prev_url,
                                "recipe": PageEditRecipe::default(),
                            }));
                        }
                        docs.push(json!({
                            "doc_id": doc_id,
                            "name": path.file_name().and_then(|n| n.to_str()).unwrap_or("document.pdf"),
                            "path": path.to_string_lossy(),
                            "kind": probe.source_kind,
                            "page_count": probe.page_count,
                            "has_digital_signature": probe.has_digital_signature,
                            "is_encrypted": probe.is_encrypted,
                            "sha256": probe.sha256,
                            "pages": pages_meta,
                        }));
                    }
                    Err(e) => docs.push(json!({
                        "path": path.to_string_lossy(),
                        "error": e,
                    })),
                }
            } else if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") {
                let sha = sha256_file_hex(path).unwrap_or_else(|_| format!("{}", now_ms()));
                let doc_id = format!("img_{}", &sha[..sha.len().min(12)]);
                let url = self.register_preview(path.clone());
                docs.push(json!({
                    "doc_id": doc_id,
                    "name": path.file_name().and_then(|n| n.to_str()).unwrap_or("image.png"),
                    "path": path.to_string_lossy(),
                    "kind": SourceKind::Image,
                    "page_count": 1,
                    "has_digital_signature": false,
                    "is_encrypted": false,
                    "sha256": sha,
                    "pages": [{
                        "page_index": 0,
                        "is_digital": false,
                        "thumb_url": url,
                        "preview_url": url,
                        "recipe": PageEditRecipe::default(),
                    }],
                }));
            }
        }
        docs
    }

    pub fn get_page_preview_url(
        &self,
        path: &Path,
        page_index: u32,
        max_edge: u32,
    ) -> Result<String, String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if ext == "pdf" {
            let out = render_pdf_page_to_file(path, page_index, max_edge)?;
            Ok(self.register_preview(out))
        } else {
            Ok(self.register_preview(path.to_path_buf()))
        }
    }

    pub fn apply_recipe_preview(
        &self,
        path: &Path,
        page_index: u32,
        recipe: &PageEditRecipe,
    ) -> Result<Value, String> {
        let src_img_path = if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            render_pdf_page_to_file(path, page_index, 1600)?
        } else {
            path.to_path_buf()
        };
        let out_path = preview_cache_dir().join(format!("edited_{}_{}.png", now_ms(), page_index));
        let (w, h, count) = apply_page_recipe_file(&src_img_path, &out_path, recipe)?;
        let url = self.register_preview(out_path.clone());
        Ok(json!({
            "ok": true,
            "preview_url": url,
            "output_path": out_path.to_string_lossy(),
            "width": w,
            "height": h,
            "pages": count,
        }))
    }

    pub fn auto_quad(&self, path: &Path, page_index: u32) -> Result<Value, String> {
        let img_path = if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            render_pdf_page_to_file(path, page_index, 1024)?
        } else {
            path.to_path_buf()
        };
        let img = zgo_ocr::image::open(&img_path)
            .map_err(|e| e.to_string())?
            .to_rgba8();
        let quad = detect_quad(img.as_raw(), img.width(), img.height());
        let split = detect_spread_split(img.as_raw(), img.width(), img.height());
        Ok(json!({ "ok": true, "quad": quad, "split_spread_x": split }))
    }

    pub fn auto_deskew(&self, path: &Path, page_index: u32) -> Result<Value, String> {
        let img_path = if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            render_pdf_page_to_file(path, page_index, 1024)?
        } else {
            path.to_path_buf()
        };
        let img = zgo_ocr::image::open(&img_path)
            .map_err(|e| e.to_string())?
            .to_rgba8();
        let deg = estimate_skew_deg(img.as_raw(), img.width(), img.height());
        Ok(json!({ "ok": true, "skew_deg": deg }))
    }

    pub fn run_ocr_document(
        &self,
        path: &Path,
        page_indices: &[u32],
        mode_s: &str,
        ignore_regions: &[BBox],
        recipe_opt: Option<&PageEditRecipe>,
    ) -> Result<DocumentIr, String> {
        let mode = match mode_s {
            "single_line" => OcrLayoutMode::SingleLine,
            "code" => OcrLayoutMode::Code,
            "table" => OcrLayoutMode::Table,
            _ => OcrLayoutMode::Natural,
        };
        let is_pdf = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));

        let mut raw_pages: Vec<OcrPageRaw> = Vec::new();
        let mut has_sig = false;
        let mut source_kind = SourceKind::Image;

        if is_pdf {
            let probe = probe_pdf(path)?;
            has_sig = probe.has_digital_signature;
            source_kind = probe.source_kind;
            let targets: Vec<u32> = if page_indices.is_empty() {
                (0..probe.page_count).collect()
            } else {
                page_indices.to_vec()
            };
            let digital_pages = extract_digital_pdf_pages(path, Some(&targets)).unwrap_or_default();
            for p_idx in targets {
                let maybe_dig = digital_pages.iter().find(|p| p.page_index == p_idx);
                if let Some(dig) = maybe_dig
                    && !dig.warnings.iter().any(|w| w == "needs_ocr")
                    && recipe_opt.is_none()
                {
                    raw_pages.push(dig.clone());
                } else {
                    let rendered = render_pdf_page_to_file(path, p_idx, 1800)?;
                    let ocr_target = if let Some(rec) = recipe_opt {
                        let tmp =
                            preview_cache_dir().join(format!("ocr_in_{}_{}.png", now_ms(), p_idx));
                        apply_page_recipe_file(&rendered, &tmp, rec)?;
                        tmp
                    } else {
                        rendered
                    };
                    let bytes = fs::read(&ocr_target).map_err(|e| e.to_string())?;
                    raw_pages.push(ocr::recognize_image_structured(&bytes, "vi", p_idx)?);
                }
            }
        } else {
            let ocr_target = if let Some(rec) = recipe_opt {
                let tmp = preview_cache_dir().join(format!("ocr_img_{}.png", now_ms()));
                apply_page_recipe_file(path, &tmp, rec)?;
                tmp
            } else {
                path.to_path_buf()
            };
            let bytes = fs::read(&ocr_target).map_err(|e| e.to_string())?;
            raw_pages.push(ocr::recognize_image_structured(&bytes, "vi", 0)?);
        }

        let pages = raw_pages
            .into_iter()
            .map(|p| build_page_ir(p, mode, ignore_regions))
            .collect();
        let sha = sha256_file_hex(path).unwrap_or_default();
        let ir = DocumentIr {
            doc_id: format!("doc_{}", &sha[..sha.len().min(12)]),
            source_path: path.to_string_lossy().to_string(),
            source_sha256: sha,
            source_kind,
            has_digital_signature: has_sig,
            pages,
        };
        if let Ok(mut guard) = self.last_ir.lock() {
            *guard = Some(ir.clone());
        }
        Ok(ir)
    }

    pub fn export_document(
        &self,
        doc_ir: &DocumentIr,
        format: &str,
        out_path: &Path,
        page_images: &[zgo_ocr::image::DynamicImage],
    ) -> Result<(), String> {
        match format {
            "pdf" | "searchable_pdf" => export_searchable_pdf(doc_ir, page_images, out_path, 86),
            "docx" => export_docx(doc_ir, out_path),
            "md" | "markdown" => export_markdown(doc_ir, out_path),
            "xlsx" => export_table_xlsx(doc_ir, out_path),
            other => Err(format!("Định dạng chưa hỗ trợ: {other}")),
        }
    }

    pub fn resolve_provider(&self, shared: &Arc<SharedApp>, provider_id: &str) -> ProviderConfig {
        let keys = shared
            .secrets
            .lock()
            .map(|s| s.snapshot_map())
            .unwrap_or_default();
        let tcfg = shared.translate_config.lock().ok();
        let (endpoint, model) = match provider_id {
            "ai_gemini" | "cloud_fast" => (
                tcfg.as_ref()
                    .and_then(|c| c.providers.iter().find(|p| p.kind.id() == "ai_gemini"))
                    .map(|p| p.endpoint.clone())
                    .unwrap_or_default(),
                tcfg.as_ref()
                    .and_then(|c| c.providers.iter().find(|p| p.kind.id() == "ai_gemini"))
                    .map(|p| p.model.clone())
                    .unwrap_or_else(|| "gemini-2.5-flash".to_string()),
            ),
            "ai_claude" | "cloud_deep" => (
                tcfg.as_ref()
                    .and_then(|c| c.providers.iter().find(|p| p.kind.id() == "ai_claude"))
                    .map(|p| p.endpoint.clone())
                    .unwrap_or_default(),
                tcfg.as_ref()
                    .and_then(|c| c.providers.iter().find(|p| p.kind.id() == "ai_claude"))
                    .map(|p| p.model.clone())
                    .unwrap_or_else(|| "claude-sonnet-4-20250514".to_string()),
            ),
            "local_vlm" => (
                "http://127.0.0.1:11434/v1/chat/completions".to_string(),
                "qwen2.5vl".to_string(),
            ),
            _ => (
                tcfg.as_ref()
                    .and_then(|c| {
                        c.providers
                            .iter()
                            .find(|p| p.kind.id() == "ai_openai_compat")
                    })
                    .map(|p| p.endpoint.clone())
                    .unwrap_or_default(),
                tcfg.as_ref()
                    .and_then(|c| {
                        c.providers
                            .iter()
                            .find(|p| p.kind.id() == "ai_openai_compat")
                    })
                    .map(|p| p.model.clone())
                    .unwrap_or_else(|| "gpt-4o-mini".to_string()),
            ),
        };
        let canonical_id = match provider_id {
            "cloud_fast" => "ai_gemini",
            "cloud_deep" => "ai_claude",
            "cloud_open" => "ai_openai_compat",
            other => other,
        };
        let api_key = keys.get(canonical_id).cloned().unwrap_or_default();
        ProviderConfig {
            provider_id: canonical_id.to_string(),
            endpoint,
            model,
            api_key,
            max_tokens: 8192,
        }
    }

    pub fn compile_schema(
        &self,
        shared: &Arc<SharedApp>,
        prompt: &str,
        provider_id: &str,
    ) -> ExtractionSchema {
        if provider_id.starts_with("cli:") || provider_id == "os_native" {
            return compile_schema_offline(prompt);
        }
        let prov = self.resolve_provider(shared, provider_id);
        let Ok(req) = plan_schema_request(self.privacy_mode(), prompt, &prov) else {
            return compile_schema_offline(prompt);
        };
        let Ok((status, bytes)) = translate_service::send_http_raw(
            true,
            &req.url,
            &req.headers,
            Some(req.body.as_bytes()),
            req.connect_timeout_ms,
            req.receive_timeout_ms,
            4 * 1024 * 1024,
        ) else {
            return compile_schema_offline(prompt);
        };
        if !(200..300).contains(&status) {
            return compile_schema_offline(prompt);
        }
        let unwrapped = unwrap_provider_text(&String::from_utf8_lossy(&bytes));
        zgo_ocr::verify::repair_json_sap_lite(&unwrapped)
            .ok()
            .and_then(|v| serde_json::from_value::<ExtractionSchema>(v).ok())
            .unwrap_or_else(|| compile_schema_offline(prompt))
    }

    pub fn run_extraction_batch(
        &self,
        shared: &Arc<SharedApp>,
        job_id: &str,
        paths: &[PathBuf],
        prompt: &str,
        schema: &ExtractionSchema,
        provider_id: &str,
    ) -> Result<ExtractionJobResult, String> {
        let mode = self.privacy_mode();
        let schema_hash = schema.hash_hex();
        let mut cp = JobCheckpoint::open(&jobs_root(), job_id)?;
        let mut all_records = Vec::new();
        let mut audit_logs = Vec::new();

        for path in paths {
            let file_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_string();
            let is_pdf = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
            let sha = sha256_file_hex(path).unwrap_or_default();
            let page_count = if is_pdf {
                probe_pdf(path).map(|p| p.page_count).unwrap_or(1)
            } else {
                1
            };
            let chunks = plan_chunks(page_count, DEFAULT_NATIVE_PDF_LIMIT, DEFAULT_CHUNK_PAGES);
            let mut carry_over: Option<OpenTableState> = None;

            for chunk in chunks {
                let page_range = format!("{}-{}", chunk.start_page, chunk.end_page);
                if let Some(cached) = cp.get(&sha, &page_range, &schema_hash) {
                    all_records.extend(cached.records.clone());
                    continue;
                }
                let t0 = Instant::now();
                let est = estimate_batch_cost(1, chunk.page_count, provider_id);

                let raw_out = if let Some(agent_id) = provider_id.strip_prefix("cli:") {
                    let schema_str =
                        serde_json::to_string(&schema.to_json_schema()).unwrap_or_default();
                    let staged = if is_pdf && agent_id == "codex" {
                        let mut pngs = Vec::new();
                        for p in chunk.start_page..chunk.end_page {
                            if let Ok(fp) = render_pdf_page_to_file(path, p, 1600) {
                                pngs.push(fp);
                            }
                        }
                        pngs
                    } else {
                        vec![path.clone()]
                    };
                    run_cli_extract(mode, agent_id, &staged, prompt, &schema_str, 180_000)?
                } else {
                    let prov = self.resolve_provider(shared, provider_id);
                    let attachments = if is_pdf {
                        if provider_id == "local_vlm" {
                            let mut atts = Vec::new();
                            for p in chunk.start_page..chunk.end_page {
                                if let Ok(fp) = render_pdf_page_to_file(path, p, 1400)
                                    && let Ok(b) = fs::read(&fp)
                                {
                                    atts.push(MediaAttachment::from_bytes("image/png", &b));
                                }
                            }
                            atts
                        } else {
                            let pdf_bytes = if page_count <= DEFAULT_NATIVE_PDF_LIMIT {
                                fs::read(path).map_err(|e| e.to_string())?
                            } else {
                                slice_pdf_pages(path, chunk.start_page, chunk.end_page)?
                            };
                            vec![MediaAttachment::from_bytes("application/pdf", &pdf_bytes)]
                        }
                    } else {
                        let b = fs::read(path).map_err(|e| e.to_string())?;
                        let mime = match path
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.to_ascii_lowercase())
                            .as_deref()
                        {
                            Some("jpg") | Some("jpeg") => "image/jpeg",
                            Some("webp") => "image/webp",
                            _ => "image/png",
                        };
                        vec![MediaAttachment::from_bytes(mime, &b)]
                    };
                    let req = plan_extract_request(
                        mode,
                        prompt,
                        schema,
                        &attachments,
                        carry_over.as_ref(),
                        &prov,
                    )?;
                    let (status, resp_bytes) = translate_service::send_http_raw(
                        true,
                        &req.url,
                        &req.headers,
                        Some(req.body.as_bytes()),
                        req.connect_timeout_ms,
                        req.receive_timeout_ms,
                        16 * 1024 * 1024,
                    )?;
                    if !(200..300).contains(&status) {
                        return Err(format!("Máy chủ AI trả mã lỗi HTTP {status}."));
                    }
                    String::from_utf8_lossy(&resp_bytes).into_owned()
                };

                let unwrapped = unwrap_provider_text(&raw_out);
                let outcome = verify_extraction_output(&unwrapped, schema, &file_name, None);
                carry_over = outcome.open_table_state;
                let has_review = outcome.records.iter().any(|r| {
                    r.get("_needs_review")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                });
                cp.record(CheckpointEntry {
                    file_sha256: sha.clone(),
                    page_range: page_range.clone(),
                    schema_hash: schema_hash.clone(),
                    records: outcome.records.clone(),
                })?;
                audit_logs.push(AuditLogEntry {
                    file: file_name.clone(),
                    pages: format!("{}-{}", chunk.start_page + 1, chunk.end_page),
                    status: if has_review {
                        "Cần kiểm tra".into()
                    } else {
                        "OK".into()
                    },
                    engine: provider_id.to_string(),
                    elapsed_ms: t0.elapsed().as_millis() as u64,
                    tokens_est: est.est_tokens,
                    note: outcome.issues.join("; "),
                });
                all_records.extend(outcome.records);
            }
        }

        let res = ExtractionJobResult {
            job_id: job_id.to_string(),
            records: all_records,
            audit_logs,
        };
        if let Ok(mut guard) = self.jobs.lock() {
            guard.insert(job_id.to_string(), res.clone());
        }
        Ok(res)
    }

    pub fn export_job_xlsx(
        &self,
        job_id: &str,
        schema: &ExtractionSchema,
        out_path: &Path,
    ) -> Result<(), String> {
        let res = self
            .jobs
            .lock()
            .ok()
            .and_then(|m| m.get(job_id).cloned())
            .ok_or_else(|| "Chưa có dữ liệu trích xuất để xuất Excel.".to_string())?;
        export_extraction_xlsx_3sheet(&res, schema, out_path)
    }

    pub fn last_ir(&self) -> Option<DocumentIr> {
        self.last_ir.lock().ok().and_then(|g| g.clone())
    }
}

/// Renders one PDF page via `Windows.Data.Pdf` (raster-only WinRT API) to a PNG cache file.
pub fn render_pdf_page_to_file(
    path: &Path,
    page_index: u32,
    max_edge: u32,
) -> Result<PathBuf, String> {
    let sha = sha256_file_hex(path).unwrap_or_else(|_| "pdf".to_string());
    let cache = preview_cache_dir().join(format!(
        "{}_p{}_{}.png",
        &sha[..sha.len().min(10)],
        page_index,
        max_edge
    ));
    if cache.exists() {
        return Ok(cache);
    }

    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let res = (|| -> Result<PathBuf, String> {
        let hpath = HSTRING::from(path.to_string_lossy().as_ref());
        let file = StorageFile::GetFileFromPathAsync(&hpath)
            .and_then(|op| op.get())
            .map_err(|e| format!("Không mở được tệp PDF: {e}"))?;
        let pdf_doc = PdfDocument::LoadFromFileAsync(&file)
            .and_then(|op| op.get())
            .map_err(|e| format!("Không nạp được trang PDF: {e}"))?;
        let count = pdf_doc.PageCount().unwrap_or(0);
        if page_index >= count {
            return Err("Chỉ số trang vượt giới hạn PDF.".into());
        }
        let page = pdf_doc
            .GetPage(page_index)
            .map_err(|e| format!("Không lấy được trang PDF: {e}"))?;
        let sz = page.Size().map_err(|e| e.to_string())?;
        let scale = (max_edge as f32 / sz.Width.max(sz.Height).max(1.0)).clamp(0.15, 4.0);
        let opts = PdfPageRenderOptions::new().map_err(|e| e.to_string())?;
        let _ = opts.SetDestinationWidth((sz.Width * scale).round().max(16.0) as u32);
        let _ = opts.SetDestinationHeight((sz.Height * scale).round().max(16.0) as u32);

        let stream = InMemoryRandomAccessStream::new().map_err(|e| e.to_string())?;
        page.RenderWithOptionsToStreamAsync(&stream, &opts)
            .and_then(|op| op.get())
            .map_err(|e| format!("Lỗi render trang PDF: {e}"))?;
        let size = stream.Size().map_err(|e| e.to_string())? as usize;
        let reader = windows::Storage::Streams::DataReader::CreateDataReader(
            &stream.GetInputStreamAt(0).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        reader
            .LoadAsync(size as u32)
            .and_then(|o| o.get())
            .map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; size];
        reader.ReadBytes(&mut buf).map_err(|e| e.to_string())?;
        fs::write(&cache, &buf).map_err(|e| e.to_string())?;
        let _ = file.OpenAsync(FileAccessMode::Read);
        Ok(cache)
    })();
    if com_ok {
        unsafe {
            CoUninitialize();
        }
    }
    res
}

/// Multi-select native Windows file picker (`IFileOpenDialog`).
pub fn pick_open_files_dialog(owner: HWND) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    unsafe {
        let dialog: Result<IFileOpenDialog, _> =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER);
        let Ok(dlg) = dialog else { return paths };
        let opts = dlg.GetOptions().unwrap_or_default();
        let _ = dlg.SetOptions(opts | FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM);
        let name = to_wide_null("Tài liệu & Ảnh (PDF, PNG, JPG, WebP)");
        let spec = to_wide_null("*.pdf;*.png;*.jpg;*.jpeg;*.webp;*.bmp");
        let filters = [COMDLG_FILTERSPEC {
            pszName: windows::core::PCWSTR(name.as_ptr()),
            pszSpec: windows::core::PCWSTR(spec.as_ptr()),
        }];
        let _ = dlg.SetFileTypes(&filters);
        if dlg.Show(owner).is_ok()
            && let Ok(results) = dlg.GetResults()
        {
            let count = results.GetCount().unwrap_or(0);
            for i in 0..count {
                if let Ok(item) = results.GetItemAt(i)
                    && let Ok(pwstr) = item.GetDisplayName(SIGDN_FILESYSPATH)
                {
                    if let Ok(s) = pwstr.to_string() {
                        paths.push(PathBuf::from(s));
                    }
                    windows::Win32::System::Com::CoTaskMemFree(Some(pwstr.0.cast()));
                }
            }
        }
    }
    paths
}

/// Native Windows Save-As dialog (`IFileSaveDialog`).
pub fn pick_save_file_dialog(owner: HWND, default_name: &str, ext: &str) -> Option<PathBuf> {
    unsafe {
        let dlg: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().unwrap_or_default();
        let _ = dlg.SetOptions(opts | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT);
        let name_w = to_wide_null(default_name);
        let _ = dlg.SetFileName(windows::core::PCWSTR(name_w.as_ptr()));
        let ext_w = to_wide_null(ext.trim_start_matches('.'));
        let _ = dlg.SetDefaultExtension(windows::core::PCWSTR(ext_w.as_ptr()));
        dlg.Show(owner).ok()?;
        let item = dlg.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = pwstr.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(pwstr.0.cast()));
        s.map(PathBuf::from)
    }
}

/// Convenience helper for converting a PNG base64 string from `capture.html` to a temp file path.
pub fn write_capture_b64_to_temp(b64: &str) -> Result<PathBuf, String> {
    let raw = BASE64
        .decode(b64.trim())
        .map_err(|e| format!("Dữ liệu ảnh không hợp lệ: {e}"))?;
    let out = preview_cache_dir().join(format!("from_capture_{}.png", now_ms()));
    fs::write(&out, &raw).map_err(|e| e.to_string())?;
    Ok(out)
}
