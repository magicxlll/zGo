# zGo v0.0.7 — Đặc tả nâng cấp

> Nền xuất phát: `v0.0.6`, commit `5383672` trên `main`. Lập ngày 2026-12-25.
> Tệp đi kèm: [`TASKS.md`](TASKS.md) (checklist triển khai) · [`HANDOFF_PROMPT.md`](HANDOFF_PROMPT.md) (prompt bàn giao).
> Luật bắt buộc của kho: [`AGENTS.md`](../../AGENTS.md). Khi spec này mâu thuẫn với `AGENTS.md`, `AGENTS.md` thắng.

## 1. Mục tiêu

1. Gõ tiếng Việt nhanh và ổn định hơn: không có việc chặn trên đường đi của phím.
2. Gõ đúng ở nhiều môi trường: terminal, trình soạn mã, ô prompt AI, form web, trang ngân hàng.
3. Dịch thuật nhanh hơn, không mất định dạng, không khóa ứng dụng khi chờ mạng.
4. Gợi ý mờ (ghost) đúng ngữ cảnh, ít làm phiền, không bao giờ nuốt nhầm phím Tab.
5. Tìm kiếm tức thì ngay khi mở, không quét lại từ đầu, không treo giao diện.
6. Không học, không lưu, không gửi đi dữ liệu nhạy cảm.

**Ngoài phạm vi v0.0.7:** ký số OTA bằng Ed25519 (cần khóa của chủ dự án), InputMethodKit, theo dõi tệp thời gian thực, các tính năng mới khác. Ghi vào "Việc sau v0.0.7" ở mục 9, không làm lén.

## 2. Ràng buộc chung

- `zgo-core`: không I/O trên đường gõ phím. `zgo-search`, `zgo-translate`: thuần Rust, không `tokio`/`reqwest`.
- Hook `WH_KEYBOARD_LL`: chỉ `try_lock` + `try_send` + `catch_unwind`. Không khóa chờ, không IPC, không UIA trong hook.
- Không nạp COM DLL vào Explorer hay tiến trình khác.
- Mọi `extern "C"`: `catch_unwind`, kiểm tra null và UTF-8, chú thích `// SAFETY:`; `include/zgo_ffi.h` khớp từng hàm.
- UI: HTML tự chứa, chạy offline; theo `docs/design/`. Cấm CDN, Inter/Roboto/Open Sans, gradient tím, emoji, `shadow-md`/`shadow-lg`, `window.confirm`, tên bên thứ ba.
- Chính sách 0đ: không bắt buộc dịch vụ hay chứng chỉ trả phí.
- **Ô mật khẩu và chế độ nhập bảo mật của hệ điều hành là ranh giới.** zGo tuân theo và tự tắt; không tìm cách vượt qua, kể cả ở trang ngân hàng.
- Nhật ký không chứa phím gõ, nội dung clipboard, nội dung dịch.
- Không ghi đè `/Applications/zGo.app`: chữ ký ad-hoc thay đổi sẽ làm mất quyền hệ thống đã cấp. Chỉ build vào `dist/`.

## 3. Hiện trạng cây mã (đã chạy kiểm tra ngày 2026-12-25)

Mọi thay đổi **chưa commit** trên `main`, đều nằm trong thư mục làm việc. Bản chụp dự phòng cục bộ: nhánh `backup/v0.0.7-wip` (chưa push, có thể cũ hơn thư mục làm việc).

| Crate / phần | Trạng thái | Kết quả kiểm tra |
|---|---|---|
| `zgo-core` | Xong | 8 unit + 32 integration test đạt |
| `zgo-search` | Lõi xong; vỏ chưa gọi cache | 5 test đạt |
| `zgo-translate` | Xong; vỏ chưa nối | 1 unit + 19 integration test đạt |
| `zgo-ffi` | Commit dịch mới và header xong; còn thiếu các hàm ở mục 6 | 8 test đạt; tên hàm khớp header |
| `zgo-ui` | Chưa sửa | 6 test đạt |
| `zgo-windows` | Chưa sửa, **không biên dịch** | `translate_service.rs:325` gọi `engine.translate()` đã xóa |
| `platforms/macos` | Chưa sửa, **sẽ không link được** | `TranslateService.swift:385` gọi hàm FFI đã xóa |

`clippy -D warnings` sạch cho năm crate đầu. Chưa chạy: `clippy`/test toàn workspace, build Windows và macOS, gõ thử thật.

## 4. Kiến trúc: chính sách nhập liệu (`InputPolicy`)

