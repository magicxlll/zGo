# zGo v0.0.7 — Kế hoạch triển khai và checklist

> **Cho agent thực thi:** làm lần lượt từng task, đánh dấu `- [x]` ngay khi bước đó đã được kiểm chứng. Nếu có bộ skill superpowers, dùng `superpowers:executing-plans`.

**Goal:** Hoàn tất nâng cấp zGo từ v0.0.6 lên v0.0.7: gõ, ghost, dịch, tìm kiếm, bảo vệ dữ liệu nhạy cảm trên Windows và macOS.

**Architecture:** Lõi Rust quyết định chính sách nhập liệu và điều phối dịch/tìm kiếm. Hai vỏ chỉ thu thập dữ kiện ở luồng phụ và thi hành.

**Tech Stack:** Rust edition 2024, C-ABI, Swift 5 + AppKit, Win32 (`windows` 0.58), HTML tự chứa.

**Spec:** [`SPEC.md`](SPEC.md)

## Global Constraints

Toàn bộ mục 2 của spec áp dụng cho mọi task. Nhắc lại các điểm dễ vi phạm nhất:

- Hook `WH_KEYBOARD_LL`: chỉ `try_lock` + `try_send` + `catch_unwind`.
- Không ghi đè `/Applications/zGo.app`; chỉ build vào `dist/`.
- Không `git checkout`/`restore`/`stash`/`clean`/`reset --hard`: phần lớn công việc **chưa commit**.
- Nhật ký không chứa phím gõ, clipboard hay nội dung dịch.
- Mỗi bản dựng cuối chu kỳ theo quy trình mục 3 của `AGENTS.md`.

## Review Focus

Các tình huống dễ gây hại nhất mà người dùng thật sẽ gặp; mỗi dòng đã gắn vào task sở hữu nó.

1. Chuyển nhanh từ ô thường sang ô mật khẩu trong cùng cửa sổ → không ký tự nào bị bỏ dấu, học hay ghost (T5, T8).
2. Kết quả dò focus hoặc ghost về muộn, sau khi đã sang ô khác → bị bỏ, không áp nhầm (T5, T8, T9).
3. Bấm Tab khi gợi ý đã tính nhưng chưa hiện → Tab chạy bình thường (T6, T9).
4. Dịch vùng chọn khi không chọn gì → báo không có vùng chọn, clipboard cũ còn nguyên và không bị gửi đi (T7, T10).
5. `config.json` có trường mà vỏ Swift chưa biết → còn nguyên sau khi lưu (T8).

---

## Tổng quan tiến độ

| Task | Nội dung | Phụ thuộc | Trạng thái |
|---|---|---|---|
| T0 | Lõi gõ, chính sách, ghost, từ ghép, tìm kiếm, mã dịch | — | **Xong** |
| T1 | Dịch: test xanh | T0 | **Xong** |
| T2 | FFI: commit mới + header | T1 | **Xong** |
| T3 | FFI: hàm mới cho vỏ | T2 | **Xong** |
| T4 | Windows: biên dịch lại, dịch không khóa, WinHTTP dùng lại | T1 | **Xong** |
| T5 | Windows: focus → chính sách, hook không khóa | T4 | **Xong** |
| T6 | Windows: ghost, phím số phụ, SendInput, lưu thói quen | T5 | **Xong** |
| T7 | Windows: dịch vùng chọn, clipboard, tìm kiếm | T4 | **Xong** |
| T8 | macOS: cấu hình, khóa phiên, tap riêng, chính sách | T3 | **Xong** |
| T9 | macOS: ghost bất đồng bộ | T8 | **Xong** |
| T10 | macOS: dịch, clipboard, OCR, tìm kiếm | T3 | **Xong** |
| T11 | Giao diện | T5, T8 | **Xong** |
| T12 | Kiểm tra toàn phần và rà soát | T1–T11 | **Xong** |
| T13 | Gõ thử tay | T12 | macOS: một phần; Windows: chưa |
| T14 | Đưa lên `main` và phát hành công khai (v0.0.15) | T12 | **Xong** |

---

### T0: Phần đã hoàn tất

