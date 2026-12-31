# Design System: xZip Tactile Desktop Workbench

## 1. Visual Theme & Atmosphere
A precision-machined, studio-grade desktop archiver interface inspired by architectural drafting instruments and physical anodized hardware controls. Density is calibrated at "Cockpit Balanced" (5–6/10) for effortless scanning of file hierarchies, with crisp 1px structural framing, subtle warm-cool neutral layering, and tactile multi-layered button surfaces that invite deliberate, confident clicking without visual noise.

## 2. Color Palette & Roles
- **Studio Alabaster** (#F2F4F7) — Light mode primary canvas background
- **Porcelain Surface** (#FFFFFF) — Light mode elevated panels, modals, and Explorer shell
- **Drafting Slate** (#F7F9FC) — Light mode secondary surface, table headers, and address bar wells
- **Obsidian Ink** (#111827) — Light mode primary headings, data rows, and active labels
- **Graphite Steel** (#4B5563) — Light mode secondary text and control labels
- **Deep Ocean Teal** (#0E7490) — Singular primary accent for CTAs, focus rings, active tab indicators, and progress bars (saturation calibrated below 80%)
- **Pressed Ocean** (#0B5B72) — Active hover and tactile pressed depth for primary controls
- **Mist Teal Wash** (#E6F4F7) — Subtle active navigation highlight and dragover zone fill
- **Hairline Slate** (rgba(15, 23, 42, 0.09)) — Crisp structural dividers and outer button borders
- **Charcoal Slate** (#0D1117) — Dark mode primary canvas (never pure `#000000`)
- **Anodized Panel** (#151B23) — Dark mode elevated card and workspace surface
- **Recessed Bay** (#1B232E) — Dark mode sunken input wells, status bars, and secondary buttons
- **Crisp Ice Ink** (#E6EDF3) — Dark mode primary readable text
- **Luminous Ocean Cyan** (#22B8CF) — Dark mode calibrated single accent

## 3. Typography Rules
- **Display & Headings:** `'Geist', 'Plus Jakarta Sans', 'PingFang SC', 'Microsoft YaHei', sans-serif` — Tight letter tracking (`-0.025em`), medium-bold weights (`600`–`700`), crisp hierarchy driven by weight and contrast rather than oversized shouting.
- **UI Body:** `'Plus Jakarta Sans', 'PingFang SC', 'Microsoft YaHei', sans-serif` — Clean, legibly spaced desktop copy (`13.5px`–`14px`).
- **Tabular Data & Paths:** `'JetBrains Mono', 'Geist Mono', monospace` — Strictly used with `tabular-nums` for file sizes, CRC32 checksums, compression ratios, archive paths, and default extraction directory paths.
- **Banned:** `Inter`, generic serifs (`Times New Roman`, `Georgia`), and pure `#000000`.

## 4. Component Stylings
* **Tactile Buttons (Signature Craft):** Precision-crafted physical pushbuttons with dual-layer shading (subtle top inner specular bevel `inset 0 1px 0 rgba(255,255,255,0.28)` on primary and `inset 0 1px 0 rgba(255,255,255,0.85)` on secondary light buttons), crisp 1px outer border (`rgba(15,23,42,0.12)`), subtle grounded shadow (`0 1px 2px rgba(15,23,42,0.08), 0 2px 6px rgba(14,116,144,0.16)`), smooth lift on hover (`translateY(-0.5px)`), and immediate physical depression on active press (`translateY(1px)` with reduced drop shadow and deepened inner inset shadow). Zero neon outer glows.
* **Explorer Ribbon Buttons:** Sculpted modular tool tiles with subtle frosted translucent icon badges, clean top-edge rim highlights, recessed hover wells, and crisp tactile active click feedback.
* **Cards & Explorer Shell:** Generously rounded precision frames (`14px`–`16px`) with hairline borders and diffused hue-tinted shadows (`0 8px 24px -6px rgba(15, 23, 42, 0.08)`).
* **Path Pickers & Inputs:** Recessed machined wells (`#F8FAFC` light / `#1B232E` dark) with subtle inner top shadow (`inset 0 1px 2px rgba(15,23,42,0.05)`), monospace folder path display, and paired tactile browse button to summon the native OS folder chooser rather than forcing manual path typing.
* **Modals & Drawers:** Layered backdrop blur (`6px`), crisp 1px rim highlight, tactile thumbnail option tiles with clear active border states.

## 5. Layout Principles
- Persistent 244px left navigation rail housing brand emblem, view tabs, engine telemetry, logo switcher, and theme switcher.
- Full-height main workspace with clean header zone, generous breathing room, and CSS Grid structural alignment.
- Classic Explorer-style compression/extraction workbench combining a big-icon ribbon toolbar, default extraction directory bar (native folder picker), address/search bar, sortable multi-column entry table, slide-over preview drawer, and bottom telemetry status bar.

## 6. Motion & Interaction
- Hardware-accelerated `transform` and `opacity` transitions only (`cubic-bezier(0.22, 1, 0.36, 1)`, 150ms–220ms).
- Tactile press physics (`translateY(1px) scale(0.992)`) on every clickable button and interactive card.

## 7. Anti-Patterns (Banned)
- No AI purple/magenta neon glows or gradients.
- No pure black (`#000000`).
- No `Inter` font.
- No flat, lifeless unstyled rectangles for primary buttons.
- No manual text-only folder path inputs without a native OS folder picker button.
