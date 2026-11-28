# Đặc tả Kiến trúc Kỹ thuật: zGo — Bộ gõ & Dịch thuật Tiếng Việt trên Windows (Rust + TSF COM DLL)

> [!NOTE]
> **Tài liệu thiết kế & kế hoạch triển khai** dựa trên việc kế thừa có chọn lọc kiến trúc lõi từ [xkey](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey) và 4 quyết định kỹ thuật đã chốt:
> 1. **TSF COM DLL (x64 / ARM64 / x86)** ngay từ đầu cho trải nghiệm composition gạch chân gốc.
> 2. **Rust** cho tầng lõi (`VNEngine` + `InputSession`) và toàn bộ workspace.
> 3. **0 chi phí / Không ký số trả phí** xuyên suốt thiết kế, build, cài đặt và phân phối.
> 4. **Dịch thuật lai**: 3 endpoint web miễn phí (Google / Tencent TranSmart / Volcano) + **BYOK (Groq / OpenAI / Gemini)**.

---

## 1. Phân tích Cộng hưởng & Các Bẫy Kỹ thuật từ 4 Quyết định đã chốt

Việc chọn **TSF COM DLL + Rust + 0 chi phí ký số** tạo ra một sự cộng hưởng rất khôn ngoan trên Windows, nhưng đồng thời đặt ra 4 bẫy kỹ thuật cấp hệ thống bắt buộc phải giải quyết ngay trong thiết kế:

### 1.1. Lợi thế sống còn: TSF phá vỡ rào cản UIPI mà không cần EV Code Signing
Với bộ gõ dùng Global Hook (`WH_KEYBOARD_LL` + `SendInput`), để gõ được vào cửa sổ quyền quản trị (Task Manager, Admin PowerShell, Regedit, Installer UAC), ứng dụng **bắt buộc** phải có `uiAccess="true"` trong manifest — điều mà Windows chỉ cấp nếu file `.exe` được ký số bằng chứng chỉ tin cậy (EV / Microsoft Trusted Signing, vốn mất phí).

Ngược lại, **TSF (`ITfTextInputProcessorEx`) là COM In-Process Server**: chính tiến trình đích (kể cả tiến trình chạy quyền Administrator) tự gọi `CoCreateInstance` để nạp `zgo-tsf.dll` trực tiếp vào không gian địa chỉ của nó thông qua đường dẫn đã đăng ký trong `HKLM\SOFTWARE\Classes\CLSID\...` (được ghi 1 lần duy nhất lúc chạy trình cài đặt). Nhờ vậy:
- **Gõ được trong app Admin/Elevated** hoàn toàn tự nhiên **không cần `uiAccess="true"` hay chứng chỉ ký số trả phí**.
- **Không bị gắn cờ keylogger heuristic** bởi Windows Defender hay các hệ thống Anti-Cheat như `WH_KEYBOARD_LL`.

### 1.2. Bốn bẫy bắt buộc phải khóa chặt trong thiết kế

