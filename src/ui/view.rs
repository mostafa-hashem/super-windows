use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use super::gdiplus::{self, GlowStyle, Graphics, LiquidGlassStyle, ScannerStyle};
use super::glass::{self, Animator, Canvas, ClipGuard, Color, Rect, Theme, mix};
use super::native::{font_with_face, has_font_family};
use super::surface::{self, Backbuffer, BackdropCache, GlowBlit, OrbCache, TelemetryRingCache};
use crate::analyzer::{AnalyzerEntry, AnalyzerSnapshot};
use crate::cleaner::{CleanCategory, CleanItem, DeleteMode, PathProtection, SafetyLevel};
use crate::cleanup::{AppSizeReport, Candidate, Kind, PreviewItem};
use crate::inventory::{App, Identity, Uninstaller};
use crate::repair::{RepairAction, RepairCategory, RepairItem, RepairStatus};
use crate::strings as copy;
use crate::win::storage::{DriveInfo, SystemTelemetry};
use crate::win::{Handle, ScanProgressSnapshot, icons};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    #[default]
    SmartClean,
    Apps,
    DiskAnalyzer,
    SystemRepair,
}

impl Mode {
    pub const ALL: [Self; 4] = [
        Self::SmartClean,
        Self::Apps,
        Self::DiskAnalyzer,
        Self::SystemRepair,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::SmartClean => 0,
            Self::Apps => 1,
            Self::DiskAnalyzer => 2,
            Self::SystemRepair => 3,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::SmartClean => copy::MODE_CLEAN,
            Self::Apps => copy::MODE_APPS,
            Self::DiskAnalyzer => copy::MODE_ANALYZER,
            Self::SystemRepair => copy::MODE_REPAIR,
        }
    }

    pub const fn eyebrow(self) -> &'static str {
        match self {
            Self::SmartClean => copy::EYEBROW_CLEAN,
            Self::Apps => copy::EYEBROW_APPS,
            Self::DiskAnalyzer => copy::EYEBROW_ANALYZER,
            Self::SystemRepair => copy::EYEBROW_REPAIR,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Filter {
    #[default]
    All,
    Desktop,
    Store,
}

impl Filter {
    pub fn includes(self, app: &App) -> bool {
        match self {
            Self::All => true,
            Self::Desktop => app.classic(),
            Self::Store => !app.classic(),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => copy::ALL,
            Self::Desktop => copy::DESKTOP,
            Self::Store => copy::STORE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HitId {
    Nav(Mode),
    Admin,
    Settings,
    Portfolio,
    GitHub,
    HeroScan,
    CancelScan,
    Rescan,
    PrimaryAction,
    ConfirmYes,
    ConfirmNo,
    AppFilter(Filter),
    AppSort,
    AppClearSearch,
    AppTogglePreview,
    AppFinishReview,
    CleanCat(Option<CleanCategory>),
    CleanModeToggle,
    CleanSelectSafe,
    CleanClearSel,
    CleanExplore,
    CleanDiskTool,
    DiskDrive(usize),
    DiskViewFolders,
    DiskViewFiles,
    DiskUp,
    DiskOpen,
    DiskExplore,
    RepairCat(Option<RepairCategory>),
    RepairFindDll,
    RepairSelectAll,
    RepairClearSel,
    RepairCheckExe,
    RepairScanFolder,
    RepairSfc,
    Row(usize),
    RowCheck(usize),
    ScrollbarThumb,
    ScrollbarTrack,
}

impl HitId {
    pub fn key(self) -> u64 {
        match self {
            Self::Nav(m) => 10 + m.index() as u64,
            Self::Admin => 20,
            Self::Settings => 21,
            Self::Portfolio => 28,
            Self::GitHub => 29,
            Self::HeroScan => 22,
            Self::CancelScan => 23,
            Self::Rescan => 24,
            Self::PrimaryAction => 25,
            Self::ConfirmYes => 26,
            Self::ConfirmNo => 27,
            Self::AppFilter(f) => 30 + f as u64,
            Self::AppSort => 35,
            Self::AppClearSearch => 36,
            Self::AppTogglePreview => 37,
            Self::AppFinishReview => 38,
            Self::CleanCat(None) => 40,
            Self::CleanCat(Some(c)) => 41 + c as u64,
            Self::CleanModeToggle => 50,
            Self::CleanSelectSafe => 51,
            Self::CleanClearSel => 52,
            Self::CleanExplore => 53,
            Self::CleanDiskTool => 54,
            Self::DiskDrive(i) => 100 + i as u64,
            Self::DiskViewFolders => 60,
            Self::DiskViewFiles => 61,
            Self::DiskUp => 62,
            Self::DiskOpen => 64,
            Self::DiskExplore => 63,
            Self::RepairCat(None) => 70,
            Self::RepairCat(Some(c)) => 71 + c as u64,
            Self::RepairFindDll => 80,
            Self::RepairSelectAll => 81,
            Self::RepairClearSel => 82,
            Self::RepairCheckExe => 83,
            Self::RepairScanFolder => 84,
            Self::RepairSfc => 85,
            Self::Row(i) => 10_000 + i as u64,
            Self::RowCheck(i) => 20_000 + i as u64,
            Self::ScrollbarThumb => 90,
            Self::ScrollbarTrack => 91,
        }
    }

    pub fn is_interactive(self) -> bool {
        !matches!(self, Self::ScrollbarTrack)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct HitBox {
    pub id: HitId,
    pub rect: Rect,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SceneFrame {
    pub hits: Vec<HitBox>,
    pub list_viewport: Rect,
    pub content_height: i32,
    pub row_height: i32,
    pub scrollbar_track: Rect,
    pub scrollbar_thumb: Rect,
    pub sidebar_target_y: f32,
    pub hero_cta_center: Option<(i32, i32, i32)>,
    pub search_rect: Option<Rect>,
    pub dll_rect: Option<Rect>,
}

impl SceneFrame {
    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitBox> {
        for hit in self.hits.iter().rev() {
            if hit.rect.contains(x, y) {
                return Some(*hit);
            }
        }
        None
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_height - self.list_viewport.height()).max(0) as f32
    }

    fn push(&mut self, id: HitId, rect: Rect, enabled: bool) {
        if rect.width() > 0 && rect.height() > 0 {
            self.hits.push(HitBox { id, rect, enabled });
        }
    }
}

pub struct Fonts {
    pub small: Handle,
    pub small_bold: Handle,
    pub eyebrow: Handle,
    pub body: Handle,
    pub body_bold: Handle,
    pub heading: Handle,
    pub title: Handle,
    pub hero: Handle,
    pub scan_btn: Handle,
}

impl Fonts {
    pub fn new(dpi: i32) -> Self {
        let has_var = has_font_family("Segoe UI Variable Display");
        let display = if has_var {
            "Segoe UI Variable Display"
        } else {
            "Segoe UI"
        };
        let text = if has_var {
            "Segoe UI Variable Text"
        } else {
            "Segoe UI"
        };
        let small = if has_var {
            "Segoe UI Variable Small"
        } else {
            "Segoe UI"
        };
        Self {
            small: font_with_face(dpi, 9, 400, small),
            small_bold: font_with_face(dpi, 9, 600, small),
            eyebrow: font_with_face(dpi, 8, 700, small),
            body: font_with_face(dpi, 10, 400, text),
            body_bold: font_with_face(dpi, 10, 600, text),
            heading: font_with_face(dpi, 13, 600, display),
            title: font_with_face(dpi, 21, 700, display),
            hero: font_with_face(dpi, 28, 700, display),
            scan_btn: font_with_face(dpi, 16, 600, display),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for f in [
            self.small,
            self.small_bold,
            self.eyebrow,
            self.body,
            self.body_bold,
            self.heading,
            self.title,
            self.hero,
            self.scan_btn,
        ] {
            unsafe { super::native::DeleteObject(f) };
        }
    }
}

pub struct ConfirmView<'a> {
    pub title: &'a str,
    pub detail: &'a str,
}

pub struct ViewData<'a> {
    pub width: i32,
    pub height: i32,
    pub dpi: i32,
    pub mode: Mode,
    pub elevated: bool,
    pub telemetry: SystemTelemetry,
    pub status: &'a str,
    pub action_busy: bool,
    pub scanning: bool,
    pub scan_progress: Option<ScanProgressSnapshot>,
    pub can_cancel_scan: bool,
    pub sfc_running: bool,
    pub focused: Option<HitId>,
    pub confirm: Option<ConfirmView<'a>>,
    pub search_query: &'a str,
    pub search_focused: bool,
    pub dll_focused: bool,

    // Apps
    pub apps: &'a [App],
    pub apps_filtered: &'a [usize],
    pub app_icons: &'a HashMap<Identity, icons::Icon>,
    pub app_sizes: &'a HashMap<Identity, AppSizeReport>,
    pub fallback_app: Option<&'a icons::Icon>,
    pub fallback_msi: Option<&'a icons::Icon>,
    pub app_filter: Filter,
    pub app_sort_size: bool,
    pub app_selected: Option<usize>,
    pub app_preview_mode: bool,
    pub app_preview_items: &'a [PreviewItem],
    pub app_preview_loading: bool,
    pub app_reviewing: bool,
    pub app_review_items: &'a [Candidate],
    pub app_review_checked: &'a HashSet<usize>,
    pub apps_scanning_sizes: bool,

    // Smart Clean
    pub clean_scanned: bool,
    pub clean_items: &'a [CleanItem],
    pub clean_visible: &'a [usize],
    pub clean_checked: &'a HashSet<String>,
    pub clean_category: Option<CleanCategory>,
    pub clean_selected_row: Option<usize>,
    pub clean_mode: DeleteMode,

    // Disk Analyzer
    pub drives: &'a [DriveInfo],
    pub selected_drive: usize,
    pub snapshot: Option<&'a AnalyzerSnapshot>,
    pub showing_files: bool,
    pub disk_selected_row: Option<usize>,

    // System Repair
    pub repair_scanned: bool,
    pub repair_scanned_count: usize,
    pub repair_items: &'a [RepairItem],
    pub repair_visible: &'a [usize],
    pub repair_checked: &'a HashSet<String>,
    pub repair_category: Option<RepairCategory>,
    pub repair_selected_row: Option<usize>,
}

/// Synchronizes GDI and GDI+ writes on the shared 32-bit DIB backbuffer with zero per-frame allocation.
struct RenderCtx<'a> {
    dc: Handle,
    gfx_ref: Option<&'a Graphics>,
    gdi_dirty: Cell<bool>,
    gdip_dirty: Cell<bool>,
    theme: &'a Theme,
    fonts: &'a Fonts,
    orbs: &'a OrbCache,
    telemetry_rings: &'a TelemetryRingCache,
    anim: &'a Animator,
    data: &'a ViewData<'a>,
    accent_a: Color,
    accent_b: Color,
    dpi: i32,
}

impl<'a> RenderCtx<'a> {
    fn s(&self, v: i32) -> i32 {
        v * self.dpi / 96
    }

    fn hover(&self, id: HitId) -> f32 {
        self.anim.hover(id.key())
    }

    fn press(&self, id: HitId) -> f32 {
        self.anim.press(id.key())
    }

    fn is_focused(&self, id: HitId) -> bool {
        self.data.focused == Some(id)
    }

    /// Returns the persistent GDI+ context, flushing any prior GDI draws first.
    fn gfx(&self) -> Option<&'a Graphics> {
        let g = self.gfx_ref?;
        if self.gdi_dirty.get() {
            glass::gdi_flush();
            self.gdi_dirty.set(false);
        }
        self.gdip_dirty.set(true);
        Some(g)
    }

    /// Returns the GDI canvas handle, flushing any prior GDI+ draws first.
    fn gdi(&self) -> Canvas {
        if self.gdip_dirty.get() {
            if let Some(g) = self.gfx_ref {
                g.flush();
            }
            self.gdip_dirty.set(false);
        }
        self.gdi_dirty.set(true);
        Canvas(self.dc)
    }

    fn flush_all(&self) {
        if self.gdip_dirty.get() {
            if let Some(g) = self.gfx_ref {
                g.flush();
            }
            self.gdip_dirty.set(false);
        }
        if self.gdi_dirty.get() {
            glass::gdi_flush();
            self.gdi_dirty.set(false);
        }
    }

    fn begin_dual_clip(&self, rect: Rect) -> DualClipGuard<'a> {
        self.flush_all();
        let dc_clip = Canvas(self.dc).begin_clip(rect);
        if let Some(g) = self.gfx_ref {
            g.set_clip_rect(rect);
        }
        DualClipGuard {
            _dc_clip: dc_clip,
            gfx: self.gfx_ref,
        }
    }
}

struct DualClipGuard<'a> {
    _dc_clip: ClipGuard,
    gfx: Option<&'a Graphics>,
}

impl Drop for DualClipGuard<'_> {
    fn drop(&mut self) {
        if let Some(g) = self.gfx {
            g.reset_clip();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnIcon {
    None,
    Refresh,
    ChevronUp,
    Shield,
    Gear,
    Globe,
    GitBranch,
    DotEmerald,
    DotCoral,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LiquidTone {
    Clear,
    Emerald,
    Coral,
    Accent,
}

#[derive(Clone, Copy)]
struct PillOpts<'a> {
    id: HitId,
    rect: Rect,
    label: &'a str,
    icon: BtnIcon,
    tone: LiquidTone,
    active: bool,
    enabled: bool,
    danger: bool,
}

#[derive(Clone, Copy)]
struct DockBtn<'a> {
    id: HitId,
    label: &'a str,
    icon: BtnIcon,
    tone: LiquidTone,
    enabled: bool,
}

#[derive(Clone, Copy)]
struct HeaderBtn<'a> {
    id: HitId,
    label: &'a str,
    icon: BtnIcon,
    enabled: bool,
}

#[derive(Clone, Copy)]
struct SearchBoxOpts {
    rect: Rect,
    focused: bool,
    show_clear: bool,
}

#[derive(Clone, Copy)]
struct SegItem<'a> {
    id: HitId,
    label: &'a str,
    active: bool,
    enabled: bool,
}

#[derive(Clone, Copy)]
struct ActionBarOpts<'a> {
    rect: Rect,
    primary_label: &'a str,
    primary_enabled: bool,
    primary_danger: bool,
}

#[derive(Clone, Copy)]
struct ScrollGeom {
    viewport: Rect,
    row_h: i32,
    count: usize,
}

#[derive(Clone, Copy)]
struct LeftoverRowOpts<'a> {
    idx: usize,
    kind: Kind,
    location: &'a str,
    bytes: Option<u64>,
    show_check: bool,
    checked: bool,
}

#[derive(Clone, Copy)]
struct HeroMetrics {
    scale: f32,
    dpi: i32,
}

impl HeroMetrics {
    fn for_area(area: Rect, dpi: i32) -> Self {
        let scale = (area.height() as f32 / 690.0)
            .min(area.width() as f32 / 880.0)
            .clamp(0.84, 1.24);
        Self { scale, dpi }
    }

    fn hs(self, v: i32) -> i32 {
        (v as f32 * self.scale * (self.dpi as f32 / 96.0)).round() as i32
    }
}

#[derive(Default)]
pub struct Surfaces {
    pub backbuffer: Backbuffer,
    pub backdrop: BackdropCache,
    pub orbs: OrbCache,
    pub telemetry_rings: TelemetryRingCache,
}

pub fn nav_item_rect(dpi: i32, mode: Mode) -> Rect {
    let s = |v: i32| v * dpi / 96;
    let sb_left = s(14);
    let sb_top = s(14);
    let sb_w = s(232);
    let x = sb_left + s(12);
    let w = sb_w - s(24);
    let (y, h) = match mode {
        Mode::SmartClean => (sb_top + s(38), s(44)),
        Mode::Apps => (sb_top + s(130), s(42)),
        Mode::DiskAnalyzer => (sb_top + s(178), s(42)),
        Mode::SystemRepair => (sb_top + s(226), s(42)),
    };
    Rect::new(x, y, w, h)
}

fn sidebar_rect(height: i32, dpi: i32) -> Rect {
    let s = |v: i32| v * dpi / 96;
    Rect::new(s(14), s(14), s(232), (height - s(28)).max(s(200)))
}

fn content_rect(width: i32, height: i32, dpi: i32) -> Rect {
    let s = |v: i32| v * dpi / 96;
    let left = s(266);
    Rect::new(
        left,
        s(18),
        (width - left - s(22)).max(s(320)),
        (height - s(36)).max(s(320)),
    )
}

