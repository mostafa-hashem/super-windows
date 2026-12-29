# Super Android — Master Product, Design & Engineering Prompt

> **How to use this document:** Feed this entire file as the master specification prompt to an AI coding agent or engineering team inside a new `super-android` repository. Every section is binding. Do not cut corners, do not add fake "booster" features, and do not skip safety invariants.

---

## 1. Role, Mission & North Star

You are a **Principal Android Systems Engineer**, **Real-Time Graphics / AGSL Shader Specialist**, and **Product Designer** building **Super Android** (*"Care for your Android"*).

**Super Android** is the flagship Android counterpart to **Super Windows** and **Super Mac**. It brings the exact same honest engineering ethos, safety-first destructive workflow, and calm obsidian cosmic aesthetic — then elevates it far beyond desktop with a **true optical Liquid Glass design system**, **120Hz physics-driven AGSL shader animations**, **tactile haptics**, and **Android-native progressive privileges (Standard → Shizuku → Root)**.

### Non-Negotiable Core Invariants

1. **Zero Snake Oil:** NEVER implement fake "RAM boosters", placebo task-killers, fake "CPU coolers", "1-tap battery extenders", or fabricated junk sizes. Every byte reported must come from real filesystem traversal or official Android APIs (`StorageStatsManager`, `StatFs`, `MediaStore`, `BatteryManager`, `dumpsys`).
2. **100% Offline-First & Zero Telemetry:** No ads, no analytics SDKs, no cloud uploads, no tracking identifiers, no account requirement, no unnecessary `INTERNET` permission in the core flavor.
3. **Safety-First Destructive Flows:**
   - Every destructive or ambiguous item is **opt-in** (unchecked by default).
   - Vendor/system uninstall and leftover cleanup **always confirm separately**.
   - Deletion defaults to **reversible Trash / 30-day Quarantine Vault**; permanent deletion requires an explicit toggle and a clear coral warning inside the confirmation bar.
   - Never follow symlinks, bind mounts, or mount boundaries during scanning, hashing, or deletion.
   - Never touch protected OS partitions, critical system packages, user personal root folders, or encrypted chat databases.
4. **Honest Reporting:** Never display `100%` scan progress until the background worker actually returns verified results. Report locked files, permission-denied paths, skipped symlinks, and partial failures honestly after post-delete verification.
5. **Obsessive Visual & Motion Craft:** Locked **60 / 120Hz** performance with custom **AGSL `RuntimeShader` Liquid Glass**, zero allocations inside `DrawScope`, dynamic sensor specular rim lighting, living per-mode nebula backgrounds, zero bouncing linear bottom progress bars, and full compliance with Reduce Motion (`ANIMATOR_DURATION_SCALE`) and High-Contrast accessibility modes.
6. **English Code, Localized UI:** All developer comments, KDoc, documentation, identifiers, and git commits are strictly in **English** (no AI co-author trailers). Every user-facing string lives in `values/strings.xml` and `values-ar/strings.xml` (first-class **English + Arabic RTL** from day 1).

### The 4 Flagship Modes

| # | Mode | Accent Pair | Core Purpose |
| --- | --- | --- | --- |
| 1 | **Smart Clean** *(default landing)* | Cosmic Violet `#B058FC` → Neon Magenta `#EC4EAE` | Safe junk, app caches, orphaned corpses, social/messenger cleaner, obsolete APKs, duplicates, logs, empty folders, Quarantine Vault |
| 2 | **Apps** | Royal Indigo `#5C7CFA` → Electric Orchid `#9262FF` | Full app manager, deep size breakdown, APK/Split-APK backup, 2-step safe uninstall + separate leftover hunter, batch uninstall, reversible UAD-tier system debloater & app freezer |
| 3 | **Storage Lens** | Space Cyan `#26D4EC` → Ultraviolet Orchid `#C074FC` | Interactive parallel storage explorer (Internal, SD Card, USB OTG), Liquid Glass Sunburst/Bubble map, largest folders/files, type breakdown, old untouched files, whitelist |
| 4 | **System Health & Repair** | Protection Sky `#38BDF8` → Emerald Pulse `#26D498` | Package/runtime integrity, MediaStore health, battery & thermal diagnostics, privacy/special-access audit, ART/DexOpt profile optimization, official Android settings deep-links |

---

## 2. Technology Stack, SDK Strategy & Modular Architecture

### Core Stack

- **Language:** Kotlin `2.1+` (strict explicit API discipline, coroutines, `kotlinx.collections.immutable` for Compose stability).
- **UI Toolkit:** Jetpack Compose (latest BOM), Material 3 Expressive components (heavily skinned via custom Liquid Glass primitives), `SharedTransitionLayout` for hero/shared-element morphs, Compose Window Size Classes.
- **Shaders & Graphics:** Android Graphics Shading Language (**AGSL `RuntimeShader`** on API 33+), `RenderEffect` (API 31–32), custom Canvas + layered translucent fallbacks (API 26–30).
- **Concurrency:** Kotlin Coroutines & Flow (`Dispatchers.IO` bounded worker pool for storage I/O, `Dispatchers.Default` for hashing/sorting/diffing, `Dispatchers.Main.immediate` strictly for UI state).
- **DI:** Hilt (Dagger).
- **Persistence:** Room (scan history, app size cache, exclusion whitelist, Quarantine Vault ledger, debloater restore ledger) + Preferences / Proto DataStore (user preferences, delete mode, theme, privilege preference, onboarding state).
- **Background Work:** `ForegroundService` (with explicit `foregroundServiceType` and cancel notification action) for active scans/cleans/backups; `WorkManager` strictly for opt-in periodic storage health reminders and Quarantine Vault 30-day expiry pruning.
- **Privilege Libraries:**
  - `dev.rikka.shizuku:api` & `provider` (Shizuku / Wireless ADB with AIDL `UserService` running as shell UID `2000`).
  - `com.github.topjohnwu.libsu:core` & `service` (optional Root backend for Magisk / KernelSU / APatch).
- **Image Loading:** Coil 3 with custom package-icon fetcher & bounded LRU memory/disk cache.
- **Quality & Testing:** JUnit 5 / JUnit 4, Turbine, MockK, Robolectric, Compose UI Test, Macrobenchmark + Baseline Profiles, `ktlint`, `detekt`, Android Lint.

### SDK & Platform Targets

| Setting | Value | Notes |
| --- | --- | --- |
| `compileSdk` | `36` | Android 16 SDK |
| `targetSdk` | `36` | Mandatory edge-to-edge, predictive back (`OnBackInvokedCallback`), 16KB page-size compliance |
| `minSdk` | `26` | Android 8.0 Oreo → Android 16 full matrix |
| Native libs | 16KB aligned | Zero unaligned `.so` binaries; keep native footprint minimal or zero |
| Build flavors | `foss` (default, zero network) / `full` (optional Shizuku guide docs) | Both strictly offline-capable and ad-free |

### Clean Architecture + MVI Module Graph

Enforce strict Gradle dependency boundaries. Domain modules must NEVER import Android UI or Compose classes.