| Bẫy kỹ thuật | Nguyên nhân gốc rễ trên Windows | Giải pháp thiết kế trong zGo |
| :--- | :--- | :--- |
| **1. AppContainer / UWP / Win11 Notepad & Edge Sandbox** | Các app hiện đại (Notepad Win11, Edge Renderer, Terminal UWP, Settings, Store apps) chạy trong AppContainer bị chặn đọc `%USERPROFILE%`, `%APPDATA%` và bị chặn kết nối Named Pipe mặc định. | Toàn bộ DLL (`x64`/`x86`/`ARM64`) cài dưới `C:\Program Files\zGo\` với ACL cấp quyền `Read & Execute` cho `ALL APPLICATION PACKAGES` (`S-1-15-2-1`). Từ điển chính tả được **nhúng tĩnh (FST)** trong DLL; IPC dùng Memory-Mapped File / Named Pipe có Security Descriptor cấp quyền `S-1-15-2-1` (Read-only). Nếu Host tắt, DLL vẫn hoạt động độc lập. |
| **2. Kỷ luật cô lập tiến trình (Ultra-Lean DLL)** | `zgo-tsf.dll` bị nạp vào hàng chục tiến trình khác nhau (Word, Explorer, Chrome, Notepad...). Nếu DLL kéo theo `tokio`, `reqwest`, TLS hay WebView2 sẽ gây phình RAM theo cấp số nhân, rò rỉ thread khi tiến trình đóng, hoặc deadlock `DllMain`. | **Cấm tuyệt đối** async runtime, HTTP/TLS, hay UI framework trong `zgo-tsf.dll`. DLL chỉ chứa `zgo-core` + từ điển FST nhúng + COM bindings `windows` (~300–800 KB), không tạo background thread khi không cần thiết. Toàn bộ Dịch thuật, UIA Capture, Floating Overlay, Settings UI nằm trong tiến trình riêng `zgo-host.exe`. |
| **3. Ma sát SmartScreen khi không có chữ ký trả phí** | Bộ cài `.exe`/`.msi` tải trực tiếp từ trình duyệt sẽ hiện cảnh báo *"Windows protected your PC"* khi chưa có danh tiếng trên Microsoft SmartScreen. | Kết hợp 3 kênh phân phối $0: **(a)** Đóng gói chuẩn để đưa lên **WinGet** và **Scoop** (tải từ CLI bỏ qua SmartScreen trình duyệt); **(b)** Công bố SHA-256 trên GitHub Releases; **(c)** Nếu phát hành mã nguồn mở công khai, có thể đăng ký **SignPath Foundation** (ký số miễn phí $0 cho OSS đủ điều kiện). |
| **4. App không hỗ trợ TSF đầy đủ** | Một số app cũ (Win32 custom edit, Java Swing, một số game/SDL/canvas) không cung cấp `ITfContext` hoàn chỉnh hoặc xử lý lỗi `ITfComposition` gạch chân. | Hỗ trợ song song **TSF Composition (gạch chân gốc, mặc định)** và **TSF Direct Commit** theo danh sách App/Window Rules (tương tự cơ chế `.markedText` vs `.direct` trong [XKeyIMController.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKeyIM/XKeyIMController.swift#L301-L303)), kèm tùy chọn fallback `SendInput` cục bộ ở `zgo-host.exe` nếu người dùng bật cho app đặc thù. |

---

## 2. Kiến trúc Tổng thể & Sơ đồ Luồng

### 2.1. Sơ đồ phân tách tiến trình (Process Isolation)

```mermaid
flowchart TD
    subgraph TargetApps["Các Tiến trình Đích (Win32 / WinUI 3 / Office / Browser / Admin / AppContainer)"]
        App64["App x64 (Chrome, VS Code, Admin Terminal)"]
        App86["App x86 WoW64 (App kế thừa 32-bit)"]
        AppARM["App ARM64 (Windows on ARM)"]
    end

    subgraph TSF["zgo-tsf.dll (COM In-Proc Server — Ultra-Lean, No HTTP/UI)"]
        TIP["ITfTextInputProcessorEx + Key/Edit/Composition Sinks"]
        CoreTSF["zgo-core (InputSession + VNEngine + FST Dict nhúng)"]
        TIP <--> CoreTSF
    end

    subgraph IPC["IPC Quyền Thấp (AppContainer-readable ACL)"]
        SHM["Shared Memory (Config Snapshot + Hot-reload Generation Counter)"]
        PIPE["Named Pipe (Command: Toggle / AddDict / TriggerTranslate)"]
    end

    subgraph Host["zgo-host.exe (User-session Daemon + UI)"]
        UIA["UIA Context & Selection Capture (IUIAutomation + Ctrl+C Sync)"]
        TRANS["zgo-translate (Google / Tencent / Volcano + Groq / OpenAI / Gemini)"]
        OVERLAY["Floating Translation Overlay (WS_EX_NOACTIVATE | TOPMOST)"]
        TRAY["System Tray + Settings UI (WebView2 / WinUI3) + DPAPI Key Vault"]
        UIA --> TRANS --> OVERLAY
        TRAY <-->|"Cập nhật cấu hình"| SHM
    end

    App64 <-->|"COM In-Proc (x64)"| TIP
    App86 <-->|"COM In-Proc (x86)"| TIP
    AppARM <-->|"COM In-Proc (ARM64)"| TIP
    CoreTSF <-->|"Đọc cấu hình O(1)"| SHM
    TIP -.->|"Phím tắt dịch / đồng bộ trạng thái"| PIPE
    PIPE <--> Host
```

### 2.2. Vòng đời xử lý một phím bấm trong TSF (`sequenceDiagram`)

Khác với `CGEventTap` (bắt sự kiện toàn cục rồi xóa bằng Backspace), TSF vận hành theo cơ chế **2 pha `OnTestKeyDown` → `OnKeyDown`** và **giao dịch `ITfEditSession` nguyên tử**:

```mermaid
sequenceDiagram
    participant OS as TSF Manager (msctf.dll)
    participant SINK as zgo-tsf (ITfKeyEventSink)
    participant CORE as zgo-core (InputSession)
    participant CTX as ITfContext / ITfComposition

    OS->>SINK: OnTestKeyDown(pic, wParam, lParam) -> pfEaten
    SINK->>SINK: Ánh xạ ScanCode -> LogicalKey (QWERTY/QWERTZ/AZERTY)
    SINK->>CORE: peek(InputEvent) [Dry-run, KHÔNG mutate buffer]
    alt InputAction == PassThrough
        SINK-->>OS: pfEaten = FALSE (App tự xử lý phím)
    else InputAction == Consume / Replace / Commit / Reset
        SINK-->>OS: pfEaten = TRUE (Giữ phím để xử lý ở OnKeyDown)
        OS->>SINK: OnKeyDown(pic, wParam, lParam) -> pfEaten
        SINK->>CORE: handle(InputEvent) -> InputAction
        SINK->>CTX: RequestEditSession(TF_ES_SYNC | TF_ES_READWRITE)
        alt Chưa có Composition đang mở
            CTX->>CTX: StartComposition(ec, rangeSelection, sink)
        end
        alt Action là Replace (ví dụ "vie" + "t" -> "việt")
            CTX->>CTX: SetText(ec, rangeComposition, "việt") + SetDisplayAttribute(underline)
        else Action là Commit / WordBreak (Space, Enter, dấu câu)
            CTX->>CTX: SetText(ec, final_word) + EndComposition(ec)
        end
        SINK-->>OS: pfEaten = TRUE
    end