Điểm cốt lõi của bản này. Trước đây mỗi vỏ tự đoán khi nào được học, gợi ý hay Enter thông minh. Nay lõi quyết định tại một chỗ, vỏ chỉ cung cấp dữ kiện.

```
Vỏ (thread phụ) thấy focus đổi -> FieldHints -> InputPolicy::resolve(config, profile, hints)
   -> session.set_policy(policy) -> hook/tap chỉ đọc policy đã có sẵn
```

- `FieldHints { app_id, is_password, role, label, location, multiline }`
- `InputPolicy { field, compose, ghost, learn, smart_enter, strip_accents, banking }`
- `FieldKind`: `Unknown, Text, Secure, Terminal, Editor, Prompt, AddressBar`

| Trường nhập | Bỏ dấu | Ghost | Học | Enter thông minh |
|---|---|---|---|---|
| `Secure` (mật khẩu, OTP) | Không | Không | Không | Không |
| `Terminal` | Có | Chỉ khi `ghost_in_terminal` | Không | Không |
| `Editor` | Có | Không | Không | Không |
| `AddressBar` | Có | Không | Không | Không |
| `Prompt` (ô chat, prompt AI) | Có | Có | Có | Không |
| `Text` | Có | Có | Có | Chỉ khi nhiều dòng **và** profile `Normal` |
| `Unknown` (dò xong, không rõ vai trò) | Có | Có | Không | Không |
| `pending()` (đang dò) | Có | Không | Không | Không |

"Có" vẫn phụ thuộc công tắc tương ứng của người dùng. `private_mode` hoặc trang ngân hàng tắt cả ghost, học và Enter thông minh. Nguồn chuẩn: `InputPolicy::resolve` trong `crates/zgo-core/src/context.rs`.

Quy tắc cho vỏ: focus vừa đổi thì đặt `InputPolicy::pending()` **ngay**, dò trường ở thread phụ, rồi mới đặt chính sách thật. Kết quả dò tới muộn (focus đã đổi tiếp) phải bị bỏ, dùng số thế hệ (generation) để nhận biết. Vỏ phải tự gọi `session.reset()` mỗi khi focus đổi: `set_policy` chỉ đặt lại phiên khi `compose` hoặc `strip_accents` thay đổi.

**Ngân hàng:** ô thường trên trang ngân hàng gõ được tiếng Việt, không học, không ghost. `banking_strip_accents = true` thì xuất chữ không dấu cho nội dung chuyển khoản. Ô mật khẩu/OTP luôn là phím thô.

## 5. Yêu cầu theo phân hệ

### 5.1 Lõi gõ (`zgo-core`) — ĐÃ XONG

- R1.1 Chính sách `Secure`: `process_key` trả `PassThrough`, không để lại dấu vết trong bộ nhớ phiên.
- R1.2 Backspace không nuốt phím. Cử chỉ ghi đè mới: gõ `her`, Backspace, gõ lại `r` → `hẻ`; được **ghi nhớ ở lần xác nhận thứ 2** (`OVERRIDE_CONFIRMATIONS = 2`), chỉ khi là âm tiết Việt hợp lệ. `take_learned_vn_override()` trả cặp mới một lần.
- R1.3 `CONFIG_SCHEMA_VERSION = 1`: thiếu `schema_version` thì hợp nhất danh sách ứng dụng mặc định một lần. JSON hỏng được sao thành `config.json.corrupt`.
- R1.4 Trường cấu hình mới: `ghost_in_terminal`, `private_mode`, `banking_hosts`, `banking_strip_accents`.
- R1.5 `is_sensitive_text` chặn thẻ (Luhn), chuỗi ≥ 6 chữ số, ngữ cảnh OTP/PIN/mật khẩu, chuỗi giống mật khẩu. `HabitStore::load()` dọn dữ liệu nhạy cảm cũ trên đĩa.
- R1.6 Ghost: tối thiểu 3 ký tự, `MIN_CONFIDENCE = 2`, theo ngôn ngữ, từ ghép từ `assets/dictionaries/vi-compounds.txt`; bị bỏ qua 3 lần thì im tới hết phiên chạy.

### 5.2 Tìm kiếm (`zgo-search`) — lõi xong, vỏ chưa nối

- R2.1 Khởi động: `load_cached_index()` trước, quét nền sau. Có kết quả ngay khi có cache hợp lệ.
- R2.2 Lập chỉ mục lại phải truyền bảng cũ (hoặc cache) để không đọc lại tệp không đổi; xong thì `save_cached_index()`.
- R2.3 Bỏ qua tệp chỉ có trên đám mây, không kích hoạt tải về.
- R2.4 Truy vấn không chạy trên luồng giao diện; chỉ hiển thị kết quả của truy vấn mới nhất.
- R2.5 Tô sáng không phân biệt dấu: tìm `tieng` tô `tiếng`.
- R2.6 Mốc cũ: 262–285 ms cho truy vấn nội dung với 60.000 mục / 6.000 tệp nội dung. Mục tiêu: dưới 80 ms cùng bộ dữ liệu. Đo rồi ghi số thật, kể cả khi không đạt.