fn paint_static_backdrop(buf: &Backbuffer, mode: Mode, theme: &Theme, dpi: i32) {
    let s = |v: i32| v * dpi / 96;
    let full = Rect::new(0, 0, buf.width(), buf.height());
    let (accent_a, accent_b) = theme.mode_accents(mode.index());

    if theme.contrast {
        let c = Canvas(buf.dc());
        c.fill(full, theme.background);
        let sb = sidebar_rect(buf.height(), dpi);
        c.glass(sb, s(20), theme.border, theme.sidebar, theme.sidebar);
        buf.gdi_flush();
        return;
    }

    surface::paint_nebula_backdrop(buf, theme.background, accent_a, accent_b);
    buf.gdi_flush();
    if let Some(g) = buf.graphics() {
        let sb = sidebar_rect(buf.height(), dpi);
        g.glass_card(
            sb,
            s(20) as f32,
            gdiplus::argb(228, mix(theme.sidebar, accent_a, 0.04)),
            gdiplus::argb(238, mix(theme.sidebar, theme.background, 0.20)),
            gdiplus::white_argb(26),
            46,
        );
        g.flush();
    }
}

pub fn render_scene(
    target_dc: Handle,
    use_backbuffer: bool,
    theme: &Theme,
    fonts: &Fonts,
    surfaces: &mut Surfaces,
    anim: &Animator,
    data: &ViewData<'_>,
) -> SceneFrame {
    let mut frame = SceneFrame::default();
    let w = data.width.max(1);
    let h = data.height.max(1);
    let dc = if use_backbuffer {
        surfaces.backbuffer.dc()
    } else {
        target_dc
    };
    let gfx_ref = if use_backbuffer {
        surfaces.backbuffer.graphics()
    } else {
        None
    };

    let backdrop = &mut surfaces.backdrop;
    let orbs = &mut surfaces.orbs;
    let telemetry_rings = &mut surfaces.telemetry_rings;

    orbs.ensure(data.dpi, theme);
    backdrop.ensure(dc, w, h, data.mode.index(), theme.contrast, |buf| {
        paint_static_backdrop(buf, data.mode, theme, data.dpi);
    });
    backdrop.blit(dc, anim.mode_crossfade());

    let area = content_rect(w, h, data.dpi);
    let show_hero = is_hero_landing(data);
    if data.scanning {
        let s = |v: i32| v * data.dpi / 96;
        let outer_r = (area.height() as f32 * 0.27)
            .min(area.width() as f32 * 0.20)
            .clamp(s(96) as f32, s(164) as f32);
        orbs.ensure_hero_size(data.dpi, theme, (outer_r * 1.56).round() as i32);
    } else if show_hero {
        let hm = HeroMetrics::for_area(area, data.dpi);
        orbs.ensure_hero_size(data.dpi, theme, hm.hs(224));
        if data.mode != Mode::DiskAnalyzer {
            let tel = data.telemetry;
            let disk_pct = (tel.disk_used_ratio * 100.0).round().clamp(0.0, 100.0) as u8;
            telemetry_rings.ensure(
                data.dpi,
                theme,
                hm.hs(19),
                hm.hs(5).max(3),
                [disk_pct, tel.memory_load_percent, tel.cpu_load_percent],
            );
        }
    }

    let (accent_a, accent_b) = theme.mode_accents(data.mode.index());
    let ctx = RenderCtx {
        dc,
        gfx_ref,
        // Backdrop blit ran through GDI BitBlt/AlphaBlend.
        gdi_dirty: Cell::new(true),
        gdip_dirty: Cell::new(false),
        theme,
        fonts,
        orbs,
        telemetry_rings,
        anim,
        data,
        accent_a,
        accent_b,
        dpi: data.dpi,
    };

    let active_nav = nav_item_rect(data.dpi, data.mode);
    frame.sidebar_target_y = active_nav.top as f32;

    paint_sidebar(&ctx, &mut frame);

    if data.scanning {
        paint_scanning_stage(&ctx, area, &mut frame);
    } else if show_hero {
        paint_hero_landing(&ctx, area, &mut frame);
    } else {
        // Keep headers, toolbars, and native Edit search boxes stationary (zero MoveWindow jitter).
        // The smooth view_reveal glide runs strictly inside the clipped list viewport.
        match data.mode {
            Mode::SmartClean => paint_clean_workspace(&ctx, area, &mut frame),
            Mode::Apps => paint_apps_workspace(&ctx, area, &mut frame),
            Mode::DiskAnalyzer => paint_disk_workspace(&ctx, area, &mut frame),
            Mode::SystemRepair => paint_repair_workspace(&ctx, area, &mut frame),
        }
    }

    ctx.flush_all();
    frame
}

fn is_hero_landing(data: &ViewData<'_>) -> bool {
    if data.confirm.is_some() || data.action_busy || data.scanning {
        return false;
    }
    match data.mode {
        Mode::SmartClean => !data.clean_scanned,
        Mode::DiskAnalyzer => data.snapshot.is_none(),
        Mode::SystemRepair => !data.repair_scanned,
        Mode::Apps => false,
    }
}

fn paint_sidebar(ctx: &RenderCtx<'_>, frame: &mut SceneFrame) {
    let sb = sidebar_rect(ctx.data.height, ctx.dpi);
    let s = |v| ctx.s(v);
    let t = ctx.theme;

    // Clean Apple HIG hierarchy: brand lives solely in the window titlebar (zero duplication).
    ctx.gdi().text(
        Rect::new(sb.left + s(22), sb.top + s(18), sb.width() - s(44), s(16)),
        copy::SIDEBAR_OVERVIEW,
        ctx.fonts.eyebrow,
        mix(t.muted, t.sidebar, 0.2),
        false,
    );

    // Subtle hairline divider separating primary Overview from Tools.
    if !t.contrast
        && let Some(g) = ctx.gfx()
    {
        g.draw_line(
            (sb.left + s(20)) as f32,
            (sb.top + s(96)) as f32,
            (sb.right - s(20)) as f32,
            (sb.top + s(96)) as f32,
            gdiplus::white_argb(18),
            1.0,
        );
    }

    ctx.gdi().text(
        Rect::new(sb.left + s(22), sb.top + s(110), sb.width() - s(44), s(16)),
        copy::SIDEBAR_TOOLS,
        ctx.fonts.eyebrow,
        mix(t.muted, t.sidebar, 0.2),
        false,
    );

    // Damped-spring sliding active nav pill + velocity-reactive glowing left indicator bar.
    let sample_nav = nav_item_rect(ctx.dpi, ctx.data.mode);
    let pill = Rect::new(
        sample_nav.left,
        ctx.anim.sidebar_y.round() as i32,
        sample_nav.width(),
        sample_nav.height(),
    );
    if !t.contrast
        && let Some(g) = ctx.gfx()
    {
        g.glass_card(
            pill,
            s(12) as f32,
            gdiplus::argb(218, mix(t.raised, ctx.accent_a, 0.24)),
            gdiplus::argb(206, mix(t.surface, ctx.accent_b, 0.14)),
            gdiplus::white_argb(30),
            44,
        );
        let stretch = (ctx.anim.sidebar_velocity().abs() / 180.0).min(1.0) * s(10) as f32;
        let ind_h =
            (pill.height() - s(20) + stretch.round() as i32).clamp(s(14), pill.height() - s(8));
        let ind_y = pill.top + (pill.height() - ind_h) / 2;
        let ind = Rect::new(pill.left + s(5), ind_y, s(3).max(3), ind_h);
        g.fill_round_rect_gradient(
            ind,
            2.0,
            gdiplus::argb(255, ctx.accent_a),
            gdiplus::argb(255, ctx.accent_b),
            true,
        );
    } else {
        ctx.gdi().glass(pill, s(12), t.accent, t.raised, t.surface);
    }

    let can_switch = !ctx.data.action_busy && !ctx.data.app_reviewing && ctx.data.confirm.is_none();
    for mode in Mode::ALL {
        let r = nav_item_rect(ctx.dpi, mode);
        let id = HitId::Nav(mode);
        let active = ctx.data.mode == mode;
        let hov = ctx.hover(id);
        frame.push(id, r, can_switch);

        if !active
            && hov > 0.02
            && !t.contrast
            && let Some(g) = ctx.gfx()
        {
            let alpha = (hov * 96.0).round() as u8;
            g.fill_round_rect(r, s(12) as f32, gdiplus::argb(alpha, t.raised));
        }
        if ctx.is_focused(id)
            && !t.contrast
            && let Some(g) = ctx.gfx()
        {
            g.stroke_round_rect(r, s(12) as f32, gdiplus::argb(200, ctx.accent_a), 1.4);
        }

        let icon_cx = r.left + s(24);
        let icon_cy = r.top + r.height() / 2;
        if !t.contrast {
            ctx.orbs
                .draw_nav(ctx.gdi().0, mode.index(), icon_cx, icon_cy);
        }

        let badge = nav_badge(ctx.data, mode);
        let badge_w = if badge.is_some() { s(58) } else { 0 };
        let label_color = if active {
            t.text
        } else if can_switch {
            mix(t.muted, t.text, 0.32 + hov * 0.68)
        } else {
            mix(t.muted, t.sidebar, 0.35)
        };
        ctx.gdi().text(
            Rect::new(
                r.left + s(44),
                r.top,
                r.width() - s(52) - badge_w,
                r.height(),
            ),
            mode.label(),
            if active {
                ctx.fonts.body_bold
            } else {
                ctx.fonts.body
            },
            label_color,
            false,
        );
        if let Some(text) = badge {
            let bw = if text.len() > 4 { s(56) } else { s(34) };
            let br = Rect::new(
                r.right - bw - s(8),
                r.top + (r.height() - s(20)) / 2,
                bw,
                s(20),
            );
            let (bg, ink) = match mode {
                Mode::SystemRepair => (mix(t.surface, t.danger, 0.28), t.danger),
                _ => (mix(t.field, t.raised, 0.85), t.text),
            };
            if !t.contrast
                && let Some(g) = ctx.gfx()
            {
                g.glass_card(
                    br,
                    s(10) as f32,
                    gdiplus::argb(230, bg),
                    gdiplus::argb(230, bg),
                    gdiplus::white_argb(24),
                    18,
                );
            } else {
                ctx.gdi().glass(br, s(10), mix(t.border, bg, 0.4), bg, bg);
            }
            ctx.gdi().text(br, &text, ctx.fonts.eyebrow, ink, true);
        }
    }

    // Utility pills above live monitor.
    let links_h = s(32);
    let links_y = sb.bottom - links_h - s(12);
    let mon_h = s(106);
    let mon_rect = Rect::new(
        sb.left + s(12),
        links_y - s(8) - mon_h,
        sb.width() - s(24),
        mon_h,
    );
    let util_y = mon_rect.top - s(42);
    let util_gap = s(6);
    let half_w = (mon_rect.width() - util_gap) / 2;
    let right_w = mon_rect.width() - util_gap - half_w;
    let admin_rect = Rect::new(mon_rect.left, util_y, half_w, s(32));
    let set_rect = Rect::new(admin_rect.right + util_gap, util_y, right_w, s(32));
    draw_liquid_glass_button(
        ctx,
        PillOpts {
            id: HitId::Admin,
            rect: admin_rect,
            label: copy::ADMIN_BADGE,
            icon: BtnIcon::Shield,
            tone: if ctx.data.elevated {
                LiquidTone::Emerald
            } else {
                LiquidTone::Clear
            },
            active: ctx.data.elevated,
            enabled: can_switch && !ctx.data.elevated,
            danger: false,
        },
        frame,
    );
    draw_liquid_glass_button(
        ctx,
        PillOpts {
            id: HitId::Settings,
            rect: set_rect,
            label: copy::SIDEBAR_SETTINGS,
            icon: BtnIcon::Gear,
            tone: LiquidTone::Clear,
            active: false,
            enabled: true,
            danger: false,
        },
        frame,
    );

    // Bottom Live System Health Card (quiet obsidian glass).
    if !t.contrast
        && let Some(g) = ctx.gfx()
    {
        g.glass_card(
            mon_rect,
            s(14) as f32,
            gdiplus::argb(176, t.field),
            gdiplus::argb(212, mix(t.field, t.background, 0.42)),
            gdiplus::white_argb(22),
            24,
        );
    } else {
        ctx.gdi().glass(mon_rect, s(14), t.border, t.field, t.field);
    }
    let tel = ctx.data.telemetry;
    let bars = [
        (
            copy::TELEMETRY_DISK,
            copy::telemetry_disk_sub(tel.disk_free_bytes),
            tel.disk_used_ratio,
            t.info,
            mix(t.info, t.success, 0.35),
        ),
        (
            copy::TELEMETRY_MEMORY,
            format!("{}%", tel.memory_load_percent),
            tel.memory_load_percent as f32 / 100.0,
            mix(t.accent, t.info, 0.2),
            mix(t.accent, t.danger, 0.45),
        ),
        (
            copy::TELEMETRY_CPU,
            format!("{}%", tel.cpu_load_percent),
            tel.cpu_load_percent as f32 / 100.0,
            t.warning,
            mix(t.warning, t.danger, 0.48),
        ),
    ];
    for (idx, (label, val, ratio, c1, c2)) in bars.into_iter().enumerate() {
        let y = mon_rect.top + s(13) + idx as i32 * s(30);
        let x = mon_rect.left + s(12);
        let w = mon_rect.width() - s(24);
        ctx.gdi().text(
            Rect::new(x, y, w / 2, s(14)),
            label,
            ctx.fonts.small_bold,
            c1,
            false,
        );
        ctx.gdi().text_right(
            Rect::new(x + w / 2, y, w / 2, s(14)),
            &val,
            ctx.fonts.small,
            t.muted,
        );
        let track = Rect::new(x, y + s(17), w, s(4).max(3));
        let fill_w = (w as f32 * ratio.clamp(0.0, 1.0)).round() as i32;
        if !t.contrast
            && let Some(g) = ctx.gfx()
        {
            g.fill_round_rect(track, s(2) as f32, gdiplus::white_argb(20));
            if fill_w > 0 {
                let fill = Rect::new(track.left, track.top, fill_w.max(s(4)), track.height());
                g.fill_round_rect_gradient(
                    fill,
                    s(2) as f32,
                    gdiplus::argb(255, c1),
                    gdiplus::argb(255, c2),
                    false,
                );
            }
        } else {
            ctx.gdi()
                .round(track, s(2), mix(t.background, t.border, 0.35));
            if fill_w > 0 {
                ctx.gdi().round(
                    Rect::new(track.left, track.top, fill_w.max(s(4)), track.height()),
                    s(2),
                    c1,
                );
            }
        }
    }

    // External project and portfolio links footer row.
    let portfolio_rect = Rect::new(mon_rect.left, links_y, half_w, links_h);
    let github_rect = Rect::new(portfolio_rect.right + util_gap, links_y, right_w, links_h);
    draw_liquid_glass_button(
        ctx,
        PillOpts {
            id: HitId::Portfolio,
            rect: portfolio_rect,
            label: copy::SIDEBAR_PORTFOLIO,
            icon: BtnIcon::Globe,
            tone: LiquidTone::Clear,
            active: false,
            enabled: true,
            danger: false,
        },
        frame,
    );
    draw_liquid_glass_button(
        ctx,
        PillOpts {
            id: HitId::GitHub,
            rect: github_rect,
            label: copy::SIDEBAR_GITHUB,
            icon: BtnIcon::GitBranch,
            tone: LiquidTone::Clear,
            active: false,
            enabled: true,
            danger: false,
        },
        frame,
    );
}

fn nav_badge(data: &ViewData<'_>, mode: Mode) -> Option<String> {
    match mode {
        Mode::SmartClean if data.clean_scanned && !data.clean_items.is_empty() => {
            let total: u64 = data.clean_items.iter().map(|i| i.bytes).sum();
            Some(copy::format_bytes(total))
        }
        Mode::Apps if !data.apps.is_empty() => Some(data.apps.len().to_string()),
        Mode::SystemRepair if data.repair_scanned && !data.repair_items.is_empty() => {
            Some(data.repair_items.len().to_string())
        }
        _ => None,
    }
}

