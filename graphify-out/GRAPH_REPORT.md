# Graph Report - zGo  (2026-12-29)

## Corpus Check
- 152 files · ~431,803 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 14 file(s) not represented in the graph (top: (none) 3, .license 3, .ico 3)

## Summary
- 4126 nodes · 9704 edges · 152 communities (108 shown, 44 thin omitted)
- Extraction: 93% EXTRACTED · 7% INFERRED · 0% AMBIGUOUS · INFERRED: 727 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `b792c17c`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- zgo-ffi/src/lib.rs
- ocr.rs
- tray.rs
- webview.rs
- ghost_overlay.rs
- selection_icon.rs
- TranslateService
- ZgoUpdater
- translate_overlay.rs
- hook.rs
- state.rs
- RustBridge
- CodingKeys
- zgo-core/src/lib.rs
- UiCommand
- translate_service.rs
- lexicon.rs
- focus.rs
- TypingSession
- smart_case.rs
- release_scan.py
- to_wide_null
- core_tests.rs
- zgo-translate/src/engine.rs
- GhostOverlayController
- diag.rs
- SettingsWindowController
- zgo-translate/src/lib.rs
- sender.rs
- SharedApp
- field_probe.rs
- clipboard.rs
- smart.rs
- table.rs
- KeyboardTap
- zgo-search/src/lib.rs
- zgo-ui/src/lib.rs
- session.rs
- cache.rs
- with
- SelectionIconController
- translate_tests.rs
- FocusProbe
- context.rs
- Recorder
- convert.rs
- ClipboardService
- Scanner
- zGo — Đặc tả Tài liệu, Quét CamScanner, OCR & Trích xuất AI → Excel (`docs/ocr-scanner-studio/`)
- extract.rs
- steps
- CaptureService
- zgo-translate/src/config.rs
- HabitStore
- english_check.rs
- scanner_service.rs
- AppDelegate
- zGo — Project Memory & Engineering Log
- tts.rs
- ClipboardStore
- TranslateProviderKind
- TranslateError
- takeZgoString
- zgo-core/src/updater.rs
- usage.rs
- Phase 1 — MVP (`T0–T10`)
- ZgoConfig
- scanner_tests.rs
- zgo-search/src/engine.rs
- zGo v0.0.7 — Đặc tả nâng cấp
- export_pdf.rs
- OcrService
- SearchConfig
- build.rs
- BBox
- Command
- ClipboardTransform
- export_xlsx.rs
- FileCategory
- Quyết định Kiến trúc — zGo (`zgo`)
- clipboard_tests.rs
- zgo_ffi.h
- preprocess_text
- _SeekableSpool
- ScannerService
- store.rs
- WebviewEvent
- Tổng quan tiến độ
- AGENTS.md
- ClipEntry
- glossary.rs
- zgo-ocr/src/providers.rs
- compounds.rs
- zgo-ffi/src/ocr.rs
- zGo — Design System Specification (`DESIGN.md`)
- Nghiên cứu & Khảo sát Mã nguồn mở: OCR, CamScanner, Lens & AI Extraction (2025–2026)
- takeZgoString
- Foundation
- zgo-search/src/lib.rs
- pdf_text.rs
- DocumentIr
- zgo-diagnose.ps1
- CaseMode
- UiSnapshot
- ZgoKeyKind
- .default
- NSObject
- run_windows
- zgo-windows
- release-macos.sh
- cli_bridge.rs
- Scanner
- verify.rs
- .learn_text
- Protected
- JobCheckpoint
- zGo (`v0.0.23`)
- .send
- build-macos.sh
- build-windows.sh
- GEMINI.md
- bump-version.sh
- setup-macos-signing.sh
- sync_to_brain.sh
- run.sh
- is_sensitive_text
- SecretStore
- DropAwareWebView
- .make
- _PrefixedStream
- has_card_number

## God Nodes (most connected - your core abstractions)
1. `SharedApp` - 130 edges
2. `RustBridge` - 111 edges
3. `KeyboardTap` - 70 edges
4. `TypingSession` - 64 edges
5. `UiCommand` - 63 edges
6. `CodingKeys` - 60 edges
7. `TranslateService` - 57 edges
8. `cstr_to_opt_str()` - 46 edges
9. `AppConfig` - 43 edges
10. `to_wide_null()` - 43 edges

## Surprising Connections (you probably didn't know these)
- `Case: Dedicated Event-Tap Thread With Non-Waiting Session Access (macOS)` --references--> `KeyboardTap`  [INFERRED]
  docs/ARCHITECTURE_DECISIONS.md → platforms/macos/Sources/KeyboardTap.swift
- `16. Nâng cấp toàn diện gõ, bảo mật ô nhập, ghost, dịch, tìm kiếm (`v0.0.7`, `2026-12-25`)` --references--> `KeyboardTap`  [INFERRED]
  MEMORY.md → platforms/macos/Sources/KeyboardTap.swift
- `1.5 Liquid Glass Material Layer (`data-style="liquid"`)` --references--> `SettingsWindowController`  [INFERRED]
  docs/design/DESIGN.md → platforms/macos/Sources/SettingsWindowController.swift