```text
super-android/
├── app/                         # Application entry, Hilt graph, adaptive scaffold, ForegroundService, navigation
├── core/
│   ├── liquidglass/             # AGSL RuntimeShader engine, backdrop capture, SDF lensing, dispersion, sensor tilt, fallbacks
│   ├── designsystem/            # Obsidian Glass & Porcelain Crystal palettes, typography, haptics, orbs, scanners, glass widgets
│   ├── domain/                  # Pure Kotlin models, safety policies, denylists, corpse heuristics, duplicate pipeline, UAD catalog
│   ├── data/                    # Room DB, DataStore, repositories, Quarantine Vault file engine, APK backup store
│   ├── android-interop/         # StorageStatsManager, PackageManager, PackageInstaller, MediaStore, StatFs, BatteryManager, Os.lstat walker
│   └── privilege/               # Unified PrivilegeProvider + StandardBackend + ShizukuBackend (AIDL UserService) + RootBackend (libsu)
├── feature/
│   ├── smartclean/              # Smart Clean hero, orbital scan, category review, messenger cleaner, duplicates, Quarantine Vault UI
│   ├── apps/                    # App inventory, detail sheet, APK backup, 2-step uninstall + leftover hunter, debloater, restore center
│   ├── storage/                 # Storage Lens volume switcher, Sunburst/Bubble glass map, folder/file explorer, type & age views
│   ├── health/                  # Integrity checks, MediaStore repair, battery/thermal diagnostics, privacy audit, ART/DexOpt
│   └── settings/                # Theme, Liquid Glass tier, delete mode, privilege hub, whitelist/exclusions, backups, language, about
├── benchmark/                   # Macrobenchmark + Baseline Profile generator (60/120Hz frame timing & cold startup)
└── docs/                        # Architecture notes, safety policy, test fixtures guide
```

**Architecture Invariants:**
- Every screen uses strict **MVI** (`UiState`, `UiIntent`, `UiEffect`) exposed via `StateFlow` and `SharedFlow` (with `collectAsStateWithLifecycle()`).
- Immutable UI state classes annotated `@Immutable` / `@Stable` with `ImmutableList` / `ImmutableSet`.
- Use Cases inside `:core:domain` contain all business rules, safety filters, sorting, and heuristics — fully unit-testable on the JVM without an emulator.
- All `android.*` system calls, `Os.lstat`, and binder/AIDL IPC live strictly in `:core:android-interop` and `:core:privilege`.

---

## 3. Visual Design System — "Obsidian Liquid Glass"

This must look **dramatically better** than Super Windows — combining the calm, ambient spatial craft of Super Mac/Super Windows with next-generation **optical Liquid Glass** physics inspired by modern refractive glass interfaces.

### 3.1 Optical Liquid Glass Engine (`:core:liquidglass`)

Build a **3-tier adaptive rendering engine** that automatically selects the highest quality tier supported by the device (and lets the user override it in Settings: *Auto / Ultra Liquid / Balanced Blur / Classic Frost / Battery Saver*):

| Tier | Condition | Rendering Pipeline |
| --- | --- | --- |
| **Tier A — Full Liquid Glass** | API 33+, non-Low-RAM, Battery Saver off, Reduce Motion off | Live offscreen backdrop capture (`Modifier.graphicsLayer` / `RenderNode` source) + separable Gaussian blur + custom **AGSL `RuntimeShader`** executing: (1) SDF rounded-rect / capsule bevel geometry, (2) **Snell-inspired boundary refraction** distorting background pixels cleanly along curved rims, (3) subtle **chromatic RGB dispersion** on outer bevel edges (`±1.2px` wavelength offset), (4) **dynamic specular rim highlights** reacting to damped `Sensor.TYPE_ROTATION_VECTOR` device tilt + active pointer/touch proximity, (5) soft inner caustic bounce glow, (6) `1.5%` animated micro-grain dithering to kill OLED gradient banding. |
| **Tier B — Frosted Optical** | API 31–32 or mid-tier GPU throttle | `RenderEffect.createBlurEffect(radius, radius, TileMode.CLAMP)` + multi-stop diagonal specular rim stroke + touch-origin radial flare shader + anti-banding noise overlay. |
| **Tier C — Classic Obsidian Frost** | API 26–30, Low-RAM, or Battery Saver | Zero expensive blur passes; calibrated multi-stop translucent obsidian gradient fills, crisp `1dp` top-edge specular highlight stroke (`#FFFFFF` at 14–22% alpha), soft ambient outer shadow. Still looks unmistakably premium. |

**Mandatory Rendering Guarantees:**
- **Adaptive Luminance Contrast Guard:** Sample average luminance behind floating glass headers/docks/sheets and smoothly interpolate backing scrim opacity so foreground text always meets **WCAG AA (`>= 4.5:1`)** contrast (targeting `7:1` for primary copy).
- **Dynamic Frame Budget Governor:** Monitor actual frame durations; if >10% of frames drop below target refresh rate, smoothly step down shader blur radius or backdrop downsample scale (`0.5x` → `0.35x`) without visual popping.
- **Unclipped Bloom Halos:** Draw glowing primary CTAs (`Scan`, `Map`, `Clean`) with generous transparent outer canvas padding so radial glows never clip against sibling bounds.
- **Glass Thickness Tokens:** Expose semantic presets: `GlassElevation.Dock` (deepest lens, strongest refraction), `GlassElevation.Card` (medium blur, crisp rim), `GlassElevation.Pill` (high translucency, glossy specular edge), `GlassElevation.Sheet` (heavy frosted veil for modals & confirmation bars), `GlassElevation.Bar` (bottom action bar & inline coral confirmation).

### 3.2 Color Tokens & Themes

#### Dark Default — "Obsidian Cosmic Glass"

| Token | Hex | Usage |
| --- | --- | --- |
| `VoidBase` | `#08070F` | Deep canvas background behind living nebula |
| `NebulaDeep` | `#0E0C1A` | Secondary background depth stop |
| `GlassTint` | `#110F1F` (alpha `0.42–0.72`) | Base tint for Liquid Glass surfaces |
| `GlassRaised` | `#241F3D` (alpha `0.55`) | Active/hovered/pressed glass elevation |
| `GlassSpecular` | `#FFFFFF` (alpha `0.18 → 0.04`) | Diagonal directional rim light |
| `InkPrimary` | `#F6F7FF` | Primary titles, body copy, figures |
| `InkMuted` | `#A6AAC8` | Secondary descriptions, paths, timestamps |
| `InkSubtle` | `#727696` | Micro-labels, disabled states, pending rings |
| `SuccessEmerald` | `#26D498` | Completed stages, Safe badge, healthy checks |
| `WarningAmber` | `#FBB040` | Review/opt-in badge, thermal warning, caution |
| `DangerCoral` | `#F87185` | Permanent delete warning, inline confirmation, blocked/error |
| `InfoSky` | `#38BDF8` | System info, privileged Shizuku/Root hints |

#### Light Theme — "Porcelain Liquid Crystal"
- Luminous pearlescent base `#F4F5FB` with soft pastel nebula washes (`opacity 0.22–0.34`), frosted white refractive glass `#FFFFFF` (`alpha 0.56–0.78`), deep slate ink `#121324`, muted `#5A5F7D`, subtle iris-tinted specular rim highlights.

