# Bài học Xương máu — zGo (`zgo`)

> Tự động đồng bộ về `$HOME/.zapp-brain/05-Apps-Knowledge/zgo/zgo-LESSONS.md` qua `bash scripts/sync_to_brain.sh`.
> Gắn nhãn `[GLOBAL:security|uiux|audio|git]` cho các bài học dùng chung toàn hệ sinh thái **zApp**.

1. **Con trỏ treo từ `Vec<u16>` rỗng trong Win32 `DrawTextW` (`0xC0000005` / `0xC000041D`) [GLOBAL:security]:**
   - Trong Rust, `.as_ptr()` của `Vec<u16>` rỗng trả về địa chỉ căn chỉnh khác null (`0x2`), khiến `user32.dll!DrawTextW` đọc bộ nhớ rác và sập ngay `WM_PAINT` đầu tiên.
   - Quy tắc: Mọi hàm vẽ GDI (`DrawTextW`, `GetTextExtentPoint32W`) phải đi qua wrapper `draw_text_safe` bỏ qua khi chuỗi rỗng hoặc cửa sổ ẩn.

2. **Chặn chuột `WH_MOUSE_LL` gây giật lag hệ thống khi khởi động [GLOBAL:uiux]:**
   - `WH_MOUSE_LL` chặn đồng bộ mọi `WM_MOUSEMOVE` (125–1000+ Hz); khi luồng hook tranh chấp CPU lúc mới mở app sẽ làm chuột giật cà giật.
   - Quy tắc: Không cài `WH_MOUSE_LL`; dùng Raw Input bất đồng bộ (`RegisterRawInputDevices` + `RIDEV_INPUTSINK` + `WM_INPUT` chỉ lọc sự kiện click chuột) và gọi `DefWindowProcW` đúng chuẩn.

3. **Edge WebView2 kẹt màn hình trắng khi ẩn cả cửa sổ con `WRY_WEBVIEW` [GLOBAL:uiux]:**
   - Gọi `with_visible(false)` đồng thời trên cả `tao::Window` và child WebView2 khiến Chromium trì hoãn compositor, dẫn đến cửa sổ trắng trơn sau khi hiện.
   - Quy tắc: Giữ child WebView2 `with_visible(true)` bên trong parent HWND ẩn, chủ động đồng bộ `WM_SIZE` / bounds sau `ShowWindow` (`InvalidateRect` + `UpdateWindow`), và retry `load_html` một lần nếu fallback timer bắn trước `PageLoaded`.

4. **Win32 `OpenClipboard(HWND(null))` làm lỗi `SetClipboardData` & AutoCAD `vi?t` [GLOBAL:uiux]:**
   - Theo MSDN, `EmptyClipboard()` sau `OpenClipboard(NULL)` đặt owner là `NULL` và có thể khiến `SetClipboardData` thất bại, làm fallback `KEYEVENTF_UNICODE` biến ký tự ngoài Windows-1252 (`ệ`) thành `?` trong AutoCAD Enhanced Attribute Editor.
   - Quy tắc: Luôn truyền HWND thật của tiến trình (`tray_hwnd`) cho `OpenClipboard`, ưu tiên `SendMessageTimeoutW(WM_PASTE)` đồng bộ cho control Unicode `Edit`/`RichEdit`, và fallback `Ctrl+V` kèm scan code `MapVirtualKeyW`.

5. **GitHub Releases OTA: redirect CDN mới, lọc asset tương thích & PowerShell BOM [GLOBAL:git]:**
   - GitHub hiện chuyển hướng tải asset sang `release-assets.githubusercontent.com` (và `github-releases.githubusercontent.com`). Dùng `/releases/latest` dễ mắc kẹt ở tag thế hệ cũ thiếu asset mới.
   - Quy tắc: Đưa đủ CDN host của GitHub vào allowlist HTTPS, truy vấn `/releases?per_page=15` lọc bỏ `draft`/`prerelease`/release thiếu `preferred_asset`, tăng `MAX_BINARY_BYTES` lên 96 MB, và ghi script PowerShell 5.1 bằng **UTF-8 BOM + CRLF** để giữ nguyên đường dẫn Unicode.

6. **Single-instance takeover bị rò rỉ mutex handle & thiếu ACK ping [GLOBAL:security]:**
   - Khi tiến trình mới thấy `ERROR_ALREADY_EXISTS` từ `CreateMutexW`, phải đóng ngay handle trùng trước khi kết thúc tiến trình cũ, nếu không chính tiến trình mới sẽ giữ named mutex sống mãi.
   - Quy tắc: Kết hợp `WM_APP_PING` trả ACK đặc trưng (`ZGO_PING_ACK`) để phân biệt bản cũ/bản treo/bản khác đường dẫn và tự takeover sạch sẽ.