```

> [!IMPORTANT]
> **Quy tắc vàng trong `OnTestKeyDown`:** Windows gọi `OnTestKeyDown` *trước* `OnKeyDown`, và một số ứng dụng có thể chỉ gọi `OnTestKeyDown` để thăm dò mà không gọi `OnKeyDown`. Vì vậy, `zgo-core` phải tách rõ `InputSession::peek(&self, event)` (bất biến hoặc kiểm tra bản sao nhẹ) khỏi `InputSession::handle(&mut self, event)` để không bao giờ làm lệch trạng thái bộ đệm!

---

## 3. Cấu trúc Cargo Workspace (`zGo`)

Khởi tạo Cargo Workspace chuẩn với 4 crates tách bạch ranh giới OS-agnostic và Windows-specific:

```text
zgo/
├── Cargo.toml                  # Workspace root
├── .github/workflows/
│   ├── ci.yml                  # Chạy test & criterion benchmark trên Linux/macOS/Windows
│   └── release.yml             # Build matrix x64/x86/ARM64 + Inno Setup + GitHub Release
├── assets/
│   └── dictionaries/
│       ├── vi-DauMoi.dic       # Nguồn từ điển Hunspell (GPL/MIT tương thích)
│       └── vi-DauCu.dic
├── crates/
│   ├── zgo-core/               # [OS-Agnostic] InputSession, VNEngine, TypingBuffer, FST Dict, Macro, ConvertTool
│   │   ├── build.rs            # Biên dịch .dic -> .fst nhúng tĩnh
│   │   ├── tests/              # Port 8.046 ca từ xkey/XKeyTests/Resources/telex_test_suite.csv
│   │   └── benches/            # Criterion keystroke latency gate (< 1.5 µs/phím)
│   ├── zgo-tsf/                # [Windows cdylib] COM In-Proc Server (x64, x86, ARM64)
│   ├── zgo-translate/          # [Async Network] Hybrid Providers: Free Web + BYOK (Groq/OpenAI/Gemini)
│   └── zgo-host/               # [Windows exe] Tray, IPC Server, UIA Capture, Floating Overlay, Settings WebView2
└── installer/
    └── zgo.iss                 # Inno Setup script (x64 + ARM64 + WoW64 x86 DLL registration, ACL Program Files)