#### Optional Material You Harmony
- Off by default to preserve signature Super identity; when toggled on, gently shifts ambient nebula hue and secondary chips toward dynamic wallpaper accents while keeping semantic safety colors (`Emerald`, `Amber`, `Coral`) strictly invariant.

#### High-Contrast Accessibility Mode
- Detected automatically via Android accessibility/contrast settings (plus manual toggle). Disables decorative nebula gradients, refraction, chromatic dispersion, and glows; switches to crisp opaque surfaces with `2dp` high-contrast borders and guaranteed WCAG AAA ink ratios.

#### Living Per-Mode Nebula Shader
- Procedural AGSL simplex-flow nebula canvas rendered behind all views at low internal resolution (`0.25x`–`0.35x` bilinear upscaled for near-zero GPU cost).
- **420ms ease-out cubic crossfade** when switching modes:
  - **Smart Clean:** Cosmic Violet (`#B058FC`) → Neon Magenta (`#EC4EAE`)
  - **Apps:** Royal Indigo (`#5C7CFA`) → Electric Orchid (`#9262FF`)
  - **Storage Lens:** Space Cyan (`#26D4EC`) → Ultraviolet Orchid (`#C074FC`)
  - **System Health & Repair:** Protection Sky (`#38BDF8`) → Emerald Pulse (`#26D498`)

### 3.3 Adaptive Navigation Shell (Edge-to-Edge)

- **Compact Width (Phones `< 600dp`):**
  - Open full-bleed ambient nebula canvas behind translucent status and navigation bars.
  - Compact top Liquid Glass status header: mode eyebrow + active privilege pill (`Standard` / `Shizuku` / `Root`) + settings button.
  - **Floating Bottom Liquid Glass Capsule Dock** sitting above gesture bar insets (`WindowInsets.navigationBars`), featuring a **physically simulated liquid-morphing active pill** (spring velocity drives horizontal stretch/gooey metaball elongation + subtle magnifying lens distortion over the active icon). Supports **horizontal finger-scrubbing** directly across tabs with per-tab micro-haptics (`CLOCK_TICK`).
- **Medium / Expanded Width (Tablets, Foldables, Landscape `>= 600dp`):**
  - Direct evolution of **Super Mac / Super Windows**: floating left **Liquid Glass Sidebar (`248dp`)** with brand mark, sliding liquid active pill, tool list, privilege status pill, and Settings anchor + open ambient right canvas.
  - **Foldable Tabletop / Book Posture:** Automatically adapts hero orb & storage map to hinge bounds (`FoldingFeature`) so nothing sits awkwardly across the crease.

### 3.4 Typography

- Use variable sans-serif typography (`Plus Jakarta Sans` or `Inter` bundled cleanly, with `IBM Plex Sans Arabic` / system Arabic fallback for Arabic RTL), honoring **dynamic font scaling up to `200%`**.
- **Tabular numerals (`fontFeatureSettings = "tnum"`)** on ALL byte sizes, percentages, counters, temperatures, voltages, and odometer readouts so numbers never jitter horizontally as they animate.
- Scale hierarchy: `Hero` (`30sp`–`34sp` Bold), `Title` (`22sp` Bold), `Heading` (`16sp` SemiBold), `Body` (`14sp` Regular/Medium), `Eyebrow` (`11sp` Bold uppercase tracked), `Micro` (`10sp`–`11sp` Medium).

---

## 4. Motion, Physics & Haptic Choreography (60 / 120Hz Locked)

Every animation must feel **alive, fluid, physically weighted, and calmer than noisy arcade UIs**.

### 4.1 Signature Hero 3D Liquid Glass Orb
- Rendered via procedural AGSL fragment shader (with pre-baked layered Canvas fallback on API <33).
- Features:
  - Translucent 3D refractive glass sphere with internal swirling mode-colored plasma/aurora currents.
  - Two angled, tilted thin glass orbital rings with traveling bright specular glints.
  - Gentle buoyant vertical breathing cycle (`±6dp`, `4.2s` sine).
  - **Gyroscope Tilt Coupling:** Subtly shifts internal caustic highlight and specular rim with real device tilt (low-pass filtered so it never jitters).
  - **Interactive Touch Response:** Touching/dragging the orb creates a liquid surface ripple, slight magnetic squash/pull toward the finger, and a delicate glass-chime haptic tick.
  - **Hero → Scan Morph:** Tapping the glowing circular `Scan` / `Map` CTA triggers a fluid **vortex-collapse → orbital-expansion** transition directly into the active scanner rings.

### 4.2 Upgraded Orbital Dual-Ring + Particle Scanner
- **Strictly NO bouncing linear bottom progress bars.**
- Centered open-canvas **Orbital Dual-Ring Scanner**:
  - Counter-rotating luminous gradient plasma arcs with tapered comet tails.
  - Sparse ambient energy motes drifting inward toward the core (capped count, zero per-frame object allocation).
  - Real-time rolling **odometer byte counter** (`AnimatedContent` sliding digits) showing verified junk/bytes discovered so far.
  - Single-line live current-path ticker (`middle` / `start` ellipsis, LTR-isolated in RTL) throttled cleanly (`~12Hz` updates) so text remains legible and never trashes layout.
- Below the rings: **Stacked Liquid Glass Stage Checklist Cards** entering with staggered spring physics (`dampingRatio = 0.78f`, `stiffness = 380f`):
  - **Completed:** Animated path-morphing emerald checkmark.
  - **Active:** Custom fluid 8-spoke / segmented orbital spinner.
  - **Pending:** Calm dotted glass ring.
- Keep **Cancel scan** immediately reachable and keep the navigation dock/sidebar fully interactive so users can switch modes while a background scan runs.

### 4.3 Clean Completion "Purge Wave" & Row Choreography
- When verified cleanup succeeds:
  - Expanding radial **Liquid Glass refraction shockwave** ripples outward from the `Clean` button across the canvas.
  - Cleaned rows smoothly collapse and fade out via `animateItem()` spring specs.
  - Storage telemetry ring smoothly sweeps to the updated free space with a celebratory rolling byte delta (`"Freed 2.48 GB"`).
  - Warm ascending haptic crescendo (`PRIMITIVE_LOW_TICK` → `PRIMITIVE_TICK` → `PRIMITIVE_CLICK`).

### 4.4 Shared Elements, Transitions & Tactile Micro-Interactions
- **`SharedTransitionLayout`:** Seamlessly morph category cards into detail lists, app icons into app detail headers, and Storage Lens sunburst wedges/bubbles into drilled-down folder headers.
- **Press Physics:** Every glass card/pill/CTA responds immediately with damped scale (`0.96f`), never shifting text layout coordinates on hover/focus.
- **Touch-Origin Specular Flare:** Pressing any glass surface illuminates a subtle radial light bloom originating directly at the touch coordinates.
- **Inertial Scrolling:** Native 120Hz Compose lazy lists with crisp edge-faded glass clipping under floating headers and docks (never overlapping behind illegible solid strips).
- **Semantic Haptic Grammar (`HapticEngine`):**
  - Subtle tick: checkbox toggle, filter switch, dock scrub step.
  - Crisp click: `Scan` / `Map` start, drill down.
  - Double warning pulse: opening inline coral destructive confirmation bar.
  - Soft thud: canceled action or blocked protected item.
  - Crescendo: verified cleanup/repair completion.
  - Always respect system haptic/vibration preferences and expose a toggle in Settings.