fn paint_hero_landing(ctx: &RenderCtx<'_>, area: Rect, frame: &mut SceneFrame) {
    let hm = HeroMetrics::for_area(area, ctx.dpi);
    let hs = |v| hm.hs(v);
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let cx = area.left + area.width() / 2;
    let block_h = hs(560);
    let top = area.top + ((area.height() - block_h) / 2).max(s(6));

    // Graceful staggered entrance reveals (orb -> typography -> chips/cards -> CTA).
    let r_orb = ctx.anim.view_reveal_stagger(0.0);
    let r_text = ctx.anim.view_reveal_stagger(0.12);
    let r_cards = ctx.anim.view_reveal_stagger(0.22);
    let r_cta = ctx.anim.view_reveal_stagger(0.30);
    let orb_enter_y = ((1.0 - r_orb) * s(12) as f32).round() as i32;
    let text_enter_y = ((1.0 - r_text) * s(14) as f32).round() as i32;
    let cards_enter_y = ((1.0 - r_cards) * s(16) as f32).round() as i32;
    let cta_enter_y = ((1.0 - r_cta) * s(18) as f32).round() as i32;

    let elapsed = ctx.anim.elapsed_secs(t.motion_enabled);
    let bob_norm = if t.motion_enabled {
        (elapsed * 1.65).sin()
    } else {
        0.0
    };
    let bob = bob_norm * (hs(8) as f32);
    let orb_base_cy = top + hs(100) + orb_enter_y;

    // Silky 3D cursor parallax on the centerpiece orb and bokeh motes.
    let (par_x, par_y) = if t.motion_enabled
        && let Some((mx, my)) = ctx.anim.cursor_smooth()
    {
        let nx = ((mx - cx as f32) / (area.width() as f32 * 0.5).max(1.0)).clamp(-1.0, 1.0);
        let ny =
            ((my - orb_base_cy as f32) / (area.height() as f32 * 0.5).max(1.0)).clamp(-1.0, 1.0);
        (nx, ny)
    } else {
        (0.0, 0.0)
    };
    let orb_px = (par_x * hs(6) as f32).round() as i32;
    let orb_py = (par_y * hs(4) as f32).round() as i32;
    let mote_px = (par_x * hs(11) as f32).round() as i32;
    let mote_py = (par_y * hs(7) as f32).round() as i32;
    let orb_cx = cx + orb_px;
    let orb_cy = orb_base_cy + bob.round() as i32 + orb_py;
    let mode_idx = ctx.data.mode.index();

    if !t.contrast {
        // Luminous VisionOS-inspired breathing aurora (no harsh static geometric ellipses).
        let aura_pulse = 0.5 + 0.5 * (elapsed * 1.35).sin();
        let p_alpha = ((74.0 + aura_pulse * 32.0) * r_orb).round() as u8;
        let s_alpha = ((52.0 + (1.0 - aura_pulse) * 28.0) * r_orb).round() as u8;
        ctx.orbs.draw_glow_primary(
            ctx.gdi().0,
            mode_idx,
            GlowBlit {
                cx: cx + orb_px / 2,
                cy: orb_base_cy + orb_py / 2,
                rx: hs(178),
                ry: hs(142),
                alpha: p_alpha,
            },
        );
        ctx.orbs.draw_glow_secondary(
            ctx.gdi().0,
            mode_idx,
            GlowBlit {
                cx: cx + hs(22) + orb_px / 2,
                cy: orb_base_cy + hs(14) + orb_py / 2,
                rx: hs(142),
                ry: hs(116),
                alpha: s_alpha,
            },
        );

        // Synchronized floor reflection pool reacting smoothly to the orb's float height.
        let floor_y = top + hs(182) + orb_enter_y;
        let floor_rx = (hs(70) as f32 * (1.0 - bob_norm * 0.14)).round() as i32;
        let floor_alpha = ((54.0 + bob_norm * 18.0) * r_orb).round() as u8;
        ctx.orbs.draw_glow_primary(
            ctx.gdi().0,
            mode_idx,
            GlowBlit {
                cx: cx + orb_px / 3,
                cy: floor_y,
                rx: floor_rx,
                ry: hs(14),
                alpha: floor_alpha,
            },
        );

        // Crisp 1:1 native hero orb with smooth fade + zoom materialization on reveal.
        let orb_size = (hs(224) as f32 * (0.90 + 0.10 * r_orb)).round() as i32;
        let orb_alpha = (255.0 * r_orb).round() as u8;
        ctx.orbs
            .draw_hero_scaled(ctx.gdi().0, mode_idx, orb_cx, orb_cy, orb_size, orb_alpha);

        // 3 soft out-of-focus luminous bokeh motes gliding gently with deeper 3D parallax.
        let motes = [
            (
                0.72_f32,
                0.0_f32,
                hs(102) as f32,
                hs(30) as f32,
                hs(14),
                true,
            ),
            (
                -0.54_f32,
                2.1_f32,
                hs(116) as f32,
                hs(36) as f32,
                hs(12),
                false,
            ),
            (
                0.42_f32,
                4.2_f32,
                hs(108) as f32,
                hs(32) as f32,
                hs(10),
                true,
            ),
        ];
        for (speed, phase, rx, ry, glow_r, is_white) in motes {
            let angle = elapsed * speed + phase;
            let mx = cx + mote_px + (angle.cos() * rx).round() as i32;
            let my = orb_cy + mote_py + (angle.sin() * ry).round() as i32;
            let depth = 0.5 + 0.5 * angle.sin();
            let alpha = ((78.0 + depth * 138.0) * r_orb).round() as u8;
            if is_white {
                ctx.orbs.draw_glow_white(
                    ctx.gdi().0,
                    GlowBlit {
                        cx: mx,
                        cy: my,
                        rx: glow_r,
                        ry: glow_r,
                        alpha,
                    },
                );
            } else {
                ctx.orbs.draw_glow_secondary(
                    ctx.gdi().0,
                    mode_idx,
                    GlowBlit {
                        cx: mx,
                        cy: my,
                        rx: glow_r,
                        ry: glow_r,
                        alpha,
                    },
                );
            }
        }
    } else {
        let r = hs(62);
        let box_r = Rect::new(cx - r, orb_cy - r, r * 2, r * 2);
        ctx.gdi().glass(box_r, r, t.accent, t.raised, t.surface);
    }

    let (title, subtitle, pills): (&str, &str, &[&str; 3]) = match ctx.data.mode {
        Mode::DiskAnalyzer => (
            copy::HERO_TITLE_DISK,
            copy::HERO_SUB_DISK,
            &copy::DISK_PILLS,
        ),
        Mode::SystemRepair => (
            copy::HERO_TITLE_REPAIR,
            copy::HERO_SUB_REPAIR,
            &copy::REPAIR_PILLS,
        ),
        _ => (
            copy::HERO_TITLE_CLEAN,
            copy::HERO_SUB_CLEAN,
            &copy::CLEAN_PILLS,
        ),
    };

    ctx.gdi().text(
        Rect::new(
            area.left,
            top + hs(196) + text_enter_y,
            area.width(),
            hs(20),
        ),
        ctx.data.mode.eyebrow(),
        ctx.fonts.eyebrow,
        mix(ctx.accent_a, t.text, 0.35),
        true,
    );
    ctx.gdi().text(
        Rect::new(
            area.left + s(12),
            top + hs(218) + text_enter_y,
            area.width() - s(24),
            hs(46),
        ),
        title,
        ctx.fonts.hero,
        t.text,
        true,
    );
    ctx.gdi().text_wrap_center(
        Rect::new(
            area.left + s(64),
            top + hs(268) + text_enter_y,
            (area.width() - s(128)).max(s(220)),
            hs(40),
        ),
        subtitle,
        ctx.fonts.body,
        t.muted,
    );

    // 3 quiet frosted feature chips with subtle accent dots.
    let pill_y = top + hs(318) + cards_enter_y;
    let pill_gap = hs(12);
    let pill_w = hs(156);
    let pill_h = hs(34);
    let pills_total = pill_w * 3 + pill_gap * 2;
    let px0 = cx - pills_total / 2;
    for (i, label) in pills.iter().enumerate() {
        let r = Rect::new(px0 + i as i32 * (pill_w + pill_gap), pill_y, pill_w, pill_h);
        if !t.contrast
            && let Some(g) = ctx.gfx()
        {
            g.draw_capsule_pill(
                r,
                gdiplus::argb(168, mix(t.surface, t.raised, 0.50)),
                gdiplus::argb(162, mix(t.surface, t.field, 0.32)),
                gdiplus::white_argb(22),
                32,
            );
            let dot_c = if i == 1 { ctx.accent_b } else { ctx.accent_a };
            g.fill_circle(
                (r.left + hs(14)) as f32,
                (r.top + pill_h / 2) as f32,
                hs(3).max(2) as f32,
                gdiplus::argb(230, dot_c),
            );
        } else {
            ctx.gdi()
                .glass(r, pill_h / 2, t.border, t.raised, t.surface);
        }
        ctx.gdi().text(
            Rect::new(r.left + hs(18), r.top, r.width() - hs(22), r.height()),
            label,
            ctx.fonts.small_bold,
            mix(t.text, t.muted, 0.14),
            true,
        );
    }

    // Middle row: Drive selector cards on Disk Analyzer, cached Telemetry Donut Cards elsewhere.
    let row_y = top + hs(366) + cards_enter_y;
    if ctx.data.mode == Mode::DiskAnalyzer && !ctx.data.drives.is_empty() {
        let show_n = ctx.data.drives.len().min(4);
        let d_gap = hs(12);
        let d_w = hs(162).min((area.width() - s(36) - d_gap * (show_n as i32 - 1)) / show_n as i32);
        let d_h = hs(60);
        let total = d_w * show_n as i32 + d_gap * (show_n as i32 - 1);
        let x0 = cx - total / 2;
        for i in 0..show_n {
            let d = &ctx.data.drives[i];
            let r = Rect::new(x0 + i as i32 * (d_w + d_gap), row_y, d_w, d_h);
            let id = HitId::DiskDrive(i);
            let active = ctx.data.selected_drive == i;
            let hov = ctx.hover(id);
            frame.push(id, r, true);
            if !t.contrast
                && let Some(g) = ctx.gfx()
            {
                let (top_c, bot_c, rim_c) = if active {
                    (
                        gdiplus::argb(222, mix(t.raised, ctx.accent_a, 0.25)),
                        gdiplus::argb(216, mix(t.surface, ctx.accent_b, 0.15)),
                        gdiplus::argb(190, ctx.accent_a),
                    )
                } else {
                    (
                        gdiplus::argb(170, mix(t.surface, t.raised, 0.32 + hov * 0.48)),
                        gdiplus::argb(166, t.surface),
                        gdiplus::white_argb((22.0 + hov * 20.0).round() as u8),
                    )
                };
                g.glass_card(r, hs(14) as f32, top_c, bot_c, rim_c, 34);
                let bar = Rect::new(
                    r.left + hs(14),
                    r.bottom - hs(10),
                    r.width() - hs(28),
                    hs(4).max(3),
                );
                g.fill_round_rect(bar, hs(2) as f32, gdiplus::white_argb(24));
                let used_ratio = if d.total_bytes > 0 {
                    (d.total_bytes.saturating_sub(d.free_bytes) as f32 / d.total_bytes as f32)
                        .clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let fw = (bar.width() as f32 * used_ratio).round() as i32;
                if fw > 0 {
                    g.fill_round_rect_gradient(
                        Rect::new(bar.left, bar.top, fw.max(hs(4)), bar.height()),
                        hs(2) as f32,
                        gdiplus::argb(250, ctx.accent_a),
                        gdiplus::argb(250, ctx.accent_b),
                        false,
                    );
                }
            } else {
                ctx.gdi().glass(
                    r,
                    hs(14),
                    if active { t.accent } else { t.border },
                    t.raised,
                    t.surface,
                );
            }
            let d_name = if d.label.is_empty() {
                copy::LOCAL_DISK_LABEL
            } else {
                &d.label
            };
            ctx.gdi().text(
                Rect::new(r.left + hs(12), r.top + hs(8), r.width() - hs(24), hs(19)),
                &format!("{}:  {d_name}", d.letter),
                ctx.fonts.body_bold,
                t.text,
                true,
            );
            ctx.gdi().text(
                Rect::new(r.left + hs(12), r.top + hs(28), r.width() - hs(24), hs(16)),
                &copy::telemetry_disk_sub(d.free_bytes),
                ctx.fonts.small,
                t.muted,
                true,
            );
        }
    } else {
        paint_hero_telemetry_cards(ctx, cx, row_y, hm);
    }

    // Magnetic elastic circular Scan / Map CTA button.
    let cta_id = HitId::HeroScan;
    let hov = ctx.hover(cta_id);
    let prs = ctx.press(cta_id);
    let base_r = hs(64);
    let cta_base_cy = top + hs(492) + cta_enter_y;
    frame.hero_cta_center = Some((cx, cta_base_cy, base_r));
    let (mag_x, mag_y) = ctx.anim.cta_magnet();
    let cta_cx = cx + mag_x.round() as i32;
    let cta_cy = cta_base_cy + mag_y.round() as i32;
    let vis_r = (base_r as f32 * ctx.anim.cta_scale() * (0.94 + 0.06 * r_cta)).round() as i32;
    let cta_d = (base_r + hs(10)) * 2;
    let cta_rect = Rect::new(
        cx - base_r - hs(10),
        cta_base_cy - base_r - hs(10),
        cta_d,
        cta_d,
    );
    frame.push(cta_id, cta_rect, true);

    let (c1, c2) = if prs > 0.1 {
        (
            mix(ctx.accent_a, t.background, 0.18),
            mix(ctx.accent_b, t.background, 0.18),
        )
    } else {
        (
            mix(ctx.accent_a, rgb_white(), hov * 0.14),
            mix(ctx.accent_b, rgb_white(), hov * 0.12),
        )
    };
    let pulse = 0.5 + 0.5 * (elapsed * 2.2).sin();
    if !t.contrast {
        if t.motion_enabled
            && let Some(g) = ctx.gfx()
        {
            let ripple_p = (elapsed * 0.48).fract();
            let ripple_r = vis_r as f32 + ripple_p * hs(36) as f32;
            let ripple_a = ((1.0 - ripple_p).powi(2) * (72.0 + hov * 48.0) * r_cta).round() as u8;
            if ripple_a > 2 {
                g.draw_ellipse_stroke(
                    cta_cx as f32,
                    cta_cy as f32,
                    ripple_r,
                    ripple_r,
                    gdiplus::argb(ripple_a, mix(ctx.accent_a, ctx.accent_b, ripple_p)),
                    1.5,
                );
            }
        }
        let glow_r = (vis_r as f32 * (1.72 + pulse * 0.12 + hov * 0.18)).round() as i32;
        let p_a = ((112.0 + pulse * 46.0 + hov * 60.0) * r_cta)
            .min(242.0)
            .round() as u8;
        let s_a = ((72.0 + (1.0 - pulse) * 32.0 + hov * 44.0) * r_cta)
            .min(192.0)
            .round() as u8;
        ctx.orbs.draw_glow_primary(
            ctx.gdi().0,
            mode_idx,
            GlowBlit {
                cx: cta_cx,
                cy: cta_cy + hs(2),
                rx: glow_r,
                ry: glow_r,
                alpha: p_a,
            },
        );
        ctx.orbs.draw_glow_secondary(
            ctx.gdi().0,
            mode_idx,
            GlowBlit {
                cx: cta_cx + hs(8),
                cy: cta_cy + hs(4),
                rx: glow_r * 86 / 100,
                ry: glow_r * 86 / 100,
                alpha: s_a,
            },
        );
        if let Some(g) = ctx.gfx() {
            g.draw_scan_orb_button(
                cta_cx as f32,
                cta_cy as f32,
                vis_r as f32,
                GlowStyle {
                    start: c1,
                    end: c2,
                    rim: if ctx.is_focused(cta_id) {
                        gdiplus::white_argb(248)
                    } else {
                        gdiplus::white_argb(175)
                    },
                },
            );
        }
    } else {
        ctx.gdi()
            .glass(cta_rect.inset(hs(10)), base_r, t.accent, c1, c2);
    }
    let btn_text = if ctx.data.mode == Mode::DiskAnalyzer {
        copy::HERO_BTN_MAP
    } else {
        copy::HERO_BTN_SCAN
    };
    ctx.gdi().text(
        Rect::new(cta_cx - vis_r, cta_cy - hs(18), vis_r * 2, hs(36)),
        btn_text,
        ctx.fonts.scan_btn,
        t.ink,
        true,
    );
}

fn paint_hero_telemetry_cards(ctx: &RenderCtx<'_>, cx: i32, top_y: i32, hm: HeroMetrics) {
    let hs = |v| hm.hs(v);
    let t = ctx.theme;
    let gap = hs(14);
    let card_w = hs(178);
    let card_h = hs(64);
    let total = card_w * 3 + gap * 2;
    let x0 = cx - total / 2;
    let tel = ctx.data.telemetry;
    let disk_pct = (tel.disk_used_ratio * 100.0).round().clamp(0.0, 100.0) as u8;
    let cards = [
        (
            copy::TELEMETRY_DISK,
            copy::telemetry_disk_sub(tel.disk_free_bytes),
            disk_pct,
        ),
        (
            copy::TELEMETRY_MEMORY,
            copy::telemetry_memory_sub(tel.memory_used_bytes, tel.memory_total_bytes),
            tel.memory_load_percent,
        ),
        (
            copy::TELEMETRY_CPU,
            copy::telemetry_cpu_sub(tel.cpu_load_percent),
            tel.cpu_load_percent,
        ),
    ];
    for (idx, (label, sub, pct)) in cards.into_iter().enumerate() {
        let card = Rect::new(x0 + idx as i32 * (card_w + gap), top_y, card_w, card_h);
        let ring_cx = card.left + hs(32);
        let ring_cy = card.top + card_h / 2;
        if !t.contrast {
            if let Some(g) = ctx.gfx() {
                g.glass_card(
                    card,
                    hs(16) as f32,
                    gdiplus::argb(208, mix(t.surface, t.raised, 0.52)),
                    gdiplus::argb(204, mix(t.surface, t.field, 0.25)),
                    gdiplus::argb(126, t.border),
                    34,
                );
            }
            ctx.telemetry_rings.draw(ctx.gdi().0, idx, ring_cx, ring_cy);
        } else {
            ctx.gdi().glass(card, hs(16), t.border, t.raised, t.surface);
        }
        ctx.gdi().text(
            Rect::new(ring_cx - hs(18), ring_cy - hs(10), hs(36), hs(20)),
            &format!("{pct}"),
            ctx.fonts.small_bold,
            t.text,
            true,
        );
        ctx.gdi().text(
            Rect::new(
                card.left + hs(60),
                card.top + hs(11),
                card.width() - hs(68),
                hs(20),
            ),
            label,
            ctx.fonts.body_bold,
            t.text,
            false,
        );
        ctx.gdi().text(
            Rect::new(
                card.left + hs(60),
                card.top + hs(33),
                card.width() - hs(68),
                hs(18),
            ),
            &sub,
            ctx.fonts.small,
            t.muted,
            false,
        );
    }
}

fn paint_scanning_stage(ctx: &RenderCtx<'_>, area: Rect, frame: &mut SceneFrame) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let scan_elapsed = ctx.anim.scan_elapsed(t.motion_enabled).unwrap_or(0.0);
    let (title, stages): (&str, &[(&str, &str)]) = if ctx.data.sfc_running {
        (copy::SCAN_HEADER_SFC, &copy::REPAIR_SCAN_STAGES)
    } else {
        match ctx.data.mode {
            Mode::SmartClean => (copy::SCAN_HEADER_CLEAN, &copy::CLEAN_SCAN_STAGES),
            Mode::Apps => (copy::SCAN_HEADER_APPS, &copy::APPS_SCAN_STAGES),
            Mode::DiskAnalyzer => (copy::SCAN_HEADER_DISK, &copy::DISK_SCAN_STAGES),
            Mode::SystemRepair => (copy::SCAN_HEADER_REPAIR, &copy::REPAIR_SCAN_STAGES),
        }
    };
    let snap = if ctx.data.sfc_running {
        None
    } else {
        ctx.data.scan_progress.as_ref()
    };
    let fallback_active = snap
        .and_then(|sp| (0..stages.len()).find(|&i| sp.done_mask & (1 << i) == 0))
        .unwrap_or(0);
    let active_sub_owned: String = if let Some(sp) = snap {
        let base = sp
            .detail
            .as_deref()
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| stages.get(fallback_active).map_or("", |(_, sub)| *sub));
        if sp.items_found > 0 {
            format!(
                "{base}  •  {} item(s) ({})",
                sp.items_found,
                copy::format_bytes(sp.bytes_found)
            )
        } else if sp.bytes_found > 0 {
            format!("{base}  •  {}", copy::format_bytes(sp.bytes_found))
        } else {
            base.to_owned()
        }
    } else if ctx.data.sfc_running {
        copy::SFC_RUNNING.to_owned()
    } else {
        stages.first().map_or("", |(_, sub)| *sub).to_owned()
    };

    let mid_y = area.top + area.height() / 2 - s(8);
    let outer_r = (area.height() as f32 * 0.27)
        .min(area.width() as f32 * 0.20)
        .clamp(s(96) as f32, s(164) as f32);
    let orb_cx = area.left + area.width() * 29 / 100;
    let mode_idx = ctx.data.mode.index();

    if !t.contrast {
        // Cached pulsing radial glow sprites behind the orbital scanner.
        let glow_pulse = 0.5 + 0.5 * (scan_elapsed * 2.0).sin();
        let gr = (outer_r * 1.9).round() as i32;
        ctx.orbs.draw_glow_primary(
            ctx.gdi().0,
            mode_idx,
            GlowBlit {
                cx: orb_cx,
                cy: mid_y,
                rx: gr,
                ry: gr,
                alpha: (66.0 + glow_pulse * 32.0).round() as u8,
            },
        );
        ctx.orbs.draw_glow_secondary(
            ctx.gdi().0,
            mode_idx,
            GlowBlit {
                cx: orb_cx + s(10),
                cy: mid_y + s(8),
                rx: gr * 78 / 100,
                ry: gr * 78 / 100,
                alpha: (46.0 + (1.0 - glow_pulse) * 28.0).round() as u8,
            },
        );

        let tip = ctx.gfx().map(|g| {
            g.draw_orbital_scanner_rings(
                orb_cx as f32,
                mid_y as f32,
                outer_r,
                ScannerStyle {
                    primary: ctx.accent_a,
                    secondary: ctx.accent_b,
                    elapsed_secs: scan_elapsed,
                },
            )
        });
        if let Some((tip_x, tip_y)) = tip {
            let tx = tip_x.round() as i32;
            let ty = tip_y.round() as i32;
            let g_r = (outer_r * 0.24).round() as i32;
            ctx.orbs.draw_glow_primary(
                ctx.gdi().0,
                mode_idx,
                GlowBlit {
                    cx: tx,
                    cy: ty,
                    rx: g_r,
                    ry: g_r,
                    alpha: 175,
                },
            );
            ctx.orbs.draw_glow_white(
                ctx.gdi().0,
                GlowBlit {
                    cx: tx,
                    cy: ty,
                    rx: g_r * 58 / 100,
                    ry: g_r * 58 / 100,
                    alpha: 225,
                },
            );
        }
    }

    let bob = if t.motion_enabled {
        (scan_elapsed * 2.1).sin() * (s(5) as f32)
    } else {
        0.0
    };
    let orb_size = (outer_r * 1.56).round() as i32;
    if !t.contrast {
        ctx.orbs.draw_hero_scaled(
            ctx.gdi().0,
            mode_idx,
            orb_cx,
            mid_y + bob.round() as i32,
            orb_size,
            255,
        );
    } else {
        let r = s(52);
        let box_r = Rect::new(orb_cx - r, mid_y - r, r * 2, r * 2);
        ctx.gdi().glass(box_r, r, t.accent, t.raised, t.surface);
    }

    let col_min_x = (orb_cx - area.left) + outer_r as i32 + s(28);
    let col_x = area.left + (area.width() * 52 / 100).max(col_min_x);
    let col_w = (area.right - col_x - s(20)).max(s(220));
    let card_h = s(52);
    let card_gap = s(10);
    let list_h = stages.len() as i32 * card_h + stages.len().saturating_sub(1) as i32 * card_gap;
    let block_h = s(70) + list_h + if ctx.data.can_cancel_scan { s(54) } else { 0 };
    let start_y = area.top + ((area.height() - block_h) / 2).max(s(14));

    ctx.gdi().text(
        Rect::new(col_x, start_y, col_w, s(40)),
        title,
        ctx.fonts.hero,
        t.text,
        false,
    );
    ctx.gdi().path_text(
        Rect::new(col_x, start_y + s(42), col_w, s(20)),
        &active_sub_owned,
        ctx.fonts.body,
        t.muted,
    );

    let cards_top = start_y + s(72);
    for (idx, (stage_title, _)) in stages.iter().enumerate() {
        let y = cards_top + idx as i32 * (card_h + card_gap);
        let card = Rect::new(col_x, y, col_w, card_h);
        let (done, active) = if let Some(sp) = snap {
            let bit = 1_u32 << idx;
            let is_done = (sp.done_mask & bit) != 0;
            let is_active = !is_done && (sp.active_mask & bit) != 0;
            (is_done, is_active)
        } else {
            (false, idx == 0)
        };
        if !t.contrast
            && let Some(g) = ctx.gfx()
        {
            let (top_c, bot_c, rim_c, hi) = if active {
                (
                    gdiplus::argb(232, mix(t.raised, ctx.accent_a, 0.22)),
                    gdiplus::argb(222, mix(t.surface, ctx.accent_b, 0.14)),
                    gdiplus::argb(205, mix(t.border, ctx.accent_a, 0.65)),
                    52_u8,
                )
            } else if done {
                (
                    gdiplus::argb(198, mix(t.surface, t.raised, 0.34)),
                    gdiplus::argb(196, mix(t.surface, t.field, 0.15)),
                    gdiplus::argb(138, mix(t.border, t.success, 0.42)),
                    26_u8,
                )
            } else {
                (
                    gdiplus::argb(136, t.field),
                    gdiplus::argb(136, t.field),
                    gdiplus::white_argb(18),
                    10_u8,
                )
            };
            g.glass_card(card, s(14) as f32, top_c, bot_c, rim_c, hi);
            // Smooth oscillating comet shimmer bar along bottom edge of every active stage card.
            if active && t.motion_enabled {
                let wave = 0.5 + 0.5 * (scan_elapsed * 2.4 + idx as f32 * 0.7).sin();
                let seg_w = (card.width() as f32 * 0.34).round() as i32;
                let max_x = (card.width() - s(24) - seg_w).max(0);
                let sx = card.left + s(12) + (max_x as f32 * wave).round() as i32;
                let bar = Rect::new(sx, card.bottom - s(3), seg_w, s(2).max(2));
                g.fill_round_rect_gradient(
                    bar,
                    1.0,
                    gdiplus::argb(20, ctx.accent_a),
                    gdiplus::argb(235, ctx.accent_b),
                    false,
                );
            }
            let dot_x = (card.left + s(20)) as f32;
            let dot_y = (card.top + card_h / 2) as f32;
            let dot_c = if done {
                t.success
            } else if active {
                ctx.accent_a
            } else {
                t.muted
            };
            let dot_alpha = if active || done { 245 } else { 105 };
            g.fill_circle(dot_x, dot_y, s(5) as f32, gdiplus::argb(dot_alpha, dot_c));
            let bx = (card.right - s(24)) as f32;
            if done {
                g.draw_check_badge(bx, dot_y, s(9) as f32, t.success, t.background);
            } else if active {
                let phase = (scan_elapsed * 1.25 + idx as f32 * 0.17).fract();
                g.draw_activity_spinner(bx, dot_y, s(8) as f32, phase, t.text);
            } else {
                g.draw_dotted_circle(bx, dot_y, s(8) as f32, gdiplus::white_argb(65));
            }
        } else {
            ctx.gdi().glass(
                card,
                s(14),
                if active { t.accent } else { t.border },
                t.raised,
                t.surface,
            );
        }
        ctx.gdi().text(
            Rect::new(card.left + s(36), card.top, card.width() - s(80), card_h),
            stage_title,
            if active {
                ctx.fonts.body_bold
            } else {
                ctx.fonts.body
            },
            if active || done { t.text } else { t.muted },
            false,
        );
    }

    if ctx.data.can_cancel_scan {
        let cancel_r = Rect::new(col_x, cards_top + list_h + s(18), s(128), s(36));
        draw_liquid_glass_button(
            ctx,
            PillOpts {
                id: HitId::CancelScan,
                rect: cancel_r,
                label: copy::CANCEL_SCAN,
                icon: BtnIcon::None,
                tone: LiquidTone::Clear,
                active: false,
                enabled: true,
                danger: false,
            },
            frame,
        );
    }
}

