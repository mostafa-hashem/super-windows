use std::collections::{HashMap, HashSet};

use super::gdiplus::{self, GlowStyle, Graphics, RingStyle, ScannerStyle};
use super::glass::{Animator, Canvas, Color, Rect, Theme, mix};
use super::native::font;
use super::surface::{BackdropCache, OrbCache};
use crate::analyzer::{AnalyzerEntry, AnalyzerSnapshot};
use crate::cleaner::{CleanCategory, CleanItem, DeleteMode, PathProtection, SafetyLevel};
use crate::cleanup::{AppSizeReport, Candidate, Kind, PreviewItem};
use crate::inventory::{App, Identity, Uninstaller};
use crate::repair::{RepairAction, RepairCategory, RepairItem, RepairStatus};
use crate::strings as copy;
use crate::win::storage::{DriveInfo, SystemTelemetry};
use crate::win::{Handle, icons};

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
        Self {
            small: font(dpi, 9, 400),
            small_bold: font(dpi, 9, 600),
            eyebrow: font(dpi, 8, 700),
            body: font(dpi, 10, 400),
            body_bold: font(dpi, 10, 600),
            heading: font(dpi, 12, 600),
            title: font(dpi, 20, 700),
            hero: font(dpi, 24, 700),
            scan_btn: font(dpi, 14, 600),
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
    pub can_cancel_scan: bool,
    pub sfc_running: bool,
    pub hovered: Option<HitId>,
    pub focused: Option<HitId>,
    pub confirm: Option<ConfirmView<'a>>,
    pub search_query: &'a str,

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

struct RenderCtx<'a> {
    c: Canvas,
    theme: &'a Theme,
    fonts: &'a Fonts,
    orbs: &'a OrbCache,
    anim: &'a Animator,
    data: &'a ViewData<'a>,
    accent_a: Color,
    accent_b: Color,
    dpi: i32,
}

impl RenderCtx<'_> {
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
}

#[derive(Clone, Copy)]
struct PillOpts<'a> {
    id: HitId,
    rect: Rect,
    label: &'a str,
    active: bool,
    enabled: bool,
    danger: bool,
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

pub struct Surfaces {
    pub backbuffer: super::surface::Backbuffer,
    pub backdrop: BackdropCache,
    pub orbs: OrbCache,
}

impl Default for Surfaces {
    fn default() -> Self {
        Self {
            backbuffer: super::surface::Backbuffer::default(),
            backdrop: BackdropCache::default(),
            orbs: OrbCache::default(),
        }
    }
}