### 4.5 Power, Lifecycle & Frame-Budget Discipline
- Pause ALL continuous shader/animation loops (`LaunchedEffect` / `withFrameNanos`) when: app is backgrounded (`ON_STOP`), screen is off, scanner finishes and UI is idle/settled, or High-Contrast / Reduce Motion (`ANIMATOR_DURATION_SCALE == 0f`) is active.
- Zero `Bitmap` / `Paint` / `Path` / `Shader` allocations inside `DrawScope` or per-frame lambdas. Cache `Brush`, `Path`, and `RuntimeShader` instances using `remember` / `drawWithCache`.
- Use stable keys on every `LazyColumn` / `LazyGrid` item.
- Deregister `Sensor.TYPE_ROTATION_VECTOR` listener immediately in `ON_PAUSE` and throttle to `SENSOR_DELAY_GAME` only when on active visible glass screens.

---

## 5. 3-Tier Progressive Privilege Engine (`:core:privilege`)

Design a unified `PrivilegeProvider` interface so every feature cleanly adapts to available capabilities — **zero nagging, fully functional without root, and crystal-clear about what each tier unlocks**.

### Capability Matrix

| Capability | Tier 1: Standard | Tier 2: Shizuku / ADB (UID 2000) | Tier 3: Root (`libsu`) |
| --- | --- | --- | --- |
| Storage Lens (Internal/SD/OTG) | Full shared storage | + `/Android/data` & `/Android/obb` | + `/data/data` breakdown |
| Visible/App Cache Sizes | `StorageStatsManager` | Exact via `StorageStatsManager` + `dumpsys` | Exact |
| Clear All App Caches | Guided / Optional Accessibility | `pm trim-caches` instant | Instant + deeper cache paths |
| Orphaned Corpses | Shared storage + accessible paths | + `/Android/data`, `/Android/obb`, `/Android/media` | + `/data/data` & `/data/user_de` |
| Messenger / Duplicate / APK Scan | Full (`MANAGE_EXTERNAL_STORAGE`) | Full | Full |
| App Uninstall | System confirmation dialog | Silent batch uninstall | Silent batch uninstall |
| APK / Split-APK Backup | Full (public base/split APKs) | Full | Full (+ optional note on data) |
| System Bloatware Debloater | View & App Info shortcut | Reversible `pm uninstall -k --user 0` & `install-existing` | Reversible + deeper inspection |
| App Freezer (Disable/Enable) | View only | `pm disable-user --user 0` / `pm enable` | Full |
| ART / DexOpt Optimization | Info & recommendation | `cmd package compile -m speed-profile` | Full |
| `fstrim` Flash Maintenance | Unavailable (honest) | Conditional/OEM-dependent | Direct `fstrim` |
| Battery / Wake-Lock Deep Stats | `UsageStatsManager` + `BatteryManager` | + `dumpsys batterystats` / `alarm` | Full |

### Implementation Details
- **Tier 1 — Standard Permissions (Just-in-Time Requests):**
  - Never ambush users with 5 permission popups on launch. Request each permission contextually with a calm Liquid Glass rationale sheet explaining **why**, **what stays offline**, and **how to revoke**.
  - Support `MANAGE_EXTERNAL_STORAGE` (Android 11+), `READ_EXTERNAL_STORAGE`/`WRITE_EXTERNAL_STORAGE` (API 26–29), `PACKAGE_USAGE_STATS` (`StorageStatsManager` sizes + last-used dates), `REQUEST_DELETE_PACKAGES`, `QUERY_ALL_PACKAGES` (core functionality justification), and SAF tree grants fallback for scoped paths.
  - **Optional Accessibility Cache Helper:** Strictly opt-in, prominently disclosed (what it reads: only button labels on Android App Info screens to tap *"Clear cache"*; never reads messages/passwords/other apps; stops immediately on user touch or Back press; auto-stops on timeout).
- **Tier 2 — Shizuku Integration:**
  - Detect installed/running Shizuku status cleanly, show one-tap setup guide (Wireless Debugging pairing steps for Android 11+), and bind an isolated **AIDL `UserService`** running under shell UID `2000`.
  - Register `Shizuku.OnBinderReceivedListener`, `Shizuku.OnBinderDeadListener`, and `Shizuku.OnRequestPermissionResultListener`. Gracefully degrade back to Standard mid-session if Shizuku stops without crashing.
  - **Command Safety:** Never concatenate raw unsanitized file paths or package names into shell strings. Validate package names against strict regex `^[a-zA-Z][a-zA-Z0-9_]*(\.[a-zA-Z0-9_]+)+$`, use argument arrays (`ProcessBuilder` / typed AIDL RPCs), and enforce the exact same denylist inside the privileged `UserService` itself (defense in depth!).
- **Tier 3 — Root (`libsu`):**
  - Strictly opt-in in Settings → Privilege Hub. Never prompt for root automatically at startup.
  - Enforce the identical path/package denylist inside the root helper service. Even with root, hard-block `/system`, `/vendor`, `/product`, `/apex`, `/boot`, `/data/system`, and critical packages.

---

## 6. Complete Feature Specification (All 4 Modes)

### 6.1 Mode 1 — Smart Clean

#### Hero Landing State
- Living Violet→Magenta nebula canvas.
- Interactive **3D Liquid Glass Orb**.
- Headline: *"Everything your phone needs, in one scan"* + calm 1-line subtitle.
- 3 Glass Feature Pills: `One-click scan` · `Trash-first safety` · `100% offline`.
- **3 Live Telemetry Liquid Glass Rings** (real APIs, tabular numerals, smooth sweep):
  - **Storage** (`used / total` + `"X GB free"` via `StatFs` / `StorageStatsManager`)
  - **Memory** (real `ActivityManager.MemoryInfo` usage — **informational only, no fake "Boost" button!**)
  - **Battery** (`°C` temp + `%` + thermal status via `BatteryManager` / `PowerManager.getCurrentThermalStatus`)
- Large glowing circular **`Scan`** CTA directly on the open canvas with unclipped radial bloom halo and magnetic hover/press glow.
- Secondary subtle pill indicating current delete mode (`Trash Vault` default vs `Direct delete`).

#### Scan Stages (Orbital Dual-Ring + Stacked Checklist)
1. **System & App Caches** — Measuring visible caches & temp files
2. **Orphaned Corpses** — Cross-checking leftover folders against all profiles
3. **Social & Messenger** — Classifying caches, thumbnails & opt-in media
4. **APKs & Logs** — Finding obsolete installers, crash logs & empty dirs
5. **Duplicates & Archives** — Hashing exact matches & extracted archives

#### Cleaning Categories & Default Selection Rules