7. **macOS ad-hoc signing làm mất hiệu lực quyền Accessibility khi nâng cấp [GLOBAL:uiux]:**
   - Khi đóng gói lại bằng `codesign --sign -`, `cdhash` thay đổi khiến macOS `tccd` từ chối `kTCCServiceAccessibility` (`Failed to match existing code requirement`, `authValue=0`) dù công tắc trong System Settings vẫn hiển thị **ON**.
   - Quy tắc: Tự động chọn chứng chỉ cục bộ cố định (`zGo Local Code Sign` / `ZGO_CODESIGN_IDENTITY`) trong `scripts/build-macos.sh` nếu có, tự động gọi lại `installEventTap()` khi chuyển app và `AXIsProcessTrusted() == true`, và reset entry cũ bằng `tccutil reset Accessibility dev.zgo.ime` nếu dùng ad-hoc.

8. **macOS 27.3 tách Accessibility khỏi `System & App Protection Override` [GLOBAL:uiux]:**
   - Trên macOS 27.3+, mục **Privacy & Security → Accessibility** chỉ dành cho công cụ trợ năng có entitlement riêng của Apple (không còn nút `+` thêm bộ gõ). Ứng dụng IME/phím tắt bên thứ ba phải thêm vào **Privacy & Security → System & App Protection Override** và chọn **Bypass System Protections**, đồng thời bật **Input Monitoring**.
   - Quy tắc: Luôn mở bảng hướng dẫn cấp quyền trực quan (`permissions.html`) tự động khi thiếu `AXIsProcessTrusted()`, kèm polling 1s, nút **Hiện zGo trong Finder** để kéo-thả nhanh và mở đúng nhánh Settings theo phiên bản OS. **KHÔNG** chặn cứng `CGEvent.tapCreate` bằng `guard CGPreflightListenEventAccess()` vì `System & App Protection Override` (global) đã đủ tạo tap; chỉ hiển thị Input Monitoring như khuyến nghị/fallback nếu `CGEvent.tapCreate` thất bại.

9. **Bộ gõ phải biết mình đang ở ô nào trước khi học hoặc gợi ý [GLOBAL:security]:**
   - Học theo dòng gõ mà không biết loại ô sẽ lưu mật khẩu, mã OTP và nội dung chuyển khoản vào tệp thói quen; lọc theo hình dạng chuỗi không đủ vì mật khẩu có thể trông như từ thường.
   - Quy tắc: Mặc định khi chưa rõ ô là gõ được nhưng không học. Khi focus vừa đổi, giữ chế độ bảo vệ của ô mật khẩu cho tới khi biết chắc ô mới. Gắn số thế hệ cho mỗi lần dò để kết quả về muộn không áp nhầm ô.

10. **Không giữ khóa khi chờ mạng [GLOBAL:uiux]:**
    - `translate` giữ mutex của engine suốt cuộc gọi HTTP khiến luồng giao diện, rồi cả hook bàn phím, đứng chờ theo.
    - Quy tắc: Khóa để lập kế hoạch, nhả ra khi gửi, khóa lại để ghi kết quả. Trong hook, kiểm cả các hàm được gọi gián tiếp: `grep .lock()` ở tệp hook không thấy khóa nằm trong hàm trợ giúp.

11. **Kênh giữ trong `static` không bao giờ tự đóng [GLOBAL:uiux]:**
    - `static OnceLock<Arc<Shared>>` giữ `Sender` suốt đời tiến trình, nên `recv()` ở luồng nền không nhận được `Disconnected` và `join()` lúc thoát có thể chờ mãi.
    - Quy tắc: Luồng nền nào được `join()` khi thoát phải có thông điệp kết thúc rõ ràng, và ghi nốt dữ liệu trước khi dừng.

12. **Sự kiện phím tổng hợp trên macOS phải giữ thứ tự với phím thật [GLOBAL:uiux]:**
    - `CGEvent.post(tap: .cghidEventTap)` đưa sự kiện vào cuối hàng đợi hệ thống, có thể đứng sau phím người dùng vừa gõ tiếp và làm đảo chữ.
    - Quy tắc: Trong callback của tap, dùng `tapPostEvent(proxy)`; chỉ dùng `post(tap:)` khi thay chữ từ ngoài callback.

13. **Hai bản mô tả cấu hình sẽ lệch nhau [GLOBAL:uiux]:**
    - Swift tự giải mã `config.json` bằng struct riêng rồi ghi lại, làm mất mọi trường chỉ lõi Rust biết.
    - Quy tắc: Một nơi sở hữu lược đồ. Vỏ chỉ gửi bản vá và giữ nguyên tài liệu JSON do lõi trả về.