```

### Bảng Dependencies cốt lõi (tối giản, thuần Rust/Win32, 0 OpenSSL)

| Crate | Dependencies chính | Mục đích |
| :--- | :--- | :--- |
| `zgo-core` | `fst`, `phf` (compile-time perfect hash), `smallvec`, `serde` | Đạt zero-allocation trên hot path, tra cứu từ điển ~500 ns, tương thích mọi OS để test trên Mac/Linux. |
| `zgo-tsf` | `zgo-core`, `windows` (chỉ bật feature COM/TSF/Registry/Security), `serde_json` | Sinh `zgo_tsf.dll` siêu nhẹ (~500 KB), không async runtime, không C++ runtime ngoài UCRT mặc định của Windows. |
| `zgo-translate` | `reqwest` (`rustls-tls`), `tokio`, `serde`, `serde_json`, `lru`, `thiserror` | Thực thi gọi HTTP bất đồng bộ đa provider, fallback chuỗi ưu tiên, LRU cache tiết kiệm quota BYOK. |
| `zgo-host` | `zgo-core`, `zgo-translate`, `windows` (Win32 UI, UIA, DPAPI, Tray, NamedPipe), `wry`/`webview2-com` (hoặc thuần Win32/WinUI) | Quản lý UI cài đặt, bắt text chọn bằng UIA/Clipboard, hiển thị popup dịch nổi không cướp focus. |

---

## 4. Thiết kế Chi tiết Tầng Lõi Ngôn ngữ học (`crates/zgo-core`)

Tái thiết kế các module từ `XKey/Core` và `Shared/InputSession` của XKey để loại bỏ hoàn toàn sự phụ thuộc vào macOS `Carbon`/`Cocoa`:

### 4.1. Chuẩn hóa Phím Phần cứng (`LogicalKey`) cho QWERTY / QWERTZ / AZERTY
Trong XKey gốc, [VietnameseData.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/VietnameseData.swift#L15-L76) dùng trực tiếp macOS Carbon Virtual KeyCode (`KEY_A = 0x00`, `KEY_S = 0x01`...). Khi chuyển sang Rust:
- Định nghĩa `enum LogicalKey: u16` độc lập hệ điều hành (`A..Z`, `Digit0..Digit9`, `LeftBracket`, `RightBracket`, `Backspace`, `Space`, `Enter`, `Tab`, `Esc`, `Left/Right/Up/Down`, `Home/End/PgUp/PgDn`...).
- Tại tầng `zgo-tsf`, dùng **Hardware ScanCode** (`(lParam >> 16) & 0xFF` + bit extended `(lParam >> 24) & 1`, PS/2 Set 1) để ánh xạ vị trí vật lý sang `LogicalKey` theo chuẩn QWERTY (kết hợp tùy chọn người dùng muốn gõ theo vị trí vật lý hay theo ký tự layout), giữ đúng giải pháp xử lý bàn phím Đức/Pháp đã chứng minh trong [KeyCodeToCharacter.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/EventHandling/KeyCodeToCharacter.swift).

### 4.2. `TypingBuffer` Zero-Allocation & `VNEngine`
- **Cấu trúc cố định trên stack**: Thay `Vec` động bằng mảng cố định `[CharacterEntry; 32]` (hoặc `SmallVec<[CharacterEntry; 32]>`) kèm `keystroke_sequence` gắn `entry_id: u64` tương tự [TypingBuffer.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/TypingBuffer.swift#L51-L88) để `Backspace` luôn gỡ đúng modifier thuộc ký tự bị xóa.
- **Tách `CompositionDiff` cho TSF**: Ngoài `(backspace_count, new_text)` giống `InputReplacement` trong [InputAction.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/Shared/InputSession/InputAction.swift#L3-L11), `InputSession` trả về thêm **toàn bộ chuỗi composition hiện tại của từ đang gõ** (`full_composed_word`). Điều này cực kỳ quan trọng cho TSF vì TSF thay thế trực tiếp toàn bộ `ITfComposition` range bằng 1 lệnh `SetText()`, không cần phát bất kỳ phím `Backspace` giả lập nào!
- **Giữ nguyên toàn bộ sức mạnh ngôn ngữ học của XKey**:
  - Đủ 5 kiểu gõ: `Telex`, `VNI`, `SimpleTelex1`, `SimpleTelex2`, `Adaptive` (tự nhận diện Telex + VNI trên từng phím như [VNEngine.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/VNEngine.swift#L262-L264)).
  - Quy tắc âm vị & đặt dấu thanh từ [VowelSequenceValidator.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Models/VowelSequenceValidator.swift) (hỗ trợ cả dấu mới `oà/uý` và dấu cũ `òa/úy`, tự sửa `ưo → ươ`).
  - `EarlyEnglishDetector` biên dịch các tập cụm chữ bất khả (`f, j, w, z`, 2–4 ký tự đầu/giữa/cuối từ [VNEngineEnglishDetection.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/VNEngineEnglishDetection.swift)) bằng `phf::Set` tại thời điểm compile — tra cứu `O(1)` không cấp phát bộ nhớ.
  - `EarlyLiteralGuard` (từ [`applyEarlyLiteralGuard`](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/VNEngine.swift#L3327-L3401)) để cắt sớm các từ tiếng Anh dính phím dấu (`s/f/r/x/j`) ngay khi gõ chứ không đợi tới dấu cách.
  - **Nâng cấp `ConvertTool`**: Trong XKey gốc, [ConvertTool.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/ConvertTool.swift#L56-L65) để trống phần chuyển bảng mã (`TCVN3` ↔ `VNI Windows` ↔ `Unicode`). Bản Rust sẽ hoàn thiện chuyển đổi 2 chiều giữa cả 5 bảng mã (`Unicode NFC`, `Unicode Compound NFD`, `TCVN3`, `VNI Windows`, `CP1258`) dựa trên bảng ánh xạ từ [VNCharacterMap.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Models/VNCharacterMap.swift) và [VietnameseData.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/VietnameseData.swift).

### 4.3. Từ điển Chính tả FST nhúng tĩnh
Khác với XKey phải tải file `.dic` từ GitHub rồi gọi fallback XPC sang `NSSpellChecker` ([VNEngineSpellCheck.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/VNEngineSpellCheck.swift#L168-L195)):
- `build.rs` của `zgo-core` đọc `vi-DauMoi.dic` và `vi-DauCu.dic`, chuẩn hóa và biên dịch thành 2 tệp **Finite State Transducer (`fst::Set`)** nén gọn (~120–180 KB mỗi bộ), nhúng bằng `include_bytes!`.
- **Ưu điểm:** Khởi tạo `O(1)` (zero-copy từ `.rdata`), tra cứu `< 500 ns`, hoạt động 100% offline, **không bao giờ chạm hệ thống tệp** khi `zgo-tsf.dll` chạy trong sandbox AppContainer!
- Từ điển cá nhân (User Dictionary) được đồng bộ từ `zgo-host.exe` qua Shared Memory (dạng danh sách UTF-8 phân tách `\0` hoặc hash set gọn).

### 4.4. Chuẩn đối chứng (Parity Gate)
Port nguyên bộ [telex_test_suite.csv](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKeyTests/Resources/telex_test_suite.csv) (`8.046` ca) vào `cargo test` của `zgo-core`, đặt ngưỡng pass tối thiểu bằng hoặc vượt các mốc của [CorpusRegressionTests.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKeyTests/CorpusRegressionTests.swift#L41-L46) (`transform ≥ 400`, `keep_as_typed ≥ 355`, `restore_raw ≥ 3776`, `cancel_keep_composed ≥ 66`) và benchmark `criterion` giữ độ trễ `< 1.5 µs/phím`.

---

## 5. Thiết kế Chi tiết `crates/zgo-tsf` (COM In-Proc Server Đa kiến trúc)

### 5.1. Danh sách COM Interfaces cần triển khai

| Interface COM | Vai trò trong vòng đời IME |
| :--- | :--- |
| `IClassFactory` + exports `DllGetClassObject`, `DllCanUnloadNow`, `DllRegisterServer`, `DllUnregisterServer` | Cho phép Windows (`msctf.dll`) khởi tạo `ZgoTextService` trong bất kỳ tiến trình nào mà không cần biết tới Rust. |
| `ITfTextInputProcessorEx` | Điểm vào `ActivateEx(ptim, tid, dwFlags)` và `Deactivate()`. Đăng ký tất cả các Sink và Display Attribute Atom. |
| `ITfThreadMgrEventSink` | Theo dõi `OnSetFocus` / `OnPushContext` / `OnPopContext` để reset `InputSession` khi chuyển ô nhập liệu hoặc chuyển cửa sổ. |
| `ITfKeyEventSink` | Nhận `OnSetFocus`, `OnTestKeyDown`, `OnKeyDown`, `OnTestKeyUp`, `OnKeyUp`, `OnPreservedKey` (phím tắt chuyển Việt/Anh ngay trong TSF). |
| `ITfCompositionSink` | Bắt `OnCompositionTerminated(ecWrite, pComposition)` — xảy ra khi người dùng bấm chuột ra chỗ khác hoặc app tự hủy composition → commit/reset `InputSession` sạch sẽ, không mất dấu từ đang gõ. |
| `ITfEditSession` | Thực thi đọc/ghi văn bản trong `ITfContext` (khởi tạo `ITfComposition`, thay thế văn bản qua `ITfRange::SetText`, gắn gạch chân qua `GUID_PROP_ATTRIBUTE`, di chuyển caret về cuối từ). |
| `ITfDisplayAttributeProvider` + `ITfDisplayAttributeInfo` | Cung cấp thuộc tính gạch chân nét đứt/liền (`TF_LS_DOT` / `TF_LS_SOLID`) cho từ đang composition (tùy chọn bật/tắt giống `imkitUseMarkedText`). |
| `ITfTextEditSink` | Phát hiện khi app đích hoặc người dùng sửa văn bản ngoài luồng phím để tránh lệch trạng thái buffer. |
| `ITfLangBarItemButton` | Tùy chọn hiển thị chỉ báo trạng thái `V`/`E` trên Language Bar / Taskbar Windows 11. |

### 5.2. Xử lý các tình huống biên (Edge Cases) đặc trưng của TSF
1. **Phát hiện ô mật khẩu / vô hiệu hóa TSF**: Kiểm tra các Compartment chuẩn của Windows:
   - `GUID_COMPARTMENT_KEYBOARD_DISABLED` và `GUID_COMPARTMENT_EMPTYCONTEXT` → pass-through hoàn toàn.
   - Kiểm tra `ITfContext::GetStatus` tìm cờ `TS_SS_NOHIDDENTEXT` hoặc property `GUID_PROP_MODEBIAS` (`GUID_MODEBIAS_PASSWORD` / `NUMERIC`) → tự động tạm tắt bỏ dấu cho ô mật khẩu (thay thế cho `IsSecureEventInputEnabled()` của macOS).
2. **Xử lý `TF_E_SYNCHRONOUS` từ `RequestEditSession`**: Một số app (như Word hoặc trình duyệt đang bận layout) có thể từ chối khóa đồng bộ `TF_ES_SYNC` ở một số thời điểm. Quy tắc xử lý: luôn thử `TF_ES_SYNC | TF_ES_READWRITE`; nếu app trả lỗi không cấp khóa đồng bộ, fallback sang `TF_ES_ASYNCDONTCARE | TF_ES_READWRITE` để đảm bảo không rớt chữ.
3. **Chế độ Dual-Presentation (`Composition` vs `Direct Commit`)**:
   - **Mặc định (`Composition`):** Dùng `ITfComposition` + gạch chân `TF_DISPLAYATTRIBUTE`, thay thế text mượt không giật trên Word, Excel, Edge, Chrome, Notepad Win11, VS Code, Windows Terminal.
   - **Direct Commit (cho app bị lỗi gạch chân TSF):** Không giữ `ITfComposition` mở lâu; chỉ mở EditSession ngắn để xóa `N` ký tự trước caret (`ITfRange::ShiftStart` lùi `N` UTF-16 code units) và chèn chuỗi mới rồi đóng ngay.
4. **Hỗ trợ đầy đủ 3 kiến trúc (`x64`, `x86`, `ARM64`)**:
   - Windows x64 cần đăng ký **cả `zgo_tsf_x64.dll`** (vào `HKLM\SOFTWARE\Classes\CLSID\{GUID}`) **và `zgo_tsf_x86.dll`** (vào `HKLM\SOFTWARE\Classes\Wow6432Node\CLSID\{GUID}`) để gõ được trong ứng dụng 32-bit cũ.
   - Windows trên ARM64 (Snapdragon X / Surface) cần đăng ký **`zgo_tsf_arm64.dll`** (native ARM64), **`zgo_tsf_x64.dll`** (cho app x64 chạy giả lập Prism trên ARM64 — lưu ý đường dẫn registry ARM64/x64 emulation), và **`zgo_tsf_x86.dll`** (`Wow6432Node`).
   - Phải đăng ký các Category GUID bắt buộc với `ITfInputProcessorProfileMgr::RegisterProfile` và `ITfCategoryMgr::RegisterCategory`:
     - `GUID_TFCAT_TIP_KEYBOARD`
     - `GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT` (bắt buộc để chạy trong UWP/WinUI3/Lock/Start Menu Search!)
     - `GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT` (hiện icon V/E trên khay hệ thống Windows 10/11)
     - `GUID_TFCAT_TIPCAP_UIELEMENTENABLED` & `GUID_TFCAT_TIPCAP_COMLESS`
     - `GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER`

---

## 6. Thiết kế Hệ thống Dịch thuật Lai (`crates/zgo-translate` & `zgo-host`)

Kế thừa kiến trúc Strategy Pattern từ [TranslationProvider.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Translation/TranslationProvider.swift) và [TranslationService.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Translation/TranslationService.swift), mở rộng thành **Hybrid Pipeline** gồm 2 nhóm nhà cung cấp:

### 6.1. Nhóm A — Endpoint Web Miễn phí (0 chi phí mặc định, không cần key)
1. **Google Translate (`google_free`)**: `GET https://translate.googleapis.com/translate_a/single?client=gtx&sl=...&tl=...&dt=t&q=...` (hỗ trợ `auto` detect, cực nhanh ~150–400 ms).
2. **Tencent TranSmart (`tencent_transmart`)**: `POST https://transmart.qq.com/api/imt` (mạnh về Trung ↔ Anh/Việt).
3. **Volcano Engine (`volcano_engine`)**: `POST https://translate.volcengine.com/crx/translate/v1/` (ByteDance, hỗ trợ tốt văn bản châu Á).