| Category | Safety Tag | Default Selected? | Details |
| --- | --- | --- | --- |
| **App Caches** | `Safe` | Yes (opt-out allowed) | Rebuilt automatically by apps; cleared via `pm trim-caches` (Shizuku/Root) or guided/Accessibility helper (Standard) |
| **Log Files, Crash Dumps & Temp** | `Safe` | Yes | `.log`, `.tmp`, `.temp`, `tombstones`, `.bak` cache temp patterns outside protected dirs |
| **Thumbnails & Cache Dirs** | `Safe` | Yes | `.thumbnails`, verified regenerable cache folders (note: explain gallery regenerates thumbnails briefly) |
| **Empty Folders** | `Safe` | Yes | Strictly bottom-up pruning excluding protected system/app-required dirs (`.nomedia` respected!) |
| **Obsolete / Installed APKs** | `Review` | **NO (opt-in)** | Compare APK `packageName` + `versionCode` + signature against installed apps: tag `Installed`, `Older version`, `Corrupted`, `Newer/Backup` (never auto-select newer/uninstalled APKs!) |
| **App Corpses (Leftovers)** | `Safe` (high confidence) / `Review` (heuristic) | High-confidence only if verified no match in ANY profile; ambiguous = **NO (opt-in)** | Matches folder names & package prefixes against complete installed-package inventory across ALL users/work/dual profiles |
| **Messenger & Social Cleaner** | Split: `Safe` vs `Review` | Caches/stickers-temp = Yes; **Sent media / voice notes / forwarded / statuses / old DB backups = NO (opt-in)** | Dedicated rules for WhatsApp, WhatsApp Business, Telegram, Signal, Instagram, TikTok, Discord, Messenger, Snapchat, Viber. **HARD-BLOCK current active encrypted chat databases (`msgstore.db.crypt*`) and key files.** Preview thumbnails before deletion! |
| **Exact Duplicate Files** | `Review` | **NO (opt-in)** | 3-stage pipeline: (1) group by exact file size, (2) BLAKE3/SHA-256 of first 64KB + last 64KB, (3) full streaming SHA-256. **Invariant: never allow selecting ALL copies in a duplicate group — always keep at least 1 copy (default keep oldest/original path in `DCIM`/`Documents`).** |
| **Near-Duplicate / Blurry Photos** *(optional toggle)* | `Review` | **NO (opt-in)** | Offline perceptual hash (dHash) + Laplacian blur variance on user-requested scan. Side-by-side comparison viewer before Trash. |
| **Duplicate Archives** | `Review` | **NO (opt-in)** | `.zip`, `.rar`, `.7z`, `.tar.gz` located beside a matching extracted folder whose size/file count verifies extraction. |
| **Large Forgotten Downloads / Old Recordings** | `Review` | **NO (opt-in)** | Configurable age threshold (30 / 60 / 90 days) & size threshold (10 / 50 / 100 MB). Never auto-selected. |

#### Trash-First Deletion & Super Quarantine Vault
- **Default Mode — Trash / Quarantine Vault:**
  - For `MediaStore` images/video/audio on API 30+, use official `MediaStore.createTrashRequest()` where appropriate so items appear natively in the system Trash.
  - For arbitrary files/archives/APKs/corpses, move safely into **Super Quarantine Vault** (private app-external/internal dir with Room ledger storing: `originalPath`, `vaultPath`, `sizeBytes`, `sha256`, `category`, `deletedAt`, `expiresAt = +30d`).
  - **Pre-flight Space Check:** Before copying across filesystems (e.g., SD Card → Internal), verify free bytes (`required * 1.15`). If `ENOSPC` / insufficient space, never corrupt or half-move — prompt the user to free space or explicitly choose Direct Delete.
  - **Quarantine Vault Screen:** Accessible from Smart Clean & Settings — shows countdown days, thumbnails, **Restore** (back to original path with conflict handling: rename vs skip), **Delete Now**, and **Empty Vault**.
- **Explicit Direct Delete Toggle:**
  - Visually turns delete confirmation coral with explicit text: *"Permanent delete enabled — files bypass Trash & Quarantine and cannot be recovered."*

---

### 6.2 Mode 2 — Apps (Uninstaller, Leftover Hunter, APK Backup & Debloater)

#### Inventory, Search & Filters
- Instant search by app name, package ID, or installer label (clear button + debounce).
- Filter capsule pills: `All` · `User` · `System` · `Bloatware` · `Disabled` · `Sideloaded` · `Unused 30d+` · `Unused 90d+`.
- Sort options: `A–Z` · `Total Size` · `App Size` · `Data Size` · `Cache Size` · `Last Used` · `Install Date`.
- Honest size display: exact `StorageStatsManager` breakdown (`App + Splits` / `User Data` / `Cache` / `External Media`) or `"~"` estimate when permission unavailable.

#### App Detail Sheet (Shared-Element Icon Morph)
- Displays icon, label, `packageName` (LTR, copyable), version name/code, `targetSdk`, `minSdk`, installer source (Play Store / F-Droid / Sideloaded / OEM), install & update timestamps, last used date.
- Color-coded visual storage bar breaking down **APK / Splits**, **App Data**, **Cache**, and **External (`/Android/data`, `/Android/obb`, `/Android/media`)**.
- Risk/Permission summary chips (Camera, Mic, Location, Contacts, SMS, Accessibility, Overlay, Unknown Sources).
- **Quick Actions:**
  - `Inspect Files` — preview every detected folder/corpse/cache/APK belonging to this app before touching anything.
  - `Backup APK` — export single APK or **Split-APK bundle (`.apks` / `.zip` with manifest)** to user-chosen folder (`Downloads/SuperAndroid/Backups` or SAF tree) with SHA-256 verification.
  - `Clear Cache` — instant via Shizuku/Root or guided Settings/Accessibility.
  - `Freeze / Unfreeze` *(Shizuku/Root)* — reversible `pm disable-user`.
  - `App Info` — deep-link to official Android App Info.
  - `Uninstall` — launches strict 2-step flow below.

#### Two-Step Safe Uninstall & Separate Leftover Review
1. **Step 1 — Confirm Uninstall:** Inline frosted coral bar confirming app name, size, and optional checkbox *"Save APK backup first"*. Run uninstall via `PackageInstaller` (Standard) or silent IPC (Shizuku/Root).
2. **Post-Uninstall Verification:** Verify package is actually gone via `PackageManager`. Handle user-canceled system dialogs cleanly (never scan leftovers if user canceled!).
3. **Step 2 — Separate Leftover Review:** Only if removal succeeded, automatically scan shared storage, `/Android/data`, `/Android/obb`, `/Android/media` (and `/data/data` on Root) for verified leftovers. Present results with **all candidates opt-in**, separate **Confirm Leftover Removal** bar, delete (Trash/Vault default), verify, and report summary.