pub fn nav_item_rect(dpi: i32, mode: Mode) -> Rect {
    let s = |v: i32| v * dpi / 96;
    let sb_left = s(14);
    let sb_top = s(14);
    let sb_w = s(232);
    let x = sb_left + s(12);
    let w = sb_w - s(24);
    let h = s(40);
    let y = match mode {
        Mode::SmartClean => sb_top + s(82),
        Mode::Apps => sb_top + s(156),
        Mode::DiskAnalyzer => sb_top + s(201),
        Mode::SystemRepair => sb_top + s(246),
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

fn paint_static_backdrop(dc: Handle, width: i32, height: i32, mode: Mode, theme: &Theme, dpi: i32) {
    let s = |v: i32| v * dpi / 96;
    let c = Canvas(dc);
    let full = Rect::new(0, 0, width, height);
    let (accent_a, accent_b) = theme.mode_accents(mode.index());

    if theme.contrast {
        c.fill(full, theme.background);
        let sb = sidebar_rect(height, dpi);
        c.glass(sb, s(20), theme.border, theme.sidebar, theme.sidebar);
        return;
    }

    c.gradient(full, mix(theme.background, accent_a, 0.14), theme.background, true);
    if let Some(g) = Graphics::from_hdc(dc) {
        let fw = width as f32;
        let fh = height as f32;
        // Soft multi-lobe ambient nebula matching Super Mac's atmospheric depth.
        g.fill_radial_glow(
            fw * 0.62,
            fh * 0.08,
            fw * 0.46,
            fh * 0.46,
            gdiplus::argb(74, accent_a),
            gdiplus::argb(0, accent_a),
        );
        g.fill_radial_glow(
            fw * 0.30,
            fh * 0.90,
            fw * 0.40,
            fh * 0.40,
            gdiplus::argb(50, accent_b),
            gdiplus::argb(0, accent_b),
        );
        g.fill_radial_glow(
            fw * 0.90,
            fh * 0.56,
            fw * 0.30,
            fh * 0.38,
            gdiplus::argb(34, accent_b),
            gdiplus::argb(0, accent_b),
        );
        let sb = sidebar_rect(height, dpi);
        g.glass_card(
            sb,
            s(20) as f32,
            gdiplus::argb(232, mix(theme.sidebar, accent_a, 0.05)),
            gdiplus::argb(242, mix(theme.sidebar, theme.background, 0.16)),
            gdiplus::argb(110, theme.border),
            42,
        );
    }
}

pub fn render_scene(
    target_dc: Handle,
    theme: &Theme,
    fonts: &Fonts,
    surfaces: &mut Surfaces,
    anim: &Animator,
    data: &ViewData<'_>,
) -> SceneFrame {
    let mut frame = SceneFrame::default();
    let w = data.width.max(1);
    let h = data.height.max(1);
    surfaces.orbs.ensure(data.dpi, theme);
    surfaces.backdrop.ensure(target_dc, w, h, data.mode.index(), theme.contrast, |dc| {
        paint_static_backdrop(dc, w, h, data.mode, theme, data.dpi);
    });
    surfaces.backdrop.blit(target_dc, anim.mode_crossfade());

    let (accent_a, accent_b) = theme.mode_accents(data.mode.index());
    let ctx = RenderCtx {
        c: Canvas(target_dc),
        theme,
        fonts,
        orbs: &surfaces.orbs,
        anim,
        data,
        accent_a,
        accent_b,
        dpi: data.dpi,
    };

    let active_nav = nav_item_rect(data.dpi, data.mode);
    frame.sidebar_target_y = active_nav.top as f32;

    paint_sidebar(&ctx, &mut frame);

    let area = content_rect(w, h, data.dpi);
    let show_hero = is_hero_landing(data);
    if data.scanning {
        paint_scanning_stage(&ctx, area, &mut frame);
    } else if show_hero {
        paint_hero_landing(&ctx, area, &mut frame);
    } else {
        match data.mode {
            Mode::SmartClean => paint_clean_workspace(&ctx, area, &mut frame),
            Mode::Apps => paint_apps_workspace(&ctx, area, &mut frame),
            Mode::DiskAnalyzer => paint_disk_workspace(&ctx, area, &mut frame),
            Mode::SystemRepair => paint_repair_workspace(&ctx, area, &mut frame),
        }
    }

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

    // Brand lockup.
    let bx = sb.left + s(32);
    let by = sb.top + s(36);
    if !t.contrast {
        ctx.orbs.draw_brand(ctx.c.0, bx, by);
    } else {
        let tile = Rect::new(sb.left + s(16), sb.top + s(20), s(32), s(32));
        ctx.c.glass(tile, s(8), t.accent, t.raised, t.surface);
    }
    ctx.c.text(
        Rect::new(sb.left + s(58), sb.top + s(17), sb.width() - s(70), s(21)),
        copy::TITLE,
        ctx.fonts.heading,
        t.text,
        false,
    );
    ctx.c.text(
        Rect::new(sb.left + s(58), sb.top + s(38), sb.width() - s(70), s(16)),
        copy::BRAND_SUBTITLE,
        ctx.fonts.small,
        t.muted,
        false,
    );

    // Smoothly sliding active nav pill.
    let sample_nav = nav_item_rect(ctx.dpi, ctx.data.mode);
    let pill = Rect::new(
        sample_nav.left,
        ctx.anim.sidebar_y.round() as i32,
        sample_nav.width(),
        sample_nav.height(),
    );
    if !t.contrast
        && let Some(g) = Graphics::from_hdc(ctx.c.0)
    {
        g.glass_card(
            pill,
            s(11) as f32,
            gdiplus::argb(225, mix(t.raised, ctx.accent_a, 0.28)),
            gdiplus::argb(210, mix(t.surface, ctx.accent_b, 0.16)),
            gdiplus::argb(180, mix(t.border, ctx.accent_a, 0.55)),
            44,
        );
    } else {
        ctx.c.glass(pill, s(11), t.accent, t.raised, t.surface);
    }

    // Section header.
    ctx.c.text(
        Rect::new(sb.left + s(20), sb.top + s(133), sb.width() - s(40), s(16)),
        copy::SIDEBAR_TOOLS,
        ctx.fonts.eyebrow,
        t.muted,
        false,
    );

    let can_switch = !ctx.data.action_busy && !ctx.data.app_reviewing && ctx.data.confirm.is_none();
    for mode in Mode::ALL {
        let r = nav_item_rect(ctx.dpi, mode);
        let id = HitId::Nav(mode);
        let active = ctx.data.mode == mode;
        let hov = ctx.hover(id);
        frame.push(id, r, can_switch);

        if !active && hov > 0.02 && !t.contrast {
            let alpha = (hov * 115.0).round() as u8;
            if let Some(g) = Graphics::from_hdc(ctx.c.0) {
                g.fill_round_rect(r, s(11) as f32, gdiplus::argb(alpha, t.raised));
            }
        }
        if ctx.is_focused(id) && !t.contrast {
            if let Some(g) = Graphics::from_hdc(ctx.c.0) {
                g.stroke_round_rect(r, s(11) as f32, gdiplus::argb(200, ctx.accent_a), 1.4);
            }
        }

        let icon_cx = r.left + s(20);
        let icon_cy = r.top + r.height() / 2;
        if !t.contrast {
            ctx.orbs.draw_nav(ctx.c.0, mode.index(), icon_cx, icon_cy);
        }

        let badge = nav_badge(ctx.data, mode);
        let badge_w = if badge.is_some() { s(58) } else { 0 };
        let label_color = if active {
            t.text
        } else if can_switch {
            mix(t.muted, t.text, 0.35 + hov * 0.65)
        } else {
            mix(t.muted, t.sidebar, 0.35)
        };
        ctx.c.text(
            Rect::new(r.left + s(40), r.top, r.width() - s(48) - badge_w, r.height()),
            mode.label(),
            if active { ctx.fonts.body_bold } else { ctx.fonts.body },
            label_color,
            false,
        );
        if let Some(text) = badge {
            let bw = if text.len() > 4 { s(56) } else { s(34) };
            let br = Rect::new(r.right - bw - s(8), r.top + s(10), bw, s(20));
            let (bg, ink) = match mode {
                Mode::SystemRepair => (mix(t.surface, t.danger, 0.28), t.danger),
                _ => (mix(t.field, t.raised, 0.85), t.text),
            };
            ctx.c.glass(br, s(10), mix(t.border, bg, 0.4), bg, bg);
            ctx.c.text(br, &text, ctx.fonts.eyebrow, ink, true);
        }
    }

    // Utility pills above live monitor.
    let mon_h = s(106);
    let mon_rect = Rect::new(sb.left + s(12), sb.bottom - mon_h - s(12), sb.width() - s(24), mon_h);
    let util_y = mon_rect.top - s(38);
    let util_gap = s(6);
    let half_w = (mon_rect.width() - util_gap) / 2;
    let admin_rect = Rect::new(mon_rect.left, util_y, half_w, s(28));
    let set_rect = Rect::new(admin_rect.right + util_gap, util_y, half_w, s(28));
    draw_glass_pill(
        ctx,
        PillOpts {
            id: HitId::Admin,
            rect: admin_rect,
            label: copy::ADMIN_BADGE,
            active: ctx.data.elevated,
            enabled: can_switch && !ctx.data.elevated,
            danger: false,
        },
        frame,
    );
    draw_glass_pill(
        ctx,
        PillOpts {
            id: HitId::Settings,
            rect: set_rect,
            label: copy::SIDEBAR_SETTINGS,
            active: false,
            enabled: true,
            danger: false,
        },
        frame,
    );

    // Bottom Live System Health Card matching Super Mac.
    if !t.contrast
        && let Some(g) = Graphics::from_hdc(ctx.c.0)
    {
        g.glass_card(
            mon_rect,
            s(14) as f32,
            gdiplus::argb(185, t.field),
            gdiplus::argb(215, mix(t.field, t.background, 0.35)),
            gdiplus::argb(105, t.border),
            24,
        );
    } else {
        ctx.c.glass(mon_rect, s(14), t.border, t.field, t.field);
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
        let y = mon_rect.top + s(12) + idx as i32 * s(30);
        let x = mon_rect.left + s(12);
        let w = mon_rect.width() - s(24);
        ctx.c.text(Rect::new(x, y, w / 2, s(14)), label, ctx.fonts.small_bold, c1, false);
        ctx.c
            .text_right(Rect::new(x + w / 2, y, w / 2, s(14)), &val, ctx.fonts.small, t.muted);
        let track = Rect::new(x, y + s(17), w, s(5));
        ctx.c.round(track, s(3), mix(t.background, t.border, 0.35));
        let fill_w = (w as f32 * ratio.clamp(0.0, 1.0)).round() as i32;
        if fill_w > 0 {
            let fill = Rect::new(track.left, track.top, fill_w.max(s(5)), track.height());
            if !t.contrast
                && let Some(g) = Graphics::from_hdc(ctx.c.0)
            {
                g.fill_round_rect_gradient(
                    fill,
                    s(3) as f32,
                    gdiplus::argb(255, c1),
                    gdiplus::argb(255, c2),
                    false,
                );
            } else {
                ctx.c.round(fill, s(3), c1);
            }
        }
    }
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
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let cx = area.left + area.width() / 2;
    let block_h = s(515);
    let top = area.top + ((area.height() - block_h) / 2).max(s(10));
    let elapsed = ctx.anim.elapsed_secs(t.motion_enabled);
    let bob = if t.motion_enabled {
        (elapsed * 2.0).sin() * (s(4) as f32)
    } else {
        0.0
    };
    let orb_cy = top + s(76) + bob.round() as i32;

    if !t.contrast {
        let pulse_scale = s(176) + ((elapsed * 1.8).sin() * s(3) as f32).round() as i32;
        ctx.orbs.draw_hero(ctx.c.0, ctx.data.mode.index(), cx, orb_cy, pulse_scale);
    } else {
        let r = Rect::new(cx - s(46), orb_cy - s(46), s(92), s(92));
        ctx.c.glass(r, s(46), t.accent, t.raised, t.surface);
    }

    let (title, subtitle, pills): (&str, &str, &[&str; 3]) = match ctx.data.mode {
        Mode::DiskAnalyzer => (copy::HERO_TITLE_DISK, copy::HERO_SUB_DISK, &copy::DISK_PILLS),
        Mode::SystemRepair => (
            copy::HERO_TITLE_REPAIR,
            copy::HERO_SUB_REPAIR,
            &copy::REPAIR_PILLS,
        ),
        _ => (copy::HERO_TITLE_CLEAN, copy::HERO_SUB_CLEAN, &copy::CLEAN_PILLS),
    };

    ctx.c.text(
        Rect::new(area.left, top + s(160), area.width(), s(18)),
        ctx.data.mode.eyebrow(),
        ctx.fonts.eyebrow,
        mix(ctx.accent_a, t.text, 0.35),
        true,
    );
    ctx.c.text(
        Rect::new(area.left + s(12), top + s(182), area.width() - s(24), s(40)),
        title,
        ctx.fonts.hero,
        t.text,
        true,
    );
    ctx.c.text_wrap_center(
        Rect::new(area.left + s(80), top + s(228), (area.width() - s(160)).max(s(220)), s(38)),
        subtitle,
        ctx.fonts.body,
        t.muted,
    );

    // 3 frosted feature pills.
    let pill_y = top + s(278);
    let pill_gap = s(10);
    let pill_w = s(138);
    let pills_total = pill_w * 3 + pill_gap * 2;
    let px0 = cx - pills_total / 2;
    for (i, label) in pills.iter().enumerate() {
        let r = Rect::new(px0 + i as i32 * (pill_w + pill_gap), pill_y, pill_w, s(30));
        if !t.contrast
            && let Some(g) = Graphics::from_hdc(ctx.c.0)
        {
            g.draw_capsule_pill(
                r,
                gdiplus::argb(175, mix(t.surface, t.raised, 0.55)),
                gdiplus::argb(165, mix(t.surface, t.field, 0.3)),
                gdiplus::argb(115, t.border),
                32,
            );
        } else {
            ctx.c.glass(r, s(15), t.border, t.raised, t.surface);
        }
        ctx.c.text(r, label, ctx.fonts.small_bold, mix(t.text, t.muted, 0.15), true);
    }

    // Middle row: Drive selector pills on Disk Analyzer, Live Donut Cards elsewhere.
    let row_y = top + s(326);
    if ctx.data.mode == Mode::DiskAnalyzer && !ctx.data.drives.is_empty() {
        let show_n = ctx.data.drives.len().min(4);
        let d_gap = s(10);
        let d_w = s(142).min((area.width() - s(48) - d_gap * (show_n as i32 - 1)) / show_n as i32);
        let total = d_w * show_n as i32 + d_gap * (show_n as i32 - 1);
        let x0 = cx - total / 2;
        for i in 0..show_n {
            let d = &ctx.data.drives[i];
            let r = Rect::new(x0 + i as i32 * (d_w + d_gap), row_y, d_w, s(50));
            let id = HitId::DiskDrive(i);
            let active = ctx.data.selected_drive == i;
            let hov = ctx.hover(id);
            frame.push(id, r, true);
            if !t.contrast
                && let Some(g) = Graphics::from_hdc(ctx.c.0)
            {
                let (top_c, bot_c, rim_c) = if active {
                    (
                        gdiplus::argb(220, mix(t.raised, ctx.accent_a, 0.25)),
                        gdiplus::argb(215, mix(t.surface, ctx.accent_b, 0.15)),
                        gdiplus::argb(215, ctx.accent_a),
                    )
                } else {
                    (
                        gdiplus::argb(175, mix(t.surface, t.raised, 0.35 + hov * 0.45)),
                        gdiplus::argb(170, t.surface),
                        gdiplus::argb(120, mix(t.border, ctx.accent_a, hov * 0.4)),
                    )
                };
                g.glass_card(r, s(12) as f32, top_c, bot_c, rim_c, 34);
            } else {
                ctx.c.glass(
                    r,
                    s(12),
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
            ctx.c.text(
                Rect::new(r.left + s(12), r.top + s(7), r.width() - s(24), s(18)),
                &format!("{}:  {d_name}", d.letter),
                ctx.fonts.body_bold,
                t.text,
                true,
            );
            ctx.c.text(
                Rect::new(r.left + s(12), r.top + s(26), r.width() - s(24), s(16)),
                &copy::telemetry_disk_sub(d.free_bytes),
                ctx.fonts.small,
                t.muted,
                true,
            );
        }
    } else {
        paint_hero_telemetry_cards(ctx, cx, row_y);
    }

    // Signature large glowing circular Scan / Map CTA button.
    let cta_id = HitId::HeroScan;
    let hov = ctx.hover(cta_id);
    let prs = ctx.press(cta_id);
    let base_r = s(54);
    let vis_r = base_r + (hov * s(3) as f32 - prs * s(3) as f32).round() as i32;
    let cta_cy = top + s(450);
    let cta_d = (base_r + s(6)) * 2;
    let cta_rect = Rect::new(cx - base_r - s(6), cta_cy - base_r - s(6), cta_d, cta_d);
    frame.push(cta_id, cta_rect, true);

    let (c1, c2) = if prs > 0.1 {
        (mix(ctx.accent_a, t.background, 0.18), mix(ctx.accent_b, t.background, 0.18))
    } else {
        (
            mix(ctx.accent_a, rgb_white(), hov * 0.12),
            mix(ctx.accent_b, rgb_white(), hov * 0.10),
        )
    };
    let pulse = 0.5 + 0.5 * (elapsed * 2.4).sin();
    if !t.contrast
        && let Some(g) = Graphics::from_hdc(ctx.c.0)
    {
        g.draw_scan_orb_button(
            cx as f32,
            cta_cy as f32,
            vis_r as f32,
            GlowStyle {
                start: c1,
                end: c2,
                glow_strength: (0.55 + pulse * 0.22 + hov * 0.25).min(1.0),
                rim: if ctx.is_focused(cta_id) {
                    gdiplus::white_argb(245)
                } else {
                    gdiplus::white_argb(155)
                },
            },
        );
    } else {
        ctx.c.glass(cta_rect.inset(s(6)), base_r, t.accent, c1, c2);
    }
    let btn_text = if ctx.data.mode == Mode::DiskAnalyzer {
        copy::HERO_BTN_MAP
    } else {
        copy::HERO_BTN_SCAN
    };
    ctx.c.text(
        Rect::new(cx - vis_r, cta_cy - s(16), vis_r * 2, s(32)),
        btn_text,
        ctx.fonts.scan_btn,
        t.ink,
        true,
    );
}

fn paint_hero_telemetry_cards(ctx: &RenderCtx<'_>, cx: i32, top_y: i32) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let gap = s(12);
    let card_w = s(152);
    let card_h = s(54);
    let total = card_w * 3 + gap * 2;
    let x0 = cx - total / 2;
    let tel = ctx.data.telemetry;
    let disk_pct = (tel.disk_used_ratio * 100.0).round().clamp(0.0, 100.0) as u8;
    let cards = [
        (
            copy::TELEMETRY_DISK,
            copy::telemetry_disk_sub(tel.disk_free_bytes),
            disk_pct,
            tel.disk_used_ratio,
            t.info,
            mix(t.info, t.success, 0.4),
        ),
        (
            copy::TELEMETRY_MEMORY,
            copy::telemetry_memory_sub(tel.memory_used_bytes),
            tel.memory_load_percent,
            tel.memory_load_percent as f32 / 100.0,
            t.accent,
            mix(t.accent, t.danger, 0.45),
        ),
        (
            copy::TELEMETRY_CPU,
            copy::telemetry_cpu_sub(tel.cpu_load_percent),
            tel.cpu_load_percent,
            tel.cpu_load_percent as f32 / 100.0,
            t.warning,
            mix(t.warning, t.danger, 0.55),
        ),
    ];
    for (idx, (label, sub, pct, ratio, c1, c2)) in cards.into_iter().enumerate() {
        let card = Rect::new(x0 + idx as i32 * (card_w + gap), top_y, card_w, card_h);
        if !t.contrast
            && let Some(g) = Graphics::from_hdc(ctx.c.0)
        {
            g.glass_card(
                card,
                s(14) as f32,
                gdiplus::argb(205, mix(t.surface, t.raised, 0.5)),
                gdiplus::argb(200, mix(t.surface, t.field, 0.25)),
                gdiplus::argb(120, t.border),
                30,
            );
            g.draw_ring_gauge(
                (card.left + s(27)) as f32,
                (card.top + card_h / 2) as f32,
                s(15) as f32,
                RingStyle {
                    ratio,
                    primary: c1,
                    secondary: c2,
                    track: gdiplus::white_argb(30),
                    stroke_width: s(4).max(3) as f32,
                },
            );
        } else {
            ctx.c.glass(card, s(14), t.border, t.raised, t.surface);
        }
        ctx.c.text(
            Rect::new(card.left + s(11), card.top + s(17), s(32), s(20)),
            &format!("{pct}"),
            ctx.fonts.eyebrow,
            t.text,
            true,
        );
        ctx.c.text(
            Rect::new(card.left + s(50), card.top + s(9), card.width() - s(58), s(18)),
            label,
            ctx.fonts.body_bold,
            t.text,
            false,
        );
        ctx.c.text(
            Rect::new(card.left + s(50), card.top + s(28), card.width() - s(58), s(16)),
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
    let active_stage = ((scan_elapsed / 1.45) as usize).min(stages.len().saturating_sub(1));
    let active_sub = stages.get(active_stage).map_or("", |(_, sub)| *sub);

    let mid_y = area.top + area.height() / 2 - s(10);
    let orb_cx = area.left + area.width() * 31 / 100;
    let outer_r = (area.height() / 4).clamp(s(92), s(134)) as f32;

    if !t.contrast
        && let Some(g) = Graphics::from_hdc(ctx.c.0)
    {
        g.fill_radial_glow(
            orb_cx as f32,
            mid_y as f32,
            outer_r * 1.65,
            outer_r * 1.5,
            gdiplus::argb(48, ctx.accent_a),
            gdiplus::argb(0, ctx.accent_a),
        );
        g.draw_orbital_scanner_rings(
            orb_cx as f32,
            mid_y as f32,
            outer_r,
            ScannerStyle {
                primary: ctx.accent_a,
                secondary: ctx.accent_b,
                elapsed_secs: scan_elapsed,
            },
        );
    }
    let bob = if t.motion_enabled {
        (scan_elapsed * 2.2).sin() * (s(4) as f32)
    } else {
        0.0
    };
    let orb_size = (outer_r * 1.55).round() as i32;
    if !t.contrast {
        ctx.orbs.draw_hero(
            ctx.c.0,
            ctx.data.mode.index(),
            orb_cx,
            mid_y + bob.round() as i32,
            orb_size,
        );
    } else {
        let r = s(44);
        let box_r = Rect::new(orb_cx - r, mid_y - r, r * 2, r * 2);
        ctx.c.glass(box_r, r, t.accent, t.raised, t.surface);
    }

    let col_x = area.left + area.width() * 52 / 100;
    let col_w = (area.right - col_x - s(24)).max(s(220));
    let card_h = s(48);
    let card_gap = s(10);
    let list_h = stages.len() as i32 * card_h + stages.len().saturating_sub(1) as i32 * card_gap;
    let block_h = s(64) + list_h + if ctx.data.can_cancel_scan { s(52) } else { 0 };
    let start_y = area.top + ((area.height() - block_h) / 2).max(s(16));

    ctx.c
        .text(Rect::new(col_x, start_y, col_w, s(34)), title, ctx.fonts.hero, t.text, false);
    ctx.c.text(
        Rect::new(col_x, start_y + s(36), col_w, s(20)),
        active_sub,
        ctx.fonts.body,
        t.muted,
        false,
    );

    let cards_top = start_y + s(66);
    for (idx, (stage_title, _)) in stages.iter().enumerate() {
        let y = cards_top + idx as i32 * (card_h + card_gap);
        let card = Rect::new(col_x, y, col_w, card_h);
        let done = idx < active_stage;
        let active = idx == active_stage;
        if !t.contrast
            && let Some(g) = Graphics::from_hdc(ctx.c.0)
        {
            let (top_c, bot_c, rim_c, hi) = if active {
                (
                    gdiplus::argb(235, mix(t.raised, ctx.accent_a, 0.22)),
                    gdiplus::argb(225, mix(t.surface, ctx.accent_b, 0.14)),
                    gdiplus::argb(215, mix(t.border, ctx.accent_a, 0.65)),
                    52_u8,
                )
            } else if done {
                (
                    gdiplus::argb(200, mix(t.surface, t.raised, 0.35)),
                    gdiplus::argb(200, mix(t.surface, t.field, 0.15)),
                    gdiplus::argb(140, mix(t.border, t.success, 0.4)),
                    26_u8,
                )
            } else {
                (
                    gdiplus::argb(135, t.field),
                    gdiplus::argb(135, t.field),
                    gdiplus::argb(85, t.border),
                    10_u8,
                )
            };
            g.glass_card(card, s(12) as f32, top_c, bot_c, rim_c, hi);
            let dot_x = (card.left + s(20)) as f32;
            let dot_y = (card.top + card_h / 2) as f32;
            let dot_c = if done {
                t.success
            } else if active {
                ctx.accent_a
            } else {
                t.muted
            };
            let dot_alpha = if active || done { 240 } else { 110 };
            g.fill_circle(dot_x, dot_y, s(5) as f32, gdiplus::argb(dot_alpha, dot_c));
            let bx = (card.right - s(24)) as f32;
            if done {
                g.draw_check_badge(bx, dot_y, s(9) as f32, t.success, t.background);
            } else if active {
                let phase = (scan_elapsed * 1.15).fract();
                g.draw_activity_spinner(bx, dot_y, s(8) as f32, phase, t.text);
            } else {
                g.draw_dotted_circle(bx, dot_y, s(8) as f32, gdiplus::white_argb(65));
            }
        } else {
            ctx.c.glass(card, s(12), if active { t.accent } else { t.border }, t.raised, t.surface);
        }
        ctx.c.text(
            Rect::new(card.left + s(36), card.top, card.width() - s(80), card_h),
            stage_title,
            if active { ctx.fonts.body_bold } else { ctx.fonts.body },
            if active || done { t.text } else { t.muted },
            false,
        );
    }

    if ctx.data.can_cancel_scan {
        let cancel_r = Rect::new(col_x, cards_top + list_h + s(18), s(118), s(34));
        draw_glass_pill(
            ctx,
            PillOpts {
                id: HitId::CancelScan,
                rect: cancel_r,
                label: copy::CANCEL_SCAN,
                active: false,
                enabled: true,
                danger: false,
            },
            frame,
        );
    }
}

fn paint_workspace_header(ctx: &RenderCtx<'_>, area: Rect, title: &str, subtitle: &str) {
    let s = |v| ctx.s(v);
    if !ctx.theme.contrast {
        ctx.orbs
            .draw_header(ctx.c.0, ctx.data.mode.index(), area.left + s(26), area.top + s(28));
    }
    let tx = area.left + s(62);
    let tw = (area.width() - s(70)).max(s(120));
    let title_r = Rect::new(tx, area.top + s(4), tw, s(30));
    ctx.c.text(title_r, title, ctx.fonts.title, ctx.theme.text, false);
    let sub_r = Rect::new(tx, area.top + s(33), tw, s(20));
    ctx.c.text(sub_r, subtitle, ctx.fonts.body, ctx.theme.muted, false);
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
    paint_workspace_header(ctx, area, &title, &sub);

    // Category capsule pills.
    let bar_y = area.top + s(66);
    let mut x = area.left;
    let cats: [Option<CleanCategory>; 6] = [
        None,
        Some(CleanCategory::System),
        Some(CleanCategory::AppCache),
        Some(CleanCategory::DevCache),
        Some(CleanCategory::ProjectBuild),
        Some(CleanCategory::Duplicates),
    ];
    for cat in cats {
        let count = d
            .clean_items
            .iter()
            .filter(|i| cat.is_none_or(|c| i.category == c))
            .count();
        let name = cat.map_or(copy::CLEAN_ALL_SHORT, copy::clean_category_short);
        let label = format!("{name}  {count}");
        let w = (s(28) + label.len() as i32 * s(7)).clamp(s(66), s(126));
        let r = Rect::new(x, bar_y, w, s(30));
        if r.right > area.right {
            break;
        }
        draw_glass_pill(
            ctx,
            PillOpts {
                id: HitId::CleanCat(cat),
                rect: r,
                label: &label,
                active: d.clean_category == cat,
                enabled: !d.action_busy && d.confirm.is_none(),
                danger: false,
            },
            frame,
        );
        x += w + s(8);
    }

    let list_top = bar_y + s(44);
    let bottom_h = s(58);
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

    let action_rect = Rect::new(area.left, area.bottom - s(46), area.width(), s(42));
    paint_action_bar(
        ctx,
        ActionBarOpts {
            rect: action_rect,
            primary_label: &copy::smart_clean_button(sel_bytes, d.clean_checked.len()),
            primary_enabled: !d.clean_checked.is_empty(),
            primary_danger: d.clean_mode == DeleteMode::Permanent,
        },
        &[
            (HitId::CleanSelectSafe, copy::SELECT_SAFE, !d.clean_visible.is_empty(), false),
            (HitId::CleanClearSel, copy::CLEAR_SELECTION, !d.clean_checked.is_empty(), false),
            (
                HitId::CleanModeToggle,
                copy::delete_mode_short(d.clean_mode),
                true,
                d.clean_mode == DeleteMode::Permanent,
            ),
            (HitId::CleanDiskTool, copy::DISK_CLEANUP, true, false),
            (HitId::CleanExplore, copy::SHOW_IN_EXPLORER, d.clean_selected_row.is_some(), false),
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
        format!("{} checked  •  Choose which leftovers to remove", d.app_review_checked.len())
    } else {
        copy::apps_header_sub(selected_app, size_rep)
    };
    paint_workspace_header(ctx, area, &title, &sub);

    // Filter + sort + native search pill row.
    let bar_y = area.top + s(66);
    if !d.app_reviewing {
        let mut x = area.left;
        for f in [Filter::All, Filter::Desktop, Filter::Store] {
            let count = d.apps.iter().filter(|a| f.includes(a)).count();
            let label = format!("{}  {count}", f.label());
            let w = (s(30) + label.len() as i32 * s(7)).clamp(s(66), s(112));
            draw_glass_pill(
                ctx,
                PillOpts {
                    id: HitId::AppFilter(f),
                    rect: Rect::new(x, bar_y, w, s(30)),
                    label: &label,
                    active: d.app_filter == f,
                    enabled: !d.action_busy && d.confirm.is_none(),
                    danger: false,
                },
                frame,
            );
            x += w + s(8);
        }
        draw_glass_pill(
            ctx,
            PillOpts {
                id: HitId::AppSort,
                rect: Rect::new(x, bar_y, s(96), s(30)),
                label: if d.app_sort_size { copy::SORT_SIZE } else { copy::SORT_NAME },
                active: d.app_sort_size,
                enabled: !d.action_busy && d.confirm.is_none(),
                danger: false,
            },
            frame,
        );
        // Frosted search pill hosting native Edit control on the right.
        let search_w = s(228).min((area.right - x - s(110)).max(s(140)));
        let search_pill = Rect::new(area.right - search_w, bar_y - s(1), search_w, s(32));
        paint_input_frame(ctx, search_pill);
        let clear_w = if d.search_query.is_empty() { 0 } else { s(44) };
        frame.search_rect = Some(Rect::new(
            search_pill.left + s(12),
            search_pill.top + s(6),
            (search_pill.width() - s(24) - clear_w).max(s(40)),
            s(20),
        ));
        if clear_w > 0 {
            let clr_r = Rect::new(
                search_pill.right - clear_w - s(4),
                search_pill.top + s(4),
                clear_w,
                s(24),
            );
            draw_glass_pill(
                ctx,
                PillOpts {
                    id: HitId::AppClearSearch,
                    rect: clr_r,
                    label: copy::CLEAR_SEARCH,
                    active: false,
                    enabled: true,
                    danger: false,
                },
                frame,
            );
        }
    }

    let list_top = bar_y + s(44);
    let bottom_h = s(58);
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
                paint_leftover_row(ctx, row_idx, cand.kind(), &loc, bytes, true, checked, rect, fr);
            });
        }
        let action_rect = Rect::new(area.left, area.bottom - s(46), area.width(), s(42));
        paint_action_bar(
            ctx,
            ActionBarOpts {
                rect: action_rect,
                primary_label: &copy::cleanup_button(d.app_review_checked.len()),
                primary_enabled: !d.app_review_checked.is_empty(),
                primary_danger: true,
            },
            &[(HitId::AppFinishReview, copy::DONE, true, false)],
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
                let loc = &item.location;
                paint_leftover_row(ctx, row_idx, item.kind, loc, bytes, false, false, rect, fr);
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
    let action_rect = Rect::new(area.left, area.bottom - s(46), area.width(), s(42));
    paint_action_bar(
        ctx,
        ActionBarOpts {
            rect: action_rect,
            primary_label: primary_lbl,
            primary_enabled: selected_app.is_some(),
            primary_danger: true,
        },
        &[(HitId::AppTogglePreview, toggle_lbl, selected_app.is_some(), false)],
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
    );

    let bar_y = area.top + s(66);
    let mut x = area.left;
    draw_glass_pill(
        ctx,
        PillOpts {
            id: HitId::DiskUp,
            rect: Rect::new(x, bar_y, s(58), s(30)),
            label: copy::UP_FOLDER,
            active: false,
            enabled: snap.root.parent().is_some() && !d.action_busy && d.confirm.is_none(),
            danger: false,
        },
        frame,
    );
    x += s(66);
    draw_glass_pill(
        ctx,
        PillOpts {
            id: HitId::DiskViewFolders,
            rect: Rect::new(x, bar_y, s(86), s(30)),
            label: copy::VIEW_FOLDERS,
            active: !d.showing_files,
            enabled: !d.action_busy && d.confirm.is_none(),
            danger: false,
        },
        frame,
    );
    x += s(94);
    draw_glass_pill(
        ctx,
        PillOpts {
            id: HitId::DiskViewFiles,
            rect: Rect::new(x, bar_y, s(96), s(30)),
            label: copy::VIEW_FILES,
            active: d.showing_files,
            enabled: !d.action_busy && d.confirm.is_none(),
            danger: false,
        },
        frame,
    );
    x += s(108);
    for (idx, dr) in d.drives.iter().enumerate().take(4) {
        let w = s(52);
        if x + w > area.right {
            break;
        }
        draw_glass_pill(
            ctx,
            PillOpts {
                id: HitId::DiskDrive(idx),
                rect: Rect::new(x, bar_y, w, s(30)),
                label: &format!("{}:", dr.letter),
                active: d.selected_drive == idx,
                enabled: !d.action_busy && d.confirm.is_none(),
                danger: false,
            },
            frame,
        );
        x += w + s(6);
    }

    let list_top = bar_y + s(44);
    let bottom_h = s(58);
    let vp_h = (area.bottom - bottom_h - list_top).max(s(80));
    let viewport = Rect::new(area.left, list_top, area.width(), vp_h);
    if rows.is_empty() {
        paint_empty_viewport(ctx, viewport, copy::ANALYZER_NONE_TITLE, copy::ANALYZER_NONE_HELP);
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
    let action_rect = Rect::new(area.left, area.bottom - s(46), area.width(), s(42));
    paint_action_bar(
        ctx,
        ActionBarOpts {
            rect: action_rect,
            primary_label: copy::RECYCLE_ITEM,
            primary_enabled: can_recycle,
            primary_danger: true,
        },
        &[
            (HitId::DiskExplore, copy::SHOW_IN_EXPLORER, true, false),
            (HitId::DiskOpen, copy::OPEN_FOLDER, sel.is_some(), false),
        ],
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
    );

    let bar_y = area.top + s(66);
    let mut x = area.left;
    let cats: [Option<RepairCategory>; 5] = [
        None,
        Some(RepairCategory::Runtimes),
        Some(RepairCategory::DirectX),
        Some(RepairCategory::SystemDlls),
        Some(RepairCategory::AppScan),
    ];
    for cat in cats {
        let count = d
            .repair_items
            .iter()
            .filter(|i| cat.is_none_or(|c| i.category == c))
            .count();
        let name = cat.map_or(copy::ALL, copy::repair_category_short);
        let label = format!("{name}  {count}");
        let w = (s(26) + label.len() as i32 * s(7)).clamp(s(62), s(118));
        if x + w > area.right - s(225) {
            break;
        }
        draw_glass_pill(
            ctx,
            PillOpts {
                id: HitId::RepairCat(cat),
                rect: Rect::new(x, bar_y, w, s(30)),
                label: &label,
                active: d.repair_category == cat,
                enabled: !d.action_busy && d.confirm.is_none(),
                danger: false,
            },
            frame,
        );
        x += w + s(6);
    }

    // Native DLL lookup input inside frosted pill on the right.
    let dll_w = s(220);
    let dll_pill = Rect::new(area.right - dll_w, bar_y - s(1), dll_w, s(32));
    paint_input_frame(ctx, dll_pill);
    let find_w = s(50);
    frame.dll_rect = Some(Rect::new(
        dll_pill.left + s(12),
        dll_pill.top + s(6),
        (dll_pill.width() - s(22) - find_w).max(s(40)),
        s(20),
    ));
    draw_glass_pill(
        ctx,
        PillOpts {
            id: HitId::RepairFindDll,
            rect: Rect::new(dll_pill.right - find_w - s(4), dll_pill.top + s(4), find_w, s(24)),
            label: copy::REPAIR_FIND_DLL,
            active: false,
            enabled: !d.action_busy && d.confirm.is_none(),
            danger: false,
        },
        frame,
    );

    let list_top = bar_y + s(44);
    let bottom_h = s(58);
    let vp_h = (area.bottom - bottom_h - list_top).max(s(80));
    let viewport = Rect::new(area.left, list_top, area.width(), vp_h);
    if d.repair_visible.is_empty() {
        paint_empty_viewport(ctx, viewport, copy::REPAIR_HEALTHY_TITLE, copy::REPAIR_HEALTHY_HELP);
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

    let action_rect = Rect::new(area.left, area.bottom - s(46), area.width(), s(42));
    paint_action_bar(
        ctx,
        ActionBarOpts {
            rect: action_rect,
            primary_label: &copy::repair_button(d.repair_checked.len()),
            primary_enabled: !d.repair_checked.is_empty(),
            primary_danger: false,
        },
        &[
            (HitId::RepairSelectAll, copy::SELECT_MISSING, !d.repair_visible.is_empty(), false),
            (HitId::RepairClearSel, copy::CLEAR_SELECTION, !d.repair_checked.is_empty(), false),
            (HitId::RepairCheckExe, copy::CHECK_EXE_DLLS, true, false),
            (HitId::RepairScanFolder, copy::SCAN_FOLDER, true, false),
            (HitId::RepairSfc, copy::VERIFY_WINDOWS_SFC, true, false),
        ],
        frame,
    );
}

fn paint_input_frame(ctx: &RenderCtx<'_>, rect: Rect) {
    let s = |v| ctx.s(v);
    if !ctx.theme.contrast
        && let Some(g) = Graphics::from_hdc(ctx.c.0)
    {
        g.draw_capsule_pill(
            rect,
            gdiplus::argb(245, ctx.theme.field),
            gdiplus::argb(245, ctx.theme.field),
            gdiplus::argb(165, ctx.theme.border),
            24,
        );
    } else {
        ctx.c.glass(rect, s(16), ctx.theme.border, ctx.theme.field, ctx.theme.field);
    }
}

fn paint_empty_viewport(ctx: &RenderCtx<'_>, viewport: Rect, title: &str, subtitle: &str) {
    let s = |v| ctx.s(v);
    let (cx, cy) = viewport.center();
    if !ctx.theme.contrast {
        ctx.orbs.draw_header(ctx.c.0, ctx.data.mode.index(), cx, cy - s(42));
    }
    ctx.c.text(
        Rect::new(viewport.left + s(20), cy - s(2), viewport.width() - s(40), s(28)),
        title,
        ctx.fonts.heading,
        ctx.theme.text,
        true,
    );
    ctx.c.text_wrap_center(
        Rect::new(viewport.left + s(40), cy + s(28), viewport.width() - s(80), s(38)),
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

    {
        let _clip = ctx.c.begin_clip(geom.viewport);
        for idx in first..last {
            let y = geom.viewport.top + idx as i32 * geom.row_h - scroll_y.round() as i32;
            let row_rect = Rect::new(geom.viewport.left, y, row_w, geom.row_h - s(6));
            draw_row(idx, row_rect, frame);
        }
    }

    if needs_scroll {
        let track = Rect::new(
            geom.viewport.right - s(8),
            geom.viewport.top + s(4),
            s(6),
            geom.viewport.height() - s(8),
        );
        let ratio = (geom.viewport.height() as f32 / content_h as f32).clamp(0.08, 1.0);
        let thumb_h = (track.height() as f32 * ratio).round().max(s(28)) as i32;
        let travel = (track.height() - thumb_h).max(0);
        let pos = if max_scroll > 0.0 { scroll_y / max_scroll } else { 0.0 };
        let thumb_y = track.top + (travel as f32 * pos).round() as i32;
        let thumb = Rect::new(track.left, thumb_y, track.width(), thumb_h);
        frame.scrollbar_track = track;
        frame.scrollbar_thumb = thumb;
        frame.push(HitId::ScrollbarTrack, track.inset(-s(4)), true);
        frame.push(HitId::ScrollbarThumb, thumb.inset(-s(4)), true);

        let hov = ctx.hover(HitId::ScrollbarThumb);
        let thumb_color = mix(ctx.theme.border, ctx.accent_a, 0.25 + hov * 0.6);
        ctx.c.round(track, s(3), mix(ctx.theme.background, ctx.theme.border, 0.28));
        ctx.c.round(thumb, s(3), thumb_color);
    }
}

fn paint_row_shell(
    ctx: &RenderCtx<'_>,
    id: HitId,
    rect: Rect,
    active: bool,
    selected: bool,
) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let hov = ctx.hover(id);
    if !t.contrast
        && let Some(g) = Graphics::from_hdc(ctx.c.0)
    {
        let top_c = if selected {
            gdiplus::argb(232, mix(t.raised, ctx.accent_a, 0.18 + hov * 0.08))
        } else {
            gdiplus::argb(
                (170.0 + hov * 45.0).round() as u8,
                mix(t.surface, t.raised, 0.36 + hov * 0.44),
            )
        };
        let bot_c = if selected {
            gdiplus::argb(222, mix(t.surface, ctx.accent_b, 0.10))
        } else {
            gdiplus::argb(
                (165.0 + hov * 40.0).round() as u8,
                mix(t.surface, t.field, 0.16),
            )
        };
        let rim = if active || selected {
            gdiplus::argb(195, mix(t.border, ctx.accent_a, 0.62))
        } else {
            let alpha = (95.0 + hov * 65.0).round() as u8;
            gdiplus::argb(alpha, mix(t.border, ctx.accent_a, hov * 0.35))
        };
        let hi = if selected || hov > 0.2 { 38 } else { 20 };
        g.glass_card(rect, s(12) as f32, top_c, bot_c, rim, hi);
    } else {
        ctx.c.glass(
            rect,
            s(12),
            if selected || active { t.accent } else { t.border },
            if selected { t.raised } else { t.surface },
            t.surface,
        );
    }
}

fn paint_checkbox(ctx: &RenderCtx<'_>, rect: Rect, checked: bool, hov: f32) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    if !t.contrast
        && let Some(g) = Graphics::from_hdc(ctx.c.0)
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
        ctx.c.glass(
            rect,
            s(5),
            if checked { t.accent } else { t.border },
            if checked { t.accent } else { t.field },
            if checked { t.accent } else { t.field },
        );
    }
}

fn paint_tag_pill(ctx: &RenderCtx<'_>, rect: Rect, label: &str, color: Color) {
    let s = |v| ctx.s(v);
    let bg = mix(ctx.theme.surface, color, 0.20);
    let rim = mix(ctx.theme.surface, color, 0.55);
    ctx.c.glass(rect, s(10), rim, bg, bg);
    ctx.c.text(rect, label, ctx.fonts.eyebrow, color, true);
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
    let cb = Rect::new(rect.left + s(14), rect.top + (rect.height() - s(18)) / 2, s(18), s(18));
    frame.push(row_id, rect, enabled);
    frame.push(chk_id, cb.inset(-s(6)), enabled);

    paint_row_shell(ctx, row_id, rect, checked, selected);
    paint_checkbox(ctx, cb, checked, ctx.hover(chk_id));

    let size_w = s(86);
    let pill_w = s(92);
    let tx = cb.right + s(12);
    let tw = (rect.right - s(16) - size_w - pill_w - s(20) - tx).max(s(80));
    let title_r = Rect::new(tx, rect.top + s(8), tw, s(20));
    ctx.c.text(title_r, &item.title, ctx.fonts.body_bold, t.text, false);
    let path_r = Rect::new(tx, rect.top + s(28), tw, s(16));
    ctx.c.path_text(path_r, &item.path_display, ctx.fonts.small, t.muted);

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
    ctx.c.text_right(sz_r, &copy::format_bytes(item.bytes), ctx.fonts.body_bold, t.text);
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
        icons::draw(ic.raw(), ctx.c.0, icon_rect.left, icon_rect.top, s(32));
    } else {
        ctx.c.glass(icon_rect, s(8), t.border, t.raised, t.surface);
        let init: String = app
            .name
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_else(|| "A".to_owned());
        ctx.c.text(icon_rect, &init, ctx.fonts.heading, ctx.accent_a, true);
    }

    let size_w = s(92);
    let tx = icon_rect.right + s(12);
    let tw = (rect.right - s(16) - size_w - s(12) - tx).max(s(80));
    let name_r = Rect::new(tx, rect.top + s(8), tw, s(20));
    ctx.c.text(name_r, &app.name, ctx.fonts.body_bold, t.text, false);
    let sub = if app.version.is_empty() {
        copy::app_type(app).to_owned()
    } else {
        format!("{}  •  {}", copy::app_type(app), app.version)
    };
    ctx.c.text(Rect::new(tx, rect.top + s(27), tw, s(16)), &sub, ctx.fonts.small, t.muted, false);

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
    ctx.c.text_right(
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

#[allow(clippy::too_many_arguments)]
fn paint_leftover_row(
    ctx: &RenderCtx<'_>,
    idx: usize,
    kind: Kind,
    location: &str,
    bytes: Option<u64>,
    show_check: bool,
    checked: bool,
    rect: Rect,
    frame: &mut SceneFrame,
) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let enabled = !ctx.data.action_busy && ctx.data.confirm.is_none();
    let row_id = HitId::Row(idx);
    frame.push(row_id, rect, enabled && show_check);
    paint_row_shell(ctx, row_id, rect, checked, false);

    let mut x = rect.left + s(14);
    if show_check {
        let cb = Rect::new(x, rect.top + (rect.height() - s(18)) / 2, s(18), s(18));
        frame.push(HitId::RowCheck(idx), cb.inset(-s(6)), enabled);
        paint_checkbox(ctx, cb, checked, ctx.hover(HitId::RowCheck(idx)));
        x = cb.right + s(12);
    }
    let tag_c = match kind {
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
        copy::category(kind),
        tag_c,
    );
    let size_w = s(88);
    let tx = x + pill_w + s(12);
    let loc_w = (rect.right - s(16) - size_w - s(8) - tx).max(s(80));
    let loc_r = Rect::new(tx, rect.top + (rect.height() - s(18)) / 2, loc_w, s(18));
    ctx.c.path_text(loc_r, location, ctx.fonts.small, t.text);
    let sz = bytes.filter(|&b| b > 0).map_or("—".to_owned(), copy::format_bytes);
    let sz_r = Rect::new(
        rect.right - s(16) - size_w,
        rect.top + (rect.height() - s(20)) / 2,
        size_w,
        s(20),
    );
    ctx.c.text_right(sz_r, &sz, ctx.fonts.body_bold, t.text);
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

    let (badge_c, glyph) = match entry.protection {
        PathProtection::SystemLocked => (t.danger, "!"),
        PathProtection::ContainerOnly => (t.warning, "D"),
        PathProtection::Deletable if entry.is_dir => (t.info, "D"),
        PathProtection::Deletable => (ctx.accent_b, "F"),
    };
    let badge = Rect::new(rect.left + s(14), rect.top + (rect.height() - s(28)) / 2, s(28), s(28));
    let bg = mix(t.surface, badge_c, 0.22);
    ctx.c.glass(badge, s(8), mix(t.surface, badge_c, 0.55), bg, bg);
    ctx.c.text(badge, glyph, ctx.fonts.body_bold, badge_c, true);

    let size_w = s(86);
    let share_w = s(98);
    let tag_w = if entry.protection == PathProtection::Deletable { 0 } else { s(88) };
    let tx = badge.right + s(12);
    let right_limit = rect.right - s(16) - size_w - share_w - tag_w - s(22);
    ctx.c.text(
        Rect::new(tx, rect.top + s(8), (right_limit - tx).max(s(80)), s(20)),
        &entry.name,
        ctx.fonts.body_bold,
        t.text,
        false,
    );
    ctx.c.path_text(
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
    ctx.c.text_right(
        Rect::new(sx, rect.top + s(10), share_w, s(15)),
        &format!("{:.1}%", entry.share_percent),
        ctx.fonts.small,
        t.muted,
    );
    let bar = Rect::new(sx, rect.top + s(29), share_w, s(6));
    ctx.c.round(bar, s(3), t.field);
    let ratio = (entry.share_percent / 100.0).clamp(0.0, 1.0);
    let fw = (bar.width() as f32 * ratio).round() as i32;
    if fw > 0 {
        let fc = if ratio >= 0.4 { t.danger } else { ctx.accent_a };
        ctx.c.round(Rect::new(bar.left, bar.top, fw.max(s(4)), bar.height()), s(3), fc);
    }
    let sz_r = Rect::new(
        rect.right - s(16) - size_w,
        rect.top + (rect.height() - s(20)) / 2,
        size_w,
        s(20),
    );
    ctx.c.text_right(sz_r, &copy::format_bytes(entry.bytes), ctx.fonts.body_bold, t.text);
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
    let cb = Rect::new(rect.left + s(14), rect.top + (rect.height() - s(18)) / 2, s(18), s(18));
    frame.push(row_id, rect, enabled);
    frame.push(chk_id, cb.inset(-s(6)), enabled);

    paint_row_shell(ctx, row_id, rect, checked, selected);
    paint_checkbox(ctx, cb, checked, ctx.hover(chk_id));

    let pill_w = s(122);
    let tx = cb.right + s(12);
    let tw = (rect.right - s(16) - pill_w - s(14) - tx).max(s(80));
    let title_r = Rect::new(tx, rect.top + s(8), tw, s(20));
    ctx.c.text(title_r, &item.title, ctx.fonts.body_bold, t.text, false);
    ctx.c.text(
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

fn draw_glass_pill(ctx: &RenderCtx<'_>, opts: PillOpts<'_>, frame: &mut SceneFrame) {
    let t = ctx.theme;
    let hov = if opts.enabled { ctx.hover(opts.id) } else { 0.0 };
    let prs = if opts.enabled { ctx.press(opts.id) } else { 0.0 };
    frame.push(opts.id, opts.rect, opts.enabled);

    let accent = if opts.danger { t.danger } else { ctx.accent_a };
    if !t.contrast
        && let Some(g) = Graphics::from_hdc(ctx.c.0)
    {
        if opts.active {
            g.draw_primary_capsule(
                opts.rect,
                GlowStyle {
                    start: mix(accent, t.background, prs * 0.2),
                    end: mix(
                        if opts.danger { t.warning } else { ctx.accent_b },
                        t.background,
                        prs * 0.2,
                    ),
                    glow_strength: if opts.enabled { 0.36 + hov * 0.24 } else { 0.0 },
                    rim: if ctx.is_focused(opts.id) {
                        gdiplus::white_argb(240)
                    } else {
                        gdiplus::white_argb(135)
                    },
                },
            );
        } else {
            let base = if opts.enabled {
                mix(t.raised, accent, hov * 0.20)
            } else {
                mix(t.surface, t.field, 0.5)
            };
            let base = mix(base, t.background, prs * 0.24);
            let rim_c = if ctx.is_focused(opts.id) {
                accent
            } else {
                mix(t.border, accent, hov * 0.45)
            };
            g.draw_capsule_pill(
                opts.rect,
                gdiplus::argb(if opts.enabled { 215 } else { 125 }, base),
                gdiplus::argb(if opts.enabled { 205 } else { 125 }, mix(base, t.field, 0.3)),
                gdiplus::argb(if opts.enabled { 165 } else { 80 }, rim_c),
                if opts.enabled { 32 } else { 10 },
            );
        }
    } else {
        ctx.c.glass(
            opts.rect,
            opts.rect.height() / 2,
            if opts.active || ctx.is_focused(opts.id) { accent } else { t.border },
            if opts.active { accent } else { t.raised },
            t.surface,
        );
    }
    let ink = if !opts.enabled {
        mix(t.muted, t.background, 0.28)
    } else if opts.active {
        t.ink
    } else if opts.danger {
        mix(t.text, t.danger, 0.55)
    } else {
        t.text
    };
    ctx.c.text(
        opts.rect,
        opts.label,
        if opts.active { ctx.fonts.small_bold } else { ctx.fonts.small },
        ink,
        true,
    );
}

fn draw_primary_cta(ctx: &RenderCtx<'_>, opts: PillOpts<'_>, frame: &mut SceneFrame) {
    let t = ctx.theme;
    let hov = if opts.enabled { ctx.hover(opts.id) } else { 0.0 };
    let prs = if opts.enabled { ctx.press(opts.id) } else { 0.0 };
    frame.push(opts.id, opts.rect, opts.enabled);
    let (start, end) = if opts.danger {
        (mix(t.danger, rgb_white(), hov * 0.08), mix(rgb_coral(), rgb_white(), hov * 0.06))
    } else {
        (mix(ctx.accent_a, rgb_white(), hov * 0.10), mix(ctx.accent_b, rgb_white(), hov * 0.08))
    };
    let s1 = mix(start, t.background, if opts.enabled { prs * 0.2 } else { 0.45 });
    let s2 = mix(end, t.background, if opts.enabled { prs * 0.2 } else { 0.45 });

    if !t.contrast
        && let Some(g) = Graphics::from_hdc(ctx.c.0)
    {
        g.draw_primary_capsule(
            opts.rect,
            GlowStyle {
                start: s1,
                end: s2,
                glow_strength: if opts.enabled { 0.52 + hov * 0.30 } else { 0.0 },
                rim: if ctx.is_focused(opts.id) {
                    gdiplus::white_argb(245)
                } else {
                    gdiplus::white_argb(if opts.enabled { 155 } else { 60 })
                },
            },
        );
    } else {
        ctx.c.glass(
            opts.rect,
            opts.rect.height() / 2,
            if opts.enabled { start } else { t.border },
            s1,
            s2,
        );
    }
    ctx.c.text(
        opts.rect,
        opts.label,
        ctx.fonts.body_bold,
        if opts.enabled { t.ink } else { mix(t.muted, t.background, 0.25) },
        true,
    );
}

fn paint_action_bar(
    ctx: &RenderCtx<'_>,
    opts: ActionBarOpts<'_>,
    secondary: &[(HitId, &str, bool, bool)],
    frame: &mut SceneFrame,
) {
    let s = |v| ctx.s(v);
    let t = ctx.theme;
    let bar = opts.rect;

    // 1. Confirmation mode: inline frosted coral bar preserving separate confirmations.
    if let Some(confirm) = &ctx.data.confirm {
        if !t.contrast
            && let Some(g) = Graphics::from_hdc(ctx.c.0)
        {
            g.glass_card(
                bar,
                s(14) as f32,
                gdiplus::argb(232, mix(t.surface, t.danger, 0.22)),
                gdiplus::argb(232, mix(t.surface, t.danger, 0.14)),
                gdiplus::argb(200, mix(t.border, t.danger, 0.65)),
                40,
            );
        } else {
            ctx.c.glass(bar, s(14), t.danger, t.raised, t.surface);
        }
        let no_rect = Rect::new(bar.right - s(208), bar.top + s(5), s(90), s(32));
        let yes_rect = Rect::new(bar.right - s(110), bar.top + s(5), s(102), s(32));
        let msg_w = (no_rect.left - bar.left - s(24)).max(s(120));
        ctx.c.text(
            Rect::new(bar.left + s(16), bar.top, msg_w, bar.height()),
            &format!("{}  {}", confirm.title, confirm.detail),
            ctx.fonts.body_bold,
            t.text,
            false,
        );
        draw_glass_pill(
            ctx,
            PillOpts {
                id: HitId::ConfirmNo,
                rect: no_rect,
                label: copy::CANCEL,
                active: false,
                enabled: true,
                danger: false,
            },
            frame,
        );
        draw_primary_cta(
            ctx,
            PillOpts {
                id: HitId::ConfirmYes,
                rect: yes_rect,
                label: copy::CONFIRM,
                active: true,
                enabled: true,
                danger: true,
            },
            frame,
        );
        return;
    }

    // 2. Blocking action running: calm inline 8-spoke spinner + status text (no bouncing bar!).
    if ctx.data.action_busy {
        if !t.contrast
            && let Some(g) = Graphics::from_hdc(ctx.c.0)
        {
            g.glass_card(
                bar,
                s(14) as f32,
                gdiplus::argb(215, mix(t.surface, ctx.accent_a, 0.14)),
                gdiplus::argb(215, t.surface),
                gdiplus::argb(165, ctx.accent_a),
                32,
            );
            let phase = (ctx.anim.elapsed_secs(t.motion_enabled) * 1.2).fract();
            g.draw_activity_spinner(
                (bar.left + s(24)) as f32,
                (bar.top + bar.height() / 2) as f32,
                s(8) as f32,
                phase,
                ctx.accent_a,
            );
        } else {
            ctx.c.glass(bar, s(14), t.accent, t.raised, t.surface);
        }
        ctx.c.text(
            Rect::new(bar.left + s(42), bar.top, bar.width() - s(56), bar.height()),
            ctx.data.status,
            ctx.fonts.body,
            t.text,
            false,
        );
        return;
    }

    // 3. Normal action bar: left Rescan + secondary pills, right glowing primary capsule CTA.
    let mut x = bar.left;
    let rescan_w = s(82);
    let rescan_lbl = if ctx.data.mode == Mode::Apps {
        copy::REFRESH
    } else {
        copy::RESCAN
    };
    draw_glass_pill(
        ctx,
        PillOpts {
            id: HitId::Rescan,
            rect: Rect::new(x, bar.top + s(4), rescan_w, s(34)),
            label: rescan_lbl,
            active: false,
            enabled: true,
            danger: false,
        },
        frame,
    );
    x += rescan_w + s(8);

    let cta_w = (s(44) + opts.primary_label.len() as i32 * s(8)).clamp(s(128), s(192));
    let cta_rect = Rect::new(bar.right - cta_w, bar.top + s(2), cta_w, s(38));

    for &(id, label, enabled, danger) in secondary {
        let w = (s(24) + label.len() as i32 * s(6)).clamp(s(60), s(112));
        if x + w > cta_rect.left - s(10) {
            break;
        }
        draw_glass_pill(
            ctx,
            PillOpts {
                id,
                rect: Rect::new(x, bar.top + s(5), w, s(32)),
                label,
                active: false,
                enabled,
                danger,
            },
            frame,
        );
        x += w + s(6);
    }

    draw_primary_cta(
        ctx,
        PillOpts {
            id: HitId::PrimaryAction,
            rect: cta_rect,
            label: opts.primary_label,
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