### 6.2. Nhóm B — BYOK LLM Providers (Tốc độ cao, hiểu ngữ cảnh, đa văn phong)

| Provider | Endpoint chuẩn | Điểm mạnh & Cấu hình mặc định |
| :--- | :--- | :--- |
| **Groq** (`byok_groq`) | `POST https://api.groq.com/openai/v1/chat/completions` | **Độ trễ cực thấp (~150–300 ms)** với LPU, rất hợp dịch inline khi đang gõ/bôi đen. Có tier miễn phí trên GroqCloud. Model gợi ý: `llama-3.3-70b-versatile` hoặc `qwen/qwen3-32b` (cho phép người dùng đổi tự do). |
| **OpenAI / Compatible** (`byok_openai`) | `POST https://api.openai.com/v1/chat/completions` | Chuẩn OpenAI Chat Completions (mặc định `gpt-4o-mini` / `gpt-4.1-mini`). **Cho phép tùy biến `base_url`** → tương thích luôn với **Ollama (`http://localhost:11434/v1`)**, **LM Studio**, **OpenRouter**, **DeepSeek** mà không phải viết thêm provider! |
| **Google Gemini** (`byok_gemini`) | `POST https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent` | Hỗ trợ API key miễn phí từ Google AI Studio (`gemini-2.5-flash` / `gemini-2.5-flash-lite`), truyền `x-goog-api-key` trong header (không gắn key lên URL query để tránh lộ log proxy). |