fn paint_workspace_header(
    ctx: &RenderCtx<'_>,
    area: Rect,
    title: &str,
    subtitle: &str,
    actions: &[HeaderBtn<'_>],
    frame: &mut SceneFrame,
) {
    let s = |v| ctx.s(v);
    if !ctx.theme.contrast {
        ctx.orbs.draw_header(
            ctx.gdi().0,
            ctx.data.mode.index(),
            area.left + s(26),
            area.top + s(28),
        );
    }
    let mut right_edge = area.right;
    if !ctx.data.action_busy && ctx.data.confirm.is_none() {
        let btn_h = s(34);
        let btn_y = area.top + s(11);
        for act in actions.iter().rev() {
            let icon_pad = if act.icon == BtnIcon::None { 0 } else { s(16) };
            let w =
                (s(28) + icon_pad + act.label.chars().count() as i32 * s(6)).clamp(s(76), s(124));
            let r = Rect::new(right_edge - w, btn_y, w, btn_h);
            draw_liquid_glass_button(
                ctx,
                PillOpts {
                    id: act.id,
                    rect: r,
                    label: act.label,
                    icon: act.icon,
                    tone: LiquidTone::Clear,
                    active: false,
                    enabled: act.enabled,
                    danger: false,
                },
                frame,
            );
            right_edge = r.left - s(8);
        }
    }
    let tx = area.left + s(64);
    let tw = (right_edge - tx - s(10)).max(s(120));
    let title_r = Rect::new(tx, area.top + s(3), tw, s(32));
    ctx.gdi()
        .text(title_r, title, ctx.fonts.title, ctx.theme.text, false);
    let sub_r = Rect::new(tx, area.top + s(34), tw, s(20));
    ctx.gdi()
        .text(sub_r, subtitle, ctx.fonts.body, ctx.theme.muted, false);
}

fn paint_clean_workspace(ctx: &RenderCtx<'_>, area: Rect, frame: &mut SceneFrame) {
    let s = |v| ctx.s(v);
    let d = ctx.data;
    let total_bytes: u64 = d.clean_items.iter().map(|i| i.bytes).sum();
    let sel_bytes: u64 = d
        .clean_items
        .iter()
        .filter(|i| d.clean_checked.contains(&i.id))
        .map(|i| i.bytes)
        .sum();
    let title = copy::smart_summary_title(total_bytes);
    let sub = copy::smart_summary_details(
        d.clean_checked.len(),
        sel_bytes,
        d.clean_items.len(),
        d.clean_mode,
    );
    paint_workspace_header(
        ctx,
        area,
        &title,
        &sub,
        &[
            HeaderBtn {
                id: HitId::CleanDiskTool,
                label: copy::DISK_CLEANUP,
                icon: BtnIcon::None,
                enabled: true,
            },
            HeaderBtn {
                id: HitId::Rescan,
                label: copy::RESCAN,
                icon: BtnIcon::Refresh,
                enabled: true,
            },
        ],
        frame,
    );

    // Unified recessed segmented control sourced from domain CleanCategory::ALL.
    let bar_y = area.top + s(66);
    let enabled = !d.action_busy && d.confirm.is_none();
    let labels: Vec<String> = std::iter::once(None)
        .chain(CleanCategory::ALL.into_iter().map(Some))
        .map(|cat| {
            let count = d
                .clean_items
                .iter()
                .filter(|i| cat.is_none_or(|c| i.category == c))
                .count();
            let name = cat.map_or(copy::CLEAN_ALL_SHORT, copy::clean_category_short);
            if count > 0 {
                format!("{name}  {count}")
            } else {
                name.to_owned()
            }
        })
        .collect();
    let segs: Vec<SegItem<'_>> = std::iter::once(None)
        .chain(CleanCategory::ALL.into_iter().map(Some))
        .enumerate()
        .map(|(i, cat)| SegItem {
            id: HitId::CleanCat(cat),
            label: &labels[i],
            active: d.clean_category == cat,
            enabled,
        })
        .collect();
    paint_segmented_bar(ctx, area.left, bar_y, area.width(), &segs, frame);

    let list_top = bar_y + s(48);
    let bottom_h = s(68);
    let vp_h = (area.bottom - bottom_h - list_top).max(s(80));
    let viewport = Rect::new(area.left, list_top, area.width(), vp_h);
    let row_h = s(60);
    if d.clean_visible.is_empty() {
        paint_empty_viewport(ctx, viewport, copy::CLEAN_NONE_TITLE, copy::CLEAN_NONE_HELP);
    } else {
        let geom = ScrollGeom {
            viewport,
            row_h,
            count: d.clean_visible.len(),
        };
        paint_virtual_list(ctx, geom, frame, |row_idx, rect, fr| {
            let item = &d.clean_items[d.clean_visible[row_idx]];
            let checked = d.clean_checked.contains(&item.id);
            let selected = d.clean_selected_row == Some(row_idx);
            paint_clean_row(ctx, row_idx, item, rect, checked, selected, fr);
        });
    }

    let action_rect = Rect::new(area.left, area.bottom - s(58), area.width(), s(56));
    let mode_icon = if d.clean_mode == DeleteMode::Permanent {
        BtnIcon::DotCoral
    } else {
        BtnIcon::DotEmerald
    };
    let mode_tone = if d.clean_mode == DeleteMode::Permanent {
        LiquidTone::Coral
    } else {
        LiquidTone::Clear
    };
    paint_action_bar(
        ctx,
        ActionBarOpts {
            rect: action_rect,
            primary_label: &copy::smart_clean_button(sel_bytes, d.clean_checked.len()),
            primary_enabled: !d.clean_checked.is_empty(),
            primary_danger: d.clean_mode == DeleteMode::Permanent,
        },
        &[
            DockBtn {
                id: HitId::CleanSelectSafe,
                label: copy::SELECT_SAFE,
                icon: BtnIcon::None,
                tone: LiquidTone::Clear,
                enabled: !d.clean_visible.is_empty(),
            },
            DockBtn {
                id: HitId::CleanClearSel,
                label: copy::CLEAR_SELECTION,
                icon: BtnIcon::None,
                tone: LiquidTone::Clear,
                enabled: !d.clean_checked.is_empty(),
            },
        ],
        &[
            DockBtn {
                id: HitId::CleanModeToggle,
                label: copy::delete_mode_short(d.clean_mode),
                icon: mode_icon,
                tone: mode_tone,
                enabled: true,
            },
            DockBtn {
                id: HitId::CleanExplore,
                label: copy::SHOW_IN_EXPLORER,
                icon: BtnIcon::None,
                tone: LiquidTone::Clear,
                enabled: d.clean_selected_row.is_some(),
            },
        ],
        frame,
    );
}

fn paint_apps_workspace(ctx: &RenderCtx<'_>, area: Rect, frame: &mut SceneFrame) {
    let s = |v| ctx.s(v);
    let d = ctx.data;
    let selected_app = d
        .app_selected
        .and_then(|r| d.apps_filtered.get(r))
        .and_then(|&idx| d.apps.get(idx));
    let size_rep = selected_app.and_then(|a| d.app_sizes.get(&a.id));
    let title = if d.app_reviewing {
        copy::REVIEW_TITLE.to_owned()
    } else {
        copy::apps_header_title(d.apps.len())
    };
    let sub = if d.app_reviewing {
        format!(
            "{} checked  •  Choose which leftovers to remove",
            d.app_review_checked.len()
        )
    } else {
        copy::apps_header_sub(selected_app, size_rep)
    };
    let header_btns: &[HeaderBtn<'_>] = if d.app_reviewing {
        &[]
    } else {
        &[HeaderBtn {
            id: HitId::Rescan,
            label: copy::REFRESH,
            icon: BtnIcon::Refresh,
            enabled: true,
        }]
    };
    paint_workspace_header(ctx, area, &title, &sub, header_btns, frame);

    // Unified filter segmented control + Sort button + Spotlight-style Search box.
    let bar_y = area.top + s(66);
    if !d.app_reviewing {
        let enabled = !d.action_busy && d.confirm.is_none();
        let filters = [Filter::All, Filter::Desktop, Filter::Store];
        let labels: Vec<String> = filters
            .iter()
            .map(|f| {
                let count = d.apps.iter().filter(|a| f.includes(a)).count();
                if count > 0 {
                    format!("{}  {count}", f.label())
                } else {
                    f.label().to_owned()
                }
            })
            .collect();
        let segs: Vec<SegItem<'_>> = filters
            .iter()
            .enumerate()
            .map(|(i, &f)| SegItem {
                id: HitId::AppFilter(f),
                label: &labels[i],
                active: d.app_filter == f,
                enabled,
            })
            .collect();
        let seg_end = paint_segmented_bar(ctx, area.left, bar_y, s(320), &segs, frame);
        let sort_x = seg_end + s(10);
        let sort_w = s(92);
        draw_liquid_glass_button(
            ctx,
            PillOpts {
                id: HitId::AppSort,
                rect: Rect::new(sort_x, bar_y, sort_w, s(36)),
                label: if d.app_sort_size {
                    copy::SORT_SIZE
                } else {
                    copy::SORT_NAME
                },
                icon: BtnIcon::None,
                tone: if d.app_sort_size {
                    LiquidTone::Accent
                } else {
                    LiquidTone::Clear
                },
                active: d.app_sort_size,
                enabled,
                danger: false,
            },
            frame,
        );
        let search_w = s(248).min((area.right - (sort_x + sort_w + s(12))).max(s(148)));
        let search_rect = Rect::new(area.right - search_w, bar_y, search_w, s(36));
        let (edit_rect, clear_rect) = paint_search_box(
            ctx,
            SearchBoxOpts {
                rect: search_rect,
                focused: d.search_focused,
                show_clear: !d.search_query.is_empty(),
            },
        );
        frame.search_rect = Some(edit_rect);
        if let Some(clr) = clear_rect {
            frame.push(HitId::AppClearSearch, clr, true);
        }
    }

    let list_top = bar_y + s(48);
    let bottom_h = s(68);
    let vp_h = (area.bottom - bottom_h - list_top).max(s(80));
    let viewport = Rect::new(area.left, list_top, area.width(), vp_h);
    if d.app_reviewing {
        if d.app_review_items.is_empty() {
            paint_empty_viewport(ctx, viewport, copy::NO_LEFTOVERS_TITLE, copy::NO_LEFTOVERS);
        } else {
            let geom = ScrollGeom {
                viewport,
                row_h: s(54),
                count: d.app_review_items.len(),
            };
            paint_virtual_list(ctx, geom, frame, |row_idx, rect, fr| {
                let cand = &d.app_review_items[row_idx];
                let checked = d.app_review_checked.contains(&row_idx);
                let bytes = (cand.kind() != Kind::RegistrySettings).then(|| cand.bytes());
                let loc = cand.location();
                paint_leftover_row(
                    ctx,
                    LeftoverRowOpts {
                        idx: row_idx,
                        kind: cand.kind(),
                        location: &loc,
                        bytes,
                        show_check: true,
                        checked,
                    },
                    rect,
                    fr,
                );
            });
        }
        let action_rect = Rect::new(area.left, area.bottom - s(58), area.width(), s(56));
        paint_action_bar(
            ctx,
            ActionBarOpts {
                rect: action_rect,
                primary_label: &copy::cleanup_button(d.app_review_checked.len()),
                primary_enabled: !d.app_review_checked.is_empty(),
                primary_danger: true,
            },
            &[DockBtn {
                id: HitId::AppFinishReview,
                label: copy::DONE,
                icon: BtnIcon::None,
                tone: LiquidTone::Clear,
                enabled: true,
            }],
            &[],
            frame,
        );
        return;
    }

    if d.app_preview_mode {
        if d.app_preview_items.is_empty() {
            let sub_txt = if d.app_preview_loading {
                copy::PREVIEW_LOADING
            } else {
                copy::PREVIEW_NONE_HELP
            };
            paint_empty_viewport(ctx, viewport, copy::PREVIEW_TITLE, sub_txt);
        } else {
            let geom = ScrollGeom {
                viewport,
                row_h: s(52),
                count: d.app_preview_items.len(),
            };
            paint_virtual_list(ctx, geom, frame, |row_idx, rect, fr| {
                let item = &d.app_preview_items[row_idx];
                let bytes = (item.kind != Kind::RegistrySettings).then_some(item.bytes);
                paint_leftover_row(
                    ctx,
                    LeftoverRowOpts {
                        idx: row_idx,
                        kind: item.kind,
                        location: &item.location,
                        bytes,
                        show_check: false,
                        checked: false,
                    },
                    rect,
                    fr,
                );
            });
        }
    } else if d.apps_filtered.is_empty() {
        paint_empty_viewport(ctx, viewport, copy::NO_APPS, copy::NO_APPS_HELP);
    } else {
        let geom = ScrollGeom {
            viewport,
            row_h: s(58),
            count: d.apps_filtered.len(),
        };
        paint_virtual_list(ctx, geom, frame, |row_idx, rect, fr| {
            let app = &d.apps[d.apps_filtered[row_idx]];
            let selected = d.app_selected == Some(row_idx);
            paint_app_row(ctx, row_idx, app, rect, selected, fr);
        });
    }

    let primary_lbl = if selected_app.is_some_and(|a| a.uninstaller == Uninstaller::Settings) {
        copy::UNINSTALL_SETTINGS
    } else {
        copy::UNINSTALL
    };
    let toggle_lbl = if d.app_preview_mode {
        copy::BACK_TO_APPS
    } else {
        copy::PREVIEW_TOGGLE
    };
    let action_rect = Rect::new(area.left, area.bottom - s(58), area.width(), s(56));
    paint_action_bar(
        ctx,
        ActionBarOpts {
            rect: action_rect,
            primary_label: primary_lbl,
            primary_enabled: selected_app.is_some(),
            primary_danger: true,
        },
        &[DockBtn {
            id: HitId::AppTogglePreview,
            label: toggle_lbl,
            icon: BtnIcon::None,
            tone: LiquidTone::Clear,
            enabled: selected_app.is_some(),
        }],
        &[],
        frame,
    );
}

fn paint_disk_workspace(ctx: &RenderCtx<'_>, area: Rect, frame: &mut SceneFrame) {
    let s = |v| ctx.s(v);
    let d = ctx.data;
    let snap = d.snapshot.expect("disk snapshot in workspace");
    let rows: &[AnalyzerEntry] = if d.showing_files {
        &snap.large_files
    } else {
        &snap.entries
    };
    let free = d.drives.iter().find_map(|dr| {
        let r = dr.root.to_string_lossy().to_ascii_lowercase();
        snap.root
            .to_string_lossy()
            .to_ascii_lowercase()
            .starts_with(&r)
            .then_some(dr.free_bytes)
    });
    paint_workspace_header(
        ctx,
        area,
        &snap.root.to_string_lossy(),
        &copy::analyzer_details(snap.total_bytes, free, rows.len(), d.showing_files),
        &[HeaderBtn {
            id: HitId::Rescan,
            label: copy::RESCAN,
            icon: BtnIcon::Refresh,
            enabled: true,
        }],
        frame,
    );

    let bar_y = area.top + s(66);
    let enabled = !d.action_busy && d.confirm.is_none();
    draw_liquid_glass_button(
        ctx,
        PillOpts {
            id: HitId::DiskUp,
            rect: Rect::new(area.left, bar_y, s(66), s(36)),
            label: copy::UP_FOLDER,
            icon: BtnIcon::ChevronUp,
            tone: LiquidTone::Clear,
            active: false,
            enabled: snap.root.parent().is_some() && enabled,
            danger: false,
        },
        frame,
    );
    let view_segs = [
        SegItem {
            id: HitId::DiskViewFolders,
            label: copy::VIEW_FOLDERS,
            active: !d.showing_files,
            enabled,
        },
        SegItem {
            id: HitId::DiskViewFiles,
            label: copy::VIEW_FILES,
            active: d.showing_files,
            enabled,
        },
    ];
    let after_views = paint_segmented_bar(ctx, area.left + s(76), bar_y, s(210), &view_segs, frame);
    if !d.drives.is_empty() {
        let drive_labels: Vec<String> = d
            .drives
            .iter()
            .take(4)
            .map(|dr| format!("{}:", dr.letter))
            .collect();
        let drive_segs: Vec<SegItem<'_>> = drive_labels
            .iter()
            .enumerate()
            .map(|(idx, lbl)| SegItem {
                id: HitId::DiskDrive(idx),
                label: lbl,
                active: d.selected_drive == idx,
                enabled,
            })
            .collect();
        let avail = (area.right - after_views - s(10)).max(s(60));
        paint_segmented_bar(ctx, after_views + s(10), bar_y, avail, &drive_segs, frame);
    }

    let list_top = bar_y + s(48);
    let bottom_h = s(68);
    let vp_h = (area.bottom - bottom_h - list_top).max(s(80));
    let viewport = Rect::new(area.left, list_top, area.width(), vp_h);
    if rows.is_empty() {
        paint_empty_viewport(
            ctx,
            viewport,
            copy::ANALYZER_NONE_TITLE,
            copy::ANALYZER_NONE_HELP,
        );
    } else {
        let geom = ScrollGeom {
            viewport,
            row_h: s(58),
            count: rows.len(),
        };
        paint_virtual_list(ctx, geom, frame, |row_idx, rect, fr| {
            let entry = &rows[row_idx];
            let selected = d.disk_selected_row == Some(row_idx);
            paint_disk_row(ctx, row_idx, entry, rect, selected, fr);
        });
    }

    let sel = d.disk_selected_row.and_then(|i| rows.get(i));
    let can_recycle = sel.is_some_and(|e| e.protection == PathProtection::Deletable);
    let action_rect = Rect::new(area.left, area.bottom - s(58), area.width(), s(56));
    paint_action_bar(
        ctx,
        ActionBarOpts {
            rect: action_rect,
            primary_label: copy::RECYCLE_ITEM,
            primary_enabled: can_recycle,
            primary_danger: true,
        },
        &[
            DockBtn {
                id: HitId::DiskOpen,
                label: copy::OPEN_FOLDER,
                icon: BtnIcon::None,
                tone: LiquidTone::Clear,
                enabled: sel.is_some(),
            },
            DockBtn {
                id: HitId::DiskExplore,
                label: copy::SHOW_IN_EXPLORER,
                icon: BtnIcon::None,
                tone: LiquidTone::Clear,
                enabled: true,
            },
        ],
        &[],
        frame,
    );
}

fn paint_repair_workspace(ctx: &RenderCtx<'_>, area: Rect, frame: &mut SceneFrame) {
    let s = |v| ctx.s(v);
    let d = ctx.data;
    paint_workspace_header(
        ctx,
        area,
        &copy::repair_summary_title(d.repair_items.len()),
        &copy::repair_summary_details(
            d.repair_checked.len(),
            d.repair_items.len(),
            d.repair_scanned_count,
        ),
        &[
            HeaderBtn {
                id: HitId::RepairSfc,
                label: copy::VERIFY_WINDOWS_SFC,
                icon: BtnIcon::Shield,
                enabled: true,
            },
            HeaderBtn {
                id: HitId::Rescan,
                label: copy::RESCAN,
                icon: BtnIcon::Refresh,
                enabled: true,
            },
        ],
        frame,
    );

    let bar_y = area.top + s(66);
    let enabled = !d.action_busy && d.confirm.is_none();
    let find_w = s(58);
    let dll_w = s(192);
    let right_group_w = dll_w + s(8) + find_w;
    let max_seg_w = (area.width() - right_group_w - s(12)).max(s(120));

    let labels: Vec<String> = std::iter::once(None)
        .chain(RepairCategory::ALL.into_iter().map(Some))
        .map(|cat| {
            let count = d
                .repair_items
                .iter()
                .filter(|i| cat.is_none_or(|c| i.category == c))
                .count();
            let name = cat.map_or(copy::ALL, copy::repair_category_short);
            if count > 0 {
                format!("{name}  {count}")
            } else {
                name.to_owned()
            }
        })
        .collect();
    let segs: Vec<SegItem<'_>> = std::iter::once(None)
        .chain(RepairCategory::ALL.into_iter().map(Some))
        .enumerate()
        .map(|(i, cat)| SegItem {
            id: HitId::RepairCat(cat),
            label: &labels[i],
            active: d.repair_category == cat,
            enabled,
        })
        .collect();
    paint_segmented_bar(ctx, area.left, bar_y, max_seg_w, &segs, frame);

    // Separate Spotlight DLL lookup box + dedicated Find button (zero overlap/clipping).
    let find_rect = Rect::new(area.right - find_w, bar_y, find_w, s(36));
    let dll_rect = Rect::new(find_rect.left - s(8) - dll_w, bar_y, dll_w, s(36));
    let (edit_rect, _) = paint_search_box(
        ctx,
        SearchBoxOpts {
            rect: dll_rect,
            focused: d.dll_focused,
            show_clear: false,
        },
    );
    frame.dll_rect = Some(edit_rect);
    draw_liquid_glass_button(
        ctx,
        PillOpts {
            id: HitId::RepairFindDll,
            rect: find_rect,
            label: copy::REPAIR_FIND_DLL,
            icon: BtnIcon::None,
            tone: LiquidTone::Clear,
            active: false,
            enabled,
            danger: false,
        },
        frame,
    );

    let list_top = bar_y + s(48);
    let bottom_h = s(68);
    let vp_h = (area.bottom - bottom_h - list_top).max(s(80));
    let viewport = Rect::new(area.left, list_top, area.width(), vp_h);
    if d.repair_visible.is_empty() {
        paint_empty_viewport(
            ctx,
            viewport,
            copy::REPAIR_HEALTHY_TITLE,
            copy::REPAIR_HEALTHY_HELP,
        );
    } else {
        let geom = ScrollGeom {
            viewport,
            row_h: s(60),
            count: d.repair_visible.len(),
        };
        paint_virtual_list(ctx, geom, frame, |row_idx, rect, fr| {
            let item = &d.repair_items[d.repair_visible[row_idx]];
            let checked = d.repair_checked.contains(&item.id);
            let selected = d.repair_selected_row == Some(row_idx);
            paint_repair_row(ctx, row_idx, item, rect, checked, selected, fr);
        });
    }

    let action_rect = Rect::new(area.left, area.bottom - s(58), area.width(), s(56));
    paint_action_bar(
        ctx,
        ActionBarOpts {
            rect: action_rect,
            primary_label: &copy::repair_button(d.repair_checked.len()),
            primary_enabled: !d.repair_checked.is_empty(),
            primary_danger: false,
        },
        &[
            DockBtn {
                id: HitId::RepairSelectAll,
                label: copy::SELECT_MISSING,
                icon: BtnIcon::None,
                tone: LiquidTone::Clear,
                enabled: !d.repair_visible.is_empty(),
            },
            DockBtn {
                id: HitId::RepairClearSel,
                label: copy::CLEAR_SELECTION,
                icon: BtnIcon::None,
                tone: LiquidTone::Clear,
                enabled: !d.repair_checked.is_empty(),
            },
        ],
        &[
            DockBtn {
                id: HitId::RepairCheckExe,
                label: copy::CHECK_EXE_DLLS,
                icon: BtnIcon::None,
                tone: LiquidTone::Clear,
                enabled: true,
            },
            DockBtn {
                id: HitId::RepairScanFolder,
                label: copy::SCAN_FOLDER,
                icon: BtnIcon::None,
                tone: LiquidTone::Clear,
                enabled: true,
            },
        ],
        frame,
    );
}

/// Spotlight/Linear-style frosted search bar with vector magnifying glass,
/// illuminated focus ring, and optional non-overlapping circular clear icon button.
/// Returns `(edit_rect, clear_button_rect)`.
fn paint_search_box(ctx: &RenderCtx<'_>, opts: SearchBoxOpts) -> (Rect, Option<Rect>) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let r = opts.rect;
    let clear_rect = opts.show_clear.then(|| {
        let sz = s(22);
        Rect::new(r.right - sz - s(8), r.top + (r.height() - sz) / 2, sz, sz)
    });

    if !t.contrast {
        if opts.focused {
            let (cx, cy) = r.center();
            ctx.orbs.draw_glow_primary(
                ctx.gdi().0,
                ctx.data.mode.index(),
                GlowBlit {
                    cx,
                    cy,
                    rx: (r.width() as f32 * 0.54).round() as i32,
                    ry: (r.height() as f32 * 0.85).round() as i32,
                    alpha: 56,
                },
            );
        }
        if let Some(g) = ctx.gfx() {
            let style = LiquidGlassStyle {
                tint_top: gdiplus::argb(255, t.field),
                tint_bottom: gdiplus::argb(255, t.field),
                rim_outer: if opts.focused {
                    gdiplus::argb(225, ctx.accent_a)
                } else {
                    gdiplus::white_argb(30)
                },
                rim_specular: if opts.focused {
                    gdiplus::argb(240, mix(ctx.accent_a, rgb_white(), 0.35))
                } else {
                    gdiplus::white_argb(85)
                },
                rim_bottom: gdiplus::white_argb(18),
                shadow_alpha: 24,
            };
            g.draw_liquid_glass_capsule(r, style);
            let icon_color = if opts.focused {
                gdiplus::argb(245, ctx.accent_a)
            } else {
                gdiplus::argb(185, t.muted)
            };
            g.draw_search_icon(
                (r.left + s(18)) as f32,
                (r.top + r.height() / 2) as f32,
                s(6) as f32,
                icon_color,
            );
            if let Some(clr) = clear_rect {
                let hov = ctx.hover(HitId::AppClearSearch);
                let bg_a = (28.0 + hov * 38.0).round() as u8;
                g.fill_circle(
                    (clr.left + clr.width() / 2) as f32,
                    (clr.top + clr.height() / 2) as f32,
                    clr.width() as f32 * 0.5,
                    gdiplus::white_argb(bg_a),
                );
                let x_c = mix(t.muted, t.text, 0.3 + hov * 0.7);
                g.draw_close_icon(
                    (clr.left + clr.width() / 2) as f32,
                    (clr.top + clr.height() / 2) as f32,
                    s(4) as f32,
                    gdiplus::argb(240, x_c),
                );
            }
        }
    } else {
        ctx.gdi().glass(
            r,
            r.height() / 2,
            if opts.focused { t.accent } else { t.border },
            t.field,
            t.field,
        );
        if let Some(clr) = clear_rect {
            ctx.gdi().text(clr, "×", ctx.fonts.small_bold, t.text, true);
        }
    }

    let right_pad = if clear_rect.is_some() { s(36) } else { s(14) };
    let edit_h = s(19);
    let edit_rect = Rect::new(
        r.left + s(34),
        r.top + (r.height() - edit_h) / 2,
        (r.width() - s(34) - right_pad).max(s(40)),
        edit_h,
    );
    (edit_rect, clear_rect)
}

/// Apple-style recessed segmented control track hosting mutually-exclusive filter tabs.
/// Returns the right X edge of the rendered track.
fn paint_segmented_bar(
    ctx: &RenderCtx<'_>,
    x: i32,
    y: i32,
    max_w: i32,
    items: &[SegItem<'_>],
    frame: &mut SceneFrame,
) -> i32 {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let h = s(36);
    let pad = s(4);
    let gap = s(2);

    let mut widths: Vec<i32> = items
        .iter()
        .map(|it| (s(22) + it.label.chars().count() as i32 * s(6)).clamp(s(40), s(126)))
        .collect();
    let natural: i32 =
        pad * 2 + widths.iter().sum::<i32>() + gap * widths.len().saturating_sub(1) as i32;
    if natural > max_w && !widths.is_empty() {
        let avail = (max_w - pad * 2 - gap * widths.len().saturating_sub(1) as i32)
            .max(widths.len() as i32 * s(28));
        let sum: i32 = widths.iter().sum();
        let scale = avail as f32 / sum.max(1) as f32;
        for w in &mut widths {
            *w = ((*w as f32 * scale).floor() as i32).max(s(28));
        }
    }
    let total_w =
        (pad * 2 + widths.iter().sum::<i32>() + gap * widths.len().saturating_sub(1) as i32)
            .min(max_w.max(s(40)));
    let track = Rect::new(x, y, total_w, h);

    if !t.contrast
        && let Some(g) = ctx.gfx()
    {
        g.draw_liquid_glass_capsule(
            track,
            LiquidGlassStyle {
                tint_top: gdiplus::white_argb(14),
                tint_bottom: gdiplus::white_argb(6),
                rim_outer: gdiplus::white_argb(26),
                rim_specular: gdiplus::white_argb(72),
                rim_bottom: gdiplus::white_argb(18),
                shadow_alpha: 20,
            },
        );
    } else {
        ctx.gdi().glass(track, h / 2, t.border, t.field, t.field);
    }

    let mut sx = x + pad;
    let seg_h = h - pad * 2;
    for (it, seg_w) in items.iter().zip(widths.iter().copied()) {
        if sx + seg_w > track.right - pad + 1 {
            break;
        }
        let sr = Rect::new(sx, y + pad, seg_w, seg_h);
        frame.push(it.id, sr, it.enabled);
        let hov = if it.enabled { ctx.hover(it.id) } else { 0.0 };

        if !t.contrast
            && let Some(g) = ctx.gfx()
        {
            if it.active {
                g.draw_liquid_glass_capsule(
                    sr,
                    LiquidGlassStyle {
                        tint_top: gdiplus::argb(142, mix(t.raised, ctx.accent_a, 0.34)),
                        tint_bottom: gdiplus::argb(128, mix(t.surface, ctx.accent_b, 0.18)),
                        rim_outer: gdiplus::white_argb(56),
                        rim_specular: gdiplus::white_argb(150),
                        rim_bottom: gdiplus::argb(95, ctx.accent_b),
                        shadow_alpha: 26,
                    },
                );
            } else if hov > 0.02 {
                g.fill_round_rect(
                    sr,
                    seg_h as f32 * 0.5,
                    gdiplus::white_argb((hov * 22.0).round() as u8),
                );
            }
            if ctx.is_focused(it.id) {
                g.stroke_round_rect(
                    sr,
                    seg_h as f32 * 0.5,
                    gdiplus::argb(210, ctx.accent_a),
                    1.3,
                );
            }
        } else if it.active {
            ctx.gdi()
                .glass(sr, seg_h / 2, ctx.accent_a, t.raised, t.surface);
        }

        let ink = if !it.enabled {
            mix(t.muted, t.background, 0.28)
        } else if it.active {
            t.text
        } else {
            mix(t.muted, t.text, hov * 0.65)
        };
        ctx.gdi().text(
            sr,
            it.label,
            if it.active {
                ctx.fonts.small_bold
            } else {
                ctx.fonts.small
            },
            ink,
            true,
        );
        sx += seg_w + gap;
    }

    track.right
}

fn paint_empty_viewport(ctx: &RenderCtx<'_>, viewport: Rect, title: &str, subtitle: &str) {
    let s = |v| ctx.s(v);
    let (cx, cy) = viewport.center();
    if !ctx.theme.contrast {
        ctx.orbs.draw_glow_primary(
            ctx.gdi().0,
            ctx.data.mode.index(),
            GlowBlit {
                cx,
                cy: cy - s(44),
                rx: s(74),
                ry: s(64),
                alpha: 54,
            },
        );
        ctx.orbs
            .draw_header(ctx.gdi().0, ctx.data.mode.index(), cx, cy - s(44));
    }
    ctx.gdi().text(
        Rect::new(
            viewport.left + s(20),
            cy - s(2),
            viewport.width() - s(40),
            s(28),
        ),
        title,
        ctx.fonts.heading,
        ctx.theme.text,
        true,
    );
    ctx.gdi().text_wrap_center(
        Rect::new(
            viewport.left + s(40),
            cy + s(28),
            viewport.width() - s(80),
            s(38),
        ),
        subtitle,
        ctx.fonts.body,
        ctx.theme.muted,
    );
}

fn paint_virtual_list(
    ctx: &RenderCtx<'_>,
    geom: ScrollGeom,
    frame: &mut SceneFrame,
    mut draw_row: impl FnMut(usize, Rect, &mut SceneFrame),
) {
    let s = |v| ctx.s(v);
    let content_h = geom.count as i32 * geom.row_h;
    let needs_scroll = content_h > geom.viewport.height();
    let sb_w = if needs_scroll { s(14) } else { 0 };
    let row_w = geom.viewport.width() - sb_w;

    frame.list_viewport = geom.viewport;
    frame.content_height = content_h;
    frame.row_height = geom.row_h;

    let max_scroll = (content_h - geom.viewport.height()).max(0) as f32;
    let scroll_y = ctx.anim.scroll_y.clamp(0.0, max_scroll);
    let first = (scroll_y / geom.row_h as f32).floor() as usize;
    let visible_n = (geom.viewport.height() / geom.row_h + 2) as usize;
    let last = (first + visible_n).min(geom.count);

    let enter_y = ((1.0 - ctx.anim.view_reveal()) * s(12) as f32).round() as i32;
    {
        let _clip = ctx.begin_dual_clip(geom.viewport);
        for idx in first..last {
            let y = geom.viewport.top + enter_y + idx as i32 * geom.row_h - scroll_y.round() as i32;
            let row_rect = Rect::new(geom.viewport.left, y, row_w, geom.row_h - s(6));
            draw_row(idx, row_rect, frame);
        }
        ctx.flush_all();
    }

    if needs_scroll {
        let track = Rect::new(
            geom.viewport.right - s(8),
            geom.viewport.top + s(4),
            s(6),
            geom.viewport.height() - s(8),
        );
        let ratio = (geom.viewport.height() as f32 / content_h as f32).clamp(0.08, 1.0);
        let thumb_h = (track.height() as f32 * ratio).round().max(s(28) as f32) as i32;
        let travel = (track.height() - thumb_h).max(0);
        let pos = if max_scroll > 0.0 {
            scroll_y / max_scroll
        } else {
            0.0
        };
        let thumb_y = track.top + (travel as f32 * pos).round() as i32;
        let hov = ctx.hover(HitId::ScrollbarThumb);
        let thumb_w = s(5) + (hov * s(3) as f32).round() as i32;
        let thumb = Rect::new(track.right - thumb_w, thumb_y, thumb_w, thumb_h);
        frame.scrollbar_track = track;
        frame.scrollbar_thumb = thumb;
        frame.push(HitId::ScrollbarTrack, track.inset(-s(4)), true);
        frame.push(HitId::ScrollbarThumb, thumb.inset(-s(4)), true);

        let thumb_color = mix(ctx.theme.border, ctx.accent_a, 0.28 + hov * 0.62);
        if !ctx.theme.contrast
            && let Some(g) = ctx.gfx()
        {
            g.fill_round_rect(track, s(3) as f32, gdiplus::white_argb(16));
            g.fill_round_rect(
                thumb,
                thumb_w as f32 * 0.5,
                gdiplus::argb((195.0 + hov * 60.0).round() as u8, thumb_color),
            );
        } else {
            ctx.gdi().round(
                track,
                s(3),
                mix(ctx.theme.background, ctx.theme.border, 0.28),
            );
            ctx.gdi().round(thumb, thumb_w / 2, thumb_color);
        }
    }
}

fn paint_row_shell(ctx: &RenderCtx<'_>, id: HitId, rect: Rect, active: bool, selected: bool) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let hov = ctx.hover(id);
    if !t.contrast
        && let Some(g) = ctx.gfx()
    {
        let top_c = if selected {
            gdiplus::argb(228, mix(t.raised, ctx.accent_a, 0.18 + hov * 0.08))
        } else {
            gdiplus::argb(
                (166.0 + hov * 48.0).round() as u8,
                mix(t.surface, t.raised, 0.32 + hov * 0.46),
            )
        };
        let bot_c = if selected {
            gdiplus::argb(218, mix(t.surface, ctx.accent_b, 0.10))
        } else {
            gdiplus::argb(
                (160.0 + hov * 42.0).round() as u8,
                mix(t.surface, t.field, 0.18),
            )
        };
        let rim = if active || selected {
            gdiplus::argb(168, mix(t.border, ctx.accent_a, 0.62))
        } else {
            gdiplus::white_argb((18.0 + hov * 20.0).round() as u8)
        };
        let hi = if selected || hov > 0.2 { 38 } else { 20 };
        g.glass_card(rect, s(12) as f32, top_c, bot_c, rim, hi);
        if selected {
            let ind = Rect::new(
                rect.left + s(3),
                rect.top + s(12),
                s(3).max(3),
                (rect.height() - s(24)).max(s(12)),
            );
            g.fill_round_rect_gradient(
                ind,
                2.0,
                gdiplus::argb(255, ctx.accent_a),
                gdiplus::argb(255, ctx.accent_b),
                true,
            );
        }
    } else {
        ctx.gdi().glass(
            rect,
            s(12),
            if selected || active {
                t.accent
            } else {
                t.border
            },
            if selected { t.raised } else { t.surface },
            t.surface,
        );
    }
}

fn paint_checkbox(ctx: &RenderCtx<'_>, rect: Rect, checked: bool, hov: f32) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    if !t.contrast
        && let Some(g) = ctx.gfx()
    {
        if checked {
            g.fill_round_rect_gradient(
                rect,
                s(5) as f32,
                gdiplus::argb(255, ctx.accent_a),
                gdiplus::argb(255, ctx.accent_b),
                false,
            );
            let w = rect.width() as f32;
            let h = rect.height() as f32;
            let x1 = rect.left as f32 + w * 0.24;
            let y1 = rect.top as f32 + h * 0.52;
            let x2 = rect.left as f32 + w * 0.43;
            let y2 = rect.top as f32 + h * 0.72;
            let x3 = rect.left as f32 + w * 0.77;
            let y3 = rect.top as f32 + h * 0.30;
            g.draw_line(x1, y1, x2, y2, gdiplus::white_argb(255), 2.0);
            g.draw_line(x2, y2, x3, y3, gdiplus::white_argb(255), 2.0);
        } else {
            g.glass_card(
                rect,
                s(5) as f32,
                gdiplus::argb(230, t.field),
                gdiplus::argb(230, mix(t.field, t.raised, hov * 0.5)),
                gdiplus::argb(200, mix(t.border, ctx.accent_a, hov * 0.55)),
                18,
            );
        }
    } else {
        ctx.gdi().glass(
            rect,
            s(5),
            if checked { t.accent } else { t.border },
            if checked { t.accent } else { t.field },
            if checked { t.accent } else { t.field },
        );
    }
}

fn paint_tag_pill(ctx: &RenderCtx<'_>, rect: Rect, label: &str, color: Color) {
    let r = rect.height() / 2;
    if !ctx.theme.contrast
        && let Some(g) = ctx.gfx()
    {
        g.draw_liquid_glass_capsule(
            rect,
            LiquidGlassStyle {
                tint_top: gdiplus::argb(42, color),
                tint_bottom: gdiplus::argb(20, color),
                rim_outer: gdiplus::argb(115, color),
                rim_specular: gdiplus::argb(165, mix(color, rgb_white(), 0.45)),
                rim_bottom: gdiplus::argb(45, color),
                shadow_alpha: 0,
            },
        );
    } else {
        let bg = mix(ctx.theme.surface, color, 0.20);
        let rim = mix(ctx.theme.surface, color, 0.55);
        ctx.gdi().glass(rect, r, rim, bg, bg);
    }
    ctx.gdi().text(rect, label, ctx.fonts.eyebrow, color, true);
}

fn paint_clean_row(
    ctx: &RenderCtx<'_>,
    idx: usize,
    item: &CleanItem,
    rect: Rect,
    checked: bool,
    selected: bool,
    frame: &mut SceneFrame,
) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let enabled = !ctx.data.action_busy && ctx.data.confirm.is_none();
    let row_id = HitId::Row(idx);
    let chk_id = HitId::RowCheck(idx);
    let cb = Rect::new(
        rect.left + s(14),
        rect.top + (rect.height() - s(18)) / 2,
        s(18),
        s(18),
    );
    frame.push(row_id, rect, enabled);
    frame.push(chk_id, cb.inset(-s(6)), enabled);

    paint_row_shell(ctx, row_id, rect, checked, selected);
    paint_checkbox(ctx, cb, checked, ctx.hover(chk_id));

    let size_w = s(86);
    let pill_w = s(92);
    let tx = cb.right + s(12);
    let tw = (rect.right - s(16) - size_w - pill_w - s(20) - tx).max(s(80));
    let title_r = Rect::new(tx, rect.top + s(8), tw, s(20));
    ctx.gdi()
        .text(title_r, &item.title, ctx.fonts.body_bold, t.text, false);
    let path_r = Rect::new(tx, rect.top + s(28), tw, s(16));
    ctx.gdi()
        .path_text(path_r, &item.path_display, ctx.fonts.small, t.muted);

    let tag_c = match item.safety {
        SafetyLevel::Safe => t.success,
        SafetyLevel::Review => t.warning,
        SafetyLevel::SystemTool => t.info,
    };
    let tag_txt = if item.requires_admin && item.safety != SafetyLevel::SystemTool {
        format!("{} · Admin", copy::safety_label(item.safety))
    } else {
        copy::safety_label(item.safety).to_owned()
    };
    let pill_r = Rect::new(
        rect.right - s(16) - size_w - pill_w - s(8),
        rect.top + (rect.height() - s(22)) / 2,
        pill_w,
        s(22),
    );
    paint_tag_pill(ctx, pill_r, &tag_txt, tag_c);
    let sz_r = Rect::new(
        rect.right - s(16) - size_w,
        rect.top + (rect.height() - s(20)) / 2,
        size_w,
        s(20),
    );
    ctx.gdi().text_right(
        sz_r,
        &copy::format_bytes(item.bytes),
        ctx.fonts.body_bold,
        t.text,
    );
}

fn paint_app_row(
    ctx: &RenderCtx<'_>,
    idx: usize,
    app: &App,
    rect: Rect,
    selected: bool,
    frame: &mut SceneFrame,
) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let enabled = !ctx.data.action_busy && ctx.data.confirm.is_none();
    let row_id = HitId::Row(idx);
    frame.push(row_id, rect, enabled);
    paint_row_shell(ctx, row_id, rect, selected, selected);

    let icon_y = rect.top + (rect.height() - s(32)) / 2;
    let icon_rect = Rect::new(rect.left + s(14), icon_y, s(32), s(32));
    let icon = ctx
        .data
        .app_icons
        .get(&app.id)
        .or_else(|| match app.uninstaller {
            Uninstaller::Msi(_) => ctx.data.fallback_msi.or(ctx.data.fallback_app),
            _ => ctx.data.fallback_app,
        });
    if let Some(ic) = icon {
        icons::draw(ic.raw(), ctx.gdi().0, icon_rect.left, icon_rect.top, s(32));
    } else {
        ctx.gdi()
            .glass(icon_rect, s(8), t.border, t.raised, t.surface);
        let init: String = app
            .name
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_else(|| "A".to_owned());
        ctx.gdi()
            .text(icon_rect, &init, ctx.fonts.heading, ctx.accent_a, true);
    }

    let size_w = s(92);
    let tx = icon_rect.right + s(12);
    let tw = (rect.right - s(16) - size_w - s(12) - tx).max(s(80));
    let name_r = Rect::new(tx, rect.top + s(8), tw, s(20));
    ctx.gdi()
        .text(name_r, &app.name, ctx.fonts.body_bold, t.text, false);
    let sub = if app.version.is_empty() {
        copy::app_type(app).to_owned()
    } else {
        format!("{}  •  {}", copy::app_type(app), app.version)
    };
    ctx.gdi().text(
        Rect::new(tx, rect.top + s(27), tw, s(16)),
        &sub,
        ctx.fonts.small,
        t.muted,
        false,
    );

    let size_txt = match ctx.data.app_sizes.get(&app.id) {
        Some(rep) if rep.total_bytes > 0 => {
            if rep.is_estimate {
                format!("~{}", copy::format_bytes(rep.total_bytes))
            } else {
                copy::format_bytes(rep.total_bytes)
            }
        }
        None if ctx.data.apps_scanning_sizes => "…".to_owned(),
        _ => "—".to_owned(),
    };
    let sz_r = Rect::new(
        rect.right - s(16) - size_w,
        rect.top + (rect.height() - s(20)) / 2,
        size_w,
        s(20),
    );
    ctx.gdi().text_right(
        sz_r,
        &size_txt,
        ctx.fonts.body_bold,
        if size_txt.ends_with("GB") {
            ctx.accent_a
        } else {
            t.text
        },
    );
}