- `T6: Windows Host (`crates/zgo-windows`)` --references--> `Scanner`  [INFERRED]
  docs/ocr-scanner-studio/TASKS.md → scripts/release_scan.py
- `Bố trí mô-đun theo lớp` --references--> `Scanner`  [INFERRED]
  docs/ocr-scanner-studio/SPEC.md → scripts/release_scan.py

## Import Cycles
- 1-file cycle: `crates/zgo-core/src/syllable.rs -> crates/zgo-core/src/syllable.rs`
- 1-file cycle: `crates/zgo-core/src/session.rs -> crates/zgo-core/src/session.rs`
- 1-file cycle: `crates/zgo-translate/src/chunk.rs -> crates/zgo-translate/src/chunk.rs`
- 2-file cycle: `crates/zgo-windows/src/secrets.rs -> crates/zgo-windows/src/state.rs -> crates/zgo-windows/src/secrets.rs`
- 2-file cycle: `crates/zgo-ffi/src/host.rs -> crates/zgo-ffi/src/lib.rs -> crates/zgo-ffi/src/host.rs`
- 2-file cycle: `crates/zgo-core/src/compounds.rs -> crates/zgo-core/src/lexicon.rs -> crates/zgo-core/src/compounds.rs`

## Communities (152 total, 44 thin omitted)

### Community 0 - "zgo-ffi/src/lib.rs"
Cohesion: 0.05
Nodes (109): split_first_word(), c(), config_patch_preserves_fields_the_host_does_not_know(), field_policy_round_trip(), ghost_helpers_round_trip(), json_or_null(), key(), learned_override_round_trip() (+101 more)

### Community 1 - "ocr.rs"
Cohesion: 0.03
Nodes (35): ActiveRecorder, Avi, Ffmpeg, capture_rect_bgra(), captures_dir(), copy_png_base64_to_clipboard(), crc32(), encode_bgra_to_jpeg() (+27 more)

### Community 2 - "tray.rs"
Cohesion: 0.02
Nodes (25): IDM_CHECK_UPDATE, IDM_CONVERT_CLIPBOARD, IDM_METHOD_SIMPLE_TELEX, IDM_METHOD_TELEX, IDM_METHOD_TELEX_W, IDM_METHOD_VIQR, IDM_METHOD_VNI, IDM_OPEN_ADVANCED (+17 more)

### Community 3 - "webview.rs"
Cohesion: 0.04
Nodes (42): ThemeMode, Dark, Light, System, resolve_is_dark(), WindowMode, Advanced, Capture (+34 more)

### Community 4 - "ghost_overlay.rs"
Cohesion: 0.04
Nodes (45): accessible_caret_rect(), blend_over(), compute_overlay_metrics(), create_ui_font(), drain_messages_and_apply(), draw_text_safe(), GENERATION, GHOST_CLASS_NAME (+37 more)

### Community 5 - "selection_icon.rs"
Cohesion: 0.04
Nodes (39): AUTOHIDE_MS, CLASS_NAME, DEBOUNCE_MS, ensure_uia(), hide(), hide_window(), ICON_HWND, ICON_LOGICAL_SIZE (+31 more)

### Community 6 - "TranslateService"
Cohesion: 0.07
Nodes (7): T6: Windows: ghost, phím số phụ, SendInput, lưu thói quen, TranslateOverlayController, TranslateService, .autoClipboardEnabled, .selectionTranslateIconEnabled, TranslationRun, .canHedge

### Community 7 - "ZgoUpdater"
Cohesion: 0.12
Nodes (5): ParsedRelease, ZgoOtaState, ZgoUpdater, UpdateSignature, Security

### Community 8 - "translate_overlay.rs"
Cohesion: 0.05
Nodes (22): draw_overlay(), draw_text_safe(), init_channel(), make_font(), OVERLAY_CLASS, OVERLAY_HWND, OVERLAY_TX, overlay_wnd_proc() (+14 more)

### Community 9 - "hook.rs"
Cohesion: 0.03
Nodes (44): ALT_LEFT, ALT_RIGHT, check_tap_release_toggle(), CHORD_ALT_SHIFT_ARMED, CHORD_CTRL_SHIFT_ARMED, CHORD_TAINTED, consume_key(), CONSUMED_VKS (+36 more)

### Community 10 - "state.rs"
Cohesion: 0.03
Nodes (49): ToggleHotkey, AltShift, AltZ, CtrlShift, ActiveApp, app_profile_slug(), app_profile_to_u8(), encode_hotkey_preset() (+41 more)

### Community 11 - "RustBridge"
Cohesion: 0.07
Nodes (8): RustBridge, .appVersion, .config, .hasRequiredPermissions, .isEnabled, .isMacOS27OrLater, .macOSVersionString, jsonText()

### Community 12 - "CodingKeys"
Cohesion: 0.03
Nodes (58): CodingKeys, accel_backspace_enabled, accel_backspace_speed, app_lang_memory, auto_learn_enabled, auto_space_punctuation, banking_strip_accents, brackets (+50 more)