### 6.3. Thiết kế Ngôn ngữ học cho Dịch thuật Lai (`TranslationEngine`)
- **Chế độ Fallback thông minh & Thứ tự ưu tiên**: Người dùng sắp xếp danh sách ưu tiên (ví dụ: `Groq (BYOK) → Google Free → Tencent Free`, hoặc chỉ dùng Free Web nếu chưa nhập key). Nếu provider gặp `HTTP 429` (Rate Limit), timeout (> 5s với Free, > 10s với LLM), hoặc lỗi mạng → tự động chuyển sang provider kế tiếp.
- **Prompt chuẩn hóa cho LLM BYOK**:
  - `temperature: 0.1` để kết quả dịch nhất quán, không sáng tạo thừa.
  - System Prompt thiết kế theo nguyên tắc dịch máy kiểm soát: *"Translate the user text from {source} to {target}. Output ONLY the translated text with no quotes, no preamble, no explanations. Preserve formatting, line breaks, inline code (`...`), URLs, and placeholders (`{x}`, `%s`)."*
  - Hỗ trợ tùy chọn **Văn phong (Tone Preset)**: *Tự nhiên (Default)*, *Kỹ thuật/IT*, *Trang trọng/Email*, và **Glossary thuật ngữ** (bảng từ điển thuật ngữ cố định không dịch hoặc dịch theo từ quy định).