fn paint_leftover_row(
    ctx: &RenderCtx<'_>,
    opts: LeftoverRowOpts<'_>,
    rect: Rect,
    frame: &mut SceneFrame,
) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let enabled = !ctx.data.action_busy && ctx.data.confirm.is_none();
    let row_id = HitId::Row(opts.idx);
    frame.push(row_id, rect, enabled && opts.show_check);
    paint_row_shell(ctx, row_id, rect, opts.checked, false);

    let mut x = rect.left + s(14);
    if opts.show_check {
        let cb = Rect::new(x, rect.top + (rect.height() - s(18)) / 2, s(18), s(18));
        frame.push(HitId::RowCheck(opts.idx), cb.inset(-s(6)), enabled);
        paint_checkbox(ctx, cb, opts.checked, ctx.hover(HitId::RowCheck(opts.idx)));
        x = cb.right + s(12);
    }
    let tag_c = match opts.kind {
        Kind::Cache => t.success,
        Kind::AndroidData => t.warning,
        Kind::RegistrySettings => t.info,
        Kind::Shortcut => ctx.accent_a,
        Kind::InstalledFiles => t.danger,
        Kind::AppData => t.muted,
    };
    let pill_w = s(112);
    paint_tag_pill(
        ctx,
        Rect::new(x, rect.top + (rect.height() - s(22)) / 2, pill_w, s(22)),
        copy::category(opts.kind),
        tag_c,
    );
    let size_w = s(88);
    let tx = x + pill_w + s(12);
    let loc_w = (rect.right - s(16) - size_w - s(8) - tx).max(s(80));
    let loc_r = Rect::new(tx, rect.top + (rect.height() - s(18)) / 2, loc_w, s(18));
    ctx.gdi()
        .path_text(loc_r, opts.location, ctx.fonts.small, t.text);
    let sz = opts
        .bytes
        .filter(|&b| b > 0)
        .map_or("—".to_owned(), copy::format_bytes);
    let sz_r = Rect::new(
        rect.right - s(16) - size_w,
        rect.top + (rect.height() - s(20)) / 2,
        size_w,
        s(20),
    );
    ctx.gdi().text_right(sz_r, &sz, ctx.fonts.body_bold, t.text);
}