- [x] `zgo-core`: `syllable.rs`, `context.rs`, `compounds.rs`; `config.rs` có `schema_version` và 4 trường mới; `session.rs` có chính sách và cử chỉ ghi đè mới; `lexicon.rs` lọc nhạy cảm và ghost mới (8 unit + 32 integration test đạt)
- [x] `assets/dictionaries/vi-compounds.txt` và tệp `.license`
- [x] `zgo-search`: `cache.rs`, quét tăng dần, bỏ qua tệp đám mây, truy vấn không gấp dấu lại (5 test đạt)
- [x] `zgo-translate`: viết `chunk.rs`, `dispatch.rs`, engine/preprocess/providers mới (test hoàn tất ở T1)
- [x] `zgo-ffi/src/lib.rs`: `zgo_translator_commit_json` (test và header hoàn tất ở T2)

---

### T1: `zgo-translate` xanh

**Files:** Modify `crates/zgo-translate/src/glossary.rs`; Test `crates/zgo-translate/tests/translate_tests.rs`

**Interfaces — Produces:** `translate_shared(...)`, `HEDGE_DELAY`, `TranslateEngine::{prepare_plan, commit_responses, note_failure}` (đã viết, xem spec R3.1).

- [x] Thêm `Default` vào `derive` của `GlossaryEntry` và `ErrorFixRule`
- [x] `cargo test -p zgo-translate` → 0 failed. Nếu test lộ lỗi hành vi thì sửa mã, không nới test
- [x] Rà soát rằng test có phủ: hedging khi nguồn đầu chậm, không gọi AI khi nguồn miễn phí thành công, cooldown sau 2 lỗi, ghép đoạn giữ khoảng trắng, đảo chiều khi văn bản là tiếng Việt, khóa engine không bị giữ khi chờ mạng. Thiếu ca nào thì bổ sung

### T2: FFI commit mới và header

**Files:** Modify `crates/zgo-ffi/src/lib.rs` (test `translator_ffi_round_trip`), `crates/zgo-ffi/include/zgo_ffi.h:270-284`

- [x] Test dùng `zgo_translator_commit_json(tr, plan_c, 0, responses_c, 12)`, với `plan_c` là nguyên chuỗi `plan_json` và `responses_c`:

```rust
serde_json::json!([{ "status": 200, "body": r#"[[["Xin chào","Hello"]],null,"en"]"# }]).to_string()
```

- [x] Thêm khẳng định: `candidate_index = 999`, plan không phải JSON, và `responses = []` đều trả null
- [x] Header: thay khai báo cũ bằng `zgo_translator_commit_json`, ghi rõ hình dạng `responses_json`
- [x] `cargo test -p zgo-ffi` → 0 failed

### T3: Hàm FFI mới cho vỏ

**Files:** Create `crates/zgo-ffi/src/host.rs`; Modify `lib.rs`, `include/zgo_ffi.h`

**Interfaces — Produces:** đúng danh sách chữ ký ở mục 6 của spec.

- [x] Viết test trước: `field_policy_round_trip`, `learned_override_round_trip`, `ghost_helpers_round_trip`, `config_patch_preserves_unknown_native_fields`, `sensitive_text_fails_closed`. Không viết `search_cache_round_trip` ở tầng FFI: hai hàm cache ghi vào đường dẫn thật của người dùng; việc nạp/lưu đã có test trong `zgo-search`. Khẳng định then chốt:

```rust
// hints {"is_password":true} -> compose=false; sau đó phím 'a','a' đều trả {"kind":"pass_through"}
assert_eq!(policy["compose"], false);
// her, Backspace, r hai lần -> {"raw":"her","vn":"hẻ"}; gọi lần nữa -> null
assert_eq!(learned["vn"], "hẻ");
// patch {"theme":"dark"} giữ nguyên schema_version và vn_word_overrides
assert_eq!(patched["schema_version"], original["schema_version"]);
// UTF-8 hỏng hoặc null -> true
assert!(unsafe { zgo_is_sensitive_text(bad_utf8.as_ptr()) });
```