### Community 13 - "zgo-core/src/lib.rs"
Cohesion: 0.05
Nodes (58): AppConfig, CAPTURE_FULLSCREEN_HOTKEY_PRESETS, CAPTURE_RECORD_HOTKEY_PRESETS, CAPTURE_REGION_HOTKEY_PRESETS, CLIPBOARD_HOTKEY_PRESETS, CLIPBOARD_STACK_HOTKEY_PRESETS, COMPACT_HOTKEY_PRESETS, CONFIG_SCHEMA_VERSION (+50 more)

### Community 14 - "UiCommand"
Cohesion: 0.03
Nodes (62): UiCommand, AddLearnedWord, CaptureFullscreen, CaptureOcrTranslate, CaptureRegion, CaptureStartRecording, CaptureStopRecording, CheckEnglishGrammar (+54 more)

### Community 15 - "translate_service.rs"
Cohesion: 0.04
Nodes (27): MapVaultLookup, execute_translation(), HInternetGuard, http_session(), init_channel(), INTERNET_SCHEME_HTTPS, MAX_RESPONSE_BYTES, run_translate_loop() (+19 more)

### Community 16 - "lexicon.rs"
Cohesion: 0.10
Nodes (25): MacroEntry, adjust_mid_sentence_case(), apply_first_case(), bigram_after_space(), bigram_partial(), CURATED_BIGRAMS, curated_next(), EN_TECH_TERMS (+17 more)

### Community 17 - "focus.rs"
Cohesion: 0.06
Nodes (14): handle_field_focus(), handle_foreground_change(), is_elevated(), notify_if_out_of_reach(), OWN_APP_ID, probe_focused_field(), ProcessHandleGuard, query_exe_info() (+6 more)

### Community 18 - "TypingSession"
Cohesion: 0.08
Nodes (19): apply_case_template(), is_listed_word(), is_marked_syllable(), is_tone_key(), is_word_separator(), minimal_char_diff(), minimal_char_diff_str(), pop_chars() (+11 more)

### Community 19 - "smart_case.rs"
Cohesion: 0.10
Nodes (26): sequence_number(), write_unicode(), CYCLE_ARMED, IN_FLIGHT, inject_char_unicode(), kb_input(), last_cycle(), LAST_CYCLE (+18 more)

### Community 20 - "release_scan.py"
Cohesion: 0.06
Nodes (14): _base62_encode(), _build_rules(), detect_magic_kind(), Finding, github_classic_crc32_valid(), is_sensitive_filename(), load_allowlist(), PatternRule (+6 more)

### Community 21 - "to_wide_null"
Cohesion: 0.08
Nodes (25): is_enabled(), open_run_key(), parse_exe_from_command_line(), quoted_current_exe(), RegKeyGuard, RUN_KEY_PATH, set_enabled(), VALUE_NAME (+17 more)

### Community 22 - "core_tests.rs"
Cohesion: 0.09
Nodes (40): charset_names(), a_mark_typed_after_deleting_the_separator_changes_the_word(), apply_action(), apply_action_cursor(), assert_typed(), auto_restore_non_vietnamese_words(), auto_space_punctuation_with_smart_guards(), backspace_mid_word_and_enter() (+32 more)

### Community 23 - "zgo-translate/src/engine.rs"
Cohesion: 0.09
Nodes (17): chunks_restore_the_text_and_respect_the_limit(), MAX_CHUNK_CHARS, push_piece(), split_chunks(), COOLDOWN, FAILURES_BEFORE_COOLDOWN, HistoryEntry, LruCache (+9 more)

### Community 24 - "GhostOverlayController"
Cohesion: 0.11
Nodes (3): GhostOverlayController, State, Suggestion

### Community 25 - "diag.rs"
Cohesion: 0.13
Nodes (8): export_autocad_lisp(), install_panic_hook(), log(), log_path(), MAX_LOG_BYTES, show_error_dialog(), unhandled_exception_filter(), try_wm_paste_focused_edit()

### Community 26 - "SettingsWindowController"
Cohesion: 0.17
Nodes (4): ManagedWebWindow, .isOpen, SettingsWindowController, .isAnyOpen

### Community 27 - "zgo-translate/src/lib.rs"
Cohesion: 0.10
Nodes (30): TonePreset, Concise, Formal, Natural, Technical, base64_encode(), format_http_gmt_date(), generate_hex_guid() (+22 more)

### Community 28 - "sender.rs"
Cohesion: 0.09
Nodes (13): held_ctrl_keys(), held_shift_keys(), flush_inputs(), now_unix_ms(), PendingGuard, push_ctrl_keys(), push_unicode_text(), push_vk_tap() (+5 more)

### Community 29 - "SharedApp"
Cohesion: 0.08
Nodes (23): GhostSuggestion, predict_line(), set_shared(), accept_ghost(), replace_job(), set_shared(), SharedApp, enqueue() (+15 more)

### Community 30 - "field_probe.rs"
Cohesion: 0.09
Nodes (14): CALL_TIMEOUT_MS, create_automation(), focused_hwnd(), init_channel(), is_native_password(), LOCATION_BUDGET, MAX_ANCESTORS, native_edit_style() (+6 more)

