# Báo cáo Nghiên cứu Chuyên sâu XKey (REA + Source Analysis) & Đánh giá Tính khả thi Xây dựng trên Nền tảng Windows

> [!NOTE]
> **Góc nhìn chuyên môn:** Kỹ sư Lập trình Ngôn ngữ học (Computational Linguist & Input Method Engineer) — chuyên về xử lý ngôn ngữ tự nhiên thời gian thực, bộ gõ (IME), và công cụ dịch thuật tích hợp hệ điều hành.
> **Đối tượng nghiên cứu:** Kho mã nguồn [xkey](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey) (commit `e84703771d28b0fb3720ec65f566fbfb66ec06f5`) và bản phát hành nhị phân thực tế `XKey.dmg` (`v1.2.31-20261126.1`).

---

## 1. Tóm tắt Điều hành (Executive Summary)

**XKey** là một bộ gõ tiếng Việt kiêm công cụ xử lý/dịch thuật văn bản mã nguồn mở (MIT) dành cho macOS, phát triển bằng Swift (~49.100 dòng code chính + ~18.000 dòng test). Qua phân tích tĩnh bằng **REA (`rea@6.8.0`)** trên gói phát hành `XKey.dmg` kết hợp kiểm tra mã nguồn, XKey cho thấy một kiến trúc kỹ thuật rất trưởng thành, vượt xa mô hình bộ gõ truyền thống ở ba điểm:

1. **Tách biệt lõi phiên nhập liệu (`InputSession`) khỏi tầng vận chuyển (Transport)**: Một state-machine ngôn ngữ học duy nhất phục vụ đồng thời cả chế độ `CGEventTap` toàn cục (gõ không cần cài Input Source) lẫn `IMKit` chuẩn hệ thống (`XKeyIM.app`), thậm chí trong `XKeyIM` còn có cơ chế *tự vũ trang `CGEventTap` nếu có quyền và hạ cấp về `markedText` khi thiếu quyền*.
2. **Engine Ngôn ngữ học hiệu năng vi giây có kiểm soát thoái lui (Ratcheted Latency & Corpus)**: Kế thừa cấu trúc bit-packed của OpenKey nhưng tái cấu trúc theo hướng *Single Source of Truth* ([TypingBuffer.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/TypingBuffer.swift)), kết hợp kiểm tra vần âm vị học ([VowelSequenceValidator.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Models/VowelSequenceValidator.swift)), cơ chế chặn sớm từ không phải tiếng Việt ([`applyEarlyLiteralGuard`](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/VNEngine.swift#L3327-L3401)) và kiểm tra chính tả đa tầng. Ngưỡng hiệu năng CI khóa trần ở `6.6 µs/phím` (đo thực tế ~`2.2 µs/phím` trên Release macOS).
3. **Tích hợp Ngữ cảnh Ứng dụng sâu & Dịch thuật tại chỗ**: Sử dụng Accessibility API + Window Title Rules + DOM/Role heuristics để chọn giữa 6 chiến lược bơm ký tự, đồng thời tích hợp dịch thuật đa nhà cung cấp (Google / Tencent TranSmart / Volcano Engine) bằng cách đọc vùng chọn qua AX / Clipboard fallback và hiển thị overlay glassmorphism.

### Kết luận Tính khả thi trên Windows: **KHẢ THI CAO (nhưng cần tách lộ trình Transport & Code Signing)**

| Trục đánh giá | Mức độ khả thi | Đánh giá kỹ thuật ngắn gọn |
| :--- | :--- | :--- |
| **Lõi Ngôn ngữ học (Telex/VNI/Adaptive, Chính tả, Macro, Convert)** | **Rất cao (95%+)** | Hoàn toàn thuần logic CPU/memory, không phụ thuộc OS. Nên viết bằng **Rust** (hoặc C++20) để chạy < 5 µs/phím và tái sử dụng đa nền tảng. |
| **Dịch thuật tích hợp & Floating Toolbar** | **Cao (85%)** | HTTP client + lấy văn bản qua **UI Automation (`IUIAutomationTextPattern`)** + fallback `Ctrl+C` + cửa sổ `WS_EX_NOACTIVATE`. Rủi ro chính nằm ở giới hạn/rate-limit của các endpoint dịch không chính thức. |
| **Chế độ Hook toàn cục (tương đương `CGEventTap`)** | **Cao (85% kỹ thuật, 60% ma sát hệ sinh thái)** | Khả thi nhanh với `SetWindowsHookEx(WH_KEYBOARD_LL)` + `SendInput(KEYEVENTF_UNICODE)`. Rào cản lớn nhất trên Windows là **UIPI/Admin apps** (`uiAccess="true"` đòi hỏi Code Signing), **SmartScreen/AV false positive**, và **Anti-cheat game**. |
| **Chế độ IME chuẩn OS (tương đương `XKeyIM`)** | **Trung bình – Khó (65%)** | Phải viết COM DLL triển khai **Windows Text Services Framework (TSF)** (`ITfTextInputProcessor`), biên dịch đa kiến trúc (x64, ARM64, thậm chí x86 WoW64 cho app 32-bit), debug rất tốn công trên các app Win32/Electron/Chromium/Office hỗn hợp. |

---

## 2. Bằng chứng Phân tích Tĩnh Artifact (`XKey.dmg`) bằng REA

> [!IMPORTANT]
> Mọi nhận định về bản phát hành thực tế dưới đây được thu thập qua công cụ **REA CLI (`rea@6.8.0`)** trên file `XKey.dmg` tải từ release `v1.2.31-20261126.1` (mount chỉ-đọc và đã unmount sạch sau khi kiểm tra). Phân tích tĩnh chứng minh cấu trúc đóng gói, metadata và liên kết thư viện nhị phân, **không** quan sát hành vi thực thi runtime.

### 2.1. Sổ cái Bằng chứng (Evidence Ledger)

| Thành phần / Thao tác REA | Evidence ID | SHA-256 / Định danh | Quan sát cốt lõi (Observed Facts) |
| :--- | :--- | :--- | :--- |
| `rea inspect-artifact` trên `XKey.dmg` | `ev_dfc39747d364eb7a147c03875724c891a59743e6ccd52f514045c4d60d6395cd` (summary: `ev_be41b726...`) | `9cca3bff90e879e0a0696a5af06e1ff147c01ab369ea495ea4b0c00bc94db4a7` (11.56 MB) | Định dạng `dmg`, `source_coverage: complete`, `139 nodes`, `152 occurrences` (`75 file`, `70 dir`, `7 symlink`), `0 integrity_contradictions`. |
| `rea inspect-artifact` trên `XKey.app` | `ev_c664cc7a3b48bab44a8bcbaf5addc535f088d4d0cd1023183ca26879df2845f5` (summary: `ev_8584e0c9...`) | `8240f64a2d6238af0ba093e1803cf43eb3b623840516554749119f35432c327b` | `137 nodes`, `149 occurrences` (`74 file`, `69 dir`, `6 symlink`). |
| `rea project-apple-application-graph` | `ev_bb97fe195519f00f0ac40eac441f9d8f90b2c9a789816b99967f591815fa485c` | `aap_c463f0b76b563e96f5ca4c128a3e5624aac6c6ca1312566f38a9e95f8186b4cc` | Xác nhận kiến trúc **bundle lồng nhau**: `XKey.app` chứa `Sparkle.framework` (kèm `Updater.app`, `Downloader.xpc`, `Installer.xpc`) và **đóng gói sẵn `Contents/Resources/XKeyIM.app`** bên trong app chính. |
| `rea inspect-plist` trên `XKey.app` | `ev_227eb697778bfb22f6bedd640cc83e5ab577d4ab30204c2c67997f978ccaf39e` | `com.codetay.XKey` (`1.2.31` / `20261126.1`) | `LSMinimumSystemVersion: 12.0`, `LSUIElement: true` (agent nền không hiện Dock icon), URL scheme `xkey://`, `NSServices` (`addToUserDictionary`), `SUFeedURL` trỏ về GitHub Pages + khóa EdDSA `SUPublicEDKey`, ATS chỉ cấu hình ngoại lệ/bảo mật cho `api.github.com`. |
| `rea inspect-plist` trên `XKeyIM.app` | `ev_1884844491f73060d48fbe0ecdee45c59008204cec139eb04f0249260d12d979` | `com.codetay.inputmethod.XKey` (`1.2.31` / `20261126.1`) | `InputMethodConnectionName: com.codetay.inputmethod.XKey_Connection`, `InputMethodServerControllerClass: XKeyIMController`, `TISIntendedLanguage: vi`, `tsInputMethodCharacterRepertoireKey: ["Latn", "Vitn"]`, `LSBackgroundOnly: true`, `LSMultipleInstancesProhibited: true`. |
| `rea inspect-macho` trên `XKey` | `ev_6ac3c0fc92fbd9a5ff80bb58b3baadc0cc438fd9cc52bedaf39b8c6d32c86044` | `b9d83539f749954794d14d039503892229673284316395b03aa36b4d7b3931ff` | Universal Mach-O (`x86_64` ~14.77 MB + `arm64` ~14.66 MB), `MACOS` min `12.0`, SDK `27.2`. Liên kết `@rpath/Sparkle.framework`, `AppKit`, `SwiftUI`, `ApplicationServices`, `Carbon`, `CoreGraphics`, `IOKit`, `ServiceManagement`, `CoreAudio`, `UserNotifications`, `Combine`. **Không** liên kết thư viện C/C++ thứ ba hay runtime ML nào ngoài Swift/Apple system libs + Sparkle. |
| `rea inspect-macho` trên `XKeyIM` | `ev_29b9db89e3b66a5227137acdd558c247ab9b2af6d6db07ad32d429e30cb27f5e` | `54ad82b31eb248ae9287b290545671aa251e02f87e1f23af04e8b342c6bee459` | Universal Mach-O (`x86_64` + `arm64`). Liên kết trực tiếp `InputMethodKit.framework`, `ApplicationServices`, `Carbon`, `CoreGraphics`, `IOKit`, `AppKit`, `SwiftUI` (tức bản thân `XKeyIM` cũng mang đủ `CoreGraphics`/`IOKit`/`ApplicationServices` để vận hành `CGEventTap`). |
| `rea trace-dylib-resolution` trên `XKey.app` | `ev_6ff8a3ae802fa6264525649615287833a7ae4ce5e1fffd9b1cbd125d4ccc9b91` | Bundle SHA `8240f64a...` | Toàn bộ `@rpath/Sparkle.framework` cho cả `x86_64` và `arm64` phân giải thành công về `Contents/Frameworks/Sparkle.framework/Versions/B/Sparkle` (`install_name_matches: true`, 0 missing/broken `@rpath`). Các dylib hệ thống `/System/Library/...` báo `outside-target` (dyld shared cache, hợp lệ theo tài liệu REA). |

### 2.2. Quan sát bổ sung về Đóng gói, Chữ ký & Tài nguyên
- **Chữ ký & Entitlements (`codesign`)**: Cả `XKey.app` và `XKeyIM.app` đều được ký bằng `Developer ID Application: Luong Van Duc (7E6Z9B4F2H)` với Hardened Runtime (`flags=0x10000(runtime)`). `XKey.app` mang `embedded.provisionprofile` cùng các entitlement: `com.apple.developer.ubiquity-kvstore-identifier` (iCloud KVS), `com.apple.security.application-groups` (`7E6Z9B4F2H.com.codetay.inputmethod.XKey`), `com.apple.security.automation.apple-events`, `com.apple.security.network.client`, và quyền đọc/ghi file người dùng chọn / Downloads. `XKeyIM.app` có `app-sandbox = false` và cùng `application-groups` để chia sẻ cấu hình & từ điển qua container nhóm ứng dụng.
- **Phát hiện quan trọng từ Artifact so với suy đoán thông thường**: Trong `XKey.app/Contents/Resources/` **không nhúng sẵn tệp từ điển tiếng Việt `.dic`**. Điều này khớp hoàn toàn với [VNDictionaryManager.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/VNDictionaryManager.swift#L19-L22): từ điển `vi-DauMoi.dic` / `vi-DauCu.dic` được tải theo nhu cầu từ GitHub (`xmannv/hunspell-vi`) vào thư mục App Group dùng chung.
- **Giới hạn & Chưa xác định (Unknowns / Limitations)**: Phân tích tĩnh REA không chạy `XKey.app` trên runtime nên chưa đo trực tiếp độ trễ AX IPC thực tế trên từng app đích, tỷ lệ HTTP 429/chặn IP từ các endpoint dịch miễn phí hiện tại, hay hành vi của `XKeyIM.app` sau khi [XKeyIMUpdateManager.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/App/XKeyIMUpdateManager.swift) cài đặt nó vào `~/Library/Input Methods/`.

---

## 3. Giải phẫu Kiến trúc XKey (Góc nhìn Ngôn ngữ học & Nhập liệu)

### 3.1. Kiến trúc Dual-Mode & Tầng Phiên Nhập liệu Hợp nhất

```mermaid
flowchart TD
    User["Phím bấm / Focus / Chuột"] --> ModeSwitch{"Chế độ chạy?"}

    ModeSwitch -->|"Mặc định: XKey.app"| Tap["EventTapManager (cghidEventTap + sessionEventTap)"]
    Tap --> KEH["KeyboardEventHandler + AppBehaviorDetector"]
    KEH -->|"Normalize"| CGT["CGEventTransport"]
    CGT -->|"InputEvent"| Session["InputSession (Shared Core)"]

    ModeSwitch -->|"IME Mode: XKeyIM.app"| TapCtrl["TapController (Kiểm tra quyền Listen/Post)"]
    TapCtrl -->|"Có quyền EventTap"| TapIM["CGEventTap trong XKeyIM (tránh block main thread)"]
    TapCtrl -->|"Không có quyền / Fallback"| IMKC["XKeyIMController (IMKInputController)"]
    TapIM --> Session
    IMKC -->|"IMKitTransport"| Session

    Session --> Engine["VNEngine + TypingBuffer + MacroManager"]
    Engine -->|"InputAction (.replacement / .consume / .passThrough / .commit)"| OutSwitch{"Đích xuất"}
    OutSwitch -->|"CGEvent path"| Inj["CharacterInjector (6 InjectionMethods + AXDirect)"]
    OutSwitch -->|"IMKit fallback path"| Marked["IMKit setMarkedText / insertText"]
```

Điểm thiết kế xuất sắc nhất của XKey nằm ở [Shared/InputSession/](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/Shared/InputSession/InputSession.swift):
- **Tách hoàn toàn quyết định ngôn ngữ học khỏi cơ chế I/O**: `InputSession` nhận vào `InputEvent` chuẩn hóa (`.keyDown`, `.flagsChanged`, `.focusChanged`, `.reset`, `.undo`) và chỉ trả về `InputAction` (`.passThrough`, `.consume`, `.replacement(backspaces, characters, codeTable)`, `.commit`, `.reset`).
- **Xử lý QWERTZ / AZERTY ở biên phần cứng**: Nhờ [KeyCodeToCharacter.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/EventHandling/KeyCodeToCharacter.swift) (xem thêm [QWERTZ_SUPPORT.md](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/QWERTZ_SUPPORT.md)), XKey ánh xạ *physical keyCode* sang vị trí QWERTY trước khi đưa vào `VNEngine`, giải quyết triệt để lỗi bàn phím Đức/Pháp khi `charactersIgnoringModifiers` trả sai ký tự `'y'/'z'`.
- **Chiến lược kép trong `XKeyIM` ([TapController.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKeyIM/TapController.swift) & [CharacterInjector.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/EventHandling/CharacterInjector.swift#L41-L55))**: Dù chạy dưới danh nghĩa Input Method (`IMKInputController`), khi có quyền EventTap thì `XKeyIM` vẫn điều hướng sự kiện qua `CGEventTap` bất đồng bộ (`prefersAsyncDirectInjection = true`) để không làm treo main loop của IMKit (nguyên nhân khiến Safari/WebKit rớt dấu do chờ phản hồi XPC của IMKit quá hạn).

### 3.2. Giải phẫu Lõi Ngôn ngữ học (`VNEngine` & `TypingBuffer`)

1. **Biểu diễn từ nội bộ (Bit-packed `UInt32` + Unified `TypingBuffer`)**:
   - Kế thừa từ OpenKey C++, mỗi ký tự xử lý lưu trong `UInt32` gồm `CHAR_MASK` (16-bit mã phím gốc), `CAPS_MASK`, `TONE_MASK` (mũ `^`), `TONEW_MASK` (trăng/móc `˘/ơ/ư`), `MARK_MASK` (5 thanh điệu), `STANDALONE_MASK`.
   - Khác biệt lớn so với OpenKey cũ: XKey hợp nhất hai mảng song song dễ lệch đồng bộ (`typingWord` và `keyStates`) thành [TypingBuffer](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/TypingBuffer.swift#L249-L400) (`MAX_SIZE = 32`, có `overflow` và `keystrokeSequence` lưu theo đúng thứ tự gõ thực tế kèm `entryId` để `Backspace` xóa đúng modifier thuộc chữ cái đó).
2. **Luồng xử lý từng phím (`VNEngine.processKey`)**:
   - **Adaptive Telex/VNI**: Nếu bật `vAdaptiveEnabled`, từng phím được phân tuyến ngay tại cửa vào: phím số `0-9` đi theo nhánh VNI, chữ cái đi theo nhánh Telex — tận dụng việc tập phím chức năng của Telex và VNI rời nhau ([VNEngine.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/VNEngine.swift#L257-L264)).
   - **Early English Detection ([VNEngineEnglishDetection.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/VNEngineEnglishDetection.swift))**: Bảng băm `O(1)` kiểm tra chữ cái đầu bất khả (`f, j, w, z`) và các cụm phụ âm đầu/giữa/cuối 2–4 ký tự không tồn tại trong tiếng Việt (loại trừ hợp lệ các chuỗi Telex như `dd`, `cc/gg/kk/nn/qq/pp/tt` của Quick Telex và `thw/chw/khw...`).
   - **Âm vị học tổ hợp nguyên âm & quy tắc bỏ dấu ([VowelSequenceValidator.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Models/VowelSequenceValidator.swift))**: Định nghĩa đầy đủ bảng `validSequences`, `completeSequences`, `incompleteSequences`, `sequencesWithConsonantSuffix` cùng thuật toán `calculateTonePosition` hỗ trợ cả dấu mới (`oà/uý`) và dấu cũ (`òa/úy`), tự động sửa cặp `ưo` → `ươ` (`checkVowelAutoFix`) và dịch chuyển dấu thanh khi gõ thêm phụ âm cuối (`ngò` + `a` → `ngoà`, `hòa` + `n` → `hoán`).
   - **Early Literal Guard ([`applyEarlyLiteralGuard`](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/VNEngine.swift#L3327-L3401))**: Chạy cuối `processKey`. Nếu chuỗi nguyên âm hiện tại không còn khả năng mở rộng thành vần tiếng Việt hợp lệ (`extendablePrefixes`) hoặc cụm phụ âm cuối không hợp lệ — và từ hiện tại không nằm trong từ điển — XKey khôi phục ngay lập tức về chuỗi phím thô (`extCode = 5`) và khóa từ đó ở chế độ nguyên văn (`forceLiteralWord = true`), tránh hiện tượng gõ tiếng Anh bị dính dấu nửa chừng (`sear` → `sẻa`) trước khi tới dấu cách.
3. **Kiểm tra chính tả 3 tầng ([VNEngineSpellCheck.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/VNEngineSpellCheck.swift))**:
   - Miễn trừ viết tắt tiếng Việt có `Đ` (`HĐQT`, `PGĐ`), phụ âm tùy chỉnh (`vCustomConsonants`).
   - **Tầng 1**: Từ điển cá nhân (`UserDefaults`/App Group).
   - **Tầng 2**: Từ điển Hunspell `vi-DauMoi.dic` / `vi-DauCu.dic` load vào `Set<String>` trên RAM (từ [VNDictionaryManager.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Engine/VNDictionaryManager.swift)).
   - **Tầng 3 (Fallback)**: `NSSpellChecker.shared.checkSpelling(of:language:"vi")` của macOS, có cache `NLSpellVerdictCache` (2048 mục) để tránh chi phí XPC tới daemon `AppleSpell` (`0.1–1 ms`, có thể vọt `10–200 ms` khi thiếu RAM).
4. **Hạ tầng kiểm thử định lượng**: Sở hữu `42` tệp test (~18.001 dòng) cùng bộ corpus hồi quy [telex_test_suite.csv](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKeyTests/Resources/telex_test_suite.csv) (`8.046` ca thực tế phân nhóm `transform`, `keep_as_typed`, `restore_raw`, `cancel_keep_composed` trong [CorpusRegressionTests.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKeyTests/CorpusRegressionTests.swift)) và cổng kiểm tra độ trễ phím [KeystrokePerfTests.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKeyTests/KeystrokePerfTests.swift) (`ceiling = 6.6 µs/keystroke`).

### 3.3. Tích hợp Ngữ cảnh Ứng dụng & 6 Chiến lược Bơm Ký tự
XKey giải quyết bài toán "gõ tiếng Việt không vỡ chữ trên mọi phần mềm" thông qua [AppBehaviorDetector.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/Shared/AppBehaviorDetector.swift), [AXHelper.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/Shared/AXHelper.swift) và [CharacterInjector.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/EventHandling/CharacterInjector.swift):
- **6 phương thức Injection**: `fast`, `slow` (Terminal/IDE, chạy qua serial queue + semaphore), `selection` (`Shift+Left` rồi ghi đè cho ComboBox/SearchField/Telegram Web), `autocomplete` (`Forward Delete` xóa gợi ý trước khi Backspace), `axDirect` (sửa trực tiếp UTF-16 `kAXSelectedTextRange` / `kAXValue` qua Accessibility API cho Spotlight, Raycast, Alfred, Firefox/Zen address bar, tránh race condition), và `passthrough` (Remote Desktop như RustDesk, TeamViewer, Parsec...).
- **Thủ thuật `EmptyCharPrefix` (`U+202F`)**: Bơm ký tự khoảng trắng hẹp không ngắt `U+202F` trước khi gửi chuỗi Backspace (rồi gửi thêm 1 Backspace) để phá hủy trạng thái inline-autocomplete của thanh địa chỉ Chrome/Safari/Firefox khi không đọc được cây AX.
- **Window Title Rules & Force AX**: Cho phép khớp theo `bundleId`, `windowTitle` (Regex/Contains), `AXRole`, `AXDOMIdentifier`, `AXDOMClassList` (ví dụ class `notranslate` của Notion Code Block, hay Google Docs/Sheets/Word for Web), đồng thời hỗ trợ bật `AXManualAccessibility = true` ([ForceAccessibilityManager.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Utilities/ForceAccessibilityManager.swift)) để ép Electron/Chromium dựng cây Accessibility.

### 3.4. Hệ thống Dịch thuật Tích hợp (`TranslationService`)
Theo [TranslationService.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Translation/TranslationService.swift) và các provider:
- **Lấy văn bản (3 tầng fallback)**: (1) Đọc `kAXSelectedTextAttribute` từ `AXHelper.getFocusedElement()`; (2) Nếu thất bại (Chrome/Electron/Canvas), lưu tạm clipboard → giả lập `Cmd+C` trực tiếp tới PID cửa sổ đang active (`keyDown.postToPid(pid)`), đợi `200 ms`, đọc chuỗi mới rồi khôi phục clipboard cũ; (3) Đọc toàn bộ `kAXValueAttribute` nếu không có vùng chọn.
- **Thay thế văn bản**: Thử ghi `kAXSelectedTextAttribute`, sau `50 ms` đọc lại để xác minh vì nhiều app Chromium báo `.success` giả; nếu không khớp thì tự động fallback sang dán qua Clipboard (`Cmd+V`). Có hàm `preserveCase` giữ kiểu viết hoa (`ALL CAPS` / `Capitalize` / `lowercase`).
- **3 Nhà cung cấp dịch (không cần API key, xếp thứ tự ưu tiên + fallback tự động)**:
  - [GoogleTranslateProvider.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Translation/GoogleTranslateProvider.swift): `GET https://translate.googleapis.com/translate_a/single?client=gtx...`
  - [TencentTransmartProvider.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Translation/TencentTransmartProvider.swift): `POST https://transmart.qq.com/api/imt`
  - [VolcanoEngineProvider.swift](file:///Volumes/ZMac1TB/Workspace/StudioProjects/zGo/xkey/XKey/Core/Translation/VolcanoEngineProvider.swift): `POST https://translate.volcengine.com/crx/translate/v1/`

---

## 4. Ánh xạ Kiến trúc macOS → Windows & Đánh giá Tính khả thi Chi tiết

| Phân hệ trên XKey (macOS) | Cơ chế / API tương ứng trên Windows | Mức khả thi | Khoảng cách hành vi & Thách thức kỹ thuật |
| :--- | :--- | :--- | :--- |
| **`EventTapManager` (`CGEvent.tapCreate` HID + Session)** | `SetWindowsHookExW(WH_KEYBOARD_LL, ...)` chạy trên thread có message pump (`GetMessage`); kết hợp `GetAsyncKeyState` / `MapVirtualKeyEx` và **ScanCode (`scanCode`, `flags`)** cho QWERTZ/AZERTY. | **Cao** | `WH_KEYBOARD_LL` có timeout toàn cục `LowLevelHooksTimeout` (~300 ms, mặc định Registry Windows; quá hạn Windows âm thầm gỡ hook!). Tuyệt đối không chạy UI Automation/HTTP đồng bộ trong callback hook. |
| **`CharacterInjector` (`CGEventKeyboardSetUnicodeString`)** | `SendInput()` với `INPUT_KEYBOARD` + `KEYEVENTF_UNICODE` (gửi chuỗi UTF-16) và `VK_BACK` (Backspace). Đánh dấu gói tin qua `dwExtraInfo` (giống `kXKeyEventMarker = 0x584B4559`). | **Cao** | **Rào cản UIPI**: Process quyền Standard không gửi được `SendInput` vào cửa sổ quyền Admin (Task Manager, Admin Terminal, Installer) trừ khi app được ký số và chạy với `uiAccess="true"` từ `Program Files` hoặc chạy Elevated Service. Một số app Electron/Game nuốt `KEYEVENTF_UNICODE` nếu quá nhanh → cần pacing/paste fallback. |
| **`XKeyIM` (`IMKit` `setMarkedText` / `insertText`)** | **Windows Text Services Framework (TSF)**: COM In-Proc DLL triển khai `ITfTextInputProcessor`, `ITfThreadMgrEventSink`, `ITfKeyEventSink`, `ITfComposition`, `ITfTextEditSink`. | **Trung bình – Khó** | TSF là chuẩn chính thống của Windows (không nhấp nháy Backspace, gạch chân composition mượt trong Word/Edge/Chrome/WinUI3/Terminal). Nhưng: phải build cả **DLL 64-bit và 32-bit (WoW64)** + **ARM64** nếu muốn gõ trong app x86 cũ, đăng ký CLSID/Category qua `ITfInputProcessorProfileMgr`, rất khó gỡ lỗi với app Win32/Java Swing/custom widget không hỗ trợ TSF đầy đủ. |
| **`AXHelper` & `AppBehaviorDetector` (Bundle ID, Title, Role, DOM)** | `GetForegroundWindow` + `GetWindowThreadProcessId` + `QueryFullProcessImageNameW` (lấy tên `.exe` thay Bundle ID), `GetWindowTextW` (tiêu đề cửa sổ), và **UI Automation (`IUIAutomation`)** (`GetFocusedElement`, `ControlType`, `AutomationId`, `ClassName`, `LegacyIAccessible`). | **Cao** | Giống AX trên macOS, gọi COM `IUIAutomation` có thể block hàng chục ms khi trình duyệt/Electron bận. Bắt buộc đẩy toàn bộ probe UIA sang **worker thread riêng + cache theo `HWND`/focus event** (`SetWinEventHook(EVENT_OBJECT_FOCUS, EVENT_SYSTEM_FOREGROUND)`), không bao giờ gọi trong `WH_KEYBOARD_LL`. |
| **`SecureInputDetector` (`IsSecureEventInputEnabled`)** | Kiểm tra thuộc tính `UIA_IsPasswordPropertyId` trên phần tử UIA đang focus + phát hiện màn hình UAC / Lock screen (Desktop switch `OpenInputDesktop`). | **Trung bình** | Windows **không có** cờ toàn cục tương đương `IsSecureEventInputEnabled()` do app tự bật. Chỉ nhận biết được ô mật khẩu chuẩn thông qua UIA `IsPassword == true` (một số app custom tự vẽ không khai báo thuộc tính này). |
| **`VNEngine` + `TypingBuffer` + `Macro` + `ConvertTool`** | Thư viện lõi độc lập OS (đề xuất **Rust** hoặc **C++20**), đóng gói thành static/shared library cho cả Hook EXE và TSF COM DLL. | **Rất cao** | Tương thích 100%. Cần xử lý lại bảng mã `VK_*` / Hardware ScanCode của Windows thay cho virtual keyCode của macOS Carbon (`HIToolbox`). |
| **`VNEngineSpellCheck` (`Hunspell` + `NSSpellChecker`)** | Nhúng sẵn từ điển tiếng Việt (nén FST/DAWG hoặc `HashSet` từ `vi-DauMoi.dic` / `vi-DauCu.dic`, chỉ ~200 KB) + tùy chọn Windows `ISpellCheckerFactory` (từ Windows 8+). | **Rất cao** | **Không nên** phụ thuộc Windows `ISpellChecker` làm tầng chính vì nhiều máy Windows chưa cài gói ngôn ngữ tiếng Việt (`vi-VN`). Tự nhúng từ điển Việt + 30.000 từ tiếng Anh thông dụng giúp kiểm tra thuần in-memory **< 1 µs**, loại bỏ độ trễ COM/XPC. |
| **`TranslationService` & Overlay UI** | `WinHTTP` / `reqwest`, lấy text qua UIA `TextPattern.GetSelection()` + fallback `Ctrl+C` (`SendInput` + `GetClipboardSequenceNumber()` để kiểm tra app đã chép xong chưa, tránh sleep cứng 200 ms!), cửa sổ nổi `WS_EX_NOACTIVATE \| WS_EX_TOPMOST \| WS_EX_TOOLWINDOW`. | **Cao** | `GetClipboardSequenceNumber()` trên Windows giúp đồng bộ hóa fallback `Ctrl+C` chính xác hơn hẳn `Thread.sleep(0.2)` của macOS. **Rủi ro lớn**: Các endpoint không chính thức (`translate.googleapis.com/translate_a/single`, `transmart.qq.com`, `translate.volcengine.com/crx/...`) có thể đổi schema hoặc chặn IP bất kỳ lúc nào → cần bổ sung cấu hình **BYOK (OpenAI/Gemini/DeepL/Google Cloud API)** hoặc mô hình dịch cục bộ (ONNX/NLLB/local LLM). |
| **`iCloudSyncManager` & `Sparkle`** | Đồng bộ qua file trong **OneDrive / Dropbox / Google Drive** hoặc **GitHub Gist / WebDAV / S3**, giữ nguyên thiết kế CRDT-lite + Tombstone rất tốt của XKey; Auto-update bằng **Velopack**, **WinSparkle** hoặc **MSIX**. | **Cao** | Cần thay thế App Group (`NSUbiquitousKeyValueStore`) bằng file JSON trong `%LOCALAPPDATA%\AppName\` (kèm Named Pipe / Memory-Mapped File để sync cấu hình real-time giữa App UI và TSF DLL). |

---

## 5. Đề xuất Kiến trúc & Lựa chọn Công nghệ (Tech Stack) cho Windows

### 5.1. Kiến trúc Hybrid hai tầng (Phản chiếu mô hình `InputSession` của XKey)

Để vừa ra mắt nhanh như OpenKey/EVKey, vừa đạt độ mượt gốc như TSF IME trên các ứng dụng hiện đại, kiến trúc tối ưu cho Windows nên **giữ nguyên triết lý `InputSession` của XKey**:

```mermaid
flowchart LR
    subgraph Core["Tầng Lõi Độc lập OS (Rust / C++ Static Lib)"]
        IS["InputSession + AppPolicyRuntime"]
        VN["VNEngine (Telex/VNI/Adaptive)"]
        DICT["In-Memory FST Dictionary (VI + EN)"]
        MACRO["Macro & ConvertTool"]
        IS --> VN --> DICT
        IS --> MACRO
    end

    subgraph Transports["Tầng Vận chuyển Windows"]
        HOOK["Transport A: Win32 Hook Daemon (WH_KEYBOARD_LL + SendInput)"]
        TSF["Transport B: TSF COM DLL (ITfTextInputProcessor - Phase 3)"]
    end

    subgraph Host["WinUI 3 / Tauri / WPF Host App"]
        UIA["UIA Context Worker (SetWinEventHook + IUIAutomation)"]
        TRANS["Translation Service + Non-Activating Popup"]
        UI["Settings, Rules, Debug Log, Tray Icon"]
    end

    HOOK <-->|"In-process FFI"| Core
    TSF <-->|"Named Pipe / In-proc FFI"| Core
    UIA -->|"AppPolicy & InjectionMethod Cache"| HOOK
    Host <-->|"Shared Config + IPC"| TSF
```

### 5.2. So sánh 3 Phương án Công nghệ

| Tiêu chí | Phương án 1: **Rust Core + Win32/TSF + Tauri/WebView2 hoặc WinUI 3** *(Khuyến nghị)* | Phương án 2: **C++20 thuần + Win32/WRL (TSF) + WinUI 3 / ImGui** | Phương án 3: **C# (.NET 8/9 NativeAOT + WinUI 3/WPF) + Native C++/Rust Hook & TSF DLL** |
| :--- | :--- | :--- | :--- |
| **Hiệu năng & Độ trễ hook** | Xuất sắc (< 2 µs/keystroke, không GC pause). | Xuất sắc (< 2 µs/keystroke, không GC pause). | Tốt nếu hook viết bằng C++/Rust; C# managed hook dễ bị GC pause làm rớt hook. |
| **Viết TSF COM DLL** | Hỗ trợ tốt qua crate `windows` (`windows-rs` chính chủ Microsoft). | Chuẩn gốc Microsoft (ATL/WRL/WIL), tài liệu mẫu phong phú nhất cho TSF. | .NET không phù hợp viết COM In-Proc DLL nạp vào mọi tiến trình khác nhau (xung đột CLR runtime). |
| **An toàn bộ nhớ & Bảo trì** | Rất cao (tránh UAF/buffer overflow khi nhận dữ liệu từ mọi tiến trình). | Trung bình (dễ lỗi bộ nhớ ở tầng TSF/COM nếu không cẩn thận). | Cao ở tầng UI, trung bình ở tầng native DLL. |
| **Tái sử dụng đa nền tảng** | **Tốt nhất**: Cùng một crate `xkey-core` có thể biên dịch qua `Swift`/`C-ABI` cho macOS, Windows, Linux (`fcitx5`/`ibus`). | Khá (C++ biên dịch chéo được, nhưng quản lý build phức tạp hơn Cargo). | Thấp cho lõi nhập liệu. |
| **Kích thước phân phối** | Nhỏ gọn (~5–10 MB nếu dùng Win32/WebView2 hệ thống). | Rất nhỏ (~2–5 MB). | Lớn hơn (~20–40 MB với WinUI 3 self-contained). |

> [!TIP]
> **Tại sao không dùng Swift on Windows?** Dù Swift đã có toolchain trên Windows, hệ sinh thái Swift/WinRT/COM cho các API cấp thấp như `WH_KEYBOARD_LL`, `IUIAutomation`, và đặc biệt là **COM In-Proc DLL cho TSF** còn thiếu trưởng thành và kéo theo dung lượng runtime lớn khi bị nạp vào tiến trình thứ ba. Do đó, **Rust (hoặc C++20) cho Core + Transport** là lựa chọn kỹ thuật đúng đắn nhất.

---

## 6. Phân tích Rủi ro Đặc thù của Windows & Lộ trình Triển khai

### 6.1. Bốn rào cản sống còn trên Windows
1. **UIPI (User Interface Privilege Isolation) & Quyền Quản trị**: Trên Windows, bộ gõ chạy ở mức *Medium Integrity* sẽ **bị chặn hoàn toàn** khi người dùng gõ trong Task Manager, PowerShell (Admin), hay hộp thoại cài đặt phần mềm. Để giải quyết sạch sẽ mà không bắt người dùng bật hộp thoại UAC mỗi lần khởi động, ứng dụng cần khai báo `uiAccess="true"` trong Application Manifest, cài trong thư mục bảo vệ (`C:\Program Files\...`) và **bắt buộc phải ký số (Code Signing)** bằng chứng chỉ tin cậy (Microsoft Trusted Signing hoặc EV Code Signing).
2. **Cảnh báo Antivirus / Windows Defender SmartScreen**: Hành vi kết hợp `WH_KEYBOARD_LL` (đọc mọi phím bấm toàn hệ thống — giống keylogger) + `SendInput` + đọc clipboard (`Ctrl+C` fallback) rất dễ bị các phần mềm diệt virus gắn cờ heuristic. Giải pháp bắt buộc: Code Signing + gửi mẫu xác minh (Microsoft Security Intelligence submission) + minh bạch mã nguồn mở.
3. **Anti-Cheat trong Game (Riot Vanguard, Easy Anti-Cheat, BattlEye)**: Các game có anti-cheat cấp kernel thường chặn `SendInput` tổng hợp hoặc cảnh báo hook bàn phím. Cần tích hợp danh sách loại trừ tự động (Game/Remote Desktop Passthrough tương tự `RemoteDesktopBundleIds` của XKey) và tự động tạm tắt hook khi phát hiện process toàn màn hình / danh sách game.
4. **Tính bền vững của Dịch thuật miễn phí**: Cả 3 provider dịch hiện tại của XKey đều dùng API web/extension công khai không chính thức. Với một sản phẩm Windows phục vụ lâu dài, nên giữ các provider này ở dạng tùy chọn cộng đồng nhưng thiết kế kiến trúc mở hỗ trợ **BYOK (Google Cloud / DeepL / OpenAI / Gemini API)** và tùy chọn **Local NMT (ONNX / Ollama)** cho người dùng doanh nghiệp cần bảo mật dữ liệu (tránh gửi nội dung gõ/bôi đen ra internet).

### 6.2. Định vị so với hệ sinh thái Windows hiện tại
Trên Windows đã có các bộ gõ phổ biến như **UniKey**, **EVKey**, **OpenKey**, và **Microsoft Vietnamese Telex/VNI**. Điểm tạo ra giá trị khác biệt rõ ràng nếu mang triết lý XKey sang Windows là:
- **Early Literal Guard + Adaptive Telex/VNI + Hệ thống test corpus**: Giảm tối đa cảm giác "gõ tiếng Anh bị biến dạng giữa chừng" mà người dùng EVKey/UniKey hay gặp khi gõ lẫn thuật ngữ kỹ thuật.
- **Window Title & UIA Rules linh hoạt**: Khắc phục có hệ thống các ô nhập liệu khó chịu trên Windows (Electron, Notion, Telegram Desktop, Google Docs, WSL/Windows Terminal, JetBrains IDEs).
- **Dịch thuật tại chỗ + giữ định dạng hoa/thường + UI hiện đại + Đồng bộ cấu hình đa thiết bị**.

### 6.3. Lộ trình Triển khai Đề xuất (3 Giai đoạn)

| Giai đoạn | Mục tiêu & Phạm vi | Thời gian ước tính (1–2 kỹ sư) | Tiêu chí hoàn thành |
| :--- | :--- | :--- | :--- |
| **Phase 1: Core Engine & Hook MVP** | Port `VNEngine`, `TypingBuffer`, `VowelSequenceValidator`, `MacroManager`, `ConvertTool` sang **Rust** kèm port bộ test `8.046` ca `telex_test_suite.csv` + latency gate `< 5 µs`. Xây dựng daemon `WH_KEYBOARD_LL` + `SendInput(KEYEVENTF_UNICODE)` + ScanCode map (QWERTY/QWERTZ/AZERTY) + Tray UI cơ bản. | **4–6 tuần** | Gõ mượt trên Notepad, Chrome, VS Code, Windows Terminal; đạt 100% parity các ca test lõi từ XKey. |
| **Phase 2: Context Intelligence, Dictionary & Translation** | Tích hợp worker `SetWinEventHook` + `IUIAutomation` (bắt `HWND`, Title, `ControlType`, `IsPassword`), bộ từ điển FST tiếng Việt/Anh nhúng sẵn, Window Title Rules, `EmptyCharPrefix` (`U+202F`) / Clipboard Paste fallback, và cụm **Dịch thuật nhanh + Floating Toolbar (`WS_EX_NOACTIVATE`)** với `GetClipboardSequenceNumber()`. | **4–6 tuần** | Hỗ trợ Smart Switch, xử lý tốt Chrome Address Bar / Google Docs / Notion / Terminal, dịch tức thì không cướp focus. |
| **Phase 3: TSF Native IME, Signing & Sync** | Triển khai **TSF COM DLL** (x64/ARM64/x86) dùng chung lõi Rust để hỗ trợ composition mượt không nháy trên Office/UWP/WinUI3, đăng ký **Code Signing (`uiAccess="true"`)** cho phép gõ trong app Admin, Auto-update (Velopack) và đồng bộ CRDT-lite (File/OneDrive/Gist). | **6–8 tuần** | Hỗ trợ đầy đủ cả chế độ Hook lẫn TSF, gõ được trong Task Manager / Admin PowerShell, vượt qua SmartScreen sạch. |