fn paint_disk_row(
    ctx: &RenderCtx<'_>,
    idx: usize,
    entry: &AnalyzerEntry,
    rect: Rect,
    selected: bool,
    frame: &mut SceneFrame,
) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let enabled = !ctx.data.action_busy && ctx.data.confirm.is_none();
    let row_id = HitId::Row(idx);
    frame.push(row_id, rect, enabled);
    paint_row_shell(ctx, row_id, rect, selected, selected);

    let badge_c = match entry.protection {
        PathProtection::SystemLocked => t.danger,
        PathProtection::ContainerOnly => t.warning,
        PathProtection::Deletable if entry.is_dir => t.info,
        PathProtection::Deletable => ctx.accent_b,
    };
    let badge = Rect::new(
        rect.left + s(14),
        rect.top + (rect.height() - s(30)) / 2,
        s(30),
        s(30),
    );
    let bg = mix(t.surface, badge_c, 0.20);
    if !t.contrast
        && let Some(g) = ctx.gfx()
    {
        g.glass_card(
            badge,
            s(9) as f32,
            gdiplus::argb(230, bg),
            gdiplus::argb(224, bg),
            gdiplus::argb(135, badge_c),
            20,
        );
        let (bcx, bcy) = badge.center();
        let ir = s(7) as f32;
        match entry.protection {
            PathProtection::SystemLocked => {
                g.draw_shield_icon(bcx as f32, bcy as f32, ir, gdiplus::argb(245, badge_c));
            }
            _ if entry.is_dir => {
                g.draw_folder_icon(bcx as f32, bcy as f32, ir, gdiplus::argb(245, badge_c));
            }
            _ => {
                g.draw_file_icon(bcx as f32, bcy as f32, ir, gdiplus::argb(245, badge_c));
            }
        }
    } else {
        let glyph = match entry.protection {
            PathProtection::SystemLocked => "!",
            _ if entry.is_dir => "D",
            _ => "F",
        };
        ctx.gdi()
            .glass(badge, s(9), mix(t.surface, badge_c, 0.55), bg, bg);
        ctx.gdi()
            .text(badge, glyph, ctx.fonts.body_bold, badge_c, true);
    }

    let size_w = s(86);
    let share_w = s(98);
    let tag_w = if entry.protection == PathProtection::Deletable {
        0
    } else {
        s(88)
    };
    let tx = badge.right + s(12);
    let right_limit = rect.right - s(16) - size_w - share_w - tag_w - s(22);
    ctx.gdi().text(
        Rect::new(tx, rect.top + s(8), (right_limit - tx).max(s(80)), s(20)),
        &entry.name,
        ctx.fonts.body_bold,
        t.text,
        false,
    );
    ctx.gdi().path_text(
        Rect::new(tx, rect.top + s(27), (right_limit - tx).max(s(80)), s(16)),
        &entry.path.to_string_lossy(),
        ctx.fonts.small,
        t.muted,
    );

    let sx = rect.right - s(16) - size_w - share_w - s(10);
    if tag_w > 0 {
        let (lbl, col) = match entry.protection {
            PathProtection::SystemLocked => (copy::BADGE_PROTECTED, t.danger),
            PathProtection::ContainerOnly => (copy::BADGE_OPEN_ONLY, t.warning),
            PathProtection::Deletable => ("", t.muted),
        };
        let tag_r = Rect::new(
            sx - tag_w - s(8),
            rect.top + (rect.height() - s(22)) / 2,
            tag_w,
            s(22),
        );
        paint_tag_pill(ctx, tag_r, lbl, col);
    }
    ctx.gdi().text_right(
        Rect::new(sx, rect.top + s(10), share_w, s(15)),
        &format!("{:.1}%", entry.share_percent),
        ctx.fonts.small,
        t.muted,
    );
    let bar = Rect::new(sx, rect.top + s(29), share_w, s(6));
    let ratio = (entry.share_percent / 100.0).clamp(0.0, 1.0);
    let fw = (bar.width() as f32 * ratio).round() as i32;
    let fc = if ratio >= 0.4 { t.danger } else { ctx.accent_a };
    if !t.contrast
        && let Some(g) = ctx.gfx()
    {
        g.fill_round_rect(bar, s(3) as f32, gdiplus::argb(235, t.field));
        if fw > 0 {
            g.fill_round_rect(
                Rect::new(bar.left, bar.top, fw.max(s(4)), bar.height()),
                s(3) as f32,
                gdiplus::argb(255, fc),
            );
        }
    } else {
        ctx.gdi().round(bar, s(3), t.field);
        if fw > 0 {
            ctx.gdi().round(
                Rect::new(bar.left, bar.top, fw.max(s(4)), bar.height()),
                s(3),
                fc,
            );
        }
    }
    let sz_r = Rect::new(
        rect.right - s(16) - size_w,
        rect.top + (rect.height() - s(20)) / 2,
        size_w,
        s(20),
    );
    ctx.gdi().text_right(
        sz_r,
        &copy::format_bytes(entry.bytes),
        ctx.fonts.body_bold,
        t.text,
    );
}