### 5.3 Dịch thuật (`zgo-translate`) — lõi xong, vỏ chưa nối

- R3.1 Không giữ khóa `TranslateEngine` khi chờ mạng. Rust host dùng `translate_shared(&Mutex<TranslateEngine>, &req, &cfg, keys, &Arc<T>, HEDGE_DELAY)`.
- R3.2 Nguồn miễn phí được gọi gối nhau sau 600 ms; nguồn AI chỉ gọi khi nguồn trước thất bại.
- R3.3 Hỏng 2 lần liên tiếp: xếp cuối trong 90 s.
- R3.4 Văn bản dài chia đoạn ≤ 4.500 ký tự, ghép lại giữ nguyên khoảng trắng.
- R3.5 Giữ xuống dòng, mã nguồn, JSON; chỉ bỏ thẻ đánh dấu đã biết.
- R3.6 Nguồn `auto`, đích `vi`, văn bản là tiếng Việt: tự dịch sang `swap_target_lang` (mặc định `en`).
- R3.7 Dịch vùng chọn: chờ người dùng nhả phím bổ trợ (tối đa 600 ms), chờ bộ đếm clipboard đổi (tối đa 500 ms) thay cho ngủ cố định, không đổi thì báo "Không có vùng chọn" và **không** dịch nội dung clipboard cũ.
- R3.8 Trên Windows, ở terminal không gửi Ctrl+C (sẽ ngắt tiến trình đang chạy); dùng Ctrl+Insert.
- R3.9 Tự dịch clipboard: bỏ qua nội dung được đánh dấu ẩn/tạm và mọi văn bản `is_sensitive_text`.
- R3.10 OCR trên macOS nhận `vi-VN` và `en-US`.

### 5.4 Ghost ở vỏ

- R4.1 Tab chỉ nhận gợi ý khi lớp phủ **đang thật sự hiển thị**. Nếu không, Tab đi qua nguyên vẹn.
- R4.2 Gõ tiếp đúng ký tự gợi ý thì thu ngắn (`shrink_suggestion`), không nhấp nháy.
- R4.3 Phím nhận từng từ: Windows `Ctrl+Right`, macOS `Option+Right`; chỉ khi ghost đang hiện (`split_first_word`).
- R4.4 Nhận hoặc bỏ qua đều gọi `note_ghost_outcome`.

### 5.5 Vỏ Windows

- R5.1 Hook không được gọi `build_snapshot_json` hay hàm nào dùng `lock()`. `notify_state_changed` chỉ gửi thông điệp; ảnh chụp trạng thái dựng ở luồng khác.
- R5.2 Phát hiện trường nhập bằng `EVENT_OBJECT_FOCUS` cộng `ES_PASSWORD`/UI Automation, trên thread focus, có giới hạn thời gian.
- R5.3 `SendInput` gửi thiếu hoặc trả 0: đặt lại phiên gõ, ghi nhật ký không kèm nội dung, báo cho người dùng một lần mỗi ứng dụng (thường do cửa sổ chạy quyền quản trị).
- R5.4 Lưu thói quen gộp 5–10 s, ghi đĩa ngoài khóa, và lưu lần cuối khi thoát.
- R5.5 Phím số bàn phím phụ là chữ số thật, không làm dấu VNI.
- R5.6 Phiên WinHTTP được dùng lại giữa các yêu cầu.

### 5.6 Vỏ macOS

- R6.1 `CGEventTap` chạy trên luồng và run loop riêng. Phiên Rust được bảo vệ bằng khóa; luồng tap chỉ thử khóa, không chờ.
- R6.2 Ghost bất đồng bộ: mọi lời gọi Accessibility rời khỏi luồng tap; kết quả cũ bị loại theo số thế hệ.
- R6.3 `IsSecureEventInputEnabled()` hoặc `AXSecureTextField` → chính sách `Secure`.
- R6.4 Ghi cấu hình không làm mất trường mà Swift chưa biết (đặc biệt `schema_version`, `vn_word_overrides`, `cad_*`).
- R6.5 Ghi đè từ đã học được lưu như trên Windows.
- R6.6 Tìm kiếm chạy ngoài luồng chính; dùng cache.
- R6.7 `Enter` thông minh và học theo `InputPolicy`, không theo cờ cấu hình đơn lẻ.