### Community 31 - "clipboard.rs"
Cohesion: 0.07
Nodes (12): CF_DIB_FMT, CF_UNICODETEXT_FMT, CLIPBOARD_OWNER_HWND, ClipboardGuard, convert_clipboard_now(), GlobalLockGuard, is_marked_private(), normalize_charset_name() (+4 more)

### Community 32 - "smart.rs"
Cohesion: 0.06
Nodes (33): SessionKey, Backspace, Boundary, Enter, Escape, Space, Tab, BackspaceAccelerator (+25 more)

### Community 33 - "table.rs"
Cohesion: 0.19
Nodes (7): SearchMode, All, Contents, Names, build_snippet(), EntryMeta, FileTable

### Community 34 - "KeyboardTap"
Cohesion: 0.12
Nodes (7): FieldPolicy, KeyboardTap, .isEnabled, .isInstalled, SessionState, TranslateHotkeys, .hotkeys

### Community 35 - "zgo-search/src/lib.rs"
Cohesion: 0.12
Nodes (30): Atom, AtomKind, Ext, Glob, InFolder, IsDir, ModifiedAfter, Size (+22 more)

### Community 36 - "zgo-ui/src/lib.rs"
Cohesion: 0.08
Nodes (33): APP_ICON_SVG, assert_common_design_invariants(), capture_and_clipboard_html_satisfy_invariants(), CAPTURE_HTML, CLIPBOARD_HTML, COMPACT_HTML, compact_html_satisfies_invariants_and_ipc(), default_accel_backspace_speed() (+25 more)

### Community 37 - "session.rs"
Cohesion: 0.07
Nodes (34): InputMethod, SimpleTelex, Telex, TelexW, Viqr, Vni, apply_tone_to_vowel(), are_often_swapped() (+26 more)

### Community 38 - "cache.rs"
Cohesion: 0.15
Nodes (12): cache_path(), get(), get_str(), get_u32(), load_table(), MAGIC, MAX_STRING, NO_CONTENT (+4 more)

### Community 39 - "with"
Cohesion: 0.06
Nodes (34): if, needs, runs-on, steps, version, jobs, draft, release-windows (+26 more)

### Community 41 - "translate_tests.rs"
Cohesion: 0.15
Nodes (19): translate_shared(), TranslationRequest, parse_response(), strip_think_blocks(), unescape_html_basic(), engine_fallback_cache_and_history_ring_buffer(), GTX, gtx_reply() (+11 more)

### Community 42 - "FocusProbe"
Cohesion: 0.12
Nodes (3): 21. Chrome trên macOS chỉ mô tả trang khi được hỏi (`v0.0.14`, `2026-12-26`), RunLoopThread, FocusProbe

### Community 43 - "context.rs"
Cohesion: 0.08
Nodes (35): AppProfile, BrowserOmnibox, CadClipboard, CodeTerminal, Normal, ADDRESS_LABELS, banking_hosts_match_only_real_subdomains(), CHAT_APPS (+27 more)

### Community 44 - "Recorder"
Cohesion: 0.12
Nodes (3): Press, Recorder, Word

### Community 45 - "convert.rs"
Cohesion: 0.09
Nodes (34): convert_smart_case(), cycle_smart_case(), find_smart_case_range(), has_accented_vn_vowel(), is_ascii_vowel(), is_horizontal_ws(), is_sentence_terminator(), is_slash_amp_pair() (+26 more)

### Community 46 - "ClipboardService"
Cohesion: 0.10
Nodes (3): ClipboardService, nowMs(), jsonObject()

### Community 47 - "Scanner"
Cohesion: 0.33
Nodes (4): archive_kind(), DecompressionBudget, DecompressionLimitError, ScanError

### Community 48 - "zGo — Đặc tả Tài liệu, Quét CamScanner, OCR & Trích xuất AI → Excel (`docs/ocr-scanner-studio/`)"
Cohesion: 0.07
Nodes (29): 10.1. Bố cục `crates/zgo-ui/assets/scanner.html` (`1080×700`, min `840×540`), 10.2. Native Drag-and-Drop, File Dialogs & IPC mới, 10. Thiết kế Giao diện `scanner.html` & Tích hợp Host, 11. Hợp đồng FFI (`crates/zgo-ffi/src/ocr.rs` & `include/zgo_ffi.h`), 12. Tiêu chuẩn Nghiệm thu, Ngân sách Hiệu năng & Rủi ro, 1. Mục tiêu & Phạm vi (đã chốt qua phỏng vấn), 2. Ràng buộc Bất biến của zGo, 3. Kiến trúc Tổng thể & Phân lớp Crate (+21 more)

### Community 49 - "extract.rs"
Cohesion: 0.12
Nodes (25): collapse_whitespace(), decode_html_entity(), decode_text_bytes(), extract_pdf_bt_blocks(), extract_pdf_text(), extract_text(), extract_zip_matching(), extract_zip_xml() (+17 more)

### Community 50 - "steps"
Cohesion: 0.09
Nodes (27): runs-on, steps, runs-on, steps, strategy, jobs, build-macos, build-windows (+19 more)

### Community 51 - "CaptureService"
Cohesion: 0.13
Nodes (3): CaptureService, .capturesDirectoryURL, .isRecording