#### Batch Uninstall & Reversible System Debloater (Shizuku / Root)
- **Batch Uninstall:** Multi-select user apps → optional APK backup → summary confirmation → sequential execution with calm progress counter (`3 of 12`) and per-app success/failure ledger.
- **Curated UAD-Style Debloater** *(offline bundled JSON catalog inside `:core:domain`)*:
  - Strictly categorized:
    - `Recommended` (safe carrier/OEM promo bloatware)
    - `Advanced` (optional OEM features — clear impact description)
    - `Expert` (power-user only — extra warning confirmation)
    - `Critical` (**hard-blocked**, impossible to remove even on Root!)
  - Shows human-readable description of **what breaks** if removed.
  - Uses reversible `pm uninstall -k --user 0` (keeps data so restore is painless) or `pm disable-user --user 0`.
  - **Restore Center:** Tracks every disabled/debloated package in Room with 1-tap `cmd package install-existing <pkg>` / `pm enable <pkg>`. Also lets users **export/import a Debloat Profile JSON** for backup after OS updates.

---

### 6.3 Mode 3 — Storage Lens (Disk Analyzer)

#### Hero Landing
- Cyan→Orchid nebula + floating 3D Glass Orb + volume selector glass pills (`Internal`, `SD Card`, `USB OTG`) with real capacity rings + glowing circular **`Map`** CTA.

#### Parallel Symlink-Safe Walker
- Bounded coroutine fan-out across top-level directories using `Os.lstat()` / `Os.stat()`.
- **Mandatory loop prevention:** Maintain visited `(st_dev, st_ino)` inode set, skip symbolic links (`S_ISLNK`), avoid double-counting `/sdcard` vs `/storage/emulated/0`, and avoid recursing across mount points unless explicitly selected.
- Live cancellable scan with honest stage progression (`Volume Layout` → `Top Folders` → `Parallel Sizing` → `Ranking Files`).

#### Interactive Visualizations & Views
- **Glass Sunburst / Bubble Lens View:** Interactive concentric arc sunburst (or fluid packed glass bubbles) rendered with smooth `Canvas` / AGSL specular rims. Tap any segment to zoom smoothly with animated radial transition; long-press for quick actions.
- **View Tabs:** `Visual Map` · `Folders` · `Large Files` · `File Types` (Images / Videos / Audio / APKs / Archives / Documents / Other) · `Untouched (90d+ / 1yr+)`.
- **Navigation & Actions:** Interactive Liquid Glass breadcrumb bar, `Up`, double-tap/tap drill-down, `Open / Preview` via secure `FileProvider`, `Share`, `Add to Whitelist`, `Move to Trash / Quarantine`, and clear badges for `Protected` / `System (read-only)` / `Open inside`.
- **Honest OS Accounting:** Clearly display the difference between **Total Hardware Capacity** (e.g., 256 GB), **User-Accessible Space**, and **System / Firmware / Reserved** space — never fake a folder for unreachable `/system`.

---

### 6.4 Mode 4 — System Health & Repair

Honest, real Android diagnostics and verifiable fixes — zero fake registry/DLL gimmicks from Windows.

#### Diagnostic Categories
1. **Package & Runtime Integrity:**
   - Detect disabled/outdated critical runtime providers (`Android System WebView`, `Google Play Services`, `Google Play Store`, `Media Storage`, `Download Manager`).
   - Detect broken/orphaned `PackageInstaller` staged sessions (cleanable via Shizuku/Root) and apps targeting critically deprecated APIs (`targetSdk < 28`).
   - Verify active default Launcher & IME are healthy.
2. **Storage & MediaStore Health:**
   - Warn honestly when internal storage `< 10%` free (critical `< 5%` — degrades UFS/eMMC wear leveling & causes crashes).
   - Detect orphaned/broken `MediaStore` entries pointing to missing files; offer safe **Re-index Media** (`MediaScannerConnection`).
   - Flash storage `fstrim` status/action *(Root, or supported Shizuku OEMs — clearly marked unavailable otherwise)*.
3. **Battery & Thermal Diagnostics:**
   - Real telemetry: battery health enum, temperature (`°C`), voltage (`mV`), charge counter, instantaneous current (`µA` → estimated wattage), cycle count (API 34+), thermal throttling level (`THERMAL_STATUS_*`).
   - Surface top high-usage / background-active apps via `UsageStatsManager` (and `dumpsys batterystats` wakeup counts on Shizuku/Root).
   - 1-tap deep-links directly to Android's official **Battery Optimization** / **Background Restriction** page for each offender.
4. **Privacy & Special-Access Audit:**
   - List every non-system app holding sensitive special permissions: **All Files Access**, **Accessibility Service**, **Notification Listener**, **Device Admin**, **Install Unknown Apps**, **Display Over Other Apps**, **Background Location**, **Write System Settings**.
   - Check OS security patch date age, Private DNS state, Developer Options / USB Debugging active warning (friendly informational pill), and unverified sideloaded apps.
   - 1-tap deep-link to exact system Settings screen to review or revoke.
5. **ART / DexOpt Compilation Optimizer *(Shizuku / Root)*:**
   - Inspect app compilation status (`verify` vs `speed-profile` vs `speed`).
   - Optionally trigger official Android `cmd package compile -m speed-profile -f <pkg>` (or changed/recently updated apps) with honest explanation: *"Re-runs Android's own ahead-of-time profile compiler — may temporarily warm the phone and use battery; best run while charging."*
6. **Official System Shortcuts:**
   - Clean glass grid linking directly to Android's native **System Update**, **Network Reset**, **App Preferences Reset**, **Storage Manager**, **DNS Settings**, and **Play Protect / Security**.

---

## 7. Safety, Trust & Protected Path Invariants

Implement these rules inside `:core:domain` as **pure, heavily unit-tested guards**, and enforce them again inside every privileged backend (`UserService` & `libsu` helper):

### Hard-Blocked Paths (NEVER Delete, NEVER Modify)
- System / kernel / firmware mounts: `/system`, `/system_ext`, `/vendor`, `/product`, `/odm`, `/apex`, `/boot`, `/recovery`, `/proc`, `/sys`, `/dev`, `/acct`, `/config`, `/oem`, `/metadata`, `/mnt`, `/efs`, `/persist`.
- Core Android state: `/data/system`, `/data/misc/keystore`, `/data/misc/keychain`, `/data/misc/vold`, `/data/property`, `/data/drm`.
- Shared-storage root & essential top-level folders (contents may be individually reviewed where policy permits, **the root directory itself is NEVER deleted**): `/storage/emulated/0`, `DCIM`, `DCIM/Camera`, `Pictures`, `Movies`, `Music`, `Documents`, `Download`, `Alarms`, `Notifications`, `Ringtones`, `Podcasts`, `Audiobooks`, `Recordings`, `Android`, `Android/data`, `Android/obb`, `Android/media`.
- Active encrypted messenger databases & key files: `msgstore.db*`, `wa.db*`, `*.crypt12`, `*.crypt14`, `*.crypt15`, `key`, `signal.db*`, `tgdata/*` (unless specifically a verified cache folder like `Telegram/Telegram Images` cache vs user media).
- Super Android's own Quarantine Vault & APK Backup directory (never scan or self-delete!).

