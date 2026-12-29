mod gdiplus;
mod glass;
mod native;
mod surface;
mod view;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;

use crate::analyzer::{self, AnalyzerEntry, AnalyzerSnapshot};
use crate::app_icons::Resolver;
use crate::cleaner::{
    self, CleanAction, CleanCategory, CleanItem, CleanOutcome, DeleteMode, PathProtection,
};
use crate::cleanup::{self, AppSizeReport, AppSizeScanner, Candidate, CleanupResult, Kind, Plan};
use crate::inventory::{self, App, Catalog, Identity, UninstallResult, Uninstaller};
use crate::repair::{
    self, FolderScanResult, RepairAction, RepairCategory, RepairItem, RepairOutcome,
    RepairScanReport, SfcVerifyReport,
};
use crate::strings as copy;
use crate::win::process::{self, BlockingApp};
use crate::win::storage::{self, DriveInfo, SystemTelemetry, TelemetrySampler};
use crate::win::{Handle, ScanProgress, icons, set_current_thread_below_normal, shell, wide};

use glass::{Animator, Canvas, Color, InvalidateRect, Rect, Theme, TickInput, apply_dc_colors};
use native::*;
use view::{ConfirmView, Filter, Fonts, HitId, Mode, SceneFrame, Surfaces, ViewData};

const WORK_TIMER: usize = 1;

const SEARCH_EDIT_ID: u16 = 101;
const DLL_EDIT_ID: u16 = 102;
const CMD_SEARCH_SHORTCUT: u16 = 201;
const CMD_REFRESH_SHORTCUT: u16 = 202;
const CMD_CANCEL_SHORTCUT: u16 = 203;
const CMD_DLL_ENTER: u16 = 204;

struct EditColors {
    search: Handle,
    dll: Handle,
    text: Color,
    field: Color,
    field_brush: Handle,
}

