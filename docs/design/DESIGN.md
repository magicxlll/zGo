# zGo v2 — Design System Specification (`DESIGN.md`)

Aesthetic movement: **Tactile Ink & Warm Paper** — see [`PHILOSOPHY.md`](PHILOSOPHY.md).  
Platform scope: Offline self-contained settings workspace (`crates/zgo-ui`), Windows WebView2 & macOS WKWebView, brand identity & tray/app icons (`assets/brand`, `assets/icons`).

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
| `--border-strong` | `#CECBC0` | Active control edges, input focus baseline, `<kbd>` bottom lip |
| `--accent` | `#1B6B5A` | Deep lacquer jade — active toggle, selected mode, Vietnamese (`V`) state |
| `--accent-hover` | `#155648` | Hover shift on primary accent actions |
| `--accent-soft` | `#E5F2EE` | Soft jade tint for active nav item, live status chip, confirmation tint |
| `--accent-ink` | `#FFFFFF` | Text/glyph on `--accent` fill |
| `--danger` | `#B8322E` | Destructive actions, validation error text, broken hook indicator |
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
| `--border-strong` | `#42423B` | Active control edges, `<kbd>` bottom lip |
| `--accent` | `#45B59B` | Oxidized jade — active toggle, selected mode, Vietnamese (`V`) state |
| `--accent-hover` | `#58C6AC` | Hover shift on primary accent actions |
| `--accent-soft` | `#17302A` | Soft jade tint for active nav item, live status chip |
| `--accent-ink` | `#0D1412` | Text/glyph on `--accent` fill |
| `--danger` | `#E86A66` | Destructive actions, validation error text, broken hook indicator |
| `--danger-soft` | `#351B1A` | Subtle error banner & destructive confirmation background |
| `--warning` | `#E5B454` | Caution notices, fallback mode indicator |
| `--warning-soft` | `#332711` | Subtle caution banner background |
| `--focus-ring` | `#58C6AC` | `:focus-visible` outline (`2px solid`, `offset: 2px`) |

### 1.3 Verified Contrast Ratios (WCAG 2.1 AA / AAA)

Computed mathematically from sRGB relative luminance:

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
| `--font-mono` | `'Cascadia Mono', 'SF Mono', 'JetBrains Mono', ui-monospace, monospace` | `<kbd>` keycaps, raw typing streams, process names, config paths, diagnostic telemetry |

### Type Scale & Rules

- **Page Title (`h1`)**: `--font-display`, `24px`, `font-weight: 600`, `line-height: 1.15`, `letter-spacing: -0.02em`, **`font-style: normal`** (no italic headers anywhere).
- **Section Heading (`h2`)**: `--font-ui`, `12px`, `font-weight: 600`, `letter-spacing: 0.06em`, `text-transform: uppercase`, `--ink-muted`.
- **Body / Setting Label**: `--font-ui`, `13.5px`, `font-weight: 500`, `line-height: 1.4`.
- **Helper / Description**: `--font-ui`, `12.5px`, `font-weight: 400`, `line-height: 1.45`, `--ink-muted`.
- **Keycap (`<kbd>`)**: `--font-mono`, `11.5px`, `font-weight: 500`, `--bg-subtle`, `1px solid var(--border-hairline)` + `border-bottom-color: var(--border-strong)`, `border-radius: 4px`.
- **Tabular Numerals**: Apply `font-variant-numeric: tabular-nums` on version strings, macro counts, and diagnostic rows.
- **No Italic Headers**: Headings and display glyphs are strictly roman (`font-style: normal`). Emphasis uses weight, jade accent, or hairline rules.

---

## 3. Spacing, Layout & Surface Elevation

Base unit: **4px**.

| Token | Value | Usage |
| :--- | :---: | :--- |
| `--space-1` | `4px` | Icon-to-text micro-gaps, keycap stack gaps |
| `--space-2` | `8px` | Tight control groups, inline badges |
| `--space-3` | `12px` | Row internal vertical padding, compact form gap |
| `--space-4` | `16px` | Card internal padding, section item gap |
| `--space-5` | `20px` | Sidebar horizontal inset, narrow breakpoint padding |
| `--space-6` | `24px` | Page content horizontal padding, vertical section gap |
| `--space-8` | `32px` | Major page header bottom clearance |

### Border Radius (Crisp Stationery Geometry)

| Token | Value | Usage |
| :--- | :---: | :--- |
| `--radius-xs` | `4px` | `<kbd>` keycaps, micro tags |
| `--radius-sm` | `6px` | Buttons, inputs, selects, nav items, segmented buttons |
| `--radius-md` | `8px` | Flat cards, tables, banners, toast notifications |
| `--radius-pill` | `999px` | Switch tracks, tiny status dots & count badges ONLY (never large buttons/cards) |

### Elevation & Depth

- Flat architectural hierarchy: depth is communicated through surface step (`--bg-canvas` -> `--bg-surface` -> `--bg-subtle`) and crisp `1px solid var(--border-hairline)` rules.
- **No `shadow-md`, `shadow-lg`, or blurred glow shadows.**
- Single exception: floating toast uses at most `0 1px 2px rgba(22, 22, 20, 0.08)` hairline lift (light) or crisp `--border-strong` border (dark).

### Window Shell & Responsive Floor

- Desktop target: `840 × 580` (`--sidebar-w: 204px`, fluid content pane `max-width: 680px` reading measure).
- Narrow breakpoint (`@media (max-width: 680px)`): sidebar collapses into a compact single-row sticky horizontal header containing wordmark, `V/E` switch, 5 scrollable nav tabs (`white-space: nowrap`), and compact theme switcher.
- Verified clean down to `320px`: `html, body { overflow-x: clip; }`, `minmax(0, 1fr)` grids, `overflow-wrap: anywhere; min-width: 0` on paths and headers.

---

## 4. The 8 Mandatory Interactive States

Every interactive control (buttons, switches, nav items, inputs, selects, segmented controls, macro actions) implements all eight states explicitly:

| State | Visual Specification |
| :--- | :--- |
| **1. default** | Surface fill + `1px solid var(--border-hairline)` (or solid `--accent` for primary action) |
| **2. hover** | Subtle background shift (`--bg-subtle` or `--accent-hover`), border tightens to `--border-strong` |
| **3. `:focus-visible`** | Crisp `2px solid var(--focus-ring)` with `outline-offset: 2px`; never removed |
| **4. `:active`** | Tactile `transform: translateY(1px)` or `scale(0.985)` (`100ms`) |
| **5. disabled** | `opacity: 0.48`, `cursor: not-allowed`, no hover lift or press transform |
| **6. loading** | `aria-busy="true"`, inline minimal CSS ring spinner (`border-top-color: currentColor`), pointer-events locked |
| **7. error** | `data-state="error"`, `--danger` text/border on `--danger-soft` background, clear inline recovery message |
| **8. success** | `data-state="success"`, `--accent` checkmark/text on `--accent-soft` background, resets smoothly |

---

## 5. Motion & Accessibility

- Standard easing: `cubic-bezier(0.16, 1, 0.3, 1)`.
- Durations: `110ms` micro press/hover, `160ms` toggle/switch thumb, `180ms` panel fade-in & toast reveal.
- Animate exclusively `transform`, `opacity`, `background-color`, `border-color`, `color` — never `width`/`height`/`top`/`left`.
- Respect `@media (prefers-reduced-motion: reduce)`: collapse all animations/transitions to `0.01ms` and remove spinner rotation/shifts.
- Minimum hit target `>= 32px` desktop / `>= 38px` compact controls, accessible `aria-label` on icon-only buttons, `role="tablist"` / `aria-selected` on segmented controls and nav, `role="switch"` / `aria-checked` on toggles, `aria-live="polite"` on toast and typing preview output.

---

## 6. Iconography & Brand Assets

- Custom inline SVG primitives ONLY (`stroke="currentColor"`, `stroke-width="1.75"`, `stroke-linecap="round"`, `stroke-linejoin="round"`, `fill="none"`, `16×16` or `18×18` optical box). No Lucide/Feather CDN, no emojis.
- Official brand & platform assets:
  - [`../../assets/brand/zgo-poster.png`](../../assets/brand/zgo-poster.png) — `1200×800` visual identity plate (*Tactile Ink & Warm Paper*)
  - [`../../assets/icons/zgo-logo.svg`](../../assets/icons/zgo-logo.svg) — vector logo mark (`#1B6B5A` jade lacquer + `#F7F6F3` roman `z` & acute diacritic)
  - [`../../assets/icons/zgo-icon.png`](../../assets/icons/zgo-icon.png) — `512×512` macOS app icon with standard squircle margin
  - [`../../assets/icons/zgo.ico`](../../assets/icons/zgo.ico) — Windows multi-size app icon (`16, 24, 32, 48, 64, 256`)
  - [`../../assets/icons/tray-v.ico`](../../assets/icons/tray-v.ico) — Windows tray icon (`V`, jade `#1B6B5A`, `16, 24, 32, 48`)
  - [`../../assets/icons/tray-e.ico`](../../assets/icons/tray-e.ico) — Windows tray icon (`E`, slate charcoal `#474742`, `16, 24, 32, 48`)

---

## 7. Host <-> UI IPC Protocol (`zgo-ui`)

- **UI -> Host (`window.__zgoPost(payload)`)**:
  1. Windows WebView2: `window.ipc.postMessage(JSON.stringify(payload))`
  2. macOS WKWebView: `window.webkit.messageHandlers.zgo.postMessage(payload)`
  3. Standalone browser QA: local mock fallback (no errors, interactive Telex mini-preview)
- **Commands (`cmd` tagged enum in `crates/zgo-ui/src/lib.rs`)**:
  - `ready`
  - `update_config { patch }`
  - `preview_typing { raw }`
  - `convert_clipboard { from, to, case_mode, strip_diacritics }`
  - `reset_defaults`
  - `open_config_folder`
  - `reinstall_hook`
  - `quit_app`
- **Host -> UI (`window.__zgoReceive(msg)`)**:
  - `{ type: "snapshot", data: UiSnapshot }`
  - `{ type: "preview", data: { raw, result } }`
  - `{ type: "convert_result", data: { ok, message } }`

---

## 8. Absolute Prohibitions

1. No `Inter`, `Roboto`, or `Open Sans`.
2. No purple, indigo, or neon gradients; no glassmorphism blur soup.
3. No `shadow-md`, `shadow-lg`, or `shadow-xl`.
4. No emoji in markup, CSS, JS, Rust, or brand assets.
5. No fake OS window chrome (traffic lights, fake titlebars, fake browser pills).
6. No italic headers (`font-style: italic` on `h1`–`h6` or display marks).
7. No fabricated telemetry, fake latency claims, or placeholder testimonials.
8. No external CDN requests, remote fonts, or tracking scripts (100% offline).