- [x] Cài đặt. `zgo_session_apply_field_json` lấy profile từ `session.profile()` rồi gọi `InputPolicy::resolve`. Test ghi tệp phải dùng thư mục tạm, không đụng cấu hình thật của người dùng
- [x] Mỗi hàm mới được gọi một lần với con trỏ null trong test
- [x] So khớp tên hàm: tập `extern "C" fn zgo_*` trong `lib.rs` bằng tập khai báo trong header

```sh
diff <(grep -hoE 'extern "C" fn zgo_[a-z0-9_]+' crates/zgo-ffi/src/*.rs | awk '{print $NF}' | sort -u) \
     <(grep -vE '^ *(/\*|\*)' crates/zgo-ffi/include/zgo_ffi.h | grep -oE 'zgo_[a-z0-9_]+\(' | tr -d '(' | sort -u)
```

- [x] `cargo test -p zgo-ffi` → 0 failed

---

### T4: Windows biên dịch lại, dịch không khóa

**Files:** Modify `crates/zgo-windows/src/translate_service.rs` (`WinHttpTransport` :56, `execute_translation` :296)

- [x] `execute_translation` gọi `translate_shared(&shared.translate_engine, &req, &cfg, Some(&keys), &transport, HEDGE_DELAY)` với `transport: Arc<WinHttpTransport>`
- [x] Phiên `WinHttpOpen` tạo một lần cho cả tiến trình (`OnceLock`); thời hạn đặt trên từng request handle, không đặt trên phiên dùng chung
- [x] Bộ đệm đường dẫn/tham số theo độ dài URL thật thay cho 4096 cố định
- [x] `cargo clippy -p zgo-windows --target x86_64-pc-windows-msvc --all-targets -- -D warnings` sạch. Nếu thiếu SDK thì dùng `cargo xwin clippy` với cùng tham số

### T5: Windows: focus → chính sách, hook không khóa

**Files:** Modify `crates/zgo-windows/src/focus.rs`, `hook.rs`, `state.rs`; Create `crates/zgo-windows/src/field_probe.rs`

**Interfaces — Produces:** `field_probe::probe(hwnd: HWND, app_id: &str) -> FieldHints`; `SharedApp::focus_generation: AtomicU64`; `SharedApp::request_state_push(&self)` (không khóa).

- [x] `notify_state_changed` gọi từ hook được thay bằng `request_state_push`: chỉ `post_tray` + gửi sự kiện; luồng nhận mới dựng ảnh chụp. Áp dụng cho `toggle_enabled_try_lock` (`hook.rs:214`)
- [x] `translate_engine.lock()` trong `build_snapshot_json` nay chỉ bị giữ rất ngắn nhờ T4; xác nhận không còn nơi nào giữ khóa này qua mạng
- [x] Đăng ký thêm `EVENT_OBJECT_FOCUS`. Khi có sự kiện: tăng `focus_generation`, đặt `policy.while_probing()` (ô mật khẩu vẫn được bảo vệ cho tới khi biết ô mới); chỉ đổi ứng dụng mới `session.reset()`, vì sự kiện focus có thể đến giữa lúc đang gõ một từ
- [x] Dò trường ngoài hook, trên một thread riêng: `ES_PASSWORD` cho Edit gốc; UI Automation lấy `IsPassword`, loại điều khiển, tên, URL của tài liệu. Đặt thời hạn UIA 200 ms. Chỉ áp kết quả khi `focus_generation` chưa đổi
- [x] Nếu dò thất bại: `FieldHints` rỗng (thành `Unknown`: gõ được, không học)
- [x] Bỏ học khi đổi cửa sổ và khi bấm chuột nếu `policy.learn == false` (`focus.rs:165`, `hook.rs:773`); `queue_learn_line`, `queue_learn_word_pair` cũng kiểm tra policy
- [x] Enter thông minh dùng `session.policy().smart_enter`, thay điều kiện profile tại `hook.rs:625`
- [x] Kiểm tra không còn khóa chờ trong đường hook. `hook.rs` vốn không gọi `.lock()` trực tiếp; khóa nằm **gián tiếp** trong các hàm của `SharedApp` mà hook gọi. Với từng hàm mà lệnh dưới liệt kê, mở `state.rs` và xác nhận thân hàm không có `.lock()`; ngoại lệ duy nhất là `notify_state_changed`/`set_last_error` trong `run_hook_loop`, chạy ngoài callback (nhưng vẫn cùng luồng hook, nên cũng chuyển sang `request_state_push`)