thread_local! {
    static COLORS: RefCell<Option<EditColors>> = const { RefCell::new(None) };
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

enum ActionWork {
    Uninstalled {
        app: Box<App>,
        result: io::Result<UninstallResult>,
        review: Option<io::Result<Vec<Candidate>>>,
    },
    Cleaned {
        attempted: usize,
        result: io::Result<CleanupResult>,
    },
    SmartCleaned(CleanOutcome),
    DiskRecycled {
        path: PathBuf,
        result: io::Result<()>,
    },
    SystemRepaired(RepairOutcome),
}

struct Review {
    app: App,
    candidates: Vec<Candidate>,
    checked: HashSet<usize>,
}

enum Pending {
    Uninstall(Box<App>),
    Cleanup {
        app: Box<App>,
        choices: Vec<Candidate>,
    },
    SmartClean {
        items: Vec<CleanItem>,
        mode: DeleteMode,
    },
    RecyclePath {
        path: PathBuf,
        bytes: u64,
    },
    SystemRepair(Vec<RepairItem>),
}

struct FallbackIcons {
    application: Option<icons::Icon>,
    installer: Option<icons::Icon>,
}

impl FallbackIcons {
    fn new(size: u16) -> Self {
        Self {
            application: icons::Icon::stock(icons::StockKind::Application, size),
            installer: icons::Icon::stock(icons::StockKind::Installer, size),
        }
    }
}

fn icon_size(dpi: i32) -> u16 {
    (32 * dpi / 96).clamp(16, 256) as u16
}

type SizeWorker = (Arc<AtomicBool>, Receiver<(Identity, AppSizeReport)>);
type PreviewWorker = (
    Identity,
    Arc<AtomicBool>,
    Receiver<io::Result<AppSizeReport>>,
);

struct State {
    window: Handle,
    dpi: i32,
    fonts: Fonts,
    theme: Theme,
    surfaces: Surfaces,
    anim: Animator,
    frame: SceneFrame,
    mouse_tracked: bool,

    search_edit: Control,
    dll_edit: Control,
    search_visible: bool,
    search_rect: Rect,
    dll_visible: bool,
    dll_rect: Rect,
    focused_edit: Option<u16>,
    search_query: String,

    mode: Mode,
    elevated: bool,
    hovered: Option<HitId>,
    pressed: Option<HitId>,
    focused: Option<HitId>,
    dragging_scroll: Option<(i32, f32)>,
    fallback_icons: FallbackIcons,

    // Per-mode status strings
    apps_status: String,
    clean_status: String,
    disk_status: String,
    repair_status: String,

    // Independent background workers (scans never block tab switching)
    catalog_worker: Option<Receiver<Catalog>>,
    catalog_progress: Option<Arc<ScanProgress>>,
    smart_scan_worker: Option<(Arc<AtomicBool>, Receiver<Vec<CleanItem>>)>,
    smart_progress: Option<Arc<ScanProgress>>,
    disk_scan_worker: Option<(Arc<AtomicBool>, Receiver<io::Result<AnalyzerSnapshot>>)>,
    disk_progress: Option<Arc<ScanProgress>>,
    repair_scan_worker: Option<Receiver<RepairScanReport>>,
    repair_progress: Option<Arc<ScanProgress>>,
    folder_scan_worker: Option<(Arc<AtomicBool>, Receiver<io::Result<FolderScanResult>>)>,
    sfc_verify_worker: Option<Receiver<io::Result<SfcVerifyReport>>>,
    action_worker: Option<Receiver<ActionWork>>,
    tool_error_tx: Sender<io::Error>,
    tool_error_rx: Receiver<io::Error>,

    // Apps mode
    apps: Vec<App>,
    icons: HashMap<Identity, icons::Icon>,
    icon_worker: Option<Receiver<(Identity, Option<icons::Icon>)>>,
    app_sizes: HashMap<Identity, AppSizeReport>,
    size_worker: Option<SizeWorker>,
    app_filter: Filter,
    sort_by_size: bool,
    filtered: Vec<usize>,
    app_selected: Option<usize>,
    app_preview_mode: bool,
    preview_app: Option<Identity>,
    preview_items: Vec<cleanup::PreviewItem>,
    preview_loading: bool,
    preview_worker: Option<PreviewWorker>,
    review: Option<Review>,

    // Smart Clean mode
    clean_items: Vec<CleanItem>,
    clean_checked: HashSet<String>,
    clean_selected_category: Option<CleanCategory>,
    clean_visible: Vec<usize>,
    clean_selected_row: Option<usize>,
    clean_scanned: bool,
    clean_mode: DeleteMode,

    // Disk Analyzer mode
    drives: Vec<DriveInfo>,
    selected_drive: usize,
    snapshot: Option<AnalyzerSnapshot>,
    showing_files: bool,
    disk_selected_row: Option<usize>,

    // System Repair mode
    repair_items: Vec<RepairItem>,
    repair_checked: HashSet<String>,
    repair_selected_category: Option<RepairCategory>,
    repair_visible: Vec<usize>,
    repair_selected_row: Option<usize>,
    repair_scanned: bool,
    repair_scanned_count: usize,

    // Live system telemetry (Disk / Memory / CPU)
    telemetry_sampler: TelemetrySampler,
    telemetry: SystemTelemetry,
    telemetry_tick: u8,

    pending: Option<Pending>,
}

impl State {
    fn repair_busy(&self) -> bool {
        self.repair_scan_worker.is_some()
            || self.folder_scan_worker.is_some()
            || self.sfc_verify_worker.is_some()
    }

    fn has_any_background_work(&self) -> bool {
        self.catalog_worker.is_some()
            || self.smart_scan_worker.is_some()
            || self.disk_scan_worker.is_some()
            || self.repair_busy()
            || self.action_worker.is_some()
    }

    fn is_active_mode_scanning(&self) -> bool {
        match self.mode {
            Mode::Apps => self.catalog_worker.is_some(),
            Mode::SmartClean => self.smart_scan_worker.is_some(),
            Mode::DiskAnalyzer => self.disk_scan_worker.is_some(),
            Mode::SystemRepair => self.repair_busy(),
        }
    }

    fn is_hero_visible(&self) -> bool {
        if self.pending.is_some() || self.action_worker.is_some() || self.is_active_mode_scanning()
        {
            return false;
        }
        match self.mode {
            Mode::SmartClean => !self.clean_scanned,
            Mode::DiskAnalyzer => self.snapshot.is_none(),
            Mode::SystemRepair => !self.repair_scanned,
            Mode::Apps => false,
        }
    }

    fn set_mode_status(&mut self, mode: Mode, text: &str) {
        match mode {
            Mode::Apps => self.apps_status = text.to_owned(),
            Mode::SmartClean => self.clean_status = text.to_owned(),
            Mode::DiskAnalyzer => self.disk_status = text.to_owned(),
            Mode::SystemRepair => self.repair_status = text.to_owned(),
        }
        if self.mode == mode {
            self.invalidate();
        }
    }

    fn set_status(&mut self, text: &str) {
        self.set_mode_status(self.mode, text);
    }

    fn invalidate(&self) {
        unsafe { InvalidateRect(self.window, std::ptr::null(), 0) };
    }

    fn wants_animation(&self) -> bool {
        if !self.theme.motion_enabled || is_minimized(self.window) {
            return false;
        }
        self.is_active_mode_scanning()
            || self.is_hero_visible()
            || self.action_worker.is_some()
            || self.anim.is_settling()
    }

    fn ensure_frame_timer(&mut self) {
        self.anim.set_scan(self.is_active_mode_scanning());
        if self.theme.motion_enabled && !is_minimized(self.window) {
            self.anim.reset_clock();
        }
    }

    fn wake_animation(&mut self) {
        if self.theme.motion_enabled && !is_minimized(self.window) {
            self.anim.wake();
        }
        // Only invalidate when the VSync loop is idle; active VSync frames render without double-paint.
        if !self.wants_animation() {
            self.invalidate();
        }
    }

    fn tick_and_present(&mut self, waking: bool) {
        if !self.theme.motion_enabled || is_minimized(self.window) {
            return;
        }
        if waking {
            self.anim.reset_clock();
        }
        self.anim.set_scan(self.is_active_mode_scanning());
        let target_y = view::nav_item_rect(self.dpi, self.mode).top as f32;
        let cta_mag_target = self.compute_cta_magnet_target();
        self.anim.tick(TickInput {
            enabled: self.theme.motion_enabled,
            hovered: self.hovered.map(HitId::key),
            pressed: self.pressed.map(HitId::key),
            target_sidebar_y: target_y,
            cta_hover: self.hovered == Some(HitId::HeroScan),
            cta_press: self.pressed == Some(HitId::HeroScan),
            cta_mag_target,
        });
        let (width, height) = client_size(self.window);
        if width <= 0 || height <= 0 {
            return;
        }
        let window = self.window;
        let mut presented = false;
        with_window_dc(window, |target_dc| {
            presented = self.render_into_backbuffer(target_dc, width, height);
            if presented {
                self.surfaces.backbuffer.present_full(target_dc);
            }
        });
        if presented {
            self.sync_edits();
        }
    }

    fn compute_cta_magnet_target(&self) -> (f32, f32) {
        if !self.is_hero_visible() {
            return (0.0, 0.0);
        }
        let Some((cx, cy, r)) = self.frame.hero_cta_center else {
            return (0.0, 0.0);
        };
        let Some((mx, my)) = self.anim.cursor_smooth() else {
            return (0.0, 0.0);
        };
        let dx = mx - cx as f32;
        let dy = my - cy as f32;
        let dist = (dx * dx + dy * dy).sqrt();
        let radius = r as f32 * 1.45;
        if dist >= radius {
            return (0.0, 0.0);
        }
        let max_pull = 6.0 * (self.dpi as f32 / 96.0);
        (
            (dx * 0.14).clamp(-max_pull, max_pull),
            (dy * 0.14).clamp(-max_pull, max_pull),
        )
    }

    fn sync_edits(&mut self) {
        match self.frame.search_rect {
            Some(r) => {
                if !self.search_visible || self.search_rect != r {
                    self.search_edit.place(r.left, r.top, r.width(), r.height());
                    if !self.search_visible {
                        self.search_edit.show(true);
                        self.search_visible = true;
                    }
                    self.search_rect = r;
                }
            }
            None => {
                if self.search_visible {
                    self.search_edit.show(false);
                    self.search_visible = false;
                }
                if self.focused_edit == Some(SEARCH_EDIT_ID) {
                    self.focused_edit = None;
                }
            }
        }
        match self.frame.dll_rect {
            Some(r) => {
                if !self.dll_visible || self.dll_rect != r {
                    self.dll_edit.place(r.left, r.top, r.width(), r.height());
                    if !self.dll_visible {
                        self.dll_edit.show(true);
                        self.dll_visible = true;
                    }
                    self.dll_rect = r;
                }
            }
            None => {
                if self.dll_visible {
                    self.dll_edit.show(false);
                    self.dll_visible = false;
                }
                if self.focused_edit == Some(DLL_EDIT_ID) {
                    self.focused_edit = None;
                }
            }
        }
    }

    fn hide_edits(&mut self) {
        if self.search_visible {
            self.search_edit.show(false);
            self.search_visible = false;
        }
        if self.dll_visible {
            self.dll_edit.show(false);
            self.dll_visible = false;
        }
        self.focused_edit = None;
    }

    fn confirm_text(&self) -> Option<(String, String)> {
        let pending = self.pending.as_ref()?;
        Some(match pending {
            Pending::Uninstall(app) => (
                copy::CONFIRM_UNINSTALL.to_owned(),
                copy::uninstall_warning(app),
            ),
            Pending::Cleanup { choices, .. } => {
                let android = choices.iter().any(|item| item.kind() == Kind::AndroidData);
                let settings = choices
                    .iter()
                    .any(|item| item.kind() == Kind::RegistrySettings);
                (
                    copy::CONFIRM_CLEANUP.to_owned(),
                    copy::removal_warning(choices.len(), android, settings),
                )
            }
            Pending::SmartClean { items, mode } => {
                let total_bytes: u64 = items.iter().map(|i| i.bytes).sum();
                let has_tool = items
                    .iter()
                    .any(|i| matches!(i.action, CleanAction::WindowsDiskCleanup(_)));
                (
                    copy::CONFIRM_SMART_CLEAN.to_owned(),
                    copy::smart_clean_warning(items.len(), total_bytes, *mode, has_tool),
                )
            }
            Pending::RecyclePath { path, bytes } => (
                copy::CONFIRM_RECYCLE_PATH.to_owned(),
                copy::recycle_path_warning(&path.to_string_lossy(), *bytes),
            ),
            Pending::SystemRepair(items) => {
                let needs_admin = items.iter().any(|i| i.requires_admin);
                (
                    copy::CONFIRM_REPAIR.to_owned(),
                    copy::repair_warning(items.len(), needs_admin),
                )
            }
        })
    }

    fn render_into_backbuffer(&mut self, target_dc: Handle, width: i32, height: i32) -> bool {
        let confirm_owned = self.confirm_text();
        let confirm_ref = confirm_owned.as_ref().map(|(title, detail)| ConfirmView {
            title: title.as_str(),
            detail: detail.as_str(),
        });
        let can_cancel_scan = matches!(
            (
                self.mode,
                self.smart_scan_worker.is_some(),
                self.disk_scan_worker.is_some()
            ),
            (Mode::SmartClean, true, _) | (Mode::DiskAnalyzer, _, true)
        );
        let review_items = self
            .review
            .as_ref()
            .map_or(&[][..], |r| r.candidates.as_slice());
        let empty_set = HashSet::new();
        let review_checked = self.review.as_ref().map_or(&empty_set, |r| &r.checked);
        let status: &str = match self.mode {
            Mode::Apps => &self.apps_status,
            Mode::SmartClean => &self.clean_status,
            Mode::DiskAnalyzer => &self.disk_status,
            Mode::SystemRepair => &self.repair_status,
        };
        let data = ViewData {
            width,
            height,
            dpi: self.dpi,
            mode: self.mode,
            elevated: self.elevated,
            telemetry: self.telemetry,
            status,
            action_busy: self.action_worker.is_some(),
            scanning: self.is_active_mode_scanning(),
            scan_progress: match self.mode {
                Mode::SmartClean => self.smart_progress.as_ref().map(|p| p.snapshot()),
                Mode::Apps => self.catalog_progress.as_ref().map(|p| p.snapshot()),
                Mode::DiskAnalyzer => self.disk_progress.as_ref().map(|p| p.snapshot()),
                Mode::SystemRepair => self.repair_progress.as_ref().map(|p| p.snapshot()),
            },
            can_cancel_scan,
            sfc_running: self.mode == Mode::SystemRepair && self.sfc_verify_worker.is_some(),
            focused: self.focused,
            confirm: confirm_ref,
            search_query: &self.search_query,
            search_focused: self.focused_edit == Some(SEARCH_EDIT_ID),
            dll_focused: self.focused_edit == Some(DLL_EDIT_ID),
            apps: &self.apps,
            apps_filtered: &self.filtered,
            app_icons: &self.icons,
            app_sizes: &self.app_sizes,
            fallback_app: self.fallback_icons.application.as_ref(),
            fallback_msi: self.fallback_icons.installer.as_ref(),
            app_filter: self.app_filter,
            app_sort_size: self.sort_by_size,
            app_selected: self.app_selected,
            app_preview_mode: self.app_preview_mode,
            app_preview_items: &self.preview_items,
            app_preview_loading: self.preview_loading,
            app_reviewing: self.review.is_some(),
            app_review_items: review_items,
            app_review_checked: review_checked,
            apps_scanning_sizes: self.size_worker.is_some(),
            clean_scanned: self.clean_scanned,
            clean_items: &self.clean_items,
            clean_visible: &self.clean_visible,
            clean_checked: &self.clean_checked,
            clean_category: self.clean_selected_category,
            clean_selected_row: self.clean_selected_row,
            clean_mode: self.clean_mode,
            drives: &self.drives,
            selected_drive: self.selected_drive,
            snapshot: self.snapshot.as_ref(),
            showing_files: self.showing_files,
            disk_selected_row: self.disk_selected_row,
            repair_scanned: self.repair_scanned,
            repair_scanned_count: self.repair_scanned_count,
            repair_items: &self.repair_items,
            repair_visible: &self.repair_visible,
            repair_checked: &self.repair_checked,
            repair_category: self.repair_selected_category,
            repair_selected_row: self.repair_selected_row,
        };
        let use_back = self.surfaces.backbuffer.ensure(target_dc, width, height);
        self.frame = view::render_scene(
            target_dc,
            use_back,
            &self.theme,
            &self.fonts,
            &mut self.surfaces,
            &self.anim,
            &data,
        );
        use_back
    }

    fn paint(&mut self) {
        let (width, height) = client_size(self.window);
        if width <= 0 || height <= 0 {
            return;
        }
        let target_y = view::nav_item_rect(self.dpi, self.mode).top as f32;
        if !self.theme.motion_enabled {
            self.anim.tick(TickInput {
                enabled: false,
                hovered: self.hovered.map(HitId::key),
                pressed: self.pressed.map(HitId::key),
                target_sidebar_y: target_y,
                cta_hover: false,
                cta_press: false,
                cta_mag_target: (0.0, 0.0),
            });
        }
        Canvas::begin_paint(self.window, |target_dc, dirty| {
            if self.render_into_backbuffer(target_dc, width, height) {
                self.surfaces.backbuffer.present(target_dc, dirty);
            }
        });
        self.sync_edits();
    }

    fn theme_changed(&mut self) {
        let new_theme = Theme::system();
        COLORS.with(|slot| {
            *slot.borrow_mut() = Some(EditColors {
                search: self.search_edit.0,
                dll: self.dll_edit.0,
                text: new_theme.text,
                field: new_theme.field,
                field_brush: new_theme.field_brush,
            });
        });
        self.theme = new_theme;
        self.theme.apply_caption(self.window);
        self.ensure_frame_timer();
        self.invalidate();
    }

    fn switch_mode(&mut self, new_mode: Mode) {
        if self.mode == new_mode
            || self.action_worker.is_some()
            || self.review.is_some()
            || self.pending.is_some()
        {
            return;
        }
        self.mode = new_mode;
        self.app_preview_mode = false;
        self.anim.trigger_mode_switch();
        self.hide_edits();
        match new_mode {
            Mode::Apps => {
                self.populate_apps();
                if self.apps.is_empty() && self.catalog_worker.is_none() {
                    self.start_catalog_scan();
                }
            }
            Mode::SmartClean => {
                self.rebuild_clean_visible();
            }
            Mode::DiskAnalyzer => {
                self.refresh_drives();
            }
            Mode::SystemRepair => {
                self.rebuild_repair_visible();
            }
        }
        self.ensure_frame_timer();
        self.wake_animation();
    }

    fn handle_mouse_move(&mut self, x: i32, y: i32) {
        if !self.mouse_tracked {
            track_mouse_leave(self.window);
            self.mouse_tracked = true;
        }
        self.anim.set_cursor(x as f32, y as f32);
        if let Some((start_y, start_scroll)) = self.dragging_scroll {
            let track = self.frame.scrollbar_track;
            let thumb = self.frame.scrollbar_thumb;
            let travel = (track.height() - thumb.height()).max(1) as f32;
            let max_s = self.frame.max_scroll();
            let next = start_scroll + ((y - start_y) as f32 / travel) * max_s;
            self.anim.snap_scroll(next.clamp(0.0, max_s));
            self.wake_animation();
            return;
        }
        let next = self
            .frame
            .hit_test(x, y)
            .filter(|h| h.enabled && h.id.is_interactive())
            .map(|h| h.id);
        if next != self.hovered {
            self.hovered = next;
            self.wake_animation();
        }
    }

    fn handle_mouse_leave(&mut self) {
        self.mouse_tracked = false;
        self.anim.clear_cursor();
        if self.hovered.take().is_some() {
            self.wake_animation();
        }
    }

    fn handle_lbutton_down(&mut self, x: i32, y: i32) {
        set_window_focus(self.window);
        let Some(hit) = self.frame.hit_test(x, y).filter(|h| h.enabled) else {
            return;
        };
        if hit.id == HitId::ScrollbarThumb {
            self.dragging_scroll = Some((y, self.anim.scroll_y));
            set_capture(self.window);
            return;
        }
        if hit.id == HitId::ScrollbarTrack {
            let track = self.frame.scrollbar_track;
            let ratio = ((y - track.top) as f32 / track.height().max(1) as f32).clamp(0.0, 1.0);
            self.anim.add_scroll(
                ratio * self.frame.max_scroll() - self.anim.scroll_y,
                self.frame.max_scroll(),
            );
            self.wake_animation();
            return;
        }
        self.pressed = Some(hit.id);
        self.focused = Some(hit.id);
        set_capture(self.window);
        self.wake_animation();
    }

    fn handle_lbutton_up(&mut self, x: i32, y: i32) {
        if self.dragging_scroll.take().is_some() {
            release_capture();
            return;
        }
        let was_pressed = self.pressed.take();
        release_capture();
        if let Some(id) = was_pressed {
            let still_over = self
                .frame
                .hit_test(x, y)
                .is_some_and(|h| h.enabled && h.id == id);
            if still_over {
                self.activate(id);
            }
            self.wake_animation();
        }
    }

    fn handle_double_click(&mut self, x: i32, y: i32) {
        let Some(hit) = self.frame.hit_test(x, y).filter(|h| h.enabled) else {
            return;
        };
        if let HitId::Row(idx) = hit.id {
            match self.mode {
                Mode::SmartClean => self.toggle_clean_item(Some(idx)),
                Mode::DiskAnalyzer => {
                    self.disk_selected_row = Some(idx);
                    self.analyzer_open_selected();
                }
                Mode::SystemRepair => self.toggle_repair_item(Some(idx)),
                Mode::Apps => {
                    if self.review.is_some() {
                        self.toggle_leftover(Some(idx));
                    } else if !self.app_preview_mode {
                        self.app_selected = Some(idx);
                        self.request_preview();
                        self.app_preview_mode = true;
                        self.anim.snap_scroll(0.0);
                        self.invalidate();
                    }
                }
            }
        }
    }

    fn handle_wheel(&mut self, delta: i16) {
        let max_s = self.frame.max_scroll();
        if max_s <= 0.0 || self.frame.row_height <= 0 {
            return;
        }
        let steps = -(delta as f32) / 120.0;
        let px = steps * self.frame.row_height as f32 * 2.5;
        self.anim.add_scroll(px, max_s);
        self.wake_animation();
    }

    fn handle_keydown(&mut self, vk: usize) {
        let max_s = self.frame.max_scroll();
        let row_h = self.frame.row_height.max(1) as f32;
        match vk {
            0x26 => self.move_selection(-1),
            0x28 => self.move_selection(1),
            0x21 => {
                self.anim
                    .add_scroll(-(self.frame.list_viewport.height() as f32 * 0.85), max_s);
                self.wake_animation();
            }
            0x22 => {
                self.anim
                    .add_scroll(self.frame.list_viewport.height() as f32 * 0.85, max_s);
                self.wake_animation();
            }
            0x24 => {
                self.anim.snap_scroll(0.0);
                self.invalidate();
            }
            0x23 => {
                self.anim.snap_scroll(max_s);
                self.invalidate();
            }
            0x20 => match self.mode {
                Mode::SmartClean => self.toggle_clean_item(self.clean_selected_row),
                Mode::SystemRepair => self.toggle_repair_item(self.repair_selected_row),
                Mode::Apps if self.review.is_some() => self.toggle_leftover(None),
                _ => {}
            },
            0x0d => {
                if self.pending.is_some() {
                    self.answer(true);
                } else if self.is_hero_visible() {
                    self.activate(HitId::HeroScan);
                } else if self.mode == Mode::DiskAnalyzer {
                    self.analyzer_open_selected();
                } else if row_h > 0.0
                    && let Some(id) = self.focused
                {
                    self.activate(id);
                }
            }
            _ => {}
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let count = match self.mode {
            Mode::SmartClean => self.clean_visible.len(),
            Mode::Apps if !self.app_preview_mode && self.review.is_none() => self.filtered.len(),
            Mode::DiskAnalyzer => self.analyzer_rows().len(),
            Mode::SystemRepair => self.repair_visible.len(),
            _ => 0,
        };
        if count == 0 {
            return;
        }
        let current = match self.mode {
            Mode::SmartClean => self.clean_selected_row,
            Mode::Apps => self.app_selected,
            Mode::DiskAnalyzer => self.disk_selected_row,
            Mode::SystemRepair => self.repair_selected_row,
        };
        let next = match current {
            Some(c) => (c as isize + delta).clamp(0, count as isize - 1) as usize,
            None => {
                if delta >= 0 {
                    0
                } else {
                    count - 1
                }
            }
        };
        match self.mode {
            Mode::SmartClean => self.clean_selected_row = Some(next),
            Mode::Apps => {
                self.app_selected = Some(next);
                self.request_preview();
            }
            Mode::DiskAnalyzer => {
                self.disk_selected_row = Some(next);
                self.disk_selection_changed();
            }
            Mode::SystemRepair => self.repair_selected_row = Some(next),
        }
        let row_h = self.frame.row_height.max(1) as f32;
        let top = next as f32 * row_h;
        let bot = top + row_h;
        let vh = self.frame.list_viewport.height() as f32;
        if top < self.anim.scroll_target {
            self.anim.snap_scroll(top);
        } else if bot > self.anim.scroll_target + vh {
            self.anim.snap_scroll((bot - vh).max(0.0));
        }
        self.invalidate();
    }

    fn activate(&mut self, id: HitId) {
        match id {
            HitId::Nav(mode) => self.switch_mode(mode),
            HitId::Admin => self.restart_as_admin(),
            HitId::Settings => self.settings(),
            HitId::Portfolio => self.open_url(copy::URL_PORTFOLIO),
            HitId::GitHub => self.open_url(copy::URL_GITHUB),
            HitId::HeroScan => match self.mode {
                Mode::SmartClean => self.start_smart_scan(),
                Mode::DiskAnalyzer => self.start_disk_scan_selected(),
                Mode::SystemRepair => self.start_repair_scan(),
                Mode::Apps => self.start_catalog_scan(),
            },
            HitId::CancelScan => match self.mode {
                Mode::SmartClean => self.cancel_smart_scan(),
                Mode::DiskAnalyzer => self.cancel_disk_scan(),
                _ => {}
            },
            HitId::Rescan => self.refresh(),
            HitId::PrimaryAction => match self.mode {
                Mode::SmartClean => self.request_smart_clean(),
                Mode::Apps if self.review.is_some() => self.cleanup(),
                Mode::Apps => self.uninstall(),
                Mode::DiskAnalyzer => self.analyzer_recycle_selected(),
                Mode::SystemRepair => self.request_system_repair(),
            },
            HitId::ConfirmYes => self.answer(true),
            HitId::ConfirmNo => self.answer(false),
            HitId::AppFilter(f) => self.filter(f),
            HitId::AppSort => self.toggle_sort(),
            HitId::AppClearSearch => {
                self.search_edit.text("");
                self.search_query.clear();
                self.populate_apps();
                self.search_edit.focus();
            }
            HitId::AppTogglePreview => {
                self.app_preview_mode = !self.app_preview_mode;
                self.anim.snap_scroll(0.0);
                self.request_preview();
                self.invalidate();
            }
            HitId::AppFinishReview => self.finish_review(),
            HitId::CleanCat(cat) => {
                self.clean_selected_category = cat;
                self.clean_selected_row = None;
                self.anim.snap_scroll(0.0);
                self.rebuild_clean_visible();
                self.invalidate();
            }
            HitId::CleanModeToggle => self.toggle_clean_mode(),
            HitId::CleanSelectSafe => self.select_safe_clean_items(),
            HitId::CleanClearSel => self.clear_clean_selection(),
            HitId::CleanExplore => self.explore_selected_clean_item(),
            HitId::CleanDiskTool => self.open_disk_cleanup_tool(),
            HitId::DiskDrive(idx) => {
                if idx < self.drives.len() {
                    self.selected_drive = idx;
                    if self.snapshot.is_some() {
                        self.start_disk_scan_selected();
                    } else {
                        self.invalidate();
                    }
                }
            }
            HitId::DiskViewFolders => self.set_analyzer_view(false),
            HitId::DiskViewFiles => self.set_analyzer_view(true),
            HitId::DiskUp => self.analyzer_up(),
            HitId::DiskOpen => self.analyzer_open_selected(),
            HitId::DiskExplore => self.analyzer_explore_selected(),
            HitId::RepairCat(cat) => {
                self.repair_selected_category = cat;
                self.repair_selected_row = None;
                self.anim.snap_scroll(0.0);
                self.rebuild_repair_visible();
                self.invalidate();
            }
            HitId::RepairFindDll => self.lookup_dll_from_input(),
            HitId::RepairSelectAll => self.select_missing_repairs(),
            HitId::RepairClearSel => self.clear_repair_selection(),
            HitId::RepairCheckExe => self.check_exe_dlls(),
            HitId::RepairScanFolder => self.start_folder_dll_scan(),
            HitId::RepairSfc => self.start_sfc_verify(),
            HitId::RowCheck(idx) => match self.mode {
                Mode::SmartClean => self.toggle_clean_item(Some(idx)),
                Mode::SystemRepair => self.toggle_repair_item(Some(idx)),
                Mode::Apps if self.review.is_some() => self.toggle_leftover(Some(idx)),
                _ => {}
            },
            HitId::Row(idx) => match self.mode {
                Mode::SmartClean => {
                    self.clean_selected_row = Some(idx);
                    self.toggle_clean_item(Some(idx));
                }
                Mode::Apps => {
                    if self.review.is_some() {
                        self.toggle_leftover(Some(idx));
                    } else if !self.app_preview_mode {
                        self.app_selected = Some(idx);
                        self.request_preview();
                        self.invalidate();
                    }
                }
                Mode::DiskAnalyzer => {
                    self.disk_selected_row = Some(idx);
                    self.disk_selection_changed();
                }
                Mode::SystemRepair => {
                    self.repair_selected_row = Some(idx);
                    self.toggle_repair_item(Some(idx));
                }
            },
            HitId::ScrollbarThumb | HitId::ScrollbarTrack => {}
        }
    }

    fn start_action(&mut self, status: &str, task: impl FnOnce() -> ActionWork + Send + 'static) {
        if self.action_worker.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        match thread::Builder::new().spawn(move || {
            drop(sender.send(task()));
        }) {
            Ok(_) => {
                self.action_worker = Some(receiver);
                self.set_status(status);
                self.ensure_frame_timer();
                self.invalidate();
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn spawn_tool(&self, task: impl FnOnce() -> io::Result<()> + Send + 'static) {
        let tx = self.tool_error_tx.clone();
        let _ = thread::Builder::new().spawn(move || {
            if let Err(err) = task() {
                drop(tx.send(err));
            }
        });
    }

    fn refresh(&mut self) {
        if self.review.is_some() || self.pending.is_some() || self.action_worker.is_some() {
            return;
        }
        match self.mode {
            Mode::Apps => self.start_catalog_scan(),
            Mode::SmartClean => {
                if self.smart_scan_worker.is_none() {
                    self.start_smart_scan();
                }
            }
            Mode::DiskAnalyzer => {
                self.refresh_drives();
                if self.disk_scan_worker.is_none() {
                    self.start_disk_scan_selected();
                }
            }
            Mode::SystemRepair => {
                if !self.repair_busy() {
                    self.start_repair_scan();
                }
            }
        }
    }

    fn start_catalog_scan(&mut self) {
        if self.catalog_worker.is_some() {
            return;
        }
        let progress = Arc::new(ScanProgress::new());
        let worker_progress = Arc::clone(&progress);
        let (sender, receiver) = mpsc::channel();
        match thread::Builder::new()
            .name("catalog-scan".into())
            .spawn(move || {
                drop(sender.send(inventory::catalog_with_progress(Some(&worker_progress))));
            }) {
            Ok(_) => {
                self.catalog_progress = Some(progress);
                self.catalog_worker = Some(receiver);
                self.set_mode_status(Mode::Apps, copy::LOADING);
                self.ensure_frame_timer();
                self.invalidate();
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn poll_all(&mut self) {
        if let Some(rx) = &self.catalog_worker {
            match rx.try_recv() {
                Ok(catalog) => {
                    self.catalog_worker = None;
                    self.catalog_progress = None;
                    self.show_catalog(catalog);
                    self.ensure_frame_timer();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.catalog_worker = None;
                    self.catalog_progress = None;
                    self.set_mode_status(Mode::Apps, copy::WORKER_STOPPED);
                    self.ensure_frame_timer();
                    self.invalidate();
                }
            }
        }

        if let Some((_, rx)) = &self.smart_scan_worker {
            match rx.try_recv() {
                Ok(items) => {
                    self.smart_scan_worker = None;
                    self.smart_progress = None;
                    self.smart_scanned(items);
                    self.ensure_frame_timer();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.smart_scan_worker = None;
                    self.smart_progress = None;
                    self.set_mode_status(Mode::SmartClean, copy::WORKER_STOPPED);
                    self.ensure_frame_timer();
                    self.invalidate();
                }
            }
        }

        if let Some((_, rx)) = &self.disk_scan_worker {
            match rx.try_recv() {
                Ok(result) => {
                    self.disk_scan_worker = None;
                    self.disk_progress = None;
                    self.disk_scanned(result);
                    self.ensure_frame_timer();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.disk_scan_worker = None;
                    self.disk_progress = None;
                    self.set_mode_status(Mode::DiskAnalyzer, copy::WORKER_STOPPED);
                    self.ensure_frame_timer();
                    self.invalidate();
                }
            }
        }

        if let Some(rx) = &self.repair_scan_worker {
            match rx.try_recv() {
                Ok(report) => {
                    self.repair_scan_worker = None;
                    self.repair_progress = None;
                    self.repair_scanned(report);
                    self.ensure_frame_timer();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.repair_scan_worker = None;
                    self.repair_progress = None;
                    self.set_mode_status(Mode::SystemRepair, copy::WORKER_STOPPED);
                    self.ensure_frame_timer();
                    self.invalidate();
                }
            }
        }

        if let Some((_, rx)) = &self.folder_scan_worker {
            match rx.try_recv() {
                Ok(result) => {
                    self.folder_scan_worker = None;
                    self.folder_dll_scanned(result);
                    self.ensure_frame_timer();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.folder_scan_worker = None;
                    self.set_mode_status(Mode::SystemRepair, copy::WORKER_STOPPED);
                    self.ensure_frame_timer();
                    self.invalidate();
                }
            }
        }

        if let Some(rx) = &self.sfc_verify_worker {
            match rx.try_recv() {
                Ok(result) => {
                    self.sfc_verify_worker = None;
                    self.sfc_verified(result);
                    self.ensure_frame_timer();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.sfc_verify_worker = None;
                    self.set_mode_status(Mode::SystemRepair, copy::WORKER_STOPPED);
                    self.ensure_frame_timer();
                    self.invalidate();
                }
            }
        }

        if let Some(rx) = &self.action_worker {
            match rx.try_recv() {
                Ok(msg) => {
                    self.action_worker = None;
                    match msg {
                        ActionWork::Uninstalled {
                            app,
                            result,
                            review,
                        } => self.uninstalled(&app, result, review),
                        ActionWork::Cleaned { attempted, result } => {
                            self.cleaned(attempted, result)
                        }
                        ActionWork::SmartCleaned(outcome) => self.smart_cleaned(outcome),
                        ActionWork::DiskRecycled { path, result } => {
                            self.disk_recycled(path, result)
                        }
                        ActionWork::SystemRepaired(outcome) => self.system_repaired(outcome),
                    }
                    self.ensure_frame_timer();
                    self.invalidate();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.action_worker = None;
                    self.set_status(copy::WORKER_STOPPED);
                    self.ensure_frame_timer();
                    self.invalidate();
                }
            }
        }

        while let Ok(err) = self.tool_error_rx.try_recv() {
            self.show_error(&err);
        }
    }

    // -------------------------------------------------------------------------
    // Apps mode
    // -------------------------------------------------------------------------

    fn selected_app(&self) -> Option<&App> {
        let row = self.app_selected?;
        self.apps.get(*self.filtered.get(row)?)
    }

    fn request_preview(&mut self) {
        let Some(app) = self.selected_app().cloned() else {
            if let Some((_, flag, _)) = self.preview_worker.take() {
                flag.store(true, Ordering::Relaxed);
            }
            self.preview_app = None;
            self.preview_items.clear();
            self.preview_loading = false;
            return;
        };
        if self.preview_app.as_ref() == Some(&app.id) {
            return;
        }
        if let Some((_, flag, _)) = self.preview_worker.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.preview_app = Some(app.id.clone());
        if let Some(report) = self.app_sizes.get(&app.id) {
            self.preview_items = report.items.clone();
            self.preview_loading = false;
            return;
        }
        self.preview_items.clear();
        self.preview_loading = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let (sender, receiver) = mpsc::channel();
        let id = app.id.clone();
        if thread::Builder::new()
            .name("app-preview".into())
            .spawn(move || {
                set_current_thread_below_normal();
                let report = cleanup::inspect_app(&app, &worker_cancel);
                if !worker_cancel.load(Ordering::Relaxed) {
                    drop(sender.send(report));
                }
            })
            .is_ok()
        {
            self.preview_worker = Some((id, cancel, receiver));
        } else {
            self.preview_loading = false;
        }
    }

    fn poll_preview(&mut self) {
        let Some((id, _, receiver)) = &self.preview_worker else {
            return;
        };
        match receiver.try_recv() {
            Ok(result) => {
                let id = id.clone();
                self.preview_worker = None;
                self.preview_loading = false;
                if let Ok(report) = result {
                    if self.apps.iter().any(|a| a.id == id) {
                        self.app_sizes.insert(id.clone(), report.clone());
                    }
                    if self.preview_app.as_ref() == Some(&id) {
                        self.preview_items = report.items;
                    }
                    if self.sort_by_size {
                        self.sort_filtered();
                    }
                }
                if self.mode == Mode::Apps {
                    self.invalidate();
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.preview_worker = None;
                self.preview_loading = false;
                if self.mode == Mode::Apps {
                    self.invalidate();
                }
            }
        }
    }

    fn show_catalog(&mut self, catalog: Catalog) {
        if let Some((flag, _)) = self.size_worker.take() {
            flag.store(true, Ordering::Relaxed);
        }
        if catalog.classic_error.is_none() {
            self.apps.retain(|a| !a.classic());
        }
        if catalog.package_error.is_none() {
            self.apps.retain(App::classic);
        }
        self.apps
            .extend(catalog.apps.into_iter().filter(|a| a.visible));
        self.apps.sort_by_cached_key(|a| a.name.to_lowercase());
        self.icons
            .retain(|id, _| self.apps.iter().any(|a| &a.id == id));
        self.app_sizes
            .retain(|id, _| self.apps.iter().any(|a| &a.id == id));
        self.resolve_icons();
        self.resolve_sizes();
        self.populate_apps();
        self.set_mode_status(
            Mode::Apps,
            if catalog.classic_error.is_none() && catalog.package_error.is_none() {
                ""
            } else {
                copy::INVENTORY_PARTIAL
            },
        );
        self.anim.trigger_view_reveal();
        self.invalidate();
    }

    fn resolve_sizes(&mut self) {
        if let Some((flag, _)) = self.size_worker.take() {
            flag.store(true, Ordering::Relaxed);
        }
        let pending: Vec<App> = self
            .apps
            .iter()
            .filter(|a| !self.app_sizes.contains_key(&a.id))
            .cloned()
            .collect();
        if pending.is_empty() {
            return;
        }
        let all_apps = self.apps.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let (sender, receiver) = mpsc::sync_channel(48);
        if thread::Builder::new()
            .name("app-sizes".into())
            .spawn(move || {
                set_current_thread_below_normal();
                let Ok(scanner) = AppSizeScanner::new(&all_apps) else {
                    return;
                };
                for app in pending {
                    if worker_cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let report = scanner.measure(&app, &worker_cancel);
                    if worker_cancel.load(Ordering::Relaxed)
                        || sender.send((app.id, report)).is_err()
                    {
                        break;
                    }
                }
            })
            .is_ok()
        {
            self.size_worker = Some((cancel, receiver));
        }
    }

    fn poll_sizes(&mut self) {
        let Some((_, receiver)) = &self.size_worker else {
            return;
        };
        let mut changed = false;
        let mut disconnected = false;
        for _ in 0..24 {
            match receiver.try_recv() {
                Ok((id, report)) => {
                    if !self.apps.iter().any(|a| a.id == id) {
                        continue;
                    }
                    if self.preview_app.as_ref() == Some(&id) {
                        if let Some((_, flag, _)) = self.preview_worker.take() {
                            flag.store(true, Ordering::Relaxed);
                        }
                        self.preview_loading = false;
                        self.preview_items = report.items.clone();
                    }
                    self.app_sizes.insert(id, report);
                    changed = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    changed = true;
                    break;
                }
            }
        }
        if disconnected {
            self.size_worker = None;
        }
        if changed && self.mode == Mode::Apps {
            if self.sort_by_size {
                self.sort_filtered();
            }
            self.invalidate();
        }
    }

    fn resolve_icons(&mut self) {
        self.icon_worker = None;
        let apps = self.apps.clone();
        let size = icon_size(self.dpi);
        let (sender, receiver) = mpsc::sync_channel(48);
        if thread::Builder::new()
            .name("app-icons".into())
            .spawn(move || {
                set_current_thread_below_normal();
                let mut resolver = Resolver::new(size);
                let mut pending = Vec::new();
                for app in apps {
                    if let Some(image) = resolver.load_published(&app) {
                        if sender.send((app.id, Some(image))).is_err() {
                            return;
                        }
                    } else {
                        pending.push(app);
                    }
                }
                for app in pending {
                    let icon = resolver.load_local_match(&app);
                    if sender.send((app.id, icon)).is_err() {
                        break;
                    }
                }
            })
            .is_ok()
        {
            self.icon_worker = Some(receiver);
        }
    }

    fn poll_icons(&mut self) {
        let Some(receiver) = &self.icon_worker else {
            return;
        };
        let mut redraw = false;
        for _ in 0..64 {
            match receiver.try_recv() {
                Ok((id, image)) => {
                    if let Some(img) = image.filter(|_| self.apps.iter().any(|a| a.id == id)) {
                        self.icons.insert(id, img);
                        redraw = true;
                    } else {
                        redraw |= self.icons.remove(&id).is_some();
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.icon_worker = None;
                    break;
                }
            }
        }
        if redraw && self.mode == Mode::Apps {
            self.invalidate();
        }
    }

    fn sort_filtered(&mut self) {
        if self.sort_by_size {
            self.filtered.sort_by(|&a, &b| {
                let aa = &self.apps[a];
                let bb = &self.apps[b];
                let sa = self.app_sizes.get(&aa.id).map_or(0, |r| r.total_bytes);
                let sb = self.app_sizes.get(&bb.id).map_or(0, |r| r.total_bytes);
                sb.cmp(&sa)
                    .then_with(|| aa.name.to_lowercase().cmp(&bb.name.to_lowercase()))
            });
        } else {
            self.filtered
                .sort_by_cached_key(|&idx| self.apps[idx].name.to_lowercase());
        }
    }

    fn populate_apps(&mut self) {
        let query = self.search_query.trim().to_lowercase();
        let selected_id = self.selected_app().map(|a| a.id.clone());
        self.filtered.clear();
        for (idx, app) in self.apps.iter().enumerate() {
            if self.app_filter.includes(app)
                && (app.name.to_lowercase().contains(&query)
                    || app.publisher.to_lowercase().contains(&query))
            {
                self.filtered.push(idx);
            }
        }
        self.sort_filtered();
        self.app_selected =
            selected_id.and_then(|id| self.filtered.iter().position(|&i| self.apps[i].id == id));
        self.anim.clamp_scroll(self.frame.max_scroll());
        self.invalidate();
    }

    fn filter(&mut self, new_filter: Filter) {
        if self.app_filter == new_filter || self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        self.app_filter = new_filter;
        self.anim.snap_scroll(0.0);
        self.populate_apps();
    }

    fn toggle_sort(&mut self) {
        if self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        self.sort_by_size = !self.sort_by_size;
        self.sort_filtered();
        self.invalidate();
    }

    fn toggle_leftover(&mut self, index: Option<usize>) {
        let Some(review) = &mut self.review else {
            return;
        };
        let Some(idx) = index else {
            return;
        };
        if idx >= review.candidates.len() {
            return;
        }
        if !review.checked.remove(&idx) {
            review.checked.insert(idx);
        }
        self.invalidate();
    }

    fn uninstall(&mut self) {
        if self.review.is_some() || self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        let Some(app) = self.selected_app().cloned() else {
            return;
        };
        if app.uninstaller == Uninstaller::Settings {
            self.settings();
            return;
        }
        self.ask(Pending::Uninstall(Box::new(app)));
    }

    fn perform_uninstall(&mut self, app: Box<App>) {
        if let Some((_, flag, _)) = self.preview_worker.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.preview_loading = false;
        self.start_action(copy::UNINSTALLING, move || {
            let plan = Plan::capture(&app);
            let result = inventory::uninstall(&app);
            let review = (app.classic() && matches!(result, Ok(UninstallResult::Removed)))
                .then(|| plan.remaining(&app));
            ActionWork::Uninstalled {
                app,
                result,
                review,
            }
        });
    }

    fn uninstalled(
        &mut self,
        app: &App,
        result: io::Result<UninstallResult>,
        review: Option<io::Result<Vec<Candidate>>>,
    ) {
        match result {
            Ok(result) => {
                if result == UninstallResult::Removed {
                    self.apps.retain(|r| r.id != app.id);
                    self.icons.remove(&app.id);
                    self.app_sizes.remove(&app.id);
                    self.populate_apps();
                }
                self.set_mode_status(Mode::Apps, &copy::uninstall_result(result));
            }
            Err(error) => self.show_error(&error),
        }
        match review {
            Some(Ok(candidates)) => {
                self.review = Some(Review {
                    app: app.clone(),
                    candidates,
                    checked: HashSet::new(),
                });
                self.anim.snap_scroll(0.0);
                self.invalidate();
            }
            Some(Err(error)) => message(self.window, copy::ERROR, &error.to_string()),
            None => {}
        }
    }

    fn cleanup(&mut self) {
        if self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        let Some(review) = &self.review else { return };
        let mut indices: Vec<_> = review.checked.iter().copied().collect();
        indices.sort_unstable();
        let choices: Vec<_> = indices
            .into_iter()
            .filter_map(|i| review.candidates.get(i).cloned())
            .collect();
        if choices.is_empty() {
            self.set_mode_status(Mode::Apps, copy::SELECT_ITEMS);
            return;
        }
        self.ask(Pending::Cleanup {
            app: Box::new(review.app.clone()),
            choices,
        });
    }

    fn perform_cleanup(&mut self, app: Box<App>, choices: Vec<Candidate>) {
        let attempted = choices.len();
        let owner = self.window as usize;
        self.start_action(copy::CLEANING, move || ActionWork::Cleaned {
            attempted,
            result: cleanup::recycle_selected(&app, choices, owner),
        });
    }

    fn cleaned(&mut self, attempted: usize, result: io::Result<CleanupResult>) {
        let result = match result {
            Ok(r) => r,
            Err(error) => return self.show_error(&error),
        };
        let status = copy::cleanup_result(
            result.removed.len(),
            result.failures.len(),
            attempted.saturating_sub(result.removed.len() + result.failures.len()),
        );
        self.set_mode_status(Mode::Apps, &status);
        if let Some(review) = &mut self.review {
            review
                .candidates
                .retain(|c| !result.removed.contains(c.location().as_ref()));
            review.checked.clear();
        }
        if !result.failures.is_empty() {
            let details: Vec<_> = result
                .failures
                .iter()
                .take(5)
                .map(|(p, e)| format!("{p}\n{e}"))
                .collect();
            message(
                self.window,
                copy::ERROR,
                &format!("{status}\n\n{}", details.join("\n\n")),
            );
        }
        if !result.backups.is_empty() {
            let paths: Vec<_> = result.backups.iter().map(|p| p.to_string_lossy()).collect();
            message(self.window, copy::BACKUPS, &paths.join("\n"));
        }
    }

    fn finish_review(&mut self) {
        if self.action_worker.is_none() {
            self.review = None;
            self.app_preview_mode = false;
            self.preview_app = None;
            self.preview_items.clear();
            self.anim.snap_scroll(0.0);
            self.invalidate();
        }
    }

    // -------------------------------------------------------------------------
    // Smart Clean mode
    // -------------------------------------------------------------------------

    fn cancel_smart_scan(&mut self) {
        if let Some((flag, _)) = self.smart_scan_worker.take() {
            flag.store(true, Ordering::Relaxed);
            self.smart_progress = None;
            self.set_mode_status(Mode::SmartClean, copy::SCAN_CANCELED);
            self.ensure_frame_timer();
            self.invalidate();
        }
    }

    fn start_smart_scan(&mut self) {
        if self.smart_scan_worker.is_some()
            || self.action_worker.is_some()
            || self.pending.is_some()
        {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let progress = Arc::new(ScanProgress::new());
        let worker_progress = Arc::clone(&progress);
        let (tx, rx) = mpsc::channel();
        match thread::Builder::new()
            .name("smart-scan".into())
            .spawn(move || {
                let items = cleaner::scan_all_with_progress(&worker_cancel, Some(&worker_progress));
                if !worker_cancel.load(Ordering::Relaxed) {
                    drop(tx.send(items));
                }
            }) {
            Ok(_) => {
                self.smart_progress = Some(progress);
                self.smart_scan_worker = Some((cancel, rx));
                self.set_mode_status(Mode::SmartClean, copy::SCANNING_PC);
                self.ensure_frame_timer();
                self.invalidate();
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn smart_scanned(&mut self, items: Vec<CleanItem>) {
        let total: u64 = items.iter().map(|i| i.bytes).sum();
        let count = items.len();
        self.clean_items = items;
        self.clean_checked
            .retain(|id| self.clean_items.iter().any(|i| &i.id == id));
        self.clean_scanned = true;
        self.rebuild_clean_visible();
        self.set_mode_status(
            Mode::SmartClean,
            &format!("Found {count} item(s), {}", copy::format_bytes(total)),
        );
        self.anim.trigger_view_reveal();
        self.invalidate();
    }

    fn rebuild_clean_visible(&mut self) {
        self.clean_visible.clear();
        for (idx, item) in self.clean_items.iter().enumerate() {
            if self
                .clean_selected_category
                .is_none_or(|c| item.category == c)
            {
                self.clean_visible.push(idx);
            }
        }
        self.anim.clamp_scroll(self.frame.max_scroll());
    }

    fn toggle_clean_item(&mut self, index: Option<usize>) {
        if self.smart_scan_worker.is_some()
            || self.action_worker.is_some()
            || self.pending.is_some()
        {
            return;
        }
        let Some(row) = index else { return };
        let Some(&idx) = self.clean_visible.get(row) else {
            return;
        };
        let id = self.clean_items[idx].id.clone();
        if !self.clean_checked.remove(&id) {
            self.clean_checked.insert(id);
        }
        self.invalidate();
    }

    fn toggle_clean_mode(&mut self) {
        if self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        self.clean_mode = match self.clean_mode {
            DeleteMode::RecycleBin => DeleteMode::Permanent,
            DeleteMode::Permanent => DeleteMode::RecycleBin,
        };
        self.invalidate();
    }

    fn select_safe_clean_items(&mut self) {
        for &idx in &self.clean_visible {
            let item = &self.clean_items[idx];
            if item.safety == cleaner::SafetyLevel::Safe {
                self.clean_checked.insert(item.id.clone());
            }
        }
        self.invalidate();
    }

    fn clear_clean_selection(&mut self) {
        self.clean_checked.clear();
        self.invalidate();
    }

    fn request_smart_clean(&mut self) {
        if self.smart_scan_worker.is_some()
            || self.action_worker.is_some()
            || self.pending.is_some()
        {
            return;
        }
        let items: Vec<CleanItem> = self
            .clean_items
            .iter()
            .filter(|i| self.clean_checked.contains(&i.id))
            .cloned()
            .collect();
        if items.is_empty() {
            self.set_mode_status(Mode::SmartClean, copy::CLEAN_NO_ITEMS);
            return;
        }
        self.ask(Pending::SmartClean {
            items,
            mode: self.clean_mode,
        });
    }

    fn perform_smart_clean(&mut self, items: Vec<CleanItem>, mode: DeleteMode) {
        let running = cleaner::running_apps_for_items(&items);
        if !running.is_empty() {
            match confirm_yes_no_cancel(
                self.window,
                copy::CLOSE_APPS_TITLE,
                &copy::close_apps_before_clean(&running),
            ) {
                ThreeWay::Yes => {
                    self.perform_smart_clean_with_close(items, mode, running);
                    return;
                }
                ThreeWay::No => {}
                ThreeWay::Cancel => return,
            }
        }
        self.perform_smart_clean_with_close(items, mode, Vec::new());
    }

    fn perform_smart_clean_with_close(
        &mut self,
        items: Vec<CleanItem>,
        mode: DeleteMode,
        apps_to_close: Vec<BlockingApp>,
    ) {
        let owner = self.window as usize;
        let status = if apps_to_close.is_empty() {
            copy::CLEANING_ITEMS
        } else {
            copy::CLOSING_AND_CLEANING
        };
        self.start_action(status, move || {
            if !apps_to_close.is_empty() {
                process::close_apps(&apps_to_close);
            }
            ActionWork::SmartCleaned(cleaner::execute_clean(&items, mode, owner))
        });
    }

    fn smart_cleaned(&mut self, outcome: CleanOutcome) {
        let summary = copy::smart_clean_result(
            outcome.removed_count,
            outcome.freed_bytes,
            outcome.skipped_locked_files,
            &outcome.locking_apps,
            outcome.failures.len(),
            outcome.launched_disk_cleanup,
            outcome.needs_admin,
        );
        self.set_mode_status(Mode::SmartClean, &summary);
        self.clean_items
            .retain(|i| !outcome.removed_ids.contains(&i.id));
        self.clean_checked
            .retain(|id| !outcome.removed_ids.contains(id));
        self.rebuild_clean_visible();

        if !outcome.retry_items.is_empty()
            && !outcome.locking_apps.is_empty()
            && confirm_dialog(
                self.window,
                copy::LOCKED_RETRY_TITLE,
                &copy::locked_retry_prompt(
                    outcome.freed_bytes,
                    outcome.skipped_locked_files,
                    outcome.skipped_locked_bytes,
                    &outcome.locking_apps,
                ),
            )
        {
            self.perform_smart_clean_with_close(
                outcome.retry_items,
                self.clean_mode,
                outcome.locking_apps,
            );
            return;
        }
        if !outcome.failures.is_empty() || outcome.needs_admin {
            let mut body = summary;
            if outcome.needs_admin {
                body.push_str("\n\n");
                body.push_str(copy::ADMIN_NEEDED_HINT);
            }
            if !outcome.failures.is_empty() {
                let details: Vec<_> = outcome
                    .failures
                    .iter()
                    .take(6)
                    .map(|(p, e)| format!("{p}\n{e}"))
                    .collect();
                body.push_str("\n\n");
                body.push_str(&details.join("\n\n"));
            }
            message(self.window, copy::ERROR, &body);
        } else if outcome.launched_disk_cleanup {
            message(self.window, copy::DISK_CLEANUP, copy::DISK_CLEANUP_LAUNCHED);
        }
    }

    fn explore_selected_clean_item(&self) {
        let Some(row) = self.clean_selected_row else {
            return;
        };
        let Some(&idx) = self.clean_visible.get(row) else {
            return;
        };
        let Some(path) = self.clean_items[idx]
            .action
            .target_path()
            .map(PathBuf::from)
        else {
            return;
        };
        self.spawn_tool(move || shell::reveal_in_explorer(&path));
    }

    fn open_disk_cleanup_tool(&self) {
        let drive = self
            .drives
            .get(self.selected_drive)
            .map_or('C', |d| d.letter);
        self.spawn_tool(move || shell::open_disk_cleanup(drive));
    }

    // -------------------------------------------------------------------------
    // Disk Analyzer mode
    // -------------------------------------------------------------------------

    fn refresh_drives(&mut self) {
        self.drives = analyzer::drives();
        if self.selected_drive >= self.drives.len() {
            self.selected_drive = 0;
        }
    }

    fn cancel_disk_scan(&mut self) {
        if let Some((flag, _)) = self.disk_scan_worker.take() {
            flag.store(true, Ordering::Relaxed);
            self.disk_progress = None;
            self.set_mode_status(Mode::DiskAnalyzer, copy::SCAN_CANCELED);
            self.ensure_frame_timer();
            self.invalidate();
        }
    }

    fn start_disk_scan_selected(&mut self) {
        if self.drives.is_empty() {
            self.refresh_drives();
        }
        let Some(drive) = self.drives.get(self.selected_drive) else {
            return;
        };
        self.start_disk_scan(drive.root.clone());
    }

    fn start_disk_scan(&mut self, root: PathBuf) {
        if self.disk_scan_worker.is_some() || self.action_worker.is_some() || self.pending.is_some()
        {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let progress = Arc::new(ScanProgress::new());
        let worker_progress = Arc::clone(&progress);
        let (tx, rx) = mpsc::channel();
        match thread::Builder::new()
            .name("disk-scan".into())
            .spawn(move || {
                let res = analyzer::scan_path_with_progress(
                    &root,
                    &worker_cancel,
                    Some(&worker_progress),
                );
                if !worker_cancel.load(Ordering::Relaxed) {
                    drop(tx.send(res));
                }
            }) {
            Ok(_) => {
                self.disk_progress = Some(progress);
                self.disk_scan_worker = Some((cancel, rx));
                self.set_mode_status(Mode::DiskAnalyzer, copy::SCANNING_DISK);
                self.ensure_frame_timer();
                self.invalidate();
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn disk_scanned(&mut self, result: io::Result<AnalyzerSnapshot>) {
        match result {
            Ok(snapshot) => {
                self.set_mode_status(
                    Mode::DiskAnalyzer,
                    &format!(
                        "Analyzed {}: {}",
                        snapshot.root.display(),
                        copy::format_bytes(snapshot.total_bytes)
                    ),
                );
                self.snapshot = Some(snapshot);
                self.disk_selected_row = None;
                self.anim.snap_scroll(0.0);
                self.anim.trigger_view_reveal();
                self.invalidate();
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn analyzer_rows(&self) -> &[AnalyzerEntry] {
        let Some(snap) = &self.snapshot else {
            return &[];
        };
        if self.showing_files {
            &snap.large_files
        } else {
            &snap.entries
        }
    }

    fn set_analyzer_view(&mut self, files: bool) {
        if self.showing_files == files {
            return;
        }
        self.showing_files = files;
        self.disk_selected_row = None;
        self.anim.snap_scroll(0.0);
        self.invalidate();
    }

    fn analyzer_open_selected(&mut self) {
        if self.disk_scan_worker.is_some() || self.action_worker.is_some() || self.pending.is_some()
        {
            return;
        }
        let Some(idx) = self.disk_selected_row else {
            return;
        };
        let Some(entry) = self.analyzer_rows().get(idx) else {
            return;
        };
        let path = entry.path.clone();
        if entry.is_dir {
            self.start_disk_scan(path);
        } else {
            self.spawn_tool(move || shell::reveal_in_explorer(&path));
        }
    }

    fn analyzer_up(&mut self) {
        let Some(snap) = &self.snapshot else { return };
        if let Some(parent) = snap.root.parent() {
            self.start_disk_scan(parent.to_path_buf());
        }
    }

    fn analyzer_explore_selected(&self) {
        let path = self
            .disk_selected_row
            .and_then(|i| self.analyzer_rows().get(i))
            .map(|e| e.path.clone())
            .or_else(|| self.snapshot.as_ref().map(|s| s.root.clone()));
        if let Some(p) = path {
            self.spawn_tool(move || shell::reveal_in_explorer(&p));
        }
    }

    fn disk_selection_changed(&mut self) {
        if let Some(entry) = self
            .disk_selected_row
            .and_then(|i| self.analyzer_rows().get(i))
        {
            match entry.protection {
                PathProtection::SystemLocked => {
                    self.set_mode_status(Mode::DiskAnalyzer, copy::DISK_PROTECTED_STATUS);
                }
                PathProtection::ContainerOnly => {
                    self.set_mode_status(Mode::DiskAnalyzer, copy::DISK_CONTAINER_STATUS);
                }
                PathProtection::Deletable => {}
            }
        }
        self.invalidate();
    }

    fn analyzer_recycle_selected(&mut self) {
        if self.disk_scan_worker.is_some() || self.action_worker.is_some() || self.pending.is_some()
        {
            return;
        }
        let Some(entry) = self
            .disk_selected_row
            .and_then(|i| self.analyzer_rows().get(i))
        else {
            self.set_mode_status(Mode::DiskAnalyzer, copy::ANALYZER_NO_SELECTION);
            return;
        };
        if entry.protection != PathProtection::Deletable {
            let msg = match entry.protection {
                PathProtection::SystemLocked => copy::DISK_PROTECTED_STATUS,
                _ => copy::DISK_CONTAINER_STATUS,
            };
            self.set_mode_status(Mode::DiskAnalyzer, msg);
            return;
        }
        self.ask(Pending::RecyclePath {
            path: entry.path.clone(),
            bytes: entry.bytes,
        });
    }

    fn perform_disk_recycle(&mut self, path: PathBuf) {
        let owner = self.window as usize;
        self.start_action(copy::RECYCLING_ITEM, move || ActionWork::DiskRecycled {
            path: path.clone(),
            result: analyzer::recycle_entry(&path, owner),
        });
    }

    fn disk_recycled(&mut self, path: PathBuf, result: io::Result<()>) {
        match result {
            Ok(()) => {
                if let Some(snap) = &mut self.snapshot {
                    let removed_bytes = snap
                        .entries
                        .iter()
                        .chain(snap.large_files.iter())
                        .find(|e| e.path == path)
                        .map_or(0, |e| e.bytes);
                    snap.entries.retain(|e| e.path != path);
                    snap.large_files.retain(|e| e.path != path);
                    snap.total_bytes = snap.total_bytes.saturating_sub(removed_bytes);
                }
                self.disk_selected_row = None;
                self.refresh_drives();
                self.set_mode_status(
                    Mode::DiskAnalyzer,
                    &format!("Moved to Recycle Bin: {}", path.display()),
                );
            }
            Err(error) => self.show_error(&error),
        }
    }

    // -------------------------------------------------------------------------
    // System Repair mode
    // -------------------------------------------------------------------------

    fn start_repair_scan(&mut self) {
        if self.repair_busy() || self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        let progress = Arc::new(ScanProgress::new());
        let worker_progress = Arc::clone(&progress);
        let (tx, rx) = mpsc::channel();
        match thread::Builder::new()
            .name("repair-scan".into())
            .spawn(move || {
                drop(tx.send(repair::scan_system_with_progress(Some(&worker_progress))));
            }) {
            Ok(_) => {
                self.repair_progress = Some(progress);
                self.repair_scan_worker = Some(rx);
                self.set_mode_status(Mode::SystemRepair, copy::REPAIR_SCANNING);
                self.ensure_frame_timer();
                self.invalidate();
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn repair_scanned(&mut self, report: RepairScanReport) {
        let mut merged = report.issues;
        for item in self.repair_items.drain(..) {
            if item.category == RepairCategory::AppScan
                && !merged.iter().any(|existing| existing.id == item.id)
            {
                merged.push(item);
            }
        }
        self.repair_items = merged;
        self.repair_scanned_count = report.scanned_count;
        self.repair_checked
            .retain(|id| self.repair_items.iter().any(|i| &i.id == id));
        self.repair_scanned = true;
        self.rebuild_repair_visible();
        self.anim.trigger_view_reveal();
        self.invalidate();
    }

    fn rebuild_repair_visible(&mut self) {
        self.repair_visible.clear();
        for (idx, item) in self.repair_items.iter().enumerate() {
            if self
                .repair_selected_category
                .is_none_or(|c| item.category == c)
            {
                self.repair_visible.push(idx);
            }
        }
        self.anim.clamp_scroll(self.frame.max_scroll());
    }

    fn toggle_repair_item(&mut self, index: Option<usize>) {
        if self.repair_busy() || self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        let Some(row) = index else { return };
        let Some(&idx) = self.repair_visible.get(row) else {
            return;
        };
        let id = self.repair_items[idx].id.clone();
        if !self.repair_checked.remove(&id) {
            self.repair_checked.insert(id);
        }
        self.invalidate();
    }

    fn select_missing_repairs(&mut self) {
        for &idx in &self.repair_visible {
            if let Some(item) = self.repair_items.get(idx) {
                self.repair_checked.insert(item.id.clone());
            }
        }
        self.invalidate();
    }

    fn clear_repair_selection(&mut self) {
        self.repair_checked.clear();
        self.invalidate();
    }

    fn add_repair_item(&mut self, item: RepairItem, check: bool) -> bool {
        let id = item.id.clone();
        let added = if self.repair_items.iter().any(|x| x.id == id) {
            false
        } else {
            self.repair_items.push(item);
            true
        };
        if check {
            self.repair_checked.insert(id);
        }
        added
    }

    fn lookup_dll_from_input(&mut self) {
        if self.repair_busy() || self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        let query = self.dll_edit.read_text();
        let result = repair::lookup_dll(&query);
        if let Some(item) = result.repair_item.clone() {
            let check = item.action != RepairAction::InfoOnly;
            self.add_repair_item(item, check);
            self.repair_selected_category = None;
            self.rebuild_repair_visible();
            self.invalidate();
        }
        message(
            self.window,
            copy::DLL_LOOKUP_TITLE,
            &copy::dll_lookup_message(&result),
        );
    }

    fn start_folder_dll_scan(&mut self) {
        if self.repair_busy() || self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        let Some(folder) = shell::pick_folder(self.window as usize) else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let (tx, rx) = mpsc::channel();
        match thread::Builder::new()
            .name("folder-dll-scan".into())
            .spawn(move || {
                set_current_thread_below_normal();
                let res = repair::scan_folder_for_missing_dlls(&folder, &worker_cancel);
                if !worker_cancel.load(Ordering::Relaxed) {
                    drop(tx.send(res));
                }
            }) {
            Ok(_) => {
                self.folder_scan_worker = Some((cancel, rx));
                self.set_mode_status(Mode::SystemRepair, copy::SCANNING_FOLDER);
                self.ensure_frame_timer();
                self.invalidate();
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn folder_dll_scanned(&mut self, result: io::Result<FolderScanResult>) {
        match result {
            Ok(report) => {
                let mut added = 0_usize;
                for item in report.repair_items.clone() {
                    let check = item.action != RepairAction::InfoOnly;
                    if self.add_repair_item(item, check) {
                        added += 1;
                    }
                }
                if !report.repair_items.is_empty() {
                    self.repair_selected_category = None;
                }
                self.rebuild_repair_visible();
                self.invalidate();
                message(
                    self.window,
                    copy::FOLDER_SCAN_TITLE,
                    &copy::folder_scan_message(&report, added),
                );
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn check_exe_dlls(&mut self) {
        if self.repair_busy() || self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        let Some(path) = pick_executable(self.window) else {
            return;
        };
        match repair::inspect_pe_imports(&path) {
            Ok(report) => {
                let mut auto_selected = 0_usize;
                for id in &report.recommended_ids {
                    if let Some(item) = repair::repair_item_by_id(id) {
                        self.add_repair_item(item, true);
                        auto_selected += 1;
                    }
                }
                for dll in &report.missing_dlls {
                    if repair::recommend_repair_for_dll(dll, report.is_64bit).is_none() {
                        let lower = dll.to_ascii_lowercase();
                        self.add_repair_item(
                            RepairItem {
                                id: format!("appscan:exe:{lower}"),
                                category: RepairCategory::AppScan,
                                status: repair::RepairStatus::Missing,
                                title: dll.clone(),
                                detail: format!("Missing dependency for {}", report.file_name),
                                status_note: "Reinstall the app or game to restore safely"
                                    .to_owned(),
                                requires_admin: false,
                                action: RepairAction::InfoOnly,
                            },
                            false,
                        );
                    }
                }
                if !report.missing_dlls.is_empty() {
                    self.repair_selected_category = None;
                    self.rebuild_repair_visible();
                    self.invalidate();
                }
                message(
                    self.window,
                    copy::PE_SCAN_TITLE,
                    &copy::pe_scan_message(&report, auto_selected),
                );
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn start_sfc_verify(&mut self) {
        if self.repair_busy() || self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        if !self.elevated {
            if confirm_dialog(self.window, copy::SFC_ADMIN_TITLE, copy::SFC_ADMIN_PROMPT) {
                self.restart_as_admin();
            }
            return;
        }
        let (tx, rx) = mpsc::channel();
        match thread::Builder::new()
            .name("sfc-verify".into())
            .spawn(move || {
                drop(tx.send(repair::verify_windows_integrity()));
            }) {
            Ok(_) => {
                self.sfc_verify_worker = Some(rx);
                self.set_mode_status(Mode::SystemRepair, copy::SFC_RUNNING);
                self.ensure_frame_timer();
                self.invalidate();
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn sfc_verified(&mut self, result: io::Result<SfcVerifyReport>) {
        match result {
            Ok(report) => {
                if let Some(item) = report.repair_item.clone() {
                    self.add_repair_item(item, true);
                    self.repair_selected_category = None;
                    self.rebuild_repair_visible();
                }
                self.set_mode_status(Mode::SystemRepair, &copy::sfc_verify_status(&report));
                self.invalidate();
                message(
                    self.window,
                    copy::SFC_RESULT_TITLE,
                    &copy::sfc_verify_message(&report),
                );
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn request_system_repair(&mut self) {
        if self.repair_busy() || self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        let items: Vec<RepairItem> = self
            .repair_items
            .iter()
            .filter(|i| self.repair_checked.contains(&i.id))
            .cloned()
            .collect();
        if items.is_empty() {
            self.set_mode_status(Mode::SystemRepair, copy::REPAIR_NO_ITEMS);
            return;
        }
        self.ask(Pending::SystemRepair(items));
    }

    fn perform_system_repair(&mut self, items: Vec<RepairItem>) {
        self.start_action(copy::REPAIR_RUNNING, move || {
            ActionWork::SystemRepaired(repair::execute_repairs(&items))
        });
    }

    fn system_repaired(&mut self, outcome: RepairOutcome) {
        let summary = copy::repair_result(
            outcome.fixed_count,
            outcome.failures.len(),
            outcome.needs_reboot,
            outcome.needs_admin,
        );
        self.repair_checked
            .retain(|id| !outcome.fixed_ids.contains(id));
        self.set_mode_status(Mode::SystemRepair, &summary);
        if !outcome.failures.is_empty() || outcome.needs_admin {
            let mut body = summary;
            if outcome.needs_admin {
                body.push_str("\n\n");
                body.push_str(copy::ADMIN_NEEDED_HINT);
            }
            if !outcome.failures.is_empty() {
                let details: Vec<_> = outcome
                    .failures
                    .iter()
                    .take(6)
                    .map(|(t, e)| format!("{t}\n{e}"))
                    .collect();
                body.push_str("\n\n");
                body.push_str(&details.join("\n\n"));
            }
            message(self.window, copy::ERROR, &body);
        } else if !outcome.notes.is_empty() || outcome.needs_reboot {
            let mut body = summary;
            if !outcome.notes.is_empty() {
                body.push_str("\n\n");
                body.push_str(&outcome.notes.join("\n"));
            }
            message(self.window, copy::MODE_REPAIR, &body);
        }
        self.start_repair_scan();
    }

    // -------------------------------------------------------------------------
    // Confirmation & shell helpers
    // -------------------------------------------------------------------------

    fn ask(&mut self, pending: Pending) {
        self.pending = Some(pending);
        self.focused = Some(HitId::ConfirmNo);
        self.invalidate();
    }

    fn answer(&mut self, proceed: bool) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        self.invalidate();
        if !proceed {
            return;
        }
        match pending {
            Pending::Uninstall(app) => self.perform_uninstall(app),
            Pending::Cleanup { app, choices } => self.perform_cleanup(app, choices),
            Pending::SmartClean { items, mode } => self.perform_smart_clean(items, mode),
            Pending::RecyclePath { path, .. } => self.perform_disk_recycle(path),
            Pending::SystemRepair(items) => self.perform_system_repair(items),
        }
    }

    fn restart_as_admin(&mut self) {
        if self.elevated || self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        match shell::launch_elevated(&exe) {
            Ok(()) => unsafe {
                DestroyWindow(self.window);
            },
            Err(error) => self.show_error(&error),
        }
    }

    fn settings(&self) {
        self.spawn_tool(shell::open_settings);
    }

    fn open_url(&self, url: &'static str) {
        self.spawn_tool(move || shell::open_url(url));
    }

    fn show_error(&mut self, error: &io::Error) {
        self.set_status(copy::ERROR);
        message(self.window, copy::ERROR, &error.to_string());
    }
}

fn mouse_xy(l: isize) -> (i32, i32) {
    let x = (l as u16) as i16 as i32;
    let y = ((l >> 16) as u16) as i16 as i32;
    (x, y)
}

unsafe extern "system" fn window_procedure(window: Handle, msg: u32, w: usize, l: isize) -> isize {
    if msg == DESTROY {
        unsafe { PostQuitMessage(0) };
        return 0;
    }

    if msg == COLOR_EDIT {
        let brush = COLORS.with(|slot| {
            let guard = slot.borrow();
            let c = guard.as_ref()?;
            let target = l as Handle;
            if target == c.search || target == c.dll {
                apply_dc_colors(w as Handle, c.text, c.field);
                Some(c.field_brush)
            } else {
                None
            }
        });
        if let Some(b) = brush {
            return b as isize;
        }
    }

    if msg == ERASE {
        return 1;
    }

    if msg == CLOSE {
        let busy = STATE.with(|s| {
            s.borrow()
                .as_ref()
                .is_some_and(State::has_any_background_work)
        });
        if busy {
            if confirm_dialog(window, copy::CONFIRM_CLOSE_TITLE, copy::CONFIRM_CLOSE_BUSY) {
                STATE.with(|s| {
                    if let Some(st) = s.borrow().as_ref() {
                        if let Some((f, _)) = &st.smart_scan_worker {
                            f.store(true, Ordering::Relaxed);
                        }
                        if let Some((f, _)) = &st.disk_scan_worker {
                            f.store(true, Ordering::Relaxed);
                        }
                        if let Some((f, _)) = &st.folder_scan_worker {
                            f.store(true, Ordering::Relaxed);
                        }
                        if let Some((f, _)) = &st.size_worker {
                            f.store(true, Ordering::Relaxed);
                        }
                        if let Some((_, f, _)) = &st.preview_worker {
                            f.store(true, Ordering::Relaxed);
                        }
                    }
                });
                unsafe { DestroyWindow(window) };
            }
            return 0;
        }
    }

    let handled = STATE.with(|state| {
        let Ok(mut guard) = state.try_borrow_mut() else {
            return None;
        };
        let state = guard.as_mut()?;
        match msg {
            PAINT => state.paint(),
            MIN_MAX if l != 0 => {
                let limits = unsafe { &mut *(l as *mut MinMax) };
                limits.min_track.x = 980 * state.dpi / 96;
                limits.min_track.y = 660 * state.dpi / 96;
            }
            SIZE => {
                // Force `sync_edits` to reposition currently visible Edit controls after resize.
                state.search_rect = Rect::default();
                state.dll_rect = Rect::default();
                state.ensure_frame_timer();
                state.invalidate();
            }
            SETTINGS_CHANGED => state.theme_changed(),
            MOUSEMOVE => {
                let (x, y) = mouse_xy(l);
                state.handle_mouse_move(x, y);
            }
            MOUSELEAVE => state.handle_mouse_leave(),
            LBUTTONDOWN => {
                let (x, y) = mouse_xy(l);
                state.handle_lbutton_down(x, y);
            }
            LBUTTONUP => {
                let (x, y) = mouse_xy(l);
                state.handle_lbutton_up(x, y);
            }
            LBUTTONDBLCLK => {
                let (x, y) = mouse_xy(l);
                state.handle_double_click(x, y);
            }
            CAPTURECHANGED => {
                state.dragging_scroll = None;
                if state.pressed.take().is_some() {
                    state.wake_animation();
                }
            }
            MOUSEWHEEL => {
                let delta = ((w >> 16) as u16) as i16;
                state.handle_wheel(delta);
            }
            SETCURSOR if (l & 0xffff) == 1 => {
                let show_hand = state.hovered.is_some() || state.dragging_scroll.is_some();
                set_cursor_hand(show_hand);
                return Some(1);
            }
            KEYDOWN => state.handle_keydown(w),
            TIMER if w == WORK_TIMER => {
                state.poll_all();
                state.poll_icons();
                state.poll_sizes();
                state.poll_preview();
                state.telemetry_tick = state.telemetry_tick.wrapping_add(1);
                if state.telemetry_tick >= 36 {
                    state.telemetry_tick = 0;
                    state.telemetry = state.telemetry_sampler.sample(&state.drives);
                    if !state.wants_animation() {
                        state.invalidate();
                    }
                }
            }
            COMMAND => match (w as u16, (w >> 16) as u16) {
                (SEARCH_EDIT_ID, EDIT_CHANGED) => {
                    let txt = state.search_edit.read_text();
                    if txt != state.search_query {
                        state.search_query = txt;
                        state.anim.snap_scroll(0.0);
                        state.populate_apps();
                    }
                }
                (id @ (SEARCH_EDIT_ID | DLL_EDIT_ID), EDIT_SETFOCUS) => {
                    state.focused_edit = Some(id);
                    state.wake_animation();
                }
                (id @ (SEARCH_EDIT_ID | DLL_EDIT_ID), EDIT_KILLFOCUS) => {
                    if state.focused_edit == Some(id) {
                        state.focused_edit = None;
                        state.wake_animation();
                    }
                }
                (CMD_DLL_ENTER, _) if state.mode == Mode::SystemRepair => {
                    state.lookup_dll_from_input();
                }
                (CMD_SEARCH_SHORTCUT, _) if state.mode == Mode::Apps && state.review.is_none() => {
                    state.search_edit.focus();
                    state.search_edit.send(0x00b1, 0, -1);
                }
                (CMD_REFRESH_SHORTCUT, _) => state.refresh(),
                (CMD_CANCEL_SHORTCUT, _) => {
                    if state.pending.is_some() {
                        state.answer(false);
                    } else {
                        set_window_focus(state.window);
                    }
                }
                _ => return None,
            },
            _ => return None,
        }
        Some(0)
    });
    handled.unwrap_or_else(|| unsafe { DefWindowProcW(window, msg, w, l) })
}

pub fn run() {
    if let Err(error) = open() {
        message(null_mut(), copy::STARTUP_FAILED, &error.to_string());
    }
}

fn open() -> io::Result<()> {
    let _gdiplus = gdiplus::Session::start();
    enable_dark_mode_app();
    let (window, dpi) = create_window(copy::TITLE, "SuperWindowsMainWindow", window_procedure)?;
    let fonts = Fonts::new(dpi);
    let theme = Theme::system();
    theme.apply_caption(window);

    let search_edit = Control::new(window, "Edit", 0x0080 | TAB, SEARCH_EDIT_ID)?;
    search_edit.send(FONT, fonts.body as usize, 1);
    search_edit.send(0x1501, 1, wide(copy::SEARCH).as_ptr() as isize);
    set_edit_input(search_edit, 0, CMD_CANCEL_SHORTCUT);
    search_edit.show(false);

    let dll_edit = Control::new(window, "Edit", 0x0080 | TAB, DLL_EDIT_ID)?;
    dll_edit.send(FONT, fonts.body as usize, 1);
    dll_edit.send(0x1501, 1, wide(copy::REPAIR_SEARCH_DLL).as_ptr() as isize);
    set_edit_input(dll_edit, CMD_DLL_ENTER, CMD_CANCEL_SHORTCUT);
    dll_edit.show(false);

    COLORS.with(|slot| {
        *slot.borrow_mut() = Some(EditColors {
            search: search_edit.0,
            dll: dll_edit.0,
            text: theme.text,
            field: theme.field,
            field_brush: theme.field_brush,
        });
    });

    let elevated = storage::is_elevated();
    if unsafe { SetTimer(window, WORK_TIMER, 50, null_mut()) } == 0 {
        unsafe { DestroyWindow(window) };
        return Err(io::Error::last_os_error());
    }

    let (tool_error_tx, tool_error_rx) = mpsc::channel();
    let initial_drives = storage::fixed_drives();
    let mut telemetry_sampler = TelemetrySampler::default();
    let initial_telemetry = telemetry_sampler.sample(&initial_drives);

    let state = State {
        window,
        dpi,
        fonts,
        theme,
        surfaces: Surfaces::default(),
        anim: Animator::default(),
        frame: SceneFrame::default(),
        mouse_tracked: false,
        search_edit,
        dll_edit,
        search_visible: false,
        search_rect: Rect::default(),
        dll_visible: false,
        dll_rect: Rect::default(),
        focused_edit: None,
        search_query: String::new(),
        mode: Mode::SmartClean,
        elevated,
        hovered: None,
        pressed: None,
        focused: None,
        dragging_scroll: None,
        fallback_icons: FallbackIcons::new(icon_size(dpi)),
        apps_status: String::new(),
        clean_status: String::new(),
        disk_status: String::new(),
        repair_status: String::new(),
        catalog_worker: None,
        catalog_progress: None,
        smart_scan_worker: None,
        smart_progress: None,
        disk_scan_worker: None,
        disk_progress: None,
        repair_scan_worker: None,
        repair_progress: None,
        folder_scan_worker: None,
        sfc_verify_worker: None,
        action_worker: None,
        tool_error_tx,
        tool_error_rx,
        apps: Vec::new(),
        icons: HashMap::new(),
        icon_worker: None,
        app_sizes: HashMap::new(),
        size_worker: None,
        app_filter: Filter::All,
        sort_by_size: false,
        filtered: Vec::new(),
        app_selected: None,
        app_preview_mode: false,
        preview_app: None,
        preview_items: Vec::new(),
        preview_loading: false,
        preview_worker: None,
        review: None,
        clean_items: Vec::new(),
        clean_checked: HashSet::new(),
        clean_selected_category: None,
        clean_visible: Vec::new(),
        clean_selected_row: None,
        clean_scanned: false,
        clean_mode: DeleteMode::RecycleBin,
        drives: initial_drives,
        selected_drive: 0,
        snapshot: None,
        showing_files: false,
        disk_selected_row: None,
        repair_items: Vec::new(),
        repair_checked: HashSet::new(),
        repair_selected_category: None,
        repair_visible: Vec::new(),
        repair_selected_row: None,
        repair_scanned: false,
        repair_scanned_count: 0,
        telemetry_sampler,
        telemetry: initial_telemetry,
        telemetry_tick: 0,
        pending: None,
    };

    STATE.with(|slot| {
        let mut guard = slot.borrow_mut();
        *guard = Some(state);
        if let Some(st) = guard.as_mut() {
            // Silently populate the Apps catalog & sidebar badge while Smart Clean hero shows.
            st.start_catalog_scan();
            st.ensure_frame_timer();
            st.invalidate();
        }
    });

    event_loop(
        window,
        CMD_SEARCH_SHORTCUT,
        CMD_REFRESH_SHORTCUT,
        CMD_CANCEL_SHORTCUT,
        || {
            STATE.with(|slot| {
                slot.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(State::wants_animation))
                    .unwrap_or(false)
            })
        },
        |waking| {
            STATE.with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut()
                    && let Some(st) = guard.as_mut()
                {
                    st.tick_and_present(waking);
                }
            });
        },
    );

    STATE.with(|slot| {
        if let Some(st) = slot.borrow_mut().take() {
            if let Some((f, _)) = &st.smart_scan_worker {
                f.store(true, Ordering::Relaxed);
            }
            if let Some((f, _)) = &st.disk_scan_worker {
                f.store(true, Ordering::Relaxed);
            }
            if let Some((f, _)) = &st.folder_scan_worker {
                f.store(true, Ordering::Relaxed);
            }
            if let Some((f, _)) = &st.size_worker {
                f.store(true, Ordering::Relaxed);
            }
            if let Some((_, f, _)) = &st.preview_worker {
                f.store(true, Ordering::Relaxed);
            }
        }
    });
    COLORS.with(|slot| *slot.borrow_mut() = None);
    Ok(())
}