### Community 52 - "zgo-translate/src/config.rs"
Cohesion: 0.15
Nodes (15): default_context_window(), default_hotkey_ocr(), default_hotkey_quick_panel(), default_hotkey_selection(), default_overlay_auto_hide_sec(), default_providers(), default_source_lang(), default_swap_target_lang() (+7 more)

### Community 53 - "HabitStore"
Cohesion: 0.17
Nodes (3): HabitStore, PhraseCount, WordCount

### Community 54 - "english_check.rs"
Cohesion: 0.13
Nodes (26): autocorrect_english_word(), check_english_text(), check_english_text_with_mode(), check_english_with_harper(), COMMON_TYPOS, CONSONANT_U_PREFIXES, damerau_levenshtein_is_1(), expects_an() (+18 more)

### Community 57 - "zGo — Project Memory & Engineering Log"
Cohesion: 0.08
Nodes (26): 10. Sửa lỗi Cửa sổ zGo Trắng & AutoCAD `phan hoàng vi?t` (`2026-12-25`), 11. Sửa lỗi OTA, Tăng phiên bản `v0.0.2`, Icon Cập nhật Góc phải Dưới & Kết nối `zapp-brain` (`2026-12-25`), 13. Chẩn đoán & Khắc phục Mất quyền Accessibility sau Cập nhật macOS (`v0.0.4`, `2026-12-25`), 14. Bảng Kích hoạt Quyền macOS 27.3 (`permissions.html`, `v0.0.5`, `2026-12-25`), 15. Sửa Regression `guard CGPreflightListenEventAccess()` trong `v0.0.5` (`v0.0.6`, `2026-12-25`), 16. Nâng cấp toàn diện gõ, bảo mật ô nhập, ghost, dịch, tìm kiếm (`v0.0.7`, `2026-12-25`), 17. Giữ quyền macOS qua các lần cập nhật và sửa lỗi khi cài thử (`v0.0.8`, `2026-12-25`), 18. Mất chữ khi bỏ dấu ngay sau phím `A` (`v0.0.9`–`v0.0.10`, `2026-12-26`) (+18 more)

### Community 58 - "tts.rs"
Cohesion: 0.11
Nodes (8): init_channel(), run_tts_loop(), speak(), TTS_TX, TtsCmd, Quit, Speak, Stop

### Community 59 - "ClipboardStore"
Cohesion: 0.13
Nodes (4): ClipEntry, ClipboardStore, normalize_app(), sha256_hex()

### Community 60 - "TranslateProviderKind"
Cohesion: 0.11
Nodes (11): MapKeyLookup, TranslateProviderKind, AiClaude, AiGemini, AiOpenAiCompat, FreeGoogleGtx, FreeGoogleWeb, FreeMicrosoft (+3 more)

### Community 61 - "TranslateError"
Cohesion: 0.11
Nodes (21): fetch(), GIVE_UP, HEDGE_DELAY, lock(), PreparedCandidate, TranslateError, AllProvidersFailed, EmptyInput (+13 more)

### Community 63 - "zgo-core/src/updater.rs"
Cohesion: 0.11
Nodes (38): ALLOWED_OTA_HOSTS, build_direct_ota_status(), bytes_to_hex_lower(), decode_sha256_hex(), GhAsset, GhRelease, hex_val(), is_allowed_ota_url() (+30 more)

### Community 64 - "usage.rs"
Cohesion: 0.15
Nodes (9): boost_for_weight(), BOOST_PER_DOUBLING, HALF_LIFE_SECS, MAX_BOOST, MAX_ENTRIES, now_secs(), StoredUsage, UsageTracker (+1 more)

### Community 65 - "Phase 1 — MVP (`T0–T10`)"
Cohesion: 0.10
Nodes (22): ZgoOcrSession, Case: OCR & Document Scanner Studio Architecture (`v0.0.24`), Global Constraints, Phase 1 — MVP (`T0–T10`), Phase 2 — Gói Offline Tải Rời & Lens Overlay (`T11–T13`), Phase 3 — Hệ sinh thái AI Mở rộng (`T14`), Review Focus, T0: Khởi tạo `crates/zgo-ocr` & cấu hình `scanner_hotkey` (+14 more)

### Community 66 - "ZgoConfig"
Cohesion: 0.18
Nodes (6): .jobsRootURL, .secretsURL, .translateConfigURL, ZgoConfig, .configURL, ZgoMacroEntry

### Community 67 - "scanner_tests.rs"
Cohesion: 0.08
Nodes (27): apply_page_recipe(), apply_page_recipe_file(), apply_scan_filter(), estimate_background_lum(), is_blank_page(), FFT_SIZE, rotate_image_deg(), compute_homography() (+19 more)

### Community 68 - "zgo-search/src/engine.rs"
Cohesion: 0.13
Nodes (14): is_cloud_placeholder(), known_contents(), KnownContents, mtime_secs(), now_unix_secs(), scan_roots_into_table(), ScannedItem, ScanScope (+6 more)