### Hard-Blocked Critical Packages (NEVER Uninstall / NEVER Disable)
- `android`, `com.android.systemui`, `com.android.settings`, `com.android.phone`, `com.android.server.telecom`, `com.android.providers.telephony`, `com.android.providers.settings`, `com.android.providers.contacts`, `com.android.providers.media`, `com.android.providers.media.module`, `com.android.packageinstaller`, `com.google.android.packageinstaller`, `com.android.permissioncontroller`, `com.google.android.permissioncontroller`, `com.android.keychain`, `com.android.shell`, `com.android.bluetooth`, `com.android.nfc`, `com.android.certinstaller`.
- **Dynamic Runtime Guards:** Resolve and hard-block the user's **currently active default Home Launcher**, **currently active default Keyboard (IME)**, **currently active default Dialer**, **currently active default SMS app**, and **current active WebView provider** (if no fallback exists).
- **Self-Guard:** Never allow Super Android to uninstall, freeze, or wipe itself.

### Confirmation & Verification Protocol
1. Every destructive batch computes an immutable `ActionPlan` containing exact paths/packages, byte total, item count, and deletion mode (`Trash` / `Quarantine` / `Permanent`).
2. User reviews and confirms via an **inline frosted coral confirmation bar** (or modal sheet on compact screens) requiring a deliberate tap — never accidentally triggered by double-tapping a row.
3. Duplicate taps while an action or scan is active are dropped via a coroutine `Mutex` / state-machine gate.
4. Execution runs off the main thread inside a `ForegroundService` with honest progress (`"Moving 14 of 42…"`) and post-execution verification checking `exists()` / `PackageManager` state.
5. Outcomes show exact counts: `Succeeded`, `Skipped (protected/symlink)`, `Failed (locked/denied)` with an expandable failure inspector.

### Whitelist / Exclusion Rules
- Users can exclude any folder, file, or app package permanently from Smart Clean, Corpse Hunter, Duplicates, and Health warnings. Persisted in Room with import/export support.

---

## 8. Complete Edge-Case & Real-World Android Use-Case Matrix

Handle ALL of these explicitly — do not treat them as afterthoughts:

| Scenario | Mandatory Handling |
| --- | --- |
| **Multi-User / Work Profile / Dual Apps** | Query installed packages across **ALL** accessible `UserHandle` profiles (Main, Work `ManagedProfile`, Samsung Dual Messenger, Xiaomi Dual Apps/Second Space, OnePlus Clone Apps). **NEVER** mark a folder belonging to a Work/Cloned app as an orphaned corpse! |
| **Android 11–16 Scoped Storage & `/Android/data` Restrictions** | Gracefully detect when `/Android/data` is blocked; show exact status badge (`Requires Shizuku` or `Restricted by Android`) instead of falsely showing `0 B` or crashing with `EACCES`. |
| **OEM Aggressive Background Killers** | Run long scans, hashing, backups, and cleans in a `ForegroundService` with low-noise notification, live byte progress, and `Cancel` action. Detect MIUI/HyperOS, One UI, ColorOS, FuntouchOS for honest guidance links (no deceptive battery tricks). |
| **Samsung Knox & My Files Trash** | Avoid touching Knox containers (`/data/knox`, secure folder); recognize Samsung Trash dirs so they aren't double-counted or corrupted. |
| **Shizuku Dies Mid-Operation** | Catch `DeadObjectException` + `OnBinderDeadListener`, abort in-flight IPC safely, preserve already-verified results, update privilege badge cleanly, offer 1-tap retry/downgrade. |
| **Permission Revoked Mid-Scan** | Catch `SecurityException` per directory, skip safely, surface partial-scan banner with exact reason instead of crashing. |
| **SD Card / USB OTG Unplugged Mid-Scan** | Listen to `Intent.ACTION_MEDIA_EJECT` / `ACTION_MEDIA_REMOVED`; cancel volume scan cleanly, navigate back to volume selector, show friendly toast/banner. |
| **Low Disk Space (`ENOSPC`) During Quarantine/Backup** | Pre-flight check (`needed * 1.15`). On failure, roll back temp partial copy immediately, never delete source file, show clear recovery dialog. |
| **Duplicate File Conflicts on Restore** | When restoring from Quarantine Vault and a new file exists at `originalPath`, offer: `Keep both (rename)` / `Skip` — never silently overwrite user files! |
| **Symlinks & Bind Mounts** | Check `Os.lstat()` before descending or deleting; track `(st_dev, st_ino)`. Treat `/sdcard` and `/storage/emulated/0` as canonical aliases to prevent double-counting. |
| **Huge Directories (50k+ files)** | Bounded streaming traversal (never load all `File` objects into RAM at once), emit batched progress snapshots (`~12Hz`), handle `OutOfMemoryError` gracefully in duplicate hashing. |
| **App Updates / Process Death / Fold / Rotate** | Persist active scan/session snapshot metadata via `SavedStateHandle` + Room; re-attach cleanly to running `ForegroundService` after rotation, foldable unfold, or dark-theme toggle. |
| **0-Byte / Sparse / Cloud Placeholder Files** | Detect `st_blocks * 512` actual disk usage vs logical `st_size` where supported; never falsely report Google Photos cloud stubs or sparse files as wasting full logical GBs. |
| **Corrupted APKs & Split Bundles** | Wrap `getPackageArchiveInfo` in safe error handling; flag unreadable APKs as `Corrupted` (still opt-in!) without crashing scanner. |
| **RTL / Long Arabic & Path Strings** | Isolate paths, package IDs, and version strings with `BidiFormatter` / LTR spans; handle middle ellipsis cleanly so filenames keep their extensions visible. |
| **Accessibility & Large Fonts (`200%`)** | Reflow dense rows/pills gracefully onto multiple lines when font scale `>= 1.3x`; never clip text or overlap trailing checkboxes/sizes; maintain `>= 48dp` touch targets. |
| **Full UI State Coverage** | Every single mode MUST implement: (1) Hero Landing, (2) Permission/Privilege Onboarding, (3) Orbital Scanning + Cancel, (4) Results Workspace, (5) Empty / Filtered-Empty, (6) Healthy / All-Clean, (7) Inline Coral Confirmation, (8) Calm Inline Busy Spinner, (9) Partial-Failure Inspector, (10) Quarantine/Restore Sheet, (11) Error Recovery State. |

---

## 9. Localization, BiDi / RTL & Accessibility

1. **String Discipline:** ZERO hardcoded user-facing strings anywhere in Kotlin/Compose code. Every label, button, error, stage description, accessibility `contentDescription`, and pluralized quantity lives in:
   - `res/values/strings.xml` (English — source of truth)
   - `res/values-ar/strings.xml` (Natural Modern Standard Arabic — full parity, correct Arabic plurals `zero`/`one`/`two`/`few`/`many`/`other`)
2. **In-App Language Switcher:** Allow switching `System Default` / `English` / `العربية` cleanly via `AppCompatDelegate.setApplicationLocales()` (API 33+ native per-app language integration).
3. **BiDi / RTL Rules:**
   - Mirror layout direction, directional icons (back/forward chevrons, progress sweeps), and dock/sidebar placement automatically.
   - Always render file paths (`/storage/emulated/0/...`), package IDs (`com.example.app`), versions, and byte values (`2.48 GB`) in **LTR** isolated spans so punctuation never scrambles inside Arabic text.