fn paint_repair_row(
    ctx: &RenderCtx<'_>,
    idx: usize,
    item: &RepairItem,
    rect: Rect,
    checked: bool,
    selected: bool,
    frame: &mut SceneFrame,
) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let enabled = !ctx.data.action_busy && ctx.data.confirm.is_none();
    let row_id = HitId::Row(idx);
    let chk_id = HitId::RowCheck(idx);
    let cb = Rect::new(
        rect.left + s(14),
        rect.top + (rect.height() - s(18)) / 2,
        s(18),
        s(18),
    );
    frame.push(row_id, rect, enabled);
    frame.push(chk_id, cb.inset(-s(6)), enabled);

    paint_row_shell(ctx, row_id, rect, checked, selected);
    paint_checkbox(ctx, cb, checked, ctx.hover(chk_id));

    let pill_w = s(122);
    let tx = cb.right + s(12);
    let tw = (rect.right - s(16) - pill_w - s(14) - tx).max(s(80));
    let title_r = Rect::new(tx, rect.top + s(8), tw, s(20));
    ctx.gdi()
        .text(title_r, &item.title, ctx.fonts.body_bold, t.text, false);
    ctx.gdi().text(
        Rect::new(tx, rect.top + s(27), tw, s(16)),
        &format!("{}  •  {}", item.status_note, item.detail),
        ctx.fonts.small,
        t.muted,
        false,
    );
    let tag_c = match item.action {
        RepairAction::InfoOnly => t.muted,
        _ => match item.status {
            RepairStatus::Missing => t.danger,
            RepairStatus::Incomplete => t.warning,
        },
    };
    let tag_txt = if item.action == RepairAction::InfoOnly {
        copy::INFO_ONLY_BADGE.to_owned()
    } else if item.requires_admin {
        format!("{} · Admin", copy::repair_status_label(item.status))
    } else {
        copy::repair_status_label(item.status).to_owned()
    };
    let pill_r = Rect::new(
        rect.right - s(16) - pill_w,
        rect.top + (rect.height() - s(22)) / 2,
        pill_w,
        s(22),
    );
    paint_tag_pill(ctx, pill_r, &tag_txt, tag_c);
}

fn draw_button_glow(ctx: &RenderCtx<'_>, rect: Rect, danger: bool, strength: f32) {
    if ctx.theme.contrast || strength <= 0.01 {
        return;
    }
    let (cx, cy) = rect.center();
    let rx = (rect.width() as f32 * 0.68).round() as i32;
    let ry = (rect.height() as f32 * 0.98).round() as i32;
    let alpha = (strength.clamp(0.0, 1.0) * 110.0).round() as u8;
    let blit = GlowBlit {
        cx,
        cy: cy + 2,
        rx,
        ry,
        alpha,
    };
    if danger {
        ctx.orbs.draw_glow_danger(ctx.gdi().0, blit);
    } else {
        ctx.orbs
            .draw_glow_primary(ctx.gdi().0, ctx.data.mode.index(), blit);
    }
}