### Community 69 - "zGo v0.0.7 — Đặc tả nâng cấp"
Cohesion: 0.11
Nodes (18): 1. Mục tiêu, 2. Ràng buộc chung, 3. Hiện trạng cây mã (đã chạy kiểm tra ngày 2026-12-25), 4. Kiến trúc: chính sách nhập liệu (`InputPolicy`), 5.2 Tìm kiếm (`zgo-search`) — lõi xong, vỏ chưa nối, 5.3 Dịch thuật (`zgo-translate`) — lõi xong, vỏ chưa nối, 5.4 Ghost ở vỏ, 5.5 Vỏ Windows (+10 more)

### Community 70 - "export_pdf.rs"
Cohesion: 0.16
Nodes (7): build_tounicode_cmap(), encode_page_jpeg(), encode_utf16be_hex(), export_searchable_pdf(), export_searchable_pdf_from_paths(), write_invisible_unicode_font(), Name

### Community 72 - "SearchConfig"
Cohesion: 0.18
Nodes (7): default_excluded_dirs(), default_hotkey(), default_max_content_kb(), default_max_files(), default_roots(), SEARCH_HOTKEYS, SearchConfig

### Community 73 - "build.rs"
Cohesion: 0.09
Nodes (22): append_ico_group(), build_res(), IDI_APP, IDI_TRAY_E, IDI_TRAY_V, is_valid_ico(), load_ico_or_fallback(), main() (+14 more)

### Community 74 - "BBox"
Cohesion: 0.10
Nodes (29): collect_fallback_boxes(), collect_page_words(), BBox, BlockIr, Figure, Footer, Header, Heading (+21 more)

### Community 75 - "Command"
Cohesion: 0.06
Nodes (28): BackspaceAccelAction, deleteChars, deleteWordFallback, normal, Command, captureFullscreen, captureRecordToggle, captureRegion (+20 more)

### Community 76 - "ClipboardTransform"
Cohesion: 0.17
Nodes (12): ClipboardTransform, DedupLines, ExtractUrls, JsonPretty, Lower, SingleLine, SortLines, StripAccents (+4 more)

### Community 77 - "export_xlsx.rs"
Cohesion: 0.10
Nodes (18): AuditLogEntry, col_letter(), export_extraction_xlsx_3sheet(), ExtractionJobResult, value_to_plain(), write_typed_cell(), compile_schema_offline(), ExtractionSchema (+10 more)

### Community 78 - "FileCategory"
Cohesion: 0.11
Nodes (15): FileCategory, Archive, Audio, Code, Document, Ebook, Executable, Folder (+7 more)

### Community 79 - "Quyết định Kiến trúc — zGo (`zgo`)"
Cohesion: 0.12
Nodes (17): ZgoClipboard, Case: Centralized Keyboard Hub & Universal Recorded Hotkeys (`v0.0.20`), Case: Dedicated Event-Tap Thread With Non-Waiting Session Access (macOS), Case: Dual Offline Warm Paper & Matte Ink UI (Compact 380x500 + Advanced 860x600), Case: Field-Aware Input Policy (`FieldHints` → `InputPolicy`), Case: Fixed Self-Signed Identity for macOS Builds and Updates, Case: Floating Non-Activating Selection Translate Icon With Anti-Overlap Placement (`v0.0.23`), Case: Free-Tone Composition With Double-`z` Raw Restore State Machine (`v0.0.23`) (+9 more)

### Community 80 - "clipboard_tests.rs"
Cohesion: 0.26
Nodes (9): classify_text(), is_sensitive_clip(), make_preview(), secret_regex(), fuzzy_tag_and_regex_search(), record_dedup_pin_preserve_and_roundtrip(), secret_masking_and_classification(), temp_dir() (+1 more)

### Community 81 - "zgo_ffi.h"
Cohesion: 0.12
Nodes (12): ZgoAppProfile, ZGO_PROFILE_BROWSER_OMNIBOX, ZGO_PROFILE_CAD_CLIPBOARD, ZGO_PROFILE_CODE_TERMINAL, ZGO_PROFILE_NORMAL, ZgoHabits, ZgoSearch, ZgoSession (+4 more)

### Community 82 - "preprocess_text"
Cohesion: 0.19
Nodes (13): collapse_horizontal_whitespace(), collapse_repeated_chars(), collapse_repeated_phrases(), is_markup_tag(), is_only_punctuation_or_space(), MARKUP_TAGS, preprocess_text(), PreprocessConfig (+5 more)

### Community 84 - "ScannerService"
Cohesion: 0.12
Nodes (12): estimate_skew_deg(), sha256_file_hex(), unwrap_provider_text(), detect_quad(), detect_spread_split(), jobs_root(), now_ms(), preview_cache_dir() (+4 more)

### Community 85 - "store.rs"
Cohesion: 0.12
Nodes (17): mask_preview(), ClipboardConfig, ClipboardQueryResponse, ClipKind, Code, Image, Link, Text (+9 more)

### Community 86 - "WebviewEvent"
Cohesion: 0.12
Nodes (16): WebviewEvent, CaptureImageReady, FilesDropped, Ipc, Open, OpenCapture, OpenScanner, OpenScannerWithPaths (+8 more)