4. **TalkBack & Keyboard/Switch Control:**
   - Meaningful `semantics` labels, `Role.Checkbox` / `Role.Tab` / `Role.Button`, `liveRegion = LiveRegionMode.Polite` for scan completion & confirmation bar announcements, logical focus traversal order for Bluetooth keyboards / Android Desktop mode / tablets.
5. **Contrast & Motion:**
   - `>= 4.5:1` contrast on every glass surface via Adaptive Luminance Contrast Guard.
   - Honor `Settings.Global.ANIMATOR_DURATION_SCALE == 0` for instant non-animated transitions + High-Contrast mode disabling refraction/nebula glows.

---

## 10. Phased Implementation Roadmap

Execute cleanly in order. Verify compilation and tests at the end of every phase before advancing.

- **Phase 1 — Foundation, Liquid Glass Engine & Adaptive Shell**
  - Scaffold multi-module Gradle project (`compileSdk 36`, `minSdk 26`, version catalog `libs.versions.toml`, `ktlint`, `detekt`).
  - Build `:core:liquidglass` (AGSL nebula shader, SDF refraction/dispersion glass shader, gyroscope tilt sensor hook with lifecycle pause, 3-tier fallback, luminance contrast guard).
  - Build `:core:designsystem` (Obsidian & Porcelain palettes, High-Contrast, typography, `HapticEngine`, 3D Liquid Glass Orb, Orbital Dual-Ring Scanner, Floating Liquid Capsule Dock with scrubbing pill, Adaptive Left Sidebar for tablets/foldables).
  - Build bilingual `values/strings.xml` & `values-ar/strings.xml` baseline.

- **Phase 2 — Domain Core, Safety Guards, Interop & Privilege Engine**
  - Build `:core:domain` pure Kotlin models, hard-blocked path/package denylists, dynamic runtime guards, corpse-matching heuristics, 3-stage duplicate hasher, APK analyzer, UAD-style offline debloater catalog, comprehensive JVM unit tests.
  - Build `:core:android-interop` (`Os.lstat` symlink-safe parallel walker, `StorageStatsManager`, `PackageManager` multi-profile inventory, `PackageInstaller`, `MediaStore`, `StatFs`, `BatteryManager`, `UsageStatsManager`).
  - Build `:core:privilege` (`StandardBackend`, `ShizukuBackend` + AIDL `UserService`, `RootBackend` via `libsu`, defense-in-depth denylist enforcement, binder-death recovery).
  - Build `:core:data` (Room schema, DataStore prefs, Quarantine Vault engine with pre-flight space check, APK/Split-APK backup manager).

- **Phase 3 — Smart Clean + Quarantine Vault**
  - Hero landing with live telemetry rings & 3D Orb → vortex transition → orbital scan with `ForegroundService` & live cancellation.
  - Category review Workspace, Messenger & Social split cleaner, Obsolete APK classifier, Duplicate file viewer (guaranteed keep-one invariant), Optional near-duplicate photo comparison, Quarantine Vault restore/expiry UI.

- **Phase 4 — Apps Manager, Leftover Hunter, Backup & Debloater**
  - Fast searchable/filterable/sortable app list with icon caching & shared-element detail sheet.
  - APK & Split-APK backup exporter.
  - 2-step safe uninstall + post-uninstall verification + separate opt-in leftover review.
  - Batch uninstall, reversible UAD-tier Debloater, App Freezer, Restore Center, and JSON profile export/import.

- **Phase 5 — Storage Lens**
  - Volume selector (`Internal`, `SD Card`, `USB OTG`) with hot-unplug handling.
  - Parallel `Os.lstat` walker + interactive Liquid Glass Sunburst/Bubble map + Folders/Large Files/Types/Untouched tabs + breadcrumb drill-down + `FileProvider` open/share + whitelist + Trash.

- **Phase 6 — System Health & Repair**
  - Package & runtime integrity checks, broken install session detector, MediaStore health & re-index, Battery & Thermal diagnostics with deep-links, Privacy & Special-Access audit, ART/DexOpt optimizer (Shizuku/Root), official Android settings shortcuts.

- **Phase 7 — Hardening, Profiling, Accessibility & Verification**
  - Macrobenchmark + Baseline Profile generation verifying `< 8.3ms` frame pacing on 120Hz (or `< 16.6ms` on 60Hz) and smooth cold start.
  - Full RTL Arabic audit, TalkBack audit, `200%` font-scale audit, High-Contrast audit, Reduce Motion audit, Low-RAM/API-26 fallback verification, Shizuku-death & permission-revocation chaos testing, `16KB` page-size check.

---

## 11. Verification & Definition of Done

### Mandatory Checks Before Completion

```bash
./gradlew ktlintCheck detekt lint
./gradlew testDebugUnitTest
./gradlew connectedDebugAndroidTest   # Using synthetic disposable fixtures ONLY
./gradlew :benchmark:connectedReleaseAndroidTest
./gradlew assembleDebug assembleRelease
```

### Synthetic Fixture Safety Rule
- **NEVER** run destructive unit or instrumentation tests against real user photos, downloads, installed apps, or messenger data.
- Create isolated disposable temp directories, synthetic duplicate files, fake symlink cycles, fake APK fixtures, and mock `PrivilegeProvider` implementations for all automated destructive tests.

### Release Acceptance Checklist
- [ ] Zero snake-oil features, zero ads, zero telemetry, zero hardcoded UI strings.
- [ ] All 4 modes fully implemented with all 11 UI states covered.
- [ ] Full AGSL Liquid Glass renders cleanly on API 33+, gracefully degrades on API 31–32 and API 26–30, honors High-Contrast and Reduce Motion, pauses loops when idle/backgrounded.
- [ ] Floating Liquid Glass Capsule Dock (phones) and Floating Left Sidebar (tablets/foldables) both smooth with scrubbing/sliding liquid pill and edge-to-edge insets.
- [ ] 3-Tier Privilege Engine handles Standard seamlessly, Shizuku AIDL `UserService` with binder-death recovery, and optional Root — all enforcing the identical hard-blocked denylist.
- [ ] Separate confirmations for uninstall vs leftover cleanup; Trash/Quarantine default; permanent delete explicit toggle with coral warning.
- [ ] Multi-user / Work Profile / Dual Apps never misclassified as corpses; symlinks and bind mounts never traversed or looped.
- [ ] Full English + Arabic RTL parity with LTR isolation for paths, package IDs, and tabular byte readouts.
- [ ] 16KB page-size alignment verified; predictive back gesture works everywhere; clean release build passes all lint, static analysis, unit, and instrumentation checks.

---

## 12. Engineering Discipline & Output Style

- Work systematically phase by phase. Keep changes minimal, cohesive, well-named, and strictly inside module boundaries.
- Document non-obvious safety invariants, shader math, AIDL IPC ownership, and OEM workarounds with crisp **English comments**.
- Write git commits in English imperative style with focused scopes and **zero AI co-author trailers**.
- Never fake success: if a test, device tier (e.g., Shizuku, Root, physical 120Hz device), or Android SDK feature could not be verified locally, state explicitly what was verified and what remains unverified.