```sh
grep -oE "shared\.[a-z_]+\(" crates/zgo-windows/src/hook.rs | sort -u
```

- [x] Clippy đích Windows sạch

### T6: Windows: ghost, phím số phụ, SendInput, lưu thói quen

**Files:** Modify `ghost_overlay.rs`, `hook.rs`, `sender.rs`, `main.rs:495-540`

**Interfaces — Produces:** `ghost_overlay::is_visible() -> bool` (đọc `AtomicBool`, chỉ `true` sau `ShowWindow(SW_SHOWNOACTIVATE)`, về `false` ngay khi gọi `hide()`).

- [x] Tab chỉ nhận ghost khi `ghost_overlay::is_visible()`; ngược lại phím đi qua bình thường
- [x] Gõ khớp ký tự gợi ý → `shrink_suggestion`; `Ctrl+Right` khi ghost hiện → `split_first_word`, đặt nhánh này **trước** nhánh chung "có Ctrl thì reset"
- [x] Nhận/bỏ qua gửi qua kênh thói quen để gọi `note_ghost_outcome` ngoài hook
- [x] Phím số phụ: không chuyển thành `SessionKey::Char`. Kết thúc từ hiện tại (`Boundary`) và cho phím đi qua, để VNI không biến số thành dấu
- [x] `flush_inputs` trả `bool`. Khi lỗi: `session.reset()` ở luồng gửi, nhật ký không chứa nội dung. Thông báo khay một lần cho mỗi ứng dụng chạy quyền quản trị (`focus.rs`), vì với các cửa sổ đó Windows không báo lỗi ở `SendInput`
- [x] Bộ lưu thói quen: cập nhật bộ nhớ ngay, ghi đĩa sau 5 s yên hoặc tối đa 10 s, sao chép dữ liệu rồi nhả khóa trước khi ghi, và ghi nốt khi kênh đóng
- [x] Clippy đích Windows sạch

### T7: Windows: dịch vùng chọn, clipboard, tìm kiếm

**Files:** Modify `translate_service.rs`, `clipboard.rs`, `webview.rs:475-507`, `webview.rs:1380`, `main.rs`

- [x] `Selection`: chờ nhả Ctrl/Shift/Alt/Win tối đa 600 ms; ghi `GetClipboardSequenceNumber`; gửi phím chép (`Ctrl+Insert` khi profile `CodeTerminal`, còn lại `Ctrl+C`); chờ số thứ tự đổi tối đa 500 ms, hỏi mỗi 15 ms
- [x] Số thứ tự không đổi → lớp phủ "Không có vùng chọn", dừng, không đọc hay gửi clipboard cũ
- [x] Chỉ khôi phục clipboard nếu trước đó là văn bản và không ai khác vừa ghi vào
- [x] Theo dõi clipboard: bỏ qua khi có định dạng `ExcludeClipboardContentFromMonitorProcessing`, khi `CanIncludeInClipboardHistory` = 0, hoặc `is_sensitive_text`
- [x] `search_query` chạy trên một thread tìm kiếm; gộp hàng đợi, chỉ trả kết quả của truy vấn mới nhất qua `WebviewEvent::PushJson`
- [x] Khởi động gọi `load_cached_index()`; `spawn_search_reindex` nạp cache vào `temp` trước khi quét, xong gọi `save_cached_index()`
- [x] Clippy đích Windows sạch

---

### T8: macOS: cấu hình, khóa phiên, event tap riêng, chính sách

**Files:** Modify `platforms/macos/Sources/RustBridge.swift`; Create `KeyboardTap.swift` (phiên gõ + event tap), `FocusProbe.swift`, `ZgoConfig.swift`, `Concurrency.swift`

> Rủi ro cao nhất của bản này: chuyển tap sang luồng khác khiến `session` và `config` bị hai luồng dùng chung. Làm xong từng gạch đầu dòng rồi mới sang gạch sau.

**Interfaces — Produces:** `KeyboardTap` (sở hữu phiên; luồng khác dùng `Protected.withLock`, tap dùng `trySession`), `FocusProbe.onFocusMoved`, `FocusProbe.onHints: (String, UInt64) -> Void`.

- [x] Cấu hình: nạp bằng `zgo_config_load_json`, vá bằng `zgo_config_apply_patch_json`, lưu bằng `zgo_config_save_json`. `ZgoConfig` giữ thêm từ điển JSON gốc để trường lạ không mất. Trước tiên xác nhận `AppConfig::config_path()` trùng `ZgoConfig.configURL`
- [x] Mọi truy cập `session` qua khóa; tap đọc một bản cấu hình bất biến (`HotConfig`) được thay nguyên khối khi cấu hình đổi
- [x] Tap chạy trên `Thread` riêng có `CFRunLoop`; `removeEventTap` gỡ đúng run loop đó và chờ luồng dừng. Hành động có UI (`toggleVietnamese`, dịch, mở cửa sổ) chuyển về luồng chính
- [x] Tranh khóa trong tap → cho phím đi qua, không chờ
- [x] `FocusProbe`: theo dõi ứng dụng kích hoạt và `kAXFocusedUIElementChangedNotification`, chạy trên hàng đợi riêng, thời hạn AX 0,1 s. Lấy subrole (`AXSecureTextField`), role, title/placeholder, URL tài liệu. Có số thế hệ
- [x] Focus đổi → `zgo_session_set_policy_pending` ngay (đổi ứng dụng thì reset phiên); có dữ kiện → `zgo_session_apply_field_json`
- [x] Trong tap: `IsSecureEventInputEnabled()` là đúng thì cho phím đi qua, không xử lý
- [x] Học và Enter thông minh theo policy; sau mỗi phím ký tự lấy `zgo_session_take_learned_override_json` và lưu vào cấu hình ở luồng nền
- [x] Giữ nguyên hành vi v0.0.6: **không** thêm điều kiện `CGPreflightListenEventAccess()` vào `installEventTap()` hay `hasRequiredPermissions` (đã từng gây lỗi ở v0.0.5)
- [x] Kiểm thử không mất trường: sao một `config.json` có `"schema_version"`, `"vn_word_overrides"`, `"cad_smart_mode"` vào thư mục HOME tạm, bật/tắt một công tắc, so sánh các trường còn nguyên
- [x] `./scripts/build-macos.sh` thành công

### T9: macOS: ghost bất đồng bộ

**Files:** Modify `platforms/macos/Sources/GhostOverlayController.swift`, `RustBridge.swift` (`updateGhostPrediction`)

- [x] Dự đoán và tra vị trí con trỏ chạy trên hàng đợi ghost, sau 65 ms ngừng gõ; mỗi phím tăng số thế hệ; chỉ hiển thị khi thế hệ còn khớp
- [x] Trạng thái hiển thị đọc được từ luồng tap (nguyên tử/khóa ngắn); Tab chỉ nhận khi panel đang hiện và thế hệ khớp
- [x] `zgo_ghost_shrink_json` khi gõ khớp; `Option+Right` khi ghost hiện → `zgo_ghost_first_word_json`; gọi `zgo_habits_note_ghost_outcome`
- [x] `habits` được bảo vệ bằng khóa riêng
- [x] `./scripts/build-macos.sh` thành công

### T10: macOS: dịch, clipboard, OCR, tìm kiếm

**Files:** Modify `TranslateService.swift`, `RustBridge.swift` (tìm kiếm :800-900), `SettingsWindowController.swift:502`

- [x] Gửi mọi mục trong `candidate["requests"]` theo thứ tự rồi gọi `zgo_translator_commit_json` với `planStr` gốc và chỉ số ứng viên. Mạng lỗi thì `zgo_translator_note_failure`
- [x] Gọi gối nhau giữa nguồn miễn phí sau 600 ms; `is_ai == true` chỉ khi không còn nguồn nào đang chạy; kết quả đầu tiên thắng, hủy các tác vụ còn lại
- [x] Chỉ `workQueue` được đụng vào `translator`; chờ mạng không chiếm `workQueue`
- [x] `translateSelection`: chờ nhả phím bổ trợ (≤ 600 ms), chờ `changeCount` đổi (≤ 500 ms); không đổi thì báo "Không có vùng chọn"
- [x] Theo dõi clipboard: bỏ qua `org.nspasteboard.ConcealedType`, `org.nspasteboard.TransientType`, `org.nspasteboard.AutoGeneratedType` và `zgo_is_sensitive_text`
- [x] OCR: `recognitionLanguages = ["vi-VN", "en-US"]`, lọc theo danh sách ngôn ngữ mà hệ điều hành hỗ trợ để không lỗi trên macOS 12
- [x] Tìm kiếm: truy vấn trên `searchQueue`, trả kết quả về luồng chính, bỏ kết quả cũ. Khởi động gọi `zgo_search_load_cache`; handle tạm cũng nạp cache trước khi quét rồi `zgo_search_save_cache`
- [x] `grep -rn "commit_response_json" crates platforms` không còn kết quả
- [x] `./scripts/build-macos.sh` thành công

---

### T11: Giao diện

**Files:** Modify `crates/zgo-ui/assets/index.html`, `search.html`, `crates/zgo-ui/src/lib.rs`, `crates/zgo-windows/src/state.rs` (ảnh chụp), `RustBridge.swift` (`buildSnapshotJSON`)

- [x] Đọc `docs/design/DESIGN.md` và `PHILOSOPHY.md` trước khi sửa
- [x] `index.html:2632`: "Khi từ bạn gõ bị giữ nguyên dạng tiếng Anh (vd: `her`), nhấn `Backspace` rồi gõ lại `r` để thành `hẻ`. Làm lần thứ hai, zGo sẽ ghi nhớ tại đây."
- [x] `index.html:4516`: "Chưa có từ ghi đè nào. Ví dụ: gõ her, nhấn Backspace rồi gõ lại r hai lần để zGo nhớ her → hẻ."
- [x] Ba công tắc `private_mode`, `ghost_in_terminal`, `banking_strip_accents`: struct `UiSnapshot`, giá trị mặc định `false`, HTML, danh sách kiểm tra trong test, ảnh chụp ở cả hai vỏ
- [x] `highlightText` so khớp trên bản bỏ dấu (`normalize("NFD")`, bỏ dấu tổ hợp, `đ`→`d`) với bảng ánh xạ vị trí về chuỗi gốc; **escape từng đoạn** sau khi cắt. Kiểm tra: `tieng` tô đúng trong `Tiếng Việt.docx`; tên `<b>tiếng</b>` hiển thị nguyên văn
- [x] `cargo test -p zgo-ui` → 0 failed (gồm test bất biến thiết kế)
- [x] Mở từng trang ở nền sáng và tối, chụp màn hình kiểm tra

### T12: Kiểm tra toàn phần và rà soát

- [x] `cargo fmt --check`
- [x] `cargo clippy --workspace --all-targets -- -D warnings`
- [x] `cargo test --workspace`
- [x] Clippy đích `x86_64-pc-windows-msvc` cho `zgo-windows`
- [x] Đo lại truy vấn nội dung với 60.000 mục / 6.000 tệp nội dung, ghi số trước/sau vào MEMORY.md (mốc cũ 262–285 ms)
- [x] Rà soát `git diff` theo 5 dòng Review Focus; kiểm tra không có bí mật, đường dẫn cá nhân hay tệp tạm

### T13: Gõ thử tay

Ghi kết quả thật: đạt / hỏng / chưa chạy. Cần người dùng hoặc máy có giao diện; agent không có thì để "chưa chạy".

| Ca | Windows | macOS |
|---|---|---|
| Telex và VNI, gõ nhanh 60 giây, không rơi chữ | chưa chạy | Telex: đạt (người dùng gõ thật 336 và 407 phím). VNI: đạt khi mô phỏng, chưa gõ thật |
| Terminal: gõ lệnh, Tab hoàn thành lệnh vẫn chạy | chưa chạy | gõ lệnh và chữ có dấu, Tab tới được chương trình: đạt |
| Trình soạn mã: vùng soạn thảo và terminal tích hợp | chưa chạy | chưa chạy |
| Ô chat/prompt AI trên trình duyệt: Enter gửi bình thường | chưa chạy | đạt trên Chrome và Safari (trang thử) |
| Ô mật khẩu: ra phím thô, không ghost, từ đã học không tăng | chưa chạy | đạt trên Chrome và Safari; mật khẩu thử không có trong dữ liệu đã học |
| Trang ngân hàng: ô nội dung có và không bỏ dấu | chưa chạy | có dấu, không ghost: đạt trên Chrome (trang mô phỏng); không dấu: đạt khi mô phỏng |
| `her`, Backspace, `r` → `hẻ`; lần hai được nhớ sau khi khởi động lại | chưa chạy | `hẻ`: đạt khi mô phỏng; nhớ sau khởi động lại: chưa chạy |
| Ghost: Tab, nhận từng từ, Esc | chưa chạy | đạt (nhận từng từ: sửa ở v0.0.15) |
| Dịch vùng chọn: có chọn, không chọn, trong terminal | chưa chạy | có chọn (TextEdit), không chọn: đạt; trong terminal: chưa chạy |
| Tìm kiếm có kết quả ngay sau khi mở lại ứng dụng | chưa chạy | chưa chạy |
| Cửa sổ chạy quyền quản trị: có thông báo, không kẹt phím | chưa chạy | không áp dụng |

### T14: Phát hành v0.0.7

- [x] `bash scripts/bump-version.sh` **một lần** (0.0.6 → 0.0.7)
- [x] Chạy lại ba lệnh cargo của T12
- [x] `./scripts/build-windows.sh` và `./scripts/build-macos.sh`
- [x] `docs/LESSONS_LEARNED.md` (gắn `[GLOBAL:...]` cho bài học dùng chung), `docs/ARCHITECTURE_DECISIONS.md` (`### Case: ...` cho InputPolicy và dịch không khóa), `MEMORY.md` mục mới, `README.md`
- [x] Cập nhật bảng tiến độ và T13 trong tệp này
- [x] `bash scripts/sync_to_brain.sh`
- [x] `git status` kiểm tra danh sách tệp, commit rõ ràng, `git push origin main`

---

## Nhật ký bàn giao

Agent nào dừng giữa chừng thì thêm một dòng ở đây: ngày, task, việc đã xong, lệnh cuối cùng và kết quả, việc kế tiếp.