### Community 87 - "Tổng quan tiến độ"
Cohesion: 0.11
Nodes (19): Global Constraints, Nhật ký bàn giao, Review Focus, T0: Phần đã hoàn tất, T10: macOS: dịch, clipboard, OCR, tìm kiếm, T11: Giao diện, T12: Kiểm tra toàn phần và rà soát, T13: Gõ thử tay (+11 more)

### Community 88 - "AGENTS.md"
Cohesion: 0.09
Nodes (13): 1. Đọc Memory đầu phiên & Truy vấn `zapp-brain`, 2. Kiến trúc & Kỷ luật An toàn, 3. Quy trình kiểm chứng, tăng phiên bản & đồng bộ `zapp-brain`, zGo v2 Workspace Rules (AGENTS.md), 1. Space & Form, 2. Color & Material, 3. Scale & Rhythm, 4. Composition & Interactive Restraint (+5 more)

### Community 89 - "ClipEntry"
Cohesion: 0.27
Nodes (5): ClipboardQuery, CompiledMatcher, is_edit_distance_at_most_one(), is_subsequence(), MAX_REGEX_BYTES

### Community 90 - "glossary.rs"
Cohesion: 0.32
Nodes (11): apply_error_fixes(), ErrorFixRule, find_match_range(), GlossaryEntry, is_word_char(), make_placeholder(), protect_terms(), replace_all() (+3 more)

### Community 91 - "zgo-ocr/src/providers.rs"
Cohesion: 0.14
Nodes (24): OpenTableState, assert_transport_allowed(), extract_host_for_message(), is_loopback_url(), local_only_blocks_external_and_allows_loopback(), PrivacyError, BlockedCliAgent, BlockedExternalHost (+16 more)

### Community 92 - "compounds.rs"
Cohesion: 0.20
Nodes (11): accented_heads(), continuations(), Index, index(), VI_COMPOUNDS, warm_up_compounds(), compound_next(), fold_vi() (+3 more)

### Community 93 - "zgo-ffi/src/ocr.rs"
Cohesion: 0.19
Nodes (24): into_c_string(), ocr_ffi_round_trip_and_null_safety(), zgo_ocr_apply_recipe_file_json(), zgo_ocr_build_doc_ir_json(), zgo_ocr_commit_extract_response_json(), zgo_ocr_detect_quad_json(), zgo_ocr_detect_spread_split(), zgo_ocr_estimate_skew_deg() (+16 more)

### Community 94 - "zGo — Design System Specification (`DESIGN.md`)"
Cohesion: 0.12
Nodes (17): 0. Brand Logo Suite (Geometric Folded-Ribbon Mark), 1.1 Light Mode — Warm Bone / Stationery (`data-theme="light"`), 1.2 Dark Mode — Warm Obsidian / Matte Ink (`data-theme="dark"`), 1.3 Verified Contrast Ratios (WCAG 2.1 AA / AAA), 1.4 System Theme Resolution, 1.5 Liquid Glass Material Layer (`data-style="liquid"`), 1. Locked Color Tokens, 2. Typography (+9 more)

### Community 95 - "Nghiên cứu & Khảo sát Mã nguồn mở: OCR, CamScanner, Lens & AI Extraction (2025–2026)"
Cohesion: 0.20
Nodes (8): 1. Các đính chính quan trọng so với bản khảo sát đầu, 2. Top Mã nguồn mở OCR & Document Parsing (2025–2026), 3. Chữ viết tay tiếng Việt (Chiến lược 3 tầng), 4. CamScanner, Page Restoration & Desktop Lens UX (2025–2026), 5.1. Pattern Trích xuất → Excel (`.xlsx`), 5.2. AI API Key & AI Agent Auth (Quy tắc đỏ ToS 2026), 5. AI Trích xuất Dữ liệu → Excel & AI Agent Auth / ToS 2026, Nghiên cứu & Khảo sát Mã nguồn mở: OCR, CamScanner, Lens & AI Extraction (2025–2026)

### Community 96 - "takeZgoString"
Cohesion: 0.10
Nodes (4): T7: macOS Host (`platforms/macos`), 5.1 Lõi gõ (`zgo-core`) — ĐÃ XONG, normalizeCharsetName(), takeZgoString()

### Community 97 - "Foundation"
Cohesion: 0.17
Nodes (11): AppKit, ApplicationServices, AVFoundation, Carbon, CoreGraphics, Foundation, PDFKit, UniformTypeIdentifiers (+3 more)

### Community 98 - "zgo-search/src/lib.rs"
Cohesion: 0.11
Nodes (23): classify_extension(), ContentKind, Docx, Epub, Html, Odf, Pdf, Pptx (+15 more)

### Community 99 - "pdf_text.rs"
Cohesion: 0.11
Nodes (19): BatchCostEstimate, DEFAULT_CHUNK_PAGES, DEFAULT_NATIVE_PDF_LIMIT, estimate_batch_cost(), PdfChunkSpec, plan_chunks(), slice_pdf_pages(), PdfProbeResult (+11 more)

### Community 100 - "DocumentIr"
Cohesion: 0.16
Nodes (13): crc32(), export_docx(), MiniZip, render_lines_text(), xml_escape(), export_markdown(), html_escape(), md_escape_cell() (+5 more)