14. **Giữ quyền macOS qua các bản cập nhật bằng một chứng chỉ tự ký cố định [GLOBAL:security]:**
    - TCC lưu quyền theo điều kiện chữ ký (designated requirement). Ad-hoc cho ra `cdhash`, đổi theo từng bản build, nên mọi quyền, kể cả quyền thư mục, bị hỏi lại.
    - Quy tắc: Ký mọi bản phát hành bằng cùng một chứng chỉ; điều kiện khi đó là `identifier + certificate leaf` và không đổi. Không cần chứng chỉ trả phí hay đặt tin cậy. Đừng tìm chứng chỉ bằng `find-identity -v` vì lệnh này bỏ qua chứng chỉ tự ký. Khóa riêng để ngoài repo và phải sao lưu.

15. **SHA-256 đặt cạnh gói tải về không chứng minh nguồn gốc [GLOBAL:security]:**
    - Tệp tổng kiểm nằm cùng bản phát hành với gói, ai thay được gói thì thay được cả tổng kiểm.
    - Quy tắc: Trình cập nhật phải so chữ ký gói mới với điều kiện chữ ký của bản đang chạy trước khi thay thế.

16. **Đừng dàn chữ trong hàm vẽ được gọi lại nhiều lần của thanh menu [GLOBAL:uiux]:**
    - Khối vẽ của `NSImage` chạy lại mỗi lần thanh menu vẽ; một ngoại lệ từ CoreText ở đó kết thúc cả ứng dụng.
    - Quy tắc: Biểu tượng cố định thì vẽ bằng nét, tạo một lần rồi dùng lại.
17. **Chữ chèn không được mượn mã phím của một chữ cái [GLOBAL:uiux]:**
    - Mã phím 0 trên macOS là phím `A`. Khi người dùng chưa nhả `A`, chữ chèn có thể bị coi là phím lặp và ứng dụng bỏ qua, nên mất chữ ở `quả`, `và`, `sửa`.
    - Quy tắc: Dùng mã phím không có trên bàn phím thường (`0x0A`), nguồn `privateState`, tự tắt cờ lặp, và mỗi ký tự một sự kiện phím (nhiều ký tự trong một phím bị trình duyệt báo là `keyCode 229`).

18. **Phím giả lập không thay được tay người khi kiểm bộ gõ [GLOBAL:uiux]:**
    - Sự kiện tạo bằng `CGEvent.post` không đổi trạng thái phần cứng, nên hàng trăm lượt thử tự động vẫn đạt trong khi người dùng gõ là hỏng.
    - Quy tắc: Có công cụ ghi song song phím bấm thật và chuỗi bộ gõ gửi ra, và cho người dùng gõ thử trước khi phát hành.

19. **Tự sửa chữ phải đo trên từ không phải tiếng Việt trước khi bật [GLOBAL:uiux]:**
    - Quy tắc "đổi chỗ hai phím bất kỳ" không sửa sai từ Việt nào nhưng lại đổi `tmux`, `cron`, `href`.
    - Quy tắc: Đo trên danh sách tên lệnh, định danh trong mã nguồn và từ điển tiếng Anh, bỏ qua các từ đã có trong danh sách loại trừ. Thà để nguyên còn hơn sửa nhầm.

20. **Trình duyệt có thể im lặng về trang đang mở; không biết thì phải thận trọng [GLOBAL:security]:**
    - Chrome trên macOS chỉ dựng cây trợ năng sau khi có ứng dụng đọc `AXRole` của nó. Bộ nhận diện trang ngân hàng vì vậy không chạy mà không báo lỗi gì.
    - Quy tắc: Không đọc được ô nhập trong trình duyệt thì coi như có thể nhạy cảm: không học, không gợi ý. Kiểm bằng cả trang thường và trang nhạy cảm với cùng thao tác, vì "không thấy gợi ý" một mình không chứng minh được gì.

21. **Ghost Inline overlap, cắt cụt chữ & trôi hệ thống thiết kế giữa các cửa sổ web [GLOBAL:uiux]:**
    - Trên macOS, `AXBoundsForRange` với con trỏ rỗng có thể trả tọa độ X trễ sau ký tự vừa gõ, còn `maxSuffixWidth = 220` và thiếu bù cell-inset khiến `NSTextField` cắt `...` sớm; trên Windows, `measure_overlay_size` tính padding lệch với `paint_overlay` và kẹp cạnh phải màn hình bằng cách đẩy ngược sang trái đè lên chữ đang viết.
    - Quy tắc: Đối chiếu thêm glyph trước (`cfRange.location - 1`) khi `length == 0`, không bao giờ kéo overlay ngược sang trái khi tràn phải (chuyển lên/xuống dòng kề bên), dùng chung một `OverlayMetrics` giữa hàm đo và hàm vẽ, giữ nền mờ trong suốt và keycap `Tab` nhỏ dịu. Toàn bộ cửa sổ HTML phải khóa chung token bán kính/chuyển động từ `DESIGN.md` và quét tự động chuỗi bên thứ ba trong unit test.

22. **Liquid Glass trên nền WebView gốc & đồng bộ phím tắt Global/Local (`v0.0.17`) [GLOBAL:uiux]:**
    - Muốn kính mờ thực sự trên macOS không bị bết màu đục giả lập, cần bọc `WKWebView` trong `NSVisualEffectView(blendingMode: .behindWindow, material: .hudWindow)` rồi bật `isOpaque = false`, `drawsBackground = false`, và class `html.is-native-liquid[data-style="liquid"]` đặt `background: transparent`; đồng thời luôn giữ fallback đặc khi `prefers-reduced-transparency: reduce`.
    - Mọi phím tắt mới thêm vào `config.rs` (`compact_hotkey`, `convert_hotkey`, `rescue_hotkey`) phải gỡ khỏi danh sách khóa chỉ-UI ở host (`normalize_ui_patch` / `uiOnlyKeys`), mã hóa atomic dùng chung cho hook, và gắn nhãn `Global`/`Local` trực tiếp trên UI để người dùng không nhầm phạm vi hoạt động.

23. **Liquid Glass quang học thật, Smart Case `Shift+A` không mất chữ & chuyển cửa sổ giữ ấm (`v0.0.18`) [GLOBAL:uiux]:**
    - Chỉ đặt `background: transparent` trên `WKWebView` sẽ làm giao diện trông như hộp trong suốt phẳng. Cần lớp nền khúc xạ tinted (`--glass-veil`), caustic gradient, `blur(28px) saturate(210%)`, viền specular/bevel, vệt cong `::before`, bo góc hữu cơ, ánh sáng theo con trỏ `--lx`/`--ly` và fallback đặc cho `prefers-reduced-transparency: reduce`.
    - Khi dùng `Shift+A` làm phím tắt xoay vòng chữ Hoa/Thường trên vùng chọn, không được chặn cứng phím `A` khi không có vùng chọn: kết hợp heuristic chọn chuột/phím lock-free với kiểm tra AX nhanh (`0.035s`), và nếu fallback copy phát hiện không có chữ thì luôn tiêm lại ký tự `'A'`. Ở bộ lọc viết tắt, với câu chữ pha trộn (mixed-case), Rule E nên kiểm tra `!has_accent_vowel` thay vì `!is_valid_vn_syllable` để giữ nguyên `RAM`, `IT`, `LED` khi người dùng chủ ý viết HOA.
    - Đóng hẳn `WKWebView` khi chuyển Mini ↔ Cài đặt sâu gây giật trắng. Giữ cửa sổ ấm bằng `orderOut(nil)` + `alphaValue` fade `0.12s/0.16s` căn theo tâm cửa sổ trước trên macOS, và dùng 1 lời gọi `SetWindowPos` nguyên tử trên Windows.

24. **`tao 0.35` trên Windows làm phình to cửa sổ Mini khi chuyển từ Chuyên sâu về (`v0.0.19`) [GLOBAL:uiux]:**
    - Trong `tao`, `set_resizable(false)` chạy bất đồng bộ qua `execute_in_thread`, còn `set_min_inner_size` tự kẹp kích thước vào `inner_size()` cũ (860×600). Khi chuyển từ Chuyên sâu về Mini mà thiếu `set_max_inner_size(Some((380,444)))` + `AdjustWindowRectExForDpi` theo style đích + `SWP_FRAMECHANGED`, cửa sổ Mini giữ nguyên khung 860×600.
    - Quy tắc: Khi chuyển về cửa sổ cố định: bỏ maximized, đặt lần lượt `set_min_inner_size` → `set_max_inner_size` → `set_inner_size` → `set_resizable(false)`, dùng `AdjustWindowRectExForDpi` tính đúng khung đích kèm `SWP_FRAMECHANGED`, và kiểm chứng lại `GetClientRect` ở `PageLoaded`/`ready`. Khi chuyển sang cửa sổ mở rộng, **luôn** gọi `set_max_inner_size(None)` trước.

25. **Gõ tiếng Việt qua điều khiển từ xa (SkyPC, UltraViewer, RustDesk) & bẫy VIQR / `TIS*` (`v0.0.19`) [GLOBAL:uiux]:**
    - Máy khách (local) phải loại trừ tự động client remote desktop (wildcard `ultraviewer*`, `skypc*`, `com.skypc*`, …) để phím thô đi thẳng sang máy đích. Trên máy đích Windows, phải cho phép `LLKHF_INJECTED` (trừ `VK_PACKET == 0xE7`) khi `dwExtraInfo != ZGO_INJECTED_TAG` và đảm bảo 100% lệnh `SendInput` của zGo gắn `ZGO_INJECTED_TAG`. Trên macOS, nhiều client gửi sự kiện với `keyboardGetUnicodeString` rỗng — dùng bảng ánh xạ ANSI tĩnh (tuyệt đối **không** gọi `TISCopyCurrentKeyboardLayoutInputSource` trên luồng event tap vì crash main-thread assert!).
    - Với tính năng tự động cách sau dấu câu (`.`, `,`, `;`, `:`, `!`, `?`), phải bỏ qua khi đang ở chế độ **VIQR** vì `.`/`?`/`'` là phím bỏ dấu.

26. **Win32 `WM_LBUTTONUP` / `WM_LBUTTONDBLCLK` trên icon khay khi đổi nhanh EN/VI (`v0.0.19`) [GLOBAL:uiux]:**
    - Nhấn đúp phát chuỗi `WM_LBUTTONUP` → `WM_LBUTTONDBLCLK` → `WM_LBUTTONUP`. Nếu click đơn đổi EN/VI ngay, phải lưu mốc thời gian để `WM_LBUTTONDBLCLK` hoàn tác lần đổi đầu và bật cờ `SUPPRESS_NEXT_LBUTTONUP` bỏ qua `WM_LBUTTONUP` đuôi.

27. **Smart Case `Shift+A` lặp nhanh & mục tiêu từ/câu khi đang gõ (`v0.0.20`) [GLOBAL:uiux]:**
    - Khi người dùng giữ `Shift` và nhấn `A` liên tục trên vùng chọn, nếu không tái bôi đen (`Shift+Left` / `AXSelectedTextRange`) hoặc không giữ cờ `CYCLE_ARMED` ở luồng hook, lần nhấn thứ 2 bị chờ 220 ms `Ctrl+C`/`Cmd+C` thất bại rồi mới dùng fallback. Đồng thời, trên macOS cần truyền cờ `isRepeat` từ tap thread sang luồng nền để tránh dùng nhầm cache cũ khi người dùng đổi vùng chọn trong 12 giây.
    - Với chế độ đang gõ (không bôi đen), tách hàm thuần `find_smart_case_range(before_cursor)` trong lõi: cuối từ → đổi từ đó; ngay sau khoảng trắng → đổi **chỉ câu hiện tại** (bỏ qua `.` trong số thập phân/phiên bản); ngay sau `. `/`! `/`? ` hoặc đầu dòng → nhường phím `A` nguyên bản để viết hoa đầu câu mới.

28. **Bàn phím tùy chỉnh ghi tự do & kiểm tra trùng phím toàn cục (`v0.0.20`) [GLOBAL:uiux]:**
    - Khóa danh sách preset cứng (`*_HOTKEY_PRESETS`) trong `sanitize_hotkey` khiến người dùng không thể tự ghi tổ hợp phím riêng. Cần chuyển sang chuẩn hóa động `normalize_hotkey_slug` theo thứ tự `ctrl → alt → shift → <key>` (giữ nguyên toàn bộ slug cũ như `alt_shift_space`, `ctrl_shift_d`), parser động trên cả Win32 và macOS, cộng thêm kiểm tra xung đột trên toàn bộ 14 phím tắt toàn cục trước khi lưu.

29. **Win32 `SendInput`: quên `KEYEVENTF_EXTENDEDKEY` cho `VK_LEFT`, quên nhả `Shift` trước `ReplaceCursor`, và hoàn trả Clipboard quá sớm (`v0.0.21`) [GLOBAL:uiux]:**
    - Khi gửi `VK_LEFT` để tái bôi đen sau Smart Case trên trình duyệt, thiếu cờ `KEYEVENTF_EXTENDEDKEY` khiến Chromium/Electron hiểu nhầm thành phím NumPad 4 và không tái bôi đen; ngoài ra khi phím tắt mặc định đổi sang `Ctrl+Shift+A`, phải nhả cả `Ctrl` và `Alt` trước `Shift+Left` để không chọn theo từ (`Ctrl+Shift+Left`).
    - Trong `SendJob::ReplaceCursor` (đóng mở ngoặc tự động), người dùng vẫn đang giữ vật lý phím `Shift` khi gõ `(`, `"`, `{` — chỉ nhả `Ctrl` mà không nhả `Shift` làm `VK_LEFT` biến thành `Shift+Left` và **bôi đen ngoặc đóng** khiến ký tự tiếp theo ghi đè mất ngoặc đóng.
    - Khôi phục Clipboard gốc sau `Ctrl+V`/`Cmd+V` chỉ sau 55–75 ms là quá ngắn với Excel/Google Sheets, làm app dán nhầm nội dung cũ trong Clipboard. Phải nâng độ trễ hoàn trả lên `350 ms` kèm bộ đếm thế hệ (`RESTORE_GEN` / `clipboardRestoreGen`) để chuỗi nhấn lặp không bao giờ hoàn trả sớm.

30. **Fallback kiểm tra OTA khi GitHub REST API chạm rate limit HTTP 403/429 (`v0.0.21`) [GLOBAL:uiux]:**
    - Giới hạn 60 lượt/giờ không đăng nhập trên `api.github.com` dễ làm kiểm tra OTA báo lỗi HTTP 403 trên mạng dùng chung. Khi gặp `403`/`429`, chuyển sang `HEAD https://github.com/<repo>/releases/latest` (0 quota REST API) để đọc tag từ URL chuyển hướng `/releases/tag/<tag>`, kiểm tra `SHA256SUMS.txt` có đúng asset của nền tảng, rồi vẫn đi qua cùng bộ kiểm tra SemVer + allowlist HTTPS + SHA-256 (+ chữ ký cố định trên macOS).

31. **Win32 `WM_SETCURSOR` / `hCursor` cho cửa sổ nổi & không khóa tính năng đang gõ theo slug mặc định (`v0.0.22`) [GLOBAL:uiux]:**
    - Cửa sổ Win32 popup (`WNDCLASSW`) bỏ trống `hCursor` và không xử lý `WM_SETCURSOR` khiến Windows giữ nguyên con trỏ bận/xoay vòng khi rê chuột vào bong bóng dịch nhanh; phải gán `hCursor: IDC_ARROW` và trả `LRESULT(1)` trong `WM_SETCURSOR` (`IDC_HAND` trên nút, `IDC_ARROW` vùng còn lại).
    - Tuyệt đối không gắn cứng nhánh tính năng (như Smart Case từ/câu đang gõ) vào đúng slug phím tắt mặc định (`is_shift_a`); khi đổi mặc định sang `ctrl_shift_a`, nhánh cũ sẽ bị tắt âm thầm. Đồng thời phải tạm nhả `Ctrl`/`Shift`/`Alt` trước `VK_BACK` để không biến thành `Ctrl+Backspace` xóa nguyên từ, và dùng `minimal_char_diff` để thay mượt giữ con trỏ cuối câu.

32. **Win32 overlay chữ trong suốt không viền ClearType (`UpdateLayeredWindow`) (`v0.0.23`) [GLOBAL:uiux]:**
    - Dùng `SetLayeredWindowAttributes` + `FillRect` + `CLEARTYPE_QUALITY` trên cửa sổ gợi ý nổi luôn để lại hình chữ nhật nền hoặc viền màu tím/xanh quanh chữ khi bỏ nền.
    - Quy tắc: Dựng chữ vào DIBSection mask xám với `ANTIALIASED_QUALITY` (quality `4`), gọi `GdiFlush()` trước khi đọc pixel, nhân alpha premultiplied (`(c * a + 127) / 255`) và cập nhật nguyên tử qua `UpdateLayeredWindow(..., ULW_ALPHA)`. **Tuyệt đối không** trộn `SetLayeredWindowAttributes` hay `SetWindowRgn` trên cùng một HWND.

33. **Không gọi `typing.rebuild(...)` giữa chừng cho nhánh bỏ dấu tự do (`v0.0.23`) [GLOBAL:uiux]:**
    - Khi áp dụng bỏ dấu tự do cho từ không chuẩn (ví dụ `Atus -> Atú`), nếu ghi đè bộ đệm của `ngosen-bamboo` bằng `rebuild()`, các tiền tố tiếng Anh tạm trùng phím dấu (`wor` trong `world`, `is` trong `issue`) sẽ mất phím gốc và làm tụt độ chính xác corpus từ `98.9%` xuống `73.4%`.
    - Quy tắc: Giữ nguyên bộ đệm gốc của engine để gõ tiếp tự hoàn nguyên; chỉ xử lý `Backspace` pop ký tự hiển thị khi `last_vn_override_applied == true`. Kiểm tra nhanh byte ASCII (`2..=7`, `last_b` là phím dấu) trước khi tra từ điển nhị phân 88k từ để giữ độ trễ `~5 µs/key`.

34. **Loại bỏ hiệu ứng quét highlight khi xoay Smart Case (`v0.0.23`) [GLOBAL:uiux]:**
    - Việc tái bôi đen bằng `Shift+Left` sau mỗi lần `Ctrl+Shift+A` gây hiệu ứng quét chữ giật mắt trên cả Windows và macOS.
    - Quy tắc: Với văn bản đơn dòng `<= 120` ký tự, dán lần đầu im lặng không bôi đen lại; những lần xoay tiếp theo thay tại chỗ qua `minimal_char_diff` (hoặc thay trực tiếp vùng `AXSelectedTextRange` rồi thu con trỏ về cuối trên macOS).

35. **Tách riêng `Windows.Data.Pdf` (chỉ rasterize) với `pdf_oxide` (trích chữ Unicode) & ghi nhận tăng dung lượng pure-Rust (`v0.0.24`):**
    - `Windows.Data.Pdf` không có API đọc text layer; phải dùng `pdf_oxide` (`default-features = false`, `PdfDocument::from_bytes`) để lấy chữ tiếng Việt Unicode + bbox + ảnh nhúng trong thuần Rust (0 C `-sys`), còn `Data_Pdf` trên Windows / `PDFKit` trên macOS lo rasterize.
    - Chia sẻ `pub use image;` từ `zgo-ocr` để host Windows không phải lặp dep `image`. Lưu ý: bộ pure-Rust PDF/ảnh/Excel (`pdf_oxide`, `lopdf`, `image`, `rust_xlsxwriter`, `rustfft`) làm `zgo-x64.exe` tăng lên `37.99 MiB` (`zgo-arm64.exe` `32.00 MiB`) nhưng vẫn giữ `0` DLL động (`vcruntime140.dll=False`).

36. **Bảo mật AI Extraction & CLI Agent Subprocess Bridge (`v0.0.24`) [GLOBAL:security]:**
    - Tuyệt đối không đọc/cào OAuth token từ `~/.claude`, `~/.gemini`, `~/.codex`, `~/.config/opencode` và cấm cờ `--yolo`/`--dangerously-skip-permissions`.
    - Mọi lời gọi CLI agent (`claude -p`, `gemini -p`, `codex exec`, `opencode run`) phải đi qua `argv` trực tiếp (không shell), cô lập trong thư mục stage tạm có `Drop` guard xóa sạch, và chặn cứng ở lõi Rust khi `PrivacyMode::LocalOnly` bật.

37. **Lỗi CSS `[hidden]` bị ghi đè bởi `display: flex`, khác biệt origin custom protocol, và SVG token động (`v0.0.24`) [GLOBAL:uiux]:**
    - `.stage-empty { display: flex; }` ghi đè thuộc tính user-agent `[hidden] { display: none; }` khiến màn hình rỗng đè thẳng lên trang tài liệu đang mở. Luôn khai báo `.foo[hidden] { display: none; }` tường minh cho mọi container `flex`/`grid`.
    - Custom protocol `zgo-local` có URL khác nhau trên WebView2 (`http://zgo-local.localhost/preview/<token>`) và WKWebView (`zgo-local://preview/<token>`), nên host phải dựng và truyền đủ `preview_url` trong JSON thay vì hardcode `http://` trong HTML.
    - Mọi nét vẽ SVG overlay tạo bằng JS phải đọc CSS variable sống (`getComputedStyle(document.documentElement).getPropertyValue("--accent")`) và re-render khi đổi `snapshot` theme để Dark Mode tự chuyển sang `#45B59B`/`#E5B454`.
    - `clippy::not_unsafe_ptr_arg_deref` trên Rust 1.100 bắt buộc mọi `pub extern "C" fn` nhận con trỏ thô phải gắn `pub unsafe extern "C" fn` + `// SAFETY:`.

38. **Thanh địa chỉ trình duyệt: gợi ý đang bôi đen nuốt mất Backspace đầu tiên (`v0.0.25`) [GLOBAL:uiux]:**
    - Gợi ý tự điền nằm trong vùng chọn sau con trỏ, nên Backspace đầu tiên chỉ xóa gợi ý và chừa lại một chữ (`hhoà`, `pphân`). Nhánh `Shift+Left` từng viết cho trình duyệt không bao giờ chạy vì `pace_ms > 0` được xét trước.
    - Quy tắc: trong thanh địa chỉ, gõ một ký tự đệm (`U+202F`) rồi gửi thêm một Backspace, tất cả trong cùng một `SendInput`. Khi có nhiều nhánh gửi phím, kiểm tra thứ tự điều kiện để không có nhánh chết.

39. **Mọi đường `return` trong bộ bắt phím phải tôn trọng hàng đợi (`v0.0.25`):**
    - Khi `session.try_lock()` thất bại, phím từng đi thẳng ra ứng dụng và vượt lên trước chữ đang chờ gửi. Phím bỏ qua xử lý vẫn phải xếp sau `pending_jobs`.

40. **Tự chuyển ngôn ngữ theo thay đổi, không theo trạng thái (`v0.0.25`) [GLOBAL:uiux]:**
    - Áp lại ngôn ngữ ở mỗi nhịp 180 ms làm phím tắt của người dùng vô tác dụng. Chỉ chuyển khi ngữ cảnh đổi, và ô nhập chữ đang chọn được ưu tiên hơn tên lệnh.

41. **Ghi phím để chẩn đoán phải tách khỏi bản phát hành (`v0.0.25`) [GLOBAL:security]:**
    - Mã ghi phím nằm sau cargo feature `trace`, thư mục build riêng, mặc định tắt, có dấu hiệu rõ khi đang ghi và tự tắt. Địa chỉ nhận chỉ truyền lúc build, không đưa vào kho mã công khai.

42. **Thông điệp gửi thẳng vượt lên trước phím đang chờ (`v0.0.26`) [GLOBAL:uiux]:**
    - `WM_PASTE` qua `SendMessage` được xử lý trước các Backspace vừa gửi bằng `SendInput`, nên `phair` ra `phaả`. Hai lệnh `Ctrl+V` liên tiếp dùng chung clipboard nên lần ghi sau đè lần trước (`mô` ra `mỗỗi`).
    - Quy tắc: không trộn hai đường gửi trong một lần thay chữ. Ô `Edit`/`RichEdit` thay trực tiếp bằng `EM_SETSEL` + `EM_REPLACESEL`, chỉ sau khi đọc thấy đúng phần chữ sắp thay; khung WPF dùng phím Unicode; chỉ vùng vẽ còn dùng clipboard, với Backspace và `Ctrl+V` chung một `SendInput`.

43. **Nghỉ giữa xóa và gõ lại làm chữ chớp (`v0.0.26`) [GLOBAL:uiux]:**
    - Trong trình duyệt, khoảng nghỉ 1 ms giữa Backspace và chữ mới kéo dài thực tế 3–7 ms, đủ để trang vẽ trạng thái đã mất chữ. Gửi cả hai trong một `SendInput`.

44. **Lớp `Edit` chưa chắc là ô nhập chữ (`v0.0.26`):**
    - Ô lệnh cạnh con trỏ của AutoCAD (`CAcDynInputWndControl`) cũng là `Edit` nhưng nhận lệnh. Khi sửa chữ trên bản vẽ, tiêu điểm vẫn ở vùng vẽ; dấu hiệu là cửa sổ "Text Formatting" đang hiện, không phải đang được chọn.

45. **Clipboard dùng chung không chịu được gõ nhanh (`v0.0.27`) [GLOBAL:uiux]:**
    - Ứng dụng chỉ đọc clipboard khi xử lý tới `Ctrl+V`. Gõ nhanh thì lần ghi sau đè lần trước, nên trình sửa chữ trên bản vẽ AutoCAD sai khi gõ nhanh và đúng khi gõ chậm. Ưu tiên phím Unicode theo thứ tự hàng đợi nếu cửa sổ nhận UTF-16 (`IsWindowUnicode`).

46. **Danh sách từ tiếng Anh lẫn mục rác (`v0.0.27`):**
    - `terr` có trong cả danh sách nhúng của zGo và danh sách riêng của lõi, nên `ter` bị tự sửa lại thành `terr`. Bỏ mục trong danh sách của zGo chưa đủ, phiên gõ còn phải tự giữ dạng đã hoàn tác dấu (`is_undone_tone`).

47. **Chờ cố định không thay được xác nhận từ ô nhập (`v0.0.28`) [GLOBAL:uiux]:**
    - Chờ 28 ms sau `Ctrl+V` là đoán: AutoCAD chậm hơn thì lần dán trước đọc nội dung của lần sau (`tốốc`). Theo dõi vị trí con trỏ sau từng bước, có giới hạn thời gian, rồi mới ghi clipboard tiếp.
    - Log chỉ ghi phím đã gửi, không chứng minh ô đã nhận đúng. Muốn kết luận "không sai chữ" phải đọc lại nội dung ô.

48. **Bật tay để bù cho nhận diện thiếu sẽ rò sang ô khác (`v0.0.28`) [GLOBAL:uiux]:**
    - Khung trợ lý không được nhận là ô nhập chữ nên người dùng tự bật tiếng Việt; khi sang ô lệnh, ngữ cảnh không đổi nên không tự về tiếng Anh. Sửa ở chỗ nhận diện, không ép ngôn ngữ theo nhịp.
