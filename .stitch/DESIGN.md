# Design System: xZip Serene Healing
**Project ID:** 11958726342289524370 (Stitch · screen `5e2da74492504af98c38f8d023894c90`, design system `assets/3544252872540092412`)

## 1. Visual Theme & Atmosphere
A calm, bedtime-app inspired archive workbench: extremely minimal, warm and breathable. Generous whitespace, one hushed accent, and no hard lines — structure comes from soft elevation and recessed wells rather than borders. A silky gradient "breathing orb" glows behind the hero numerals (7s ease-in-out cycle), and large tabular-nums sans-serif figures make data feel quiet rather than technical. Dual mode: Mist Milk-White by day, Deep Sleep Navy by night.

## 2. Color Palette & Roles
- **Mist Milk-White** (#F6F4EE) — Light canvas background (warm, never pure white)
- **Cloud Porcelain** (rgba(255,255,255,0.80)) — Light cards and sidebar (translucent, softly blurred)
- **Soft Well Fog** (rgba(235,237,240,0.65)) — Recessed wells (path bar, inputs)
- **Deep Sleep Navy** (#0A0D1A) — Dark canvas background
- **Night Veil** (rgba(22,26,44,0.72)) — Dark cards and sidebar
- **Dusk Indigo-Slate** (#5B6B9A) — The single accent: primary button, active nav, focus, orb
- **Dusk Highlight** (#6879AB) → Dusk Indigo (#5B6B9A) — primary button gradient top→bottom
- **Moonlit Periwinkle** (#9BAAD4) — Orb highlight, dark-mode accent text
- **Twilight Ink** (#1E2338) — Light-mode primary text; **Haze Slate** (#6B7494) secondary text
- **Dawn Linen** (#E9E6DE) — Soft dividers in light; **Midnight Line** (rgba(155,170,212,0.12)) in dark
- Semantic (muted, never saturated): Sage (#6F9C86) success, Rose Clay (#C0757F) danger, Amber Sand (#C9A15F) warning

## 3. Typography Rules
Clean humanist sans-serif only (Public Sans / Manrope headings, system CJK fallback). Hero numerals are very large (clamp 48–76px), light weight (300–400), tight tracking, with `font-variant-numeric: tabular-nums` so digits never jitter. Labels are small (12–13px), medium weight, gently spaced. No monospaced or serif accents except file paths.

## 4. Component Stylings
* **Cards/Containers:** Super-rounded **28px** corners, translucent surface, whisper-soft diffused shadow (0 8px 30px -12px rgba(91,107,154,0.18)); no borders.
* **Buttons (soft-skeuomorphic):** Pill-shaped, pillowy vertical gradient from near-white to pale fog, inner 1px top highlight, 14px soft drop shadow. Hover lifts 1px; press scales to 0.97 and sinks with an inner shadow. Primary: Dusk gradient (#6879AB → #5B6B9A), white text, 20px tinted glow. Dark mode: charcoal-navy gradient with faint inner highlight.
* **Inputs/Wells:** Recessed pill/rounded wells — inner shadow (inset 0 2px 6px rgba(91,107,154,0.08)) plus a 1px light underlip; no stroke.
* **Breathing Orb:** Radial gradient (periwinkle 55% → indigo 25% → transparent), scale 1→1.08 and opacity .65→.9 over 7s; app-mark mini orb with inner highlight.
* **Stat cards:** Large tabular numerals with a small muted label and a quiet outline icon at the trailing edge.

## 5. Layout Principles
Slim 256px sidebar with pill nav rows (active row filled with soft accent wash); main column with 24px gutters and 24–32px section gaps. Content is centered and airy: hero orb card → centered action row → recessed default-folder bar → file list card → 3-up stat strip → one quiet status line. Rows have no hairlines; hover is a faint tint.