### Community 101 - "zgo-diagnose.ps1"
Cohesion: 0.38
Nodes (6): Add-Blocker(), Find-ZgoWindows(), Invoke-LiveLaunchProbe(), Test-ZgoMutex(), Write-Out(), Write-Section()

### Community 102 - "CaseMode"
Cohesion: 0.17
Nodes (12): apply_transform(), percent_decode(), url_regex(), CaseMode, Keep, Lower, Sentence, Title (+4 more)

### Community 103 - "UiSnapshot"
Cohesion: 0.12
Nodes (15): default_app_profile(), default_engine(), default_ota_state(), default_version(), HostStatus, MacroEntry, OtaSnapshot, ThemeMode (+7 more)

### Community 104 - "ZgoKeyKind"
Cohesion: 0.25
Nodes (8): ZgoKeyKind, ZGO_KEY_BACKSPACE, ZGO_KEY_BOUNDARY, ZGO_KEY_CHAR, ZGO_KEY_ENTER, ZGO_KEY_ESCAPE, ZGO_KEY_SPACE, ZGO_KEY_TAB

### Community 105 - ".default"
Cohesion: 0.15
Nodes (12): default_hotkey_ocr(), default_hotkey_quick_panel(), default_hotkey_selection(), default_overlay_auto_hide_sec(), default_translate_source(), default_translate_target(), default_translate_tone(), TranslateErrorFixEntry (+4 more)

### Community 107 - "run_windows"
Cohesion: 0.14
Nodes (18): set_shared(), acquire_single_instance(), HandleGuard, is_same_executable(), is_zgo_exe_name(), main(), run_habits_loop(), run_windows() (+10 more)

### Community 108 - "zgo-windows"
Cohesion: 0.43
Nodes (8): zgo-clipboard, zgo-core, zgo-ffi, zgo-ocr, zgo-search, zgo-translate, zgo-ui, zgo-windows

### Community 109 - "release-macos.sh"
Cohesion: 0.76
Nodes (6): check_signature(), fail(), require_draft(), require_scanner(), scan_release_files(), release-macos.sh script

### Community 110 - "cli_bridge.rs"
Cohesion: 0.23
Nodes (9): build_cli_argv(), cli_argv_never_uses_unsafe_flags_or_shell(), CliAgentInfo, find_in_path(), KNOWN_AGENTS, list_installed_cli_agents(), run_cli_extract(), set_readonly_best_effort() (+1 more)

### Community 112 - "verify.rs"
Cohesion: 0.39
Nodes (9): extract_balanced_json(), is_valid_vn_date(), is_valid_vn_mst(), num_from(), parse_vn_number(), repair_json_sap_lite(), verify_extraction_output(), VerifyOutcome (+1 more)

### Community 113 - ".learn_text"
Cohesion: 0.35
Nodes (6): clean_token(), diacritic_count(), has_credential_shape(), is_all_digits(), is_password_like(), recency_decay()

### Community 116 - "zGo (`v0.0.23`)"
Cohesion: 0.40
Nodes (4): Build từ mã nguồn, Giấy phép, zGo (`v0.0.24`), Điểm nổi bật (`v0.0.24`)

### Community 126 - "is_sensitive_text"
Cohesion: 0.25
Nodes (7): has_email(), has_long_hex_run(), has_long_url(), has_prefixed_token(), is_sensitive_text(), lexicon_secret_filter_fold_vi_predict_and_speed(), sensitive_filter_catches_passwords_cards_and_otp()

## Knowledge Gaps
- **399 isolated node(s):** `Paper`, `Liquid`, `Basic`, `Harper`, `Normal` (+394 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 1439 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **44 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `main()` connect `zGo v0.0.7 — Đặc tả nâng cấp` to `release_scan.py`, `Scanner`, `Tổng quan tiến độ`?**
  _High betweenness centrality (0.237) - this node is a cross-community bridge._
- **Are the 2 inferred relationships involving `SharedApp` (e.g. with `run_habits_loop()` and `ScannerService`) actually correct?**
  _`SharedApp` has 2 INFERRED edges - model-reasoned connections that need verification._
- **What connects `Paper`, `Liquid`, `Basic` to the rest of the system?**
  _399 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `zgo-ffi/src/lib.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.051923678448545514 - nodes in this community are weakly interconnected._
- **Why does `KeyboardTap` connect `KeyboardTap` to `Foundation`, `TranslateService`, `FocusProbe`, `Command`, `RustBridge`, `Quyết định Kiến trúc — zGo (`zgo`)`, `Protected`, `Tổng quan tiến độ`, `GhostOverlayController`, `zGo — Project Memory & Engineering Log`, `takeZgoString`?**
  _High betweenness centrality (0.193) - this node is a cross-community bridge._
- **Are the 15 inferred relationships involving `RustBridge` (e.g. with `AppDelegate` and `.handleToggleAutoClipTranslate()`) actually correct?**
  _`RustBridge` has 15 INFERRED edges - model-reasoned connections that need verification._
- **Should `ocr.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.031211426556162936 - nodes in this community are weakly interconnected._