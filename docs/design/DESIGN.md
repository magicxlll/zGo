# zGo v0.0.1 — Design System Specification (`DESIGN.md`)

Aesthetic movement: **Warm Paper & Matte Ink** — see [`PHILOSOPHY.md`](PHILOSOPHY.md).  
Platform scope: Dual offline self-contained UI bundle (`crates/zgo-ui`), Windows & macOS native web hosts, brand identity & tray/app icons (`assets/brand`, `assets/icons`).

---

## 1. Locked Color Tokens

Every colour declaration in UI markup and stylesheets MUST reference a CSS custom property from this table. No inline hex/RGB/OKLCH literals outside `:root` / `[data-theme]` token blocks.

### 1.1 Light Mode — Warm Bone / Stationery (`data-theme="light"`)

| Token | Value | Role |
| :--- | :--- | :--- |
| `--bg-canvas` | `#F7F6F3` | App shell / sidebar / page backdrop |
| `--bg-surface` | `#FFFFFF` | Primary cards, inputs, tables, segmented tracks |
| `--bg-subtle` | `#EFEDE8` | Recessed fills, `<kbd>` caps, hover wash, inactive pills |
| `--ink-primary` | `#161614` | Primary headings, labels, body copy |
| `--ink-muted` | `#5F5E58` | Helper prose, secondary metadata, inactive icons |
| `--border-hairline` | `#E4E2DA` | Standard 1px structural dividers, card & row borders |
| `--border-strong` | `#CECBC0` | Active control edges, input focus baseline, `<kbd>` bottom lip, auto-hide scrollbar thumb |
| `--accent` | `#1B6B5A` | Deep lacquer jade — active toggle, selected mode, Vietnamese (`V`) state |
| `--accent-hover` | `#155648` | Hover shift on primary accent actions |
| `--accent-soft` | `#E5F2EE` | Soft jade tint for active nav item, live status chip, confirmation tint |
| `--accent-ink` | `#FFFFFF` | Text/glyph on `--accent` fill |
| `--danger` | `#B8322E` | Destructive actions, validation error text, inactive key listener indicator |
| `--danger-soft` | `#FBECEB` | Subtle error banner & destructive confirmation background |
| `--warning` | `#8F5B00` | Caution notices, fallback mode indicator |
| `--warning-soft` | `#FBF3DC` | Subtle caution banner background |
| `--focus-ring` | `#1B6B5A` | `:focus-visible` outline (`2px solid`, `offset: 2px`) |

### 1.2 Dark Mode — Warm Obsidian / Matte Ink (`data-theme="dark"`)

| Token | Value | Role |
| :--- | :--- | :--- |
| `--bg-canvas` | `#121210` | App shell / sidebar / page backdrop |
| `--bg-surface` | `#1A1A17` | Primary cards, inputs, tables, segmented tracks |
| `--bg-subtle` | `#23231F` | Recessed fills, `<kbd>` caps, hover wash, inactive pills |
| `--ink-primary` | `#F2F1EC` | Primary headings, labels, body copy |
| `--ink-muted` | `#A3A198` | Helper prose, secondary metadata, inactive icons |
| `--border-hairline` | `#2E2E29` | Standard 1px structural dividers, card & row borders |
| `--border-strong` | `#42423B` | Active control edges, `<kbd>` bottom lip, auto-hide scrollbar thumb |
| `--accent` | `#45B59B` | Oxidized jade — active toggle, selected mode, Vietnamese (`V`) state |
| `--accent-hover` | `#58C6AC` | Hover shift on primary accent actions |
| `--accent-soft` | `#17302A` | Soft jade tint for active nav item, live status chip |
| `--accent-ink` | `#0D1412` | Text/glyph on `--accent` fill |
| `--danger` | `#E86A66` | Destructive actions, validation error text, inactive key listener indicator |
| `--danger-soft` | `#351B1A` | Subtle error banner & destructive confirmation background |
| `--warning` | `#E5B454` | Caution notices, fallback mode indicator |
| `--warning-soft` | `#332711` | Subtle caution banner background |
| `--focus-ring` | `#58C6AC` | `:focus-visible` outline (`2px solid`, `offset: 2px`) |

### 1.3 Verified Contrast Ratios (WCAG 2.1 AA / AAA)

| Pair | Light Mode | Dark Mode | Requirement |
| :--- | :---: | :---: | :---: |
| `--ink-primary` on `--bg-canvas` | **16.77:1** | **16.58:1** | >= 4.5:1 (AAA) |
| `--ink-primary` on `--bg-surface` | **18.12:1** | **15.42:1** | >= 4.5:1 (AAA) |
| `--ink-muted` on `--bg-surface` | **6.50:1** | **6.73:1** | >= 4.5:1 (AA+) |
| `--ink-muted` on `--bg-canvas` | **6.02:1** | **7.24:1** | >= 4.5:1 (AA+) |
| `--ink-muted` on `--bg-subtle` | **5.56:1** | **6.09:1** | >= 4.5:1 (AA+) |
| `--accent-ink` on `--accent` | **6.37:1** | **7.40:1** | >= 4.5:1 (AA+) |
| `--accent` on `--bg-surface` | **6.37:1** | **6.92:1** | >= 4.5:1 (AA+) |
| `--accent` on `--accent-soft` | **5.54:1** | **5.58:1** | >= 4.5:1 (AA+) |
| `--danger` on `--danger-soft` | **5.18:1** | **5.05:1** | >= 4.5:1 (AA) |
| `--warning` on `--warning-soft` | **5.17:1** | **7.64:1** | >= 4.5:1 (AA) |

### 1.4 System Theme Resolution

- `theme === "system"` (default): respects `@media (prefers-color-scheme: dark)` automatically when `data-theme` attribute is unset or `"system"`.
- `theme === "light"` sets `document.documentElement.dataset.theme = "light"`.
- `theme === "dark"` sets `document.documentElement.dataset.theme = "dark"`.

---

## 2. Typography

Zero external CDN font requests. 100% offline-safe OS serif/sans/mono stacks. **Inter, Roboto, and Open Sans are strictly banned.**

| Token | Font Stack | Use |
| :--- | :--- | :--- |
| `--font-display` | `'Iowan Old Style', 'Palatino Linotype', 'Georgia', serif` | Wordmark `zGo`, page titles (`h1`), editorial specimen marks |
| `--font-ui` | `'Segoe UI Variable Text', 'SF Pro Text', 'Helvetica Neue', system-ui, sans-serif` | Controls, labels, descriptions, table cells, navigation |
| `--font-mono` | `'Cascadia Mono', 'SF Mono', 'JetBrains Mono', ui-monospace, monospace` | `<kbd>` keycaps, raw typing streams, process names, config paths, version numbers |

### Type Scale & Rules

- **Page Title (`h1`)**: `--font-display`, `24px`, `font-weight: 600`, `line-height: 1.15`, `letter-spacing: -0.02em`, **`font-style: normal`**.
- **Section Heading (`h2`)**: `--font-ui`, `11.5px`, `font-weight: 600`, `letter-spacing: 0.06em`, `text-transform: uppercase`, `--ink-muted`.
- **Body / Setting Label**: `--font-ui`, `13.5px`, `font-weight: 500`, `line-height: 1.4`.
- **Helper / Description**: `--font-ui`, `12.5px`, `font-weight: 400`, `line-height: 1.45`, `--ink-muted`.
- **Keycap (`<kbd>`)**: `--font-mono`, `11px`, `font-weight: 500`, `--bg-subtle`, `1px solid var(--border-hairline)` + `border-bottom: 2px solid var(--border-strong)`, `border-radius: 4px`.
- **Tabular Numerals**: Apply `font-variant-numeric: tabular-nums` on version strings, counts, sliders, and diagnostic rows.

---

## 3. Dual-UI Architecture

### 3.1 Compact Tool Card (`compact.html`, `COMPACT_HTML`)
- Target viewport: **`380 × 500`**, zero vertical scroll, zero horizontal overflow.
- Opens on single/double-click of the tray / menu bar icon.
- Components:
  - Top bar: logo SVG, wordmark `zGo`, `v0.0.1` badge, subtle update dot (only when `ota.update_available`), compact theme toggle (`Máy / Sáng / Tối`).
  - Hero switch card: large **Tiếng Việt (`V`) / Tiếng Anh (`E`)** toggle with geometric tonal orbit ring, focused app name, and *Chế độ Code* pill when `status.app_profile === "code_terminal"`.
  - Quick input method selector: 4-way segmented control (`Telex · VNI · Simple · VIQR`).
  - 4+1 essential hairline toggle rows: *Đặt dấu mới*, *Khôi phục tiếng Anh*, *Tối ưu Terminal & IDE*, *Trợ lý gõ thông minh*, *Tự dịch Clipboard*.
  - Quick translate row: *Dịch OCR* & *Dịch Clipboard*.
  - Quick utility row: *Chuyển mã Clipboard* & *Kiểm tra cập nhật* with reserved inline status line.
  - Primary full-width footer button: **Thiết lập chuyên sâu →** (`{ cmd: "open_advanced" }`).