### 5.7 Giao diện

- R7.1 Sửa mô tả cử chỉ ghi đè ở `index.html:2632` và `:4516` theo R1.2.
- R7.2 Ba công tắc: **Chế độ riêng tư** (`private_mode`), **Gợi ý trong terminal** (`ghost_in_terminal`), **Bỏ dấu trên trang ngân hàng** (`banking_strip_accents`). Hoạt động trên cả hai hệ điều hành.
- R7.3 Tô sáng tìm kiếm theo R2.5 và vẫn an toàn với HTML trong tên tệp.

## 6. Hợp đồng FFI

Đã có: `zgo_translator_commit_json(translator, plan_json, candidate_index: u32, responses_json, latency_ms: u32) -> char*`. `responses_json` là `[{"status":200,"body":"..."}]`, đủ một phần tử cho mỗi mục trong `candidates[i].requests`.

Cần thêm (chuỗi trả về giải phóng bằng `zgo_string_free`; lỗi trả `NULL`/`false`):

```c
char* zgo_session_apply_field_json(ZgoSession*, const char* config_json, const char* hints_json); /* trả InputPolicy */
void  zgo_session_set_policy_pending(ZgoSession*);
char* zgo_session_take_learned_override_json(ZgoSession*);          /* {"raw":"her","vn":"hẻ"} hoặc NULL */
bool  zgo_is_sensitive_text(const char* text);                      /* đầu vào lỗi -> true (an toàn) */
char* zgo_habits_predict_with_macros_json(ZgoHabits*, const char* line, const char* macros_json, uint64_t now_ms);
void  zgo_habits_learn_word_pair(ZgoHabits*, const char* prev_or_null, const char* word, uint64_t now_ms);
void  zgo_habits_note_ghost_outcome(ZgoHabits*, const char* suggestion_json, bool accepted);
char* zgo_ghost_shrink_json(const char* suggestion_json, const char* typed);
char* zgo_ghost_first_word_json(const char* suggestion_json);
char* zgo_config_load_json(void);
bool  zgo_config_save_json(const char* config_json);
char* zgo_config_apply_patch_json(const char* config_json, const char* patch_json);
bool  zgo_search_load_cache(ZgoSearch*);
bool  zgo_search_save_cache(const ZgoSearch*);
void  zgo_translator_note_failure(ZgoTranslator*, const char* provider_id);
```

Không đổi JSON từng phím sang struct nhị phân ở bản này trừ khi đo được lợi ích; đó là tối ưu tùy chọn.

## 7. Quyết định đã chốt và lý do

- **Học ghi đè bằng cử chỉ gõ lại, 2 lần.** Đề xuất ban đầu "chỉ học từ không có trong từ điển tiếng Anh" sẽ vô hiệu tính năng, vì ca điển hình (`her`) chính là từ tiếng Anh.
- **Chính sách nằm ở lõi**, để hai hệ điều hành không lệch nhau và kiểm thử được không cần GUI.
- **`pending()` vẫn cho bỏ dấu.** Chặn gõ trong lúc dò trường sẽ mất dấu ở những chữ đầu; đổi lại không học và không ghost.
- **Hedging chỉ với nguồn miễn phí**, để không tốn khóa API của người dùng.
- **Bỏ `translate()` và `commit_response()` cũ**, không giữ lớp tương thích, vì mọi nơi gọi nằm trong cùng kho.

## 8. Nghiệm thu

1. `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` đều sạch.
2. `clippy` cho đích `x86_64-pc-windows-msvc` sạch; `build-windows.sh` và `build-macos.sh` ra tệp chạy được.
3. Trong đường gọi của hook, kể cả các hàm `SharedApp` mà hook gọi tới, không còn `.lock()` (chỉ `try_lock`).
4. `grep -rn "commit_response_json" crates platforms` không còn kết quả.
5. Các ca gõ tay trong `TASKS.md` (T13) được ghi rõ: đạt / hỏng / **chưa chạy**. Không ghi "đạt" cho ca chưa chạy.

## 9. Việc sau v0.0.7

- Chữ ký Ed25519 cho OTA: cần chủ dự án tạo và giữ khóa bí mật.
- InputMethodKit cho macOS (gõ trong ô mà event tap không tới được).
- Theo dõi tệp thời gian thực thay cho quét định kỳ.
- Model Claude mặc định `claude-3-5-haiku-latest` trong `zgo-translate` đã cũ; cần chủ dự án chọn model mới.
- Nếu từng gõ mật khẩu trong terminal ở bản cũ: người dùng nên xóa dữ liệu từ đã học.