- 2026-12-25 — T0, T1, T2 xong. Sửa thêm một lỗi thật ở `chunk.rs`: dấu xuống dòng dính vào cuối đoạn gửi đi. Lệnh cuối: `cargo clippy` và `cargo test` cho core, search, translate, ffi, ui → sạch, 0 failed. `zgo-windows` và vỏ macOS **chưa biên dịch lại được**. Chưa commit trên `main`. Việc kế tiếp: T3 hoặc T4.
- 2026-12-25 — T3–T7 xong. FFI 14 test đạt. Vỏ Windows biên dịch được, clippy đích `x86_64-pc-windows-msvc` sạch với `-D warnings`; **chưa chạy thật trên Windows**. Sửa thêm lỗi có sẵn: `hook`/`focus` giữ `Arc<SharedApp>` suốt đời tiến trình nên các kênh không tự đóng, `join()` lúc thoát có thể chờ mãi; nay gửi tín hiệu kết thúc rõ ràng. Việc kế tiếp: T8.
- 2026-12-25 — T8–T12 xong. macOS build được, giả lập chuỗi phím qua `KeyboardTap` đạt (Telex, VNI, phím số phụ, ô mật khẩu, ngân hàng, tranh chấp luồng, giữ trường cấu hình lạ). Ba công tắc mới gửi đúng lệnh, không lỗi JavaScript, đã xem ở nền sáng và tối. 86 test Rust đạt. Số đo tìm kiếm nằm trong MEMORY.md mục 16. T13 **chưa chạy**: cần người dùng gõ thử trên máy thật; nên thử trước hết gõ nhanh trong terminal và ô mật khẩu trên macOS, vì event tap đã đổi luồng và cách chèn phím.
- 2026-12-25 — T14: tăng lên 0.0.7, build Windows (x64, arm64) và macOS xong, đẩy mã nguồn lên `main`. Chưa tạo thẻ phát hành/GitHub Release nên OTA chưa thấy bản này; nên làm T13 trước khi phát hành cho người dùng. Đã thử thật trên macOS: dò ô nhập và dịch qua mạng (thư mục cấu hình tạm). Ứng dụng đầy đủ chưa được mở, vì máy đang chạy zGo v0.0.5.
- 2026-12-25 — Sửa hai lỗi chỉ hiện trên CI (clippy 1.101, trình biên dịch Swift của CI); CI của `4ae9741` xanh cả 6 mục. Còn lại hai việc cần người dùng quyết định: gõ thử T13 (phải thoát zGo v0.0.5 đang chạy) và tạo Release (bản sẽ tới người dùng qua OTA).
- 2026-12-25 — Người dùng xác nhận "v6" là v0.0.6 và cho cài thử trên máy này. Đã sao lưu v0.0.5 vào `dist/backup-v0.0.5`. Cài thử phát hiện 4 lỗi, sửa trong v0.0.8 (MEMORY.md mục 17). Đã chạy thật trên macOS: menu, các cửa sổ, tìm không dấu, dịch, chỉ mục lưu sẵn. Phần gõ của T13 chờ cấp quyền.
- 2026-12-25 — T13 trên macOS, bản v0.0.8, phím giả lập qua event tap thật. **Đạt:** TextEdit (Telex, chữ hoa, tiếng Anh, xóa lùi, xuống dòng, 1–25 ms/phím); Terminal (2–20 ms/phím, lẫn lệnh git). **Giữ quyền đạt:** cài đè bản có `cdhash` khác rồi cài lại, bộ bắt phím chạy ngay cả hai lần, không có câu hỏi cấp quyền. **Chưa có kết quả:** trình duyệt và ô mật khẩu (zGo bị tắt nhầm giữa lần thử), ghost, Tab trong terminal, trang ngân hàng, và toàn bộ Windows.
- 2026-12-26 — Bản v0.0.9. **Đạt thêm trên Chrome (trang thử trên máy):** ô mật khẩu ra phím thô kể cả gõ ngay sau Tab, ô chat gõ dấu và Enter gửi được. **Còn mở:** xác nhận `suwar` trong Orca, một lần từ đầu tiên trong Chrome không được bỏ dấu (1/4 lần mở, chưa tìm chắc nguyên nhân), ghost, trang ngân hàng mô phỏng, Windows.
- 2026-12-26 — Bản v0.0.10: sửa mất chữ khi bỏ dấu ngay sau phím `A` (MEMORY.md mục 18). Giả lập đạt trên TextEdit, Terminal và terminal web; chờ người dùng gõ thật để xác nhận.
- 2026-12-26 — Người dùng gõ thật 336 phím trên v0.0.10: không mất chữ, không chữ nào bị gắn cờ phím lặp. Lỗi ở MEMORY.md mục 18 coi như đã hết.
- 2026-12-26 — Bản v0.0.11: `kas␣⌫` ra `ká`, tự sửa phím đảo (MEMORY.md mục 19). Gõ phím thật 40/40 lượt đúng khi tắt tự sửa chính tả của macOS.
- 2026-12-26 — Bản v0.0.13: sửa ba lỗi người dùng báo (MEMORY.md mục 20). Gõ phím thật 20/20 lượt đúng.
- 2026-12-26 — Bản v0.0.14: nhận diện trang ngân hàng và gợi ý chạy thật trong Chrome trên macOS (MEMORY.md mục 21). **Còn mở:** Safari, Windows, xác nhận trong Orca, tạo Release.
- 2026-12-26 — Bản v0.0.15: nhận từng từ (`Option+→`, Windows `Ctrl+→`) không hoạt động với từ cuối của gợi ý. Thử thật thêm Safari, dịch vùng chọn, Esc, Tab trong Terminal: đạt. **Còn mở:** xác nhận trong Orca, Windows, tạo Release.
- 2026-12-26 — Người dùng yêu cầu phát hành: v0.0.15 đã công khai trên GitHub (Windows x64, arm64; macOS chip Apple). Tệp tải từ trang công khai khớp `SHA256SUMS.txt`, chữ ký macOS đúng. **Còn mở:** gõ thử Windows trên máy thật, xác nhận trong Orca, các ca nhỏ ở T13.