### 3.2 Advanced Settings Workspace (`index.html`, `SETTINGS_HTML`)
- Target viewport: **`860 × 600`**, `--sidebar-w: 212px`, fluid content pane `max-width: 680px`.
- Responsive cleanly down to `520px` and `320px` (`@media (max-width: 680px)` collapses sidebar into sticky horizontal header).
- **Auto-hide scrollbar** (`.scroll-area`): `6px` slim track, `transparent` at rest, reveals softly with `--border-strong` on `:hover` or during scroll (`.is-scrolling` cleared `900ms` after last scroll event). Supports both `::-webkit-scrollbar` and standard `scrollbar-color`.
- **6 Navigation Pages**:
  1. **Gõ chữ** — Input methods, tone placement, basic rules, hotkeys, and upgraded Live Typing Sandbox (inline Ghost suggestion via `Tab`, Smart Enter lists/tasks/unindent, accelerated Backspace hold).
  2. **Thông minh** — Ghost Inline, auto-learning, Smart Enter, accelerated Backspace with 1–5 speed slider, short forms, teencode, SmartSwitch, launch at login, learned words manager (add / 24×24 chip delete / inline-confirmed clear), and clipboard encoding converter.
  3. **Gõ tắt** — Search, quick add, flat hairline table, per-row toggle, delete with Undo toast.
  4. **Code & Ứng dụng** — Terminal/IDE/CLI optimization (`code_mode`, `terminal_pace_ms` `0–15 ms`, editable `code_terminal_apps`), excluded apps, and Shift+Left browser apps.
  5. **Dịch thuật** — Live translator (24 languages + Swap + Tone), screen-region OCR, Clipboard auto-monitor, OS TTS, floating overlay options, OCR/markup pre-processing, 3 zero-cost + 3 optional AI engines (encrypted local API keys), fixed glossary & post-translation error-fix tables, and recent history.
  6. **Cập nhật & Kiểm tra** — OTA updates (`v0.0.1`, all 8 states, slim progress bar, auto-check toggle, check/install actions), host diagnostics (`zGo Core`, key listener status, focused app profile, config path), maintenance actions (inline confirmations), and minimal About card.

---

## 4. Spacing, Radii, Elevation & States

Base unit: **4px** (`--space-1`..`--space-8`).

| Radius Token | Value | Usage |
| :--- | :---: | :--- |
| `--radius-xs` | `4px` | `<kbd>` keycaps, micro tags, app/word chips |
| `--radius-sm` | `6px` | Buttons, inputs, selects, nav items, segmented buttons |
| `--radius-md` | `8px` | Flat cards, tables, banners, toast notifications |
| `--radius-pill` | `999px` | Switch tracks, scrollbar thumbs, tiny status dots & count badges |

- Flat architectural elevation: surface stepping + `1px solid var(--border-hairline)`. No `shadow-md`/`shadow-lg`.
- All interactive controls implement the 8 states: default, hover, `:focus-visible`, `:active`, disabled, loading, error, success.
- Standard easing `cubic-bezier(0.16, 1, 0.3, 1)`, durations `110ms` / `170ms`. Honors `prefers-reduced-motion: reduce`.
- Custom inline SVG icons only (`stroke="currentColor"`, `stroke-width="1.75"`, `fill="none"`).

---

## 5. Host <-> UI IPC Protocol (`zgo-ui`)

- **UI -> Host (`window.__zgoPost(payload)`)**:
  1. Windows native IPC bridge: `window.ipc.postMessage(JSON.stringify(payload))`
  2. macOS native WKWebView bridge: `window.webkit.messageHandlers.zgo.postMessage(payload)`
  3. Standalone browser preview: local mock fallback (no fake host diagnostics)
- **Commands (`UiCommand` tagged enum)**:
  - `ready`
  - `open_advanced`
  - `update_config { patch }`
  - `preview_typing { raw }`
  - `convert_clipboard { from, to, case_mode, strip_diacritics }`
  - `check_update`
  - `install_update`
  - `add_learned_word { word }`
  - `remove_learned_word { word }`
  - `clear_learned_words`
  - `update_translate_config { patch }`
  - `set_translate_api_key { provider, api_key }`
  - `clear_translate_api_key { provider }`
  - `translate_text { text, source_lang, target_lang, show_overlay }`
  - `translate_clipboard`
  - `capture_ocr_translate`
  - `speak_text { text, lang }`
  - `stop_speaking`
  - `clear_translate_history`
  - `reset_defaults`
  - `open_config_folder`
  - `reinstall_hook` (label shown to user: *Làm mới bộ bắt phím*)
  - `quit_app`
- **Host -> UI (`window.__zgoReceive(msg)`)**:
  - `{ type: "snapshot", data: UiSnapshot }`
  - `{ type: "preview", data: { raw, result } }`
  - `{ type: "convert_result", data: { ok, status?, message } }`
  - `{ type: "translate_result", data: { ok, original_text?, translated_text?, provider_label?, latency_ms?, from_cache?, message? } }`

---

## 6. Absolute Prohibitions

1. No `Inter`, `Roboto`, or `Open Sans`.
2. No purple, indigo, or neon gradients; no glassmorphism blur soup.
3. No `shadow-md`, `shadow-lg`, or `shadow-xl`.
4. No emoji in markup, CSS, JS, Rust, or brand assets.
5. No fake OS window chrome (traffic lights, fake titlebars, fake browser pills).
6. No italic headers (`font-style: italic` on `h1`–`h6` or display marks).
7. No fabricated telemetry, fake latency claims, or placeholder testimonials.
8. No external CDN requests, remote fonts, or tracking scripts (100% offline).
9. No third-party product/engine names in user-facing UI strings; engine is presented strictly as **zGo Core**.