- **Preserve Case & Cache**: Giữ nguyên logic `preserveCase` (`ALL CAPS`, `Capitalize`, `lowercase`) từ [TranslationService.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Translation/TranslationService.swift#L317-L341) cho cụm từ ngắn, kết hợp **LRU Cache (256 mục gần nhất theo hash `(text, source, target, provider, tone)`)** để tránh tốn token BYOK nếu người dùng dịch lại cùng một đoạn.
- **Bảo mật API Key trên Windows**: Lưu key mã hóa theo user hiện tại bằng **Windows DPAPI (`CryptProtectData` / `CryptUnprotectData`)** (hoặc Windows Credential Manager), **tuyệt đối không lưu plaintext** trong file JSON cấu hình và **không bao giờ đồng bộ API key** ra file export/sync.

### 6.4. Cơ chế Lấy & Thay thế Văn bản + Floating Overlay trên Windows (`zgo-host.exe`)
1. **Lấy text đang chọn (3 tầng, nhanh hơn macOS)**:
   - **Tầng 1 (UIA trực tiếp):** Dùng `IUIAutomation::GetFocusedElement()` → `GetCurrentPattern(UIA_TextPatternId)` → `GetSelection()` để lấy chuỗi mà không đụng tới clipboard.
   - **Tầng 2 (Clipboard + Sequence Number Sync):** Lưu dữ liệu clipboard hiện tại (`CF_UNICODETEXT` và nếu có thể giữ snapshot các format khác), ghi lại `seq_before = GetClipboardSequenceNumber()`, gửi `Ctrl+C` bằng `SendInput`, sau đó **poll `GetClipboardSequenceNumber() != seq_before` mỗi `5 ms` (tối đa `150 ms`)** — nhanh và chính xác hơn hẳn `Thread.sleep(0.2)` của macOS. Đọc xong lập tức khôi phục clipboard cũ.
   - **Tầng 3:** Đọc `UIA_ValuePatternId` nếu ô nhập liệu không có vùng chọn (dịch toàn bộ ô đang nhập).
2. **Thay thế text**: Nếu có vùng chọn và ô hỗ trợ chỉnh sửa, fallback an toàn nhất trên mọi app Windows (từ Win32, Word tới Chrome/Electron) là ghi bản dịch vào clipboard và phát `Ctrl+V` (sau đó khôi phục clipboard cũ sau độ trễ ngắn).
3. **Floating Result Overlay & Toolbar**: Cửa sổ Win32/WebView2 dùng style `WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW` + `DwmSetWindowAttribute` (`DWMWA_SYSTEMBACKDROP_TYPE` Mica/Acrylic trên Win 11) để hiển thị kết quả ngay gần vị trí caret (`IUIAutomationTextRange::GetBoundingRectangles` hoặc `GetGUIThreadInfo`) mà **không cướp focus** khỏi ứng dụng đang gõ.

---

## 7. Pipeline Build, Đóng gói & Phân phối $0 + Lộ trình Triển khai

### 7.1. Ma trận Build & Đóng gói (Chi phí: $0)
- **CI/CD**: GitHub Actions (`windows-latest` / `windows-11-arm` runners miễn phí cho public repo):
  - `cargo test -p zgo-core` (chạy 8.046 ca corpus + unit tests trên cả Windows/Linux/macOS).
  - Cross/native compile 3 kiến trúc cho `zgo-tsf`:
    - `x86_64-pc-windows-msvc` → `zgo_tsf_x64.dll`
    - `i686-pc-windows-msvc` → `zgo_tsf_x86.dll`
    - `aarch64-pc-windows-msvc` → `zgo_tsf_arm64.dll`
  - Compile `zgo-host.exe` (x64 và ARM64).
- **Trình cài đặt ($0)**: Dùng **Inno Setup** (hoặc **WiX Toolset v4**):
  - Cài đặt vào `C:\Program Files\zGo\` (yêu cầu UAC 1 lần duy nhất lúc cài/cập nhật).
  - Thiết lập ACL đọc/thực thi cho `ALL APPLICATION PACKAGES` (`S-1-15-2-1`).
  - Gọi `regsvr32 /s` (hoặc thực thi trực tiếp đăng ký COM + TSF Profile) cho cả DLL 64-bit và 32-bit `Wow6432Node`.
  - Tạo Scheduled Task hoặc Registry `Run` khởi động `zgo-host.exe` khi đăng nhập.
- **Phân phối ($0)**:
  - **GitHub Releases** kèm file `SHA256SUMS.txt`.
  - **WinGet (`winget-pkgs`)** & **Scoop (`extras` / custom bucket)** — cài đặt/cập nhật qua dòng lệnh tránh hoàn toàn cảnh báo SmartScreen trình duyệt.
  - **Auto-update nhẹ trong app**: `zgo-host.exe` kiểm tra `version.json` từ GitHub Releases, xác minh SHA-256 trước khi chạy trình cập nhật.
  - *(Tùy chọn mở rộng khi public repo)*: Nộp đơn **SignPath Foundation** ($0 cho dự án mã nguồn mở) để được ký số chính thức qua GitHub Actions nếu cộng đồng yêu cầu triệt tiêu hoàn toàn cảnh báo SmartScreen khi tải trực tiếp từ web.

### 7.2. Lộ trình Thực thi (4 Milestones)

| Milestone | Mục tiêu & Sản phẩm bàn giao | Tiêu chí nghiệm thu (Definition of Done) |
| :--- | :--- | :--- |
| **M1: Core Ngôn ngữ học (`zgo-core`)** | Workspace Rust, `LogicalKey` (ScanCode map), `TypingBuffer`, `VNEngine` (Telex/VNI/Simple/Adaptive), `VowelSequenceValidator`, `EarlyEnglishDetector`, `EarlyLiteralGuard`, `MacroEngine`, `ConvertTool` full 5 bảng mã, từ điển FST nhúng. | Chạy được trên macOS/Linux/Windows; pass `8.046` ca `telex_test_suite.csv` đạt/vượt floor của XKey; `criterion` < `1.5 µs/phím`. |
| **M2: TSF COM Server (`zgo-tsf`)** | COM DLL triển khai đầy đủ TSF interfaces, edit session đồng bộ/bất đồng bộ, gạch chân composition + chế độ direct commit, phát hiện ô mật khẩu, script đăng ký x64/x86/ARM64 + AppContainer ACL. | Cài đặt & gõ mượt tiếng Việt có gạch chân composition trên Win11 Notepad (AppContainer), Edge/Chrome, VS Code, MS Word, Windows Terminal, và Task Manager (Admin). |
| **M3: Dịch thuật Lai & Host Daemon (`zgo-translate` + `zgo-host`)** | Triển khai 3 provider Free Web + 3 provider BYOK (Groq/OpenAI/Gemini + custom URL), DPAPI vault, UIA + `GetClipboardSequenceNumber()` capture, Floating Overlay `WS_EX_NOACTIVATE`, Tray Icon & Settings UI. | Nhấn phím tắt dịch tức thì văn bản bôi đen trong Chrome/Word/Terminal, hỗ trợ fallback mượt khi provider lỗi, API key mã hóa DPAPI. |
| **M4: App Rules, SmartSwitch & Đóng gói $0** | Tích hợp SmartSwitch (nhớ ngôn ngữ theo `.exe`), Window Title & UIA ControlType Rules, Inno Setup đa kiến trúc, GitHub Actions CI/CD, manifest WinGet/Scoop. | Bộ cài 1-click sạch sẽ (cài/gỡ sạch registry TSF), vượt qua kiểm thử trên cả Windows 11 x64 và ARM64. |

---

> [!WARNING]
> **Ghi chú về môi trường máy hiện tại:** Máy macOS hiện tại chưa cài đặt `rustc` / `cargo` / `rustup`. Ta vẫn có thể khởi tạo toàn bộ khung Cargo workspace và viết mã nguồn `zgo-core` ngay, nhưng để biên dịch và chạy tại chỗ bộ `8.046` test trên Mac sẽ cần cài `rustup` (hoặc đẩy lên GitHub Actions CI miễn phí). Phần biên dịch & kiểm thử runtime cho `zgo-tsf.dll` cần build trên Windows (hoặc GitHub Actions `windows-latest`) và chạy kiểm thử trực tiếp trên máy Windows.