fn draw_liquid_glass_button(ctx: &RenderCtx<'_>, opts: PillOpts<'_>, frame: &mut SceneFrame) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let hov = if opts.enabled {
        ctx.hover(opts.id)
    } else {
        0.0
    };
    let prs = if opts.enabled {
        ctx.press(opts.id)
    } else {
        0.0
    };
    frame.push(opts.id, opts.rect, opts.enabled);

    let effective_tone = if opts.danger && opts.tone == LiquidTone::Clear {
        LiquidTone::Coral
    } else {
        opts.tone
    };
    let ink = match effective_tone {
        LiquidTone::Emerald => mix(t.success, rgb_white(), 0.58),
        LiquidTone::Coral => mix(t.danger, rgb_white(), 0.45),
        LiquidTone::Accent => t.ink,
        LiquidTone::Clear if !opts.enabled => mix(t.muted, t.background, 0.22),
        LiquidTone::Clear => mix(t.text, t.muted, 0.14 - hov * 0.14),
    };

    if !t.contrast {
        if effective_tone == LiquidTone::Accent && opts.enabled {
            draw_button_glow(ctx, opts.rect, false, 0.30 + hov * 0.24);
        }
        if let Some(g) = ctx.gfx() {
            let style = match effective_tone {
                LiquidTone::Emerald => LiquidGlassStyle {
                    tint_top: gdiplus::argb(46, t.success),
                    tint_bottom: gdiplus::argb(22, t.success),
                    rim_outer: gdiplus::argb(122, t.success),
                    rim_specular: gdiplus::argb(190, mix(t.success, rgb_white(), 0.55)),
                    rim_bottom: gdiplus::argb(64, t.success),
                    shadow_alpha: 24,
                },
                LiquidTone::Coral => LiquidGlassStyle {
                    tint_top: gdiplus::argb((48.0 + hov * 24.0).round() as u8, t.danger),
                    tint_bottom: gdiplus::argb((22.0 + hov * 14.0).round() as u8, t.danger),
                    rim_outer: gdiplus::argb((122.0 + hov * 45.0).round() as u8, t.danger),
                    rim_specular: gdiplus::argb(190, mix(t.danger, rgb_white(), 0.55)),
                    rim_bottom: gdiplus::argb(64, t.danger),
                    shadow_alpha: 24,
                },
                LiquidTone::Accent => LiquidGlassStyle {
                    tint_top: gdiplus::argb(
                        (124.0 + hov * 28.0 - prs * 16.0).round() as u8,
                        ctx.accent_a,
                    ),
                    tint_bottom: gdiplus::argb(
                        (92.0 + hov * 24.0 - prs * 14.0).round() as u8,
                        ctx.accent_b,
                    ),
                    rim_outer: gdiplus::white_argb(72),
                    rim_specular: gdiplus::white_argb(180),
                    rim_bottom: gdiplus::argb(95, ctx.accent_b),
                    shadow_alpha: 28,
                },
                LiquidTone::Clear => {
                    let top_a = if opts.enabled {
                        (20.0 + hov * 18.0 - prs * 6.0).max(10.0).round() as u8
                    } else {
                        10
                    };
                    let bot_a = if opts.enabled {
                        (7.0 + hov * 8.0).round() as u8
                    } else {
                        4
                    };
                    let rim_outer = if ctx.is_focused(opts.id) {
                        gdiplus::argb(215, ctx.accent_a)
                    } else {
                        gdiplus::white_argb(if opts.enabled {
                            (34.0 + hov * 28.0).round() as u8
                        } else {
                            16
                        })
                    };
                    let rim_spec = gdiplus::white_argb(if opts.enabled {
                        (105.0 + hov * 40.0).round() as u8
                    } else {
                        36
                    });
                    LiquidGlassStyle {
                        tint_top: gdiplus::white_argb(top_a),
                        tint_bottom: gdiplus::white_argb(bot_a),
                        rim_outer,
                        rim_specular: rim_spec,
                        rim_bottom: gdiplus::white_argb(if opts.enabled { 28 } else { 10 }),
                        shadow_alpha: if opts.enabled { 22 } else { 8 },
                    }
                }
            };
            g.draw_liquid_glass_capsule(opts.rect, style);
            if opts.icon != BtnIcon::None {
                let icx = (opts.rect.left + s(16)) as f32;
                let icy = (opts.rect.top + opts.rect.height() / 2) as f32;
                let ir = s(5).max(4) as f32;
                let ic = gdiplus::argb(
                    if opts.enabled || effective_tone == LiquidTone::Emerald {
                        238
                    } else {
                        110
                    },
                    ink,
                );
                match opts.icon {
                    BtnIcon::Refresh => g.draw_refresh_icon(icx, icy, ir, ic),
                    BtnIcon::ChevronUp => g.draw_chevron_up_icon(icx, icy, ir, ic),
                    BtnIcon::Shield => g.draw_shield_icon(icx, icy, ir, ic),
                    BtnIcon::Gear => g.draw_gear_icon(icx, icy, ir, ic),
                    BtnIcon::Globe => g.draw_globe_icon(icx, icy, ir, ic),
                    BtnIcon::GitBranch => g.draw_git_branch_icon(icx, icy, ir, ic),
                    BtnIcon::DotEmerald => {
                        g.fill_circle(
                            icx - s(2) as f32,
                            icy,
                            s(3).max(3) as f32,
                            gdiplus::argb(245, t.success),
                        );
                    }
                    BtnIcon::DotCoral => {
                        g.fill_circle(
                            icx - s(2) as f32,
                            icy,
                            s(3).max(3) as f32,
                            gdiplus::argb(245, t.danger),
                        );
                    }
                    BtnIcon::None => {}
                }
            }
        }
    } else {
        ctx.gdi().glass(
            opts.rect,
            opts.rect.height() / 2,
            if opts.active || ctx.is_focused(opts.id) {
                t.accent
            } else {
                t.border
            },
            if opts.active { t.accent } else { t.raised },
            t.surface,
        );
    }

    let text_rect = match opts.icon {
        BtnIcon::None => opts.rect,
        BtnIcon::DotEmerald | BtnIcon::DotCoral => Rect::new(
            opts.rect.left + s(20),
            opts.rect.top,
            opts.rect.width() - s(24),
            opts.rect.height(),
        ),
        _ => Rect::new(
            opts.rect.left + s(24),
            opts.rect.top,
            opts.rect.width() - s(28),
            opts.rect.height(),
        ),
    };
    ctx.gdi().text(
        text_rect,
        opts.label,
        if opts.active || effective_tone == LiquidTone::Emerald {
            ctx.fonts.small_bold
        } else {
            ctx.fonts.small
        },
        ink,
        true,
    );
}

fn draw_liquid_primary_cta(ctx: &RenderCtx<'_>, opts: PillOpts<'_>, frame: &mut SceneFrame) {
    let t = ctx.theme;
    let hov = if opts.enabled {
        ctx.hover(opts.id)
    } else {
        0.0
    };
    let prs = if opts.enabled {
        ctx.press(opts.id)
    } else {
        0.0
    };
    frame.push(opts.id, opts.rect, opts.enabled);
    let (start, end) = if opts.danger {
        (
            mix(t.danger, rgb_white(), hov * 0.10),
            mix(rgb_coral(), rgb_white(), hov * 0.08),
        )
    } else {
        (
            mix(ctx.accent_a, rgb_white(), hov * 0.12),
            mix(ctx.accent_b, rgb_white(), hov * 0.10),
        )
    };
    let s1 = mix(start, t.background, prs * 0.2);
    let s2 = mix(end, t.background, prs * 0.2);

    if !t.contrast {
        if opts.enabled {
            draw_button_glow(ctx, opts.rect, opts.danger, 0.56 + hov * 0.36);
        }
        if let Some(g) = ctx.gfx() {
            let style = if opts.enabled {
                LiquidGlassStyle {
                    tint_top: gdiplus::argb(226, s1),
                    tint_bottom: gdiplus::argb(238, s2),
                    rim_outer: if ctx.is_focused(opts.id) {
                        gdiplus::white_argb(245)
                    } else {
                        gdiplus::white_argb(128)
                    },
                    rim_specular: gdiplus::white_argb(210),
                    rim_bottom: gdiplus::white_argb(95),
                    shadow_alpha: 42,
                }
            } else {
                // Disabled primary CTA becomes a calm frosted Clear Liquid Glass capsule (zero muddy slab).
                LiquidGlassStyle {
                    tint_top: gdiplus::white_argb(14),
                    tint_bottom: gdiplus::white_argb(6),
                    rim_outer: gdiplus::white_argb(22),
                    rim_specular: gdiplus::white_argb(48),
                    rim_bottom: gdiplus::white_argb(10),
                    shadow_alpha: 10,
                }
            };
            g.draw_liquid_glass_capsule(opts.rect, style);
        }
    } else {
        ctx.gdi().glass(
            opts.rect,
            opts.rect.height() / 2,
            if opts.enabled { start } else { t.border },
            if opts.enabled { s1 } else { t.surface },
            if opts.enabled { s2 } else { t.surface },
        );
    }
    ctx.gdi().text(
        opts.rect,
        opts.label,
        ctx.fonts.body_bold,
        if opts.enabled {
            t.ink
        } else {
            mix(t.muted, t.background, 0.20)
        },
        true,
    );
}

fn paint_action_bar(
    ctx: &RenderCtx<'_>,
    opts: ActionBarOpts<'_>,
    primary_group: &[DockBtn<'_>],
    context_group: &[DockBtn<'_>],
    frame: &mut SceneFrame,
) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let bar = opts.rect;

    // 1. Confirmation mode: crimson-obsidian Liquid Glass floating capsule dock.
    if let Some(confirm) = &ctx.data.confirm {
        if !t.contrast
            && let Some(g) = ctx.gfx()
        {
            g.draw_liquid_glass_capsule(
                bar,
                LiquidGlassStyle {
                    tint_top: gdiplus::argb(72, t.danger),
                    tint_bottom: gdiplus::argb(42, mix(t.surface, t.danger, 0.5)),
                    rim_outer: gdiplus::argb(150, t.danger),
                    rim_specular: gdiplus::argb(185, mix(t.danger, rgb_white(), 0.5)),
                    rim_bottom: gdiplus::argb(65, t.danger),
                    shadow_alpha: 38,
                },
            );
            g.draw_warning_icon(
                (bar.left + s(26)) as f32,
                (bar.top + bar.height() / 2) as f32,
                s(9) as f32,
                gdiplus::argb(245, t.danger),
            );
        } else {
            ctx.gdi()
                .glass(bar, bar.height() / 2, t.danger, t.raised, t.surface);
        }
        let no_rect = Rect::new(
            bar.right - s(212),
            bar.top + (bar.height() - s(36)) / 2,
            s(90),
            s(36),
        );
        let yes_rect = Rect::new(
            bar.right - s(114),
            bar.top + (bar.height() - s(36)) / 2,
            s(102),
            s(36),
        );
        let msg_w = (no_rect.left - bar.left - s(54)).max(s(120));
        ctx.gdi().text(
            Rect::new(bar.left + s(44), bar.top, msg_w, bar.height()),
            &format!("{}  {}", confirm.title, confirm.detail),
            ctx.fonts.body_bold,
            t.text,
            false,
        );
        draw_liquid_glass_button(
            ctx,
            PillOpts {
                id: HitId::ConfirmNo,
                rect: no_rect,
                label: copy::CANCEL,
                icon: BtnIcon::None,
                tone: LiquidTone::Clear,
                active: false,
                enabled: true,
                danger: false,
            },
            frame,
        );
        draw_liquid_primary_cta(
            ctx,
            PillOpts {
                id: HitId::ConfirmYes,
                rect: yes_rect,
                label: copy::CONFIRM,
                icon: BtnIcon::None,
                tone: LiquidTone::Coral,
                active: true,
                enabled: true,
                danger: true,
            },
            frame,
        );
        return;
    }

    // 2. Blocking action running: calm Liquid Glass floating capsule dock with spinner.
    if ctx.data.action_busy {
        if !t.contrast
            && let Some(g) = ctx.gfx()
        {
            g.draw_liquid_glass_capsule(
                bar,
                LiquidGlassStyle {
                    tint_top: gdiplus::argb(46, ctx.accent_a),
                    tint_bottom: gdiplus::argb(24, ctx.accent_b),
                    rim_outer: gdiplus::argb(128, ctx.accent_a),
                    rim_specular: gdiplus::white_argb(135),
                    rim_bottom: gdiplus::argb(58, ctx.accent_b),
                    shadow_alpha: 32,
                },
            );
            let phase = (ctx.anim.elapsed_secs(t.motion_enabled) * 1.25).fract();
            g.draw_activity_spinner(
                (bar.left + s(28)) as f32,
                (bar.top + bar.height() / 2) as f32,
                s(8) as f32,
                phase,
                ctx.accent_a,
            );
        } else {
            ctx.gdi()
                .glass(bar, bar.height() / 2, t.accent, t.raised, t.surface);
        }
        ctx.gdi().text(
            Rect::new(bar.left + s(48), bar.top, bar.width() - s(64), bar.height()),
            ctx.data.status,
            ctx.fonts.body,
            t.text,
            false,
        );
        return;
    }

    // 3. Normal mode: floating full-capsule Apple Liquid Glass command dock.
    if !t.contrast
        && let Some(g) = ctx.gfx()
    {
        g.draw_liquid_glass_capsule(
            bar,
            LiquidGlassStyle {
                tint_top: gdiplus::white_argb(18),
                tint_bottom: gdiplus::white_argb(8),
                rim_outer: gdiplus::white_argb(30),
                rim_specular: gdiplus::white_argb(92),
                rim_bottom: gdiplus::white_argb(22),
                shadow_alpha: 36,
            },
        );
    } else {
        ctx.gdi()
            .glass(bar, bar.height() / 2, t.border, t.surface, t.surface);
    }

    let btn_h = s(36);
    let btn_y = bar.top + (bar.height() - btn_h) / 2;
    let cta_w = (s(48) + opts.primary_label.len() as i32 * s(8)).clamp(s(132), s(202));
    let cta_h = s(38);
    let cta_rect = Rect::new(
        bar.right - s(10) - cta_w,
        bar.top + (bar.height() - cta_h) / 2,
        cta_w,
        cta_h,
    );

    let mut x = bar.left + s(12);
    for btn in primary_group {
        let icon_pad = match btn.icon {
            BtnIcon::None => 0,
            BtnIcon::DotEmerald | BtnIcon::DotCoral => s(14),
            _ => s(18),
        };
        let w = (s(26) + icon_pad + btn.label.chars().count() as i32 * s(6)).clamp(s(62), s(134));
        if x + w > cta_rect.left - s(12) {
            break;
        }
        draw_liquid_glass_button(
            ctx,
            PillOpts {
                id: btn.id,
                rect: Rect::new(x, btn_y, w, btn_h),
                label: btn.label,
                icon: btn.icon,
                tone: btn.tone,
                active: false,
                enabled: btn.enabled,
                danger: false,
            },
            frame,
        );
        x += w + s(8);
    }

    if !primary_group.is_empty() && !context_group.is_empty() && x + s(18) < cta_rect.left {
        if !t.contrast
            && let Some(g) = ctx.gfx()
        {
            g.draw_line(
                (x + s(2)) as f32,
                (bar.top + s(16)) as f32,
                (x + s(2)) as f32,
                (bar.bottom - s(16)) as f32,
                gdiplus::white_argb(26),
                1.0,
            );
        }
        x += s(12);
    }

    for btn in context_group {
        let icon_pad = match btn.icon {
            BtnIcon::None => 0,
            BtnIcon::DotEmerald | BtnIcon::DotCoral => s(14),
            _ => s(18),
        };
        let w = (s(26) + icon_pad + btn.label.chars().count() as i32 * s(6)).clamp(s(62), s(134));
        if x + w > cta_rect.left - s(12) {
            break;
        }
        draw_liquid_glass_button(
            ctx,
            PillOpts {
                id: btn.id,
                rect: Rect::new(x, btn_y, w, btn_h),
                label: btn.label,
                icon: btn.icon,
                tone: btn.tone,
                active: false,
                enabled: btn.enabled,
                danger: false,
            },
            frame,
        );
        x += w + s(8);
    }

    draw_liquid_primary_cta(
        ctx,
        PillOpts {
            id: HitId::PrimaryAction,
            rect: cta_rect,
            label: opts.primary_label,
            icon: BtnIcon::None,
            tone: LiquidTone::Accent,
            active: true,
            enabled: opts.primary_enabled,
            danger: opts.primary_danger,
        },
        frame,
    );
}

const fn rgb_white() -> Color {
    super::glass::rgb(255, 255, 255)
}

const fn rgb_coral() -> Color {
    super::glass::rgb(236, 78, 128)
}
