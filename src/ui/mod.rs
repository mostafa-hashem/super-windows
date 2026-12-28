mod gdiplus;
mod glass;
mod native;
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
use crate::cleanup::{
    self, AppSizeReport, AppSizeScanner, Candidate, CleanupResult, Kind, Plan, PreviewItem,
};
use crate::inventory::{self, App, Catalog, Identity, UninstallResult, Uninstaller};
use crate::repair::{
    self, FolderScanResult, RepairCategory, RepairItem, RepairOutcome, RepairScanReport,
    SfcVerifyReport,
};
use crate::strings as copy;
use crate::win::process::{self, BlockingApp};
use crate::win::storage::{self, DriveInfo, SystemTelemetry, TelemetrySampler};
use crate::win::{Handle, icons, shell, wide};

use glass::{Color, InvalidateRect, Motion, Theme, apply_dc_colors};
use native::*;
use view::*;

const WORK_TIMER: usize = 1;
const FRAME_TIMER: usize = 2;
const HOVER_TIMER: usize = 3;
const SEARCH_SHORTCUT: u16 = 115;

struct ControlColors {
    edits: [Handle; 2],
    rail_lists: [Handle; 4],
    surface_lists: [Handle; 4],
    text: Color,
    field: Color,
    rail: Color,
    surface: Color,
    field_brush: Handle,
    rail_brush: Handle,
    surface_brush: Handle,
    hollow_brush: Handle,
}

impl ControlColors {
    fn from_state(controls: &Controls, theme: &Theme) -> Self {
        Self {
            edits: [controls.search.0, controls.repair_dll_input.0],
            rail_lists: [
                controls.apps.0,
                controls.clean_cats.0,
                controls.disk_drives.0,
                controls.repair_cats.0,
            ],
            surface_lists: [
                controls.leftovers.0,
                controls.clean_list.0,
                controls.disk_list.0,
                controls.repair_list.0,
            ],
            text: theme.text,
            field: theme.field,
            rail: theme.rail,
            surface: theme.surface,
            field_brush: theme.field_brush,
            rail_brush: theme.rail_brush,
            surface_brush: theme.surface_brush,
            hollow_brush: hollow_brush(),
        }
    }
}

thread_local! {
    static COLORS: RefCell<Option<ControlColors>> = const { RefCell::new(None) };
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

    fn for_app(&self, app: &App) -> Option<&icons::Icon> {
        match app.uninstaller {
            Uninstaller::Msi(_) => self.installer.as_ref().or(self.application.as_ref()),
            _ => self.application.as_ref(),
        }
    }
}

fn icon_size(dpi: i32) -> u16 {
    (32 * dpi / 96).clamp(16, 256) as u16
}

fn populate_owner_listbox(list: Control, count: usize) {
    let dummy = wide("");
    list.send(0x000b, 0, 0);
    list.send(0x0184, 0, 0);
    for _ in 0..count {
        list.send(0x0180, 0, dummy.as_ptr() as isize);
    }
    list.send(0x000b, 1, 0);
    unsafe { InvalidateRect(list.0, std::ptr::null(), 1) };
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
    controls: Controls,
    fonts: Fonts,
    theme: Theme,
    motion: Motion,
    mode: Mode,
    elevated: bool,
    filter: Filter,
    hovered: Handle,
    previous_hovered: Handle,
    fallback_icons: FallbackIcons,

    // Per-mode status strings
    apps_status: String,
    clean_status: String,
    disk_status: String,
    repair_status: String,

    // Independent background workers (scans never block tab switching)
    catalog_worker: Option<Receiver<Catalog>>,
    smart_scan_worker: Option<(Arc<AtomicBool>, Receiver<Vec<CleanItem>>)>,
    disk_scan_worker: Option<(Arc<AtomicBool>, Receiver<io::Result<AnalyzerSnapshot>>)>,
    repair_scan_worker: Option<Receiver<RepairScanReport>>,
    folder_scan_worker: Option<(Arc<AtomicBool>, Receiver<io::Result<FolderScanResult>>)>,
    sfc_verify_worker: Option<Receiver<io::Result<SfcVerifyReport>>>,
    action_worker: Option<Receiver<ActionWork>>,
    tool_error_tx: Sender<io::Error>,
    tool_error_rx: Receiver<io::Error>,

    // Apps mode state
    apps: Vec<App>,
    icons: HashMap<Identity, icons::Icon>,
    icon_worker: Option<Receiver<(Identity, Option<icons::Icon>)>>,
    app_sizes: HashMap<Identity, AppSizeReport>,
    size_worker: Option<SizeWorker>,
    sort_by_size: bool,
    filtered: Vec<usize>,
    preview_app: Option<Identity>,
    preview_report: Option<AppSizeReport>,
    preview_items: Vec<PreviewItem>,
    preview_loading: bool,
    preview_worker: Option<PreviewWorker>,
    review: Option<Review>,

    // Smart Clean mode state
    clean_items: Vec<CleanItem>,
    clean_checked: HashSet<String>,
    clean_category_rows: Vec<CleanCategoryRow>,
    clean_selected_category: Option<CleanCategory>,
    clean_visible: Vec<usize>,
    clean_scanned: bool,
    clean_mode: DeleteMode,

    // Disk Analyzer mode state
    drives: Vec<DriveInfo>,
    selected_drive: usize,
    snapshot: Option<AnalyzerSnapshot>,
    showing_files: bool,

    // System Repair mode state
    repair_items: Vec<RepairItem>,
    repair_checked: HashSet<String>,
    repair_category_rows: Vec<RepairCategoryRow>,
    repair_selected_category: Option<RepairCategory>,
    repair_visible: Vec<usize>,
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

    fn active_has_rows(&self) -> bool {
        match self.mode {
            Mode::Apps => {
                if let Some(review) = &self.review {
                    !review.candidates.is_empty()
                } else {
                    !self.preview_items.is_empty()
                }
            }
            Mode::SmartClean => !self.clean_visible.is_empty(),
            Mode::DiskAnalyzer => !self.analyzer_rows().is_empty(),
            Mode::SystemRepair => !self.repair_visible.is_empty(),
        }
    }

    fn should_show_hero_cta(&self) -> bool {
        if self.pending.is_some()
            || self.review.is_some()
            || self.is_active_mode_scanning()
            || self.active_has_rows()
        {
            return false;
        }
        match self.mode {
            Mode::Apps => false,
            Mode::SmartClean => !self.clean_scanned,
            Mode::DiskAnalyzer => self.snapshot.is_none(),
            Mode::SystemRepair => !self.repair_scanned,
        }
    }

    fn is_idle_orb_visible(&self) -> bool {
        !self.is_active_mode_scanning() && !self.active_has_rows()
    }

    fn sync_hero_cta(&self) {
        let show = self.should_show_hero_cta();
        if show {
            self.controls.hero_scan.text(match self.mode {
                Mode::DiskAnalyzer => copy::HERO_BTN_MAP,
                _ => copy::HERO_BTN_SCAN,
            });
        }
        self.controls.hero_scan.show(show);
        self.controls
            .hero_scan
            .enable(show && self.action_worker.is_none() && self.pending.is_none());
    }

    fn apply_scan_stage_visibility(&self, scanning: bool) {
        if scanning {
            self.controls.review_label.show(false);
            self.controls.review_help.show(false);
            self.controls.empty_title.show(false);
            self.controls.empty_help.show(false);
            self.controls.hero_scan.show(false);
            self.controls.leftovers.show(false);
            self.controls.clean_list.show(false);
            self.controls.disk_list.show(false);
            self.controls.repair_list.show(false);
        } else {
            self.controls.review_label.show(true);
        }
    }

    fn active_status(&self) -> &str {
        match self.mode {
            Mode::Apps => &self.apps_status,
            Mode::SmartClean => &self.clean_status,
            Mode::DiskAnalyzer => &self.disk_status,
            Mode::SystemRepair => &self.repair_status,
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
            let footer = self.appearance().layout.footer;
            unsafe { InvalidateRect(self.window, &footer, 0) };
        }
    }

    fn set_status(&mut self, text: &str) {
        self.set_mode_status(self.mode, text);
    }

    fn appearance(&self) -> Appearance<'_> {
        let (width, height) = client_size(self.window);
        Appearance {
            theme: &self.theme,
            fonts: &self.fonts,
            layout: Layout::new(width, height, self.dpi),
            mode: self.mode,
            filter: self.filter,
            showing_files: self.showing_files,
            delete_mode: self.clean_mode,
            elevated: self.elevated,
            hovered: self.hovered,
            previous_hovered: self.previous_hovered,
            telemetry: self.telemetry,
            scanning_active_mode: self.is_active_mode_scanning(),
            show_hero_cta: self.should_show_hero_cta(),
            sfc_running: self.mode == Mode::SystemRepair && self.sfc_verify_worker.is_some(),
        }
    }

    fn layout(&self) {
        self.controls.layout(
            self.appearance().layout,
            self.mode,
            self.review.is_some(),
            self.should_show_hero_cta(),
        );
        redraw_all(self.window);
    }

    fn redraw(&self) {
        unsafe { InvalidateRect(self.window, std::ptr::null(), 0) };
    }

    fn set_motion(&mut self) {
        self.motion.work(self.has_any_background_work());
        self.motion.set_scan(self.is_active_mode_scanning());
        let needs_frames = self.theme.motion_enabled
            && !is_minimized(self.window)
            && (self.motion.active()
                || self.is_active_mode_scanning()
                || self.is_idle_orb_visible());
        if needs_frames {
            unsafe { SetTimer(self.window, FRAME_TIMER, 16, null_mut()) };
        } else {
            unsafe { KillTimer(self.window, FRAME_TIMER) };
        }
        self.redraw();
    }

    fn frame(&self) {
        if !self.theme.motion_enabled || is_minimized(self.window) {
            unsafe { KillTimer(self.window, FRAME_TIMER) };
            return;
        }
        let layout = self.appearance().layout;
        let scanning = self.is_active_mode_scanning();
        let idle_orb = self.is_idle_orb_visible();
        let show_cta = self.should_show_hero_cta();
        let mode_switching = self.motion.recent_mode_switch();
        unsafe {
            if mode_switching {
                InvalidateRect(self.window, &layout.header, 0);
                for ctrl in self.controls.mode_tabs {
                    InvalidateRect(ctrl.0, std::ptr::null(), 0);
                }
                InvalidateRect(self.controls.admin.0, std::ptr::null(), 0);
                InvalidateRect(self.controls.settings.0, std::ptr::null(), 0);
                InvalidateRect(self.window, &layout.hero, 0);
                InvalidateRect(self.window, &layout.review, 0);
            }
            if self.motion.recent_reveal() || mode_switching {
                InvalidateRect(self.window, &layout.hero, 0);
                for control in [
                    self.controls.app_name,
                    self.controls.details,
                    self.controls.uninstall,
                    self.controls.confirm,
                    self.controls.cancel,
                    self.controls.clean_run,
                    self.controls.clean_mode,
                    self.controls.clean_safe,
                    self.controls.clean_tool,
                    self.controls.disk_up,
                    self.controls.disk_open,
                    self.controls.disk_folders,
                    self.controls.disk_files,
                    self.controls.disk_explore,
                    self.controls.disk_recycle,
                    self.controls.repair_run,
                    self.controls.repair_missing,
                    self.controls.repair_exe,
                    self.controls.repair_folder,
                ] {
                    InvalidateRect(control.0, std::ptr::null(), 0);
                }
            }
            if scanning || idle_orb {
                let hero_orb = glass::Rect::new(
                    layout.hero.left + layout.s(12),
                    layout.hero.top + layout.s(12),
                    layout.s(68),
                    layout.s(68),
                );
                InvalidateRect(self.window, &hero_orb, 0);
                InvalidateRect(self.window, &layout.review, 0);
                if show_cta {
                    InvalidateRect(self.controls.hero_scan.0, std::ptr::null(), 0);
                }
            }
            if self.has_any_background_work() {
                InvalidateRect(self.window, &layout.footer, 0);
            }
            if self.motion.recent_hover() {
                self.controls
                    .invalidate_buttons(self.previous_hovered, self.hovered);
            }
            if !self.motion.active() && !scanning && !idle_orb {
                KillTimer(self.window, FRAME_TIMER);
            }
        }
    }

    fn hover(&mut self) {
        let hovered = self.controls.known_button(hovered_window());
        if hovered != self.hovered {
            self.controls
                .invalidate_buttons(self.previous_hovered, self.hovered);
            self.previous_hovered = self.hovered;
            self.hovered = hovered;
            self.controls
                .invalidate_buttons(self.previous_hovered, self.hovered);
            self.motion.hover();
            if self.theme.motion_enabled {
                unsafe { SetTimer(self.window, FRAME_TIMER, 16, null_mut()) };
            }
        }
    }

    fn theme_changed(&mut self) {
        let new_theme = Theme::system();
        // Update COLORS before dropping the previous Theme so brushes remain valid throughout.
        COLORS.with(|slot| {
            *slot.borrow_mut() = Some(ControlColors::from_state(&self.controls, &new_theme));
        });
        self.theme = new_theme;
        self.theme.apply_caption(self.window);
        self.controls.apply_theme(&self.theme);
        self.set_motion();
        self.layout();
    }

    fn draw_item(&self, item: &DrawItem) {
        let style = self.appearance();
        let id = item.id as u16;
        match id {
            APPS_ID => {
                let app = self
                    .filtered
                    .get(item.index as usize)
                    .and_then(|row| self.apps.get(*row));
                let icon = app.and_then(|app| {
                    self.icons
                        .get(&app.id)
                        .or_else(|| self.fallback_icons.for_app(app))
                });
                let size = app
                    .and_then(|app| self.app_sizes.get(&app.id))
                    .map(|report| (report.total_bytes, report.is_estimate));
                style.draw_app(item, app, icon, size, self.size_worker.is_some());
            }
            LEFTOVERS_ID => {
                let idx = item.index as usize;
                if let Some(review) = &self.review {
                    if let Some(candidate) = review.candidates.get(idx) {
                        let bytes =
                            (candidate.kind() != Kind::RegistrySettings).then(|| candidate.bytes());
                        style.draw_leftover_item(
                            item,
                            candidate.kind(),
                            &candidate.location(),
                            bytes,
                            true,
                            review.checked.contains(&idx),
                        );
                    }
                } else if let Some(preview) = self.preview_items.get(idx) {
                    let bytes = (preview.kind != Kind::RegistrySettings).then_some(preview.bytes);
                    style.draw_leftover_item(
                        item,
                        preview.kind,
                        &preview.location,
                        bytes,
                        false,
                        false,
                    );
                }
            }
            CLEAN_CATS_ID => {
                let row = self.clean_category_rows.get(item.index as usize);
                style.draw_category(item, row);
            }
            CLEAN_LIST_ID => {
                let entry = self
                    .clean_visible
                    .get(item.index as usize)
                    .and_then(|idx| self.clean_items.get(*idx));
                let checked = entry.is_some_and(|e| self.clean_checked.contains(&e.id));
                style.draw_clean_item(item, entry, checked);
            }
            DISK_DRIVES_ID => {
                let drive = self.drives.get(item.index as usize);
                style.draw_drive(item, drive);
            }
            DISK_LIST_ID => {
                let entry = self.analyzer_rows().get(item.index as usize);
                style.draw_disk_entry(item, entry);
            }
            REPAIR_CATS_ID => {
                let row = self.repair_category_rows.get(item.index as usize);
                style.draw_repair_category(item, row);
            }
            REPAIR_LIST_ID => {
                let entry = self
                    .repair_visible
                    .get(item.index as usize)
                    .and_then(|idx| self.repair_items.get(*idx));
                let checked = entry.is_some_and(|e| self.repair_checked.contains(&e.id));
                style.draw_repair_item(item, entry, checked);
            }
            _ if Controls::is_owner_drawn_button(id) => {
                style.draw_button(item, &self.motion);
            }
            _ => style.draw_label(item, &self.motion),
        }
    }

    fn switch_mode(&mut self, new_mode: Mode) {
        if self.mode == new_mode
            || self.action_worker.is_some()
            || self.review.is_some()
            || self.pending.is_some()
        {
            return;
        }
        let old_index = self.mode.index();
        self.mode = new_mode;
        self.motion.switch_mode(old_index, new_mode.index());
        self.motion.reveal();
        self.controls.show_mode(new_mode);
        for ctrl in self.controls.mode_tabs {
            unsafe { InvalidateRect(ctrl.0, std::ptr::null(), 0) };
        }
        match new_mode {
            Mode::Apps => {
                self.controls.rail_label.text(copy::INSTALLED);
                self.populate_apps();
                self.render_panel();
            }
            Mode::SmartClean => {
                self.controls.rail_label.text(copy::CLEAN_CATEGORIES);
                self.populate_clean_categories();
                self.render_clean_panel();
                if !self.clean_scanned && self.smart_scan_worker.is_none() {
                    self.start_smart_scan();
                }
            }
            Mode::DiskAnalyzer => {
                self.controls.rail_label.text(copy::DRIVES_LABEL);
                self.refresh_drives();
                self.render_analyzer_panel();
            }
            Mode::SystemRepair => {
                self.controls.rail_label.text(copy::REPAIR_CATEGORIES);
                self.populate_repair_categories();
                self.render_repair_panel();
                if !self.repair_scanned && self.repair_scan_worker.is_none() {
                    self.start_repair_scan();
                }
            }
        }
        self.details();
        self.actions();
        self.set_motion();
        self.layout();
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
                self.actions();
                self.set_motion();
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
        let (sender, receiver) = mpsc::channel();
        match thread::Builder::new()
            .name("catalog-scan".into())
            .spawn(move || {
                drop(sender.send(inventory::catalog()));
            }) {
            Ok(_) => {
                self.catalog_worker = Some(receiver);
                self.set_mode_status(Mode::Apps, copy::LOADING);
                if self.mode == Mode::Apps {
                    self.render_panel();
                }
                self.actions();
                self.set_motion();
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn poll_all(&mut self) {
        // 1. Catalog worker
        if let Some(rx) = &self.catalog_worker {
            match rx.try_recv() {
                Ok(catalog) => {
                    self.catalog_worker = None;
                    self.show_catalog(catalog);
                    self.set_motion();
                    self.actions();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.catalog_worker = None;
                    self.set_mode_status(Mode::Apps, copy::WORKER_STOPPED);
                    if self.mode == Mode::Apps {
                        self.render_panel();
                    }
                    self.set_motion();
                    self.actions();
                }
            }
        }

        // 2. Smart Clean scan worker
        if let Some((_, rx)) = &self.smart_scan_worker {
            match rx.try_recv() {
                Ok(items) => {
                    self.smart_scan_worker = None;
                    self.smart_scanned(items);
                    self.set_motion();
                    self.actions();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.smart_scan_worker = None;
                    self.set_mode_status(Mode::SmartClean, copy::WORKER_STOPPED);
                    self.render_clean_panel();
                    self.set_motion();
                    self.actions();
                }
            }
        }

        // 3. Disk Analyzer scan worker
        if let Some((_, rx)) = &self.disk_scan_worker {
            match rx.try_recv() {
                Ok(result) => {
                    self.disk_scan_worker = None;
                    self.disk_scanned(result);
                    self.set_motion();
                    self.actions();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.disk_scan_worker = None;
                    self.set_mode_status(Mode::DiskAnalyzer, copy::WORKER_STOPPED);
                    self.render_analyzer_panel();
                    self.set_motion();
                    self.actions();
                }
            }
        }

        // 3b. System Repair scan worker
        if let Some(rx) = &self.repair_scan_worker {
            match rx.try_recv() {
                Ok(report) => {
                    self.repair_scan_worker = None;
                    self.repair_scanned(report);
                    self.set_motion();
                    self.actions();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.repair_scan_worker = None;
                    self.set_mode_status(Mode::SystemRepair, copy::WORKER_STOPPED);
                    self.render_repair_panel();
                    self.set_motion();
                    self.actions();
                }
            }
        }

        // 3c. Folder DLL scan worker
        if let Some((_, rx)) = &self.folder_scan_worker {
            match rx.try_recv() {
                Ok(result) => {
                    self.folder_scan_worker = None;
                    self.folder_dll_scanned(result);
                    self.set_motion();
                    self.actions();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.folder_scan_worker = None;
                    self.set_mode_status(Mode::SystemRepair, copy::WORKER_STOPPED);
                    self.render_repair_panel();
                    self.set_motion();
                    self.actions();
                }
            }
        }

        // 3d. Official Windows SFC integrity check worker
        if let Some(rx) = &self.sfc_verify_worker {
            match rx.try_recv() {
                Ok(result) => {
                    self.sfc_verify_worker = None;
                    self.sfc_verified(result);
                    self.set_motion();
                    self.actions();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.sfc_verify_worker = None;
                    self.set_mode_status(Mode::SystemRepair, copy::WORKER_STOPPED);
                    self.render_repair_panel();
                    self.set_motion();
                    self.actions();
                }
            }
        }

        // 4. Blocking action worker (uninstall / cleanup / recycle / repair)
        if let Some(rx) = &self.action_worker {
            match rx.try_recv() {
                Ok(msg) => {
                    self.action_worker = None;
                    self.set_motion();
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
                    self.actions();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.action_worker = None;
                    self.set_status(copy::WORKER_STOPPED);
                    self.set_motion();
                    self.actions();
                }
            }
        }

        // 5. Non-blocking shell tool errors
        while let Ok(err) = self.tool_error_rx.try_recv() {
            self.show_error(&err);
        }
    }

    // -------------------------------------------------------------------------
    // Apps mode
    // -------------------------------------------------------------------------

    fn request_preview(&mut self) {
        if self.mode != Mode::Apps || self.review.is_some() {
            return;
        }
        let Some(app) = self.selected().cloned() else {
            if self.preview_app.is_some()
                || self.preview_report.is_some()
                || !self.preview_items.is_empty()
                || self.preview_loading
            {
                if let Some((_, flag, _)) = self.preview_worker.take() {
                    flag.store(true, Ordering::Relaxed);
                }
                self.preview_app = None;
                self.preview_report = None;
                self.preview_items.clear();
                self.preview_loading = false;
                self.details();
                self.render_panel();
            }
            return;
        };
        if self.preview_app.as_ref() == Some(&app.id) {
            return;
        }
        if let Some((_, flag, _)) = self.preview_worker.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.preview_app = Some(app.id.clone());
        if let Some(report) = self.app_sizes.get(&app.id).cloned() {
            self.preview_items = report.items.clone();
            self.preview_report = Some(report);
            self.preview_loading = false;
            self.details();
            self.render_panel();
            return;
        }
        self.preview_report = None;
        self.preview_items.clear();
        self.preview_loading = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let (sender, receiver) = mpsc::channel();
        let id = app.id.clone();
        if thread::Builder::new()
            .name("app-preview".into())
            .spawn(move || {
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
        self.details();
        self.render_panel();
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
                    let known = self.apps.iter().any(|app| app.id == id);
                    if known {
                        self.app_sizes.insert(id.clone(), report.clone());
                    }
                    if self.mode == Mode::Apps
                        && self.review.is_none()
                        && self.preview_app.as_ref() == Some(&id)
                    {
                        self.preview_items = report.items.clone();
                        self.preview_report = Some(report);
                        self.details();
                        self.render_panel();
                        self.actions();
                    }
                    if known && self.mode == Mode::Apps {
                        if self.sort_by_size {
                            self.resort_filtered_in_place();
                        } else {
                            unsafe { InvalidateRect(self.controls.apps.0, std::ptr::null(), 0) };
                        }
                    }
                } else if self.mode == Mode::Apps
                    && self.review.is_none()
                    && self.preview_app.as_ref() == Some(&id)
                {
                    self.details();
                    self.render_panel();
                    self.actions();
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.preview_worker = None;
                self.preview_loading = false;
                if self.mode == Mode::Apps && self.review.is_none() {
                    self.details();
                    self.render_panel();
                    self.actions();
                }
            }
        }
    }

    fn show_catalog(&mut self, catalog: Catalog) {
        if let Some((flag, _)) = self.size_worker.take() {
            flag.store(true, Ordering::Relaxed);
        }
        if catalog.classic_error.is_none() {
            self.apps.retain(|app| !app.classic());
        }
        if catalog.package_error.is_none() {
            self.apps.retain(App::classic);
        }
        self.apps
            .extend(catalog.apps.into_iter().filter(|app| app.visible));
        self.apps.sort_by_cached_key(|app| app.name.to_lowercase());
        self.icons
            .retain(|id, _| self.apps.iter().any(|app| &app.id == id));
        self.app_sizes
            .retain(|id, _| self.apps.iter().any(|app| &app.id == id));
        self.resolve_icons();
        self.resolve_sizes();
        if self.mode == Mode::Apps {
            self.populate_apps();
        }
        self.set_mode_status(
            Mode::Apps,
            if catalog.classic_error.is_none() && catalog.package_error.is_none() {
                ""
            } else {
                copy::INVENTORY_PARTIAL
            },
        );
        if self.mode == Mode::Apps {
            self.render_panel();
        }
    }

    fn resolve_sizes(&mut self) {
        if let Some((flag, _)) = self.size_worker.take() {
            flag.store(true, Ordering::Relaxed);
        }
        let pending: Vec<App> = self
            .apps
            .iter()
            .filter(|app| !self.app_sizes.contains_key(&app.id))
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
                let Ok(scanner) = AppSizeScanner::new(&all_apps) else {
                    return;
                };
                for app in pending {
                    if worker_cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let report = scanner.measure(&app, &worker_cancel);
                    if worker_cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    if sender.send((app.id, report)).is_err() {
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
        let mut preview_changed = false;
        let mut disconnected = false;
        for _ in 0..24 {
            match receiver.try_recv() {
                Ok((id, report)) => {
                    if !self.apps.iter().any(|app| app.id == id) {
                        continue;
                    }
                    if self.preview_app.as_ref() == Some(&id) && self.review.is_none() {
                        if let Some((_, flag, _)) = self.preview_worker.take() {
                            flag.store(true, Ordering::Relaxed);
                        }
                        self.preview_loading = false;
                        self.preview_items = report.items.clone();
                        self.preview_report = Some(report.clone());
                        preview_changed = true;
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
                self.resort_filtered_in_place();
            } else {
                unsafe { InvalidateRect(self.controls.apps.0, std::ptr::null(), 0) };
            }
            if preview_changed || disconnected {
                self.details();
            }
            if preview_changed {
                self.render_panel();
                self.actions();
            }
        }
    }

    fn resort_filtered_in_place(&mut self) {
        let previous = self.filtered.clone();
        let selected_id = self.selected().map(|app| app.id.clone());
        let top_index = self.controls.apps.send(0x018e, 0, 0).max(0) as usize;
        self.sort_filtered();
        if self.filtered != previous {
            let list = self.controls.apps;
            list.send(0x000b, 0, 0);
            list.send(0x0184, 0, 0);
            let mut restored = None;
            for (row, &index) in self.filtered.iter().enumerate() {
                let app = &self.apps[index];
                let name = wide(&app.name);
                list.send(0x0180, 0, name.as_ptr() as isize);
                if selected_id.as_ref() == Some(&app.id) {
                    restored = Some(row);
                }
            }
            if let Some(row) = restored {
                list.send(0x0186, row, 0);
            }
            let max_top = self.filtered.len().saturating_sub(1);
            list.send(0x0197, top_index.min(max_top), 0);
            list.send(0x000b, 1, 0);
        }
        unsafe { InvalidateRect(self.controls.apps.0, std::ptr::null(), 0) };
    }

    fn sort_filtered(&mut self) {
        if self.sort_by_size {
            self.filtered.sort_by(|&a, &b| {
                let app_a = &self.apps[a];
                let app_b = &self.apps[b];
                let size_a = self.app_sizes.get(&app_a.id).map_or(0, |r| r.total_bytes);
                let size_b = self.app_sizes.get(&app_b.id).map_or(0, |r| r.total_bytes);
                size_b
                    .cmp(&size_a)
                    .then_with(|| app_a.name.to_lowercase().cmp(&app_b.name.to_lowercase()))
            });
        } else {
            self.filtered
                .sort_by_cached_key(|&idx| self.apps[idx].name.to_lowercase());
        }
    }

    fn toggle_sort(&mut self) {
        if self.mode != Mode::Apps
            || self.review.is_some()
            || self.pending.is_some()
            || self.action_worker.is_some()
        {
            return;
        }
        self.sort_by_size = !self.sort_by_size;
        self.controls.sort_apps.text(if self.sort_by_size {
            copy::SORT_SIZE
        } else {
            copy::SORT_NAME
        });
        unsafe { InvalidateRect(self.controls.sort_apps.0, std::ptr::null(), 0) };
        self.populate_apps();
        self.actions();
    }

    fn resolve_icons(&mut self) {
        self.icon_worker = None;
        let apps = self.apps.clone();
        let size = icon_size(self.dpi);
        let (sender, receiver) = mpsc::sync_channel(48);
        if thread::Builder::new()
            .name("app-icons".into())
            .spawn(move || {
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
                    let image = resolver.load_local_match(&app);
                    if sender.send((app.id, image)).is_err() {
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
                    if let Some(image) = image.filter(|_| self.apps.iter().any(|app| app.id == id))
                    {
                        self.icons.insert(id, image);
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
            unsafe { InvalidateRect(self.controls.apps.0, std::ptr::null(), 0) };
        }
    }

    fn selected(&self) -> Option<&App> {
        let row = listbox_selected(self.controls.apps)?;
        self.apps.get(*self.filtered.get(row)?)
    }

    fn populate_apps(&mut self) {
        let query = self.controls.search.read_text().trim().to_lowercase();
        let selected_id = self.selected().map(|app| app.id.clone());
        let list = self.controls.apps;
        self.filtered.clear();
        for (index, app) in self.apps.iter().enumerate() {
            if self.filter.includes(app)
                && (app.name.to_lowercase().contains(&query)
                    || app.publisher.to_lowercase().contains(&query))
            {
                self.filtered.push(index);
            }
        }
        self.sort_filtered();
        list.send(0x000b, 0, 0);
        list.send(0x0184, 0, 0);
        let mut restored = None;
        for (row, &index) in self.filtered.iter().enumerate() {
            let app = &self.apps[index];
            let name = wide(&app.name);
            if list.send(0x0180, 0, name.as_ptr() as isize) >= 0
                && selected_id.as_ref() == Some(&app.id)
            {
                restored = Some(row);
            }
        }
        if let Some(row) = restored {
            list.send(0x0186, row, 0);
        }
        list.send(0x000b, 1, 0);
        if self.mode != Mode::Apps {
            return;
        }
        let empty = self.filtered.is_empty();
        list.show(!empty);
        self.controls.search_empty.show(empty);
        self.controls.clear.show(!query.is_empty());
        unsafe { InvalidateRect(list.0, std::ptr::null(), 1) };
        self.controls
            .count
            .text(&copy::apps_count(self.filtered.len(), self.apps.len()));
        self.details();
        self.request_preview();
        self.redraw();
    }

    fn filter(&mut self, new_filter: Filter) {
        if self.mode != Mode::Apps
            || self.filter == new_filter
            || self.catalog_worker.is_some()
            || self.action_worker.is_some()
            || self.review.is_some()
            || self.pending.is_some()
        {
            return;
        }
        self.filter = new_filter;
        self.populate_apps();
        for control in self.controls.filters {
            unsafe { InvalidateRect(control.0, std::ptr::null(), 0) };
        }
        self.actions();
    }

    fn render_panel(&mut self) {
        if self.mode != Mode::Apps {
            return;
        }
        if let Some(review) = &self.review {
            let count = review.candidates.len();
            self.apply_scan_stage_visibility(false);
            self.controls.review_label.text(copy::REVIEW);
            self.controls.clean.show(true);
            self.controls.done.show(true);
            populate_owner_listbox(self.controls.leftovers, count);
            let has_rows = count > 0;
            self.controls.leftovers.show(has_rows);
            self.controls.review_help.show(has_rows);
            self.controls.empty_title.show(!has_rows);
            self.controls.empty_help.show(!has_rows);
            self.controls.empty_title.text(copy::REVIEW_EMPTY_TITLE);
            self.controls.empty_help.text(copy::NO_LEFTOVERS);
            self.sync_hero_cta();
            self.update_cleanup_selection();
            self.layout();
            return;
        }
        if self.catalog_worker.is_some() {
            self.controls.clean.show(false);
            self.controls.done.show(false);
            self.apply_scan_stage_visibility(true);
            self.redraw();
            return;
        }
        let count = self.preview_items.len();
        self.apply_scan_stage_visibility(false);
        self.controls.review_label.text(copy::PREVIEW_TITLE);
        self.controls.clean.show(false);
        self.controls.done.show(false);
        populate_owner_listbox(self.controls.leftovers, count);
        let has_rows = count > 0;
        self.controls.leftovers.show(has_rows);
        self.controls.review_help.show(has_rows);
        self.controls.empty_title.show(!has_rows);
        self.controls.empty_help.show(!has_rows);
        if has_rows {
            self.controls.review_help.text(copy::PREVIEW_HELP);
        } else {
            let (title, help) = if self.preview_loading {
                (copy::PREVIEW_LOADING_TITLE, copy::PREVIEW_LOADING_HELP)
            } else if let Some(app) = self.selected() {
                if !app.classic() {
                    (copy::PREVIEW_STORE_TITLE, copy::PREVIEW_STORE_HELP)
                } else {
                    (copy::PREVIEW_NONE_TITLE, copy::PREVIEW_NONE_HELP)
                }
            } else {
                (copy::REVIEW_WAIT_TITLE, copy::REVIEW_WAIT_HELP)
            };
            self.controls.empty_title.text(title);
            self.controls.empty_help.text(help);
        }
        self.sync_hero_cta();
        self.layout();
    }

    fn toggle_leftover(&mut self, index: Option<usize>) {
        let Some(review) = &mut self.review else {
            return;
        };
        let Some(idx) = index.or_else(|| listbox_selected(self.controls.leftovers)) else {
            return;
        };
        if idx >= review.candidates.len() {
            return;
        }
        if !review.checked.remove(&idx) {
            review.checked.insert(idx);
        }
        unsafe { InvalidateRect(self.controls.leftovers.0, std::ptr::null(), 0) };
        self.update_cleanup_selection();
    }

    fn update_cleanup_selection(&self) {
        let Some(review) = &self.review else { return };
        let checked = review.checked.len();
        if checked == 0 {
            self.controls.review_help.text(copy::REMAINING);
            self.controls.clean.text(copy::CLEAN);
        } else {
            self.controls
                .review_help
                .text(&copy::selected_count(checked, review.candidates.len()));
            self.controls.clean.text(&copy::cleanup_button(checked));
        }
        self.actions();
    }

    fn uninstall(&mut self) {
        if self.review.is_some()
            || self.catalog_worker.is_some()
            || self.action_worker.is_some()
            || self.pending.is_some()
        {
            return;
        }
        let Some(app) = self.selected().cloned() else {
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
                    self.apps.retain(|row| row.id != app.id);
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
                self.render_panel();
                self.details();
                self.actions();
                if self
                    .review
                    .as_ref()
                    .is_some_and(|review| !review.candidates.is_empty())
                {
                    self.controls.leftovers.focus();
                } else {
                    self.controls.done.focus();
                }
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
            .filter_map(|index| review.candidates.get(index).cloned())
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
            Ok(result) => result,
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
                .retain(|candidate| !result.removed.contains(candidate.location().as_ref()));
            review.checked.clear();
            self.render_panel();
        }
        if !result.failures.is_empty() {
            let details: Vec<_> = result
                .failures
                .iter()
                .take(5)
                .map(|(path, error)| format!("{path}\n{error}"))
                .collect();
            message(
                self.window,
                copy::ERROR,
                &format!("{status}\n\n{}", details.join("\n\n")),
            );
        }
        if !result.backups.is_empty() {
            let paths: Vec<_> = result
                .backups
                .iter()
                .map(|path| path.to_string_lossy())
                .collect();
            message(self.window, copy::BACKUPS, &paths.join("\n"));
        }
    }

    fn finish_review(&mut self) {
        if self.action_worker.is_none() {
            self.review = None;
            self.preview_app = None;
            self.preview_report = None;
            self.preview_items.clear();
            self.controls.clean.text(copy::CLEAN);
            self.render_panel();
            self.details();
            self.request_preview();
            self.actions();
            self.controls.search.focus();
        }
    }

    // -------------------------------------------------------------------------
    // Smart Clean mode
    // -------------------------------------------------------------------------

    fn toggle_or_start_smart_scan(&mut self) {
        if let Some((flag, _)) = self.smart_scan_worker.take() {
            flag.store(true, Ordering::Relaxed);
            self.set_mode_status(Mode::SmartClean, copy::SCAN_CANCELED);
            self.render_clean_panel();
            self.set_motion();
            self.actions();
            return;
        }
        self.start_smart_scan();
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
        let (tx, rx) = mpsc::channel();
        match thread::Builder::new()
            .name("smart-scan".into())
            .spawn(move || {
                let items = cleaner::scan_all(&worker_cancel);
                if !worker_cancel.load(Ordering::Relaxed) {
                    drop(tx.send(items));
                }
            }) {
            Ok(_) => {
                self.smart_scan_worker = Some((cancel, rx));
                self.set_mode_status(Mode::SmartClean, copy::SCANNING_PC);
                self.render_clean_panel();
                self.set_motion();
                self.actions();
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn smart_scanned(&mut self, items: Vec<CleanItem>) {
        let total_bytes: u64 = items.iter().map(|item| item.bytes).sum();
        let count = items.len();
        self.clean_items = items;
        self.clean_checked
            .retain(|id| self.clean_items.iter().any(|item| &item.id == id));
        self.clean_scanned = true;
        self.populate_clean_categories();
        self.render_clean_panel();
        self.details();
        self.set_mode_status(
            Mode::SmartClean,
            &format!(
                "Scan complete: {count} item(s), {} reclaimable",
                copy::format_bytes(total_bytes)
            ),
        );
    }

    fn populate_clean_categories(&mut self) {
        self.clean_category_rows.clear();
        let total_bytes: u64 = self.clean_items.iter().map(|item| item.bytes).sum();
        self.clean_category_rows.push(CleanCategoryRow {
            category: None,
            bytes: total_bytes,
            count: self.clean_items.len(),
        });
        for category in CleanCategory::ALL {
            let mut bytes = 0_u64;
            let mut count = 0_usize;
            for item in &self.clean_items {
                if item.category == category {
                    bytes = bytes.saturating_add(item.bytes);
                    count += 1;
                }
            }
            self.clean_category_rows.push(CleanCategoryRow {
                category: Some(category),
                bytes,
                count,
            });
        }
        populate_owner_listbox(self.controls.clean_cats, self.clean_category_rows.len());
        let select_idx = self
            .clean_selected_category
            .and_then(|cat| {
                self.clean_category_rows
                    .iter()
                    .position(|r| r.category == Some(cat))
            })
            .unwrap_or(0);
        self.controls.clean_cats.send(0x0186, select_idx, 0);
        self.controls
            .count
            .text(&format!("{}", self.clean_items.len()));
    }

    fn clean_category_changed(&mut self) {
        let Some(idx) = listbox_selected(self.controls.clean_cats) else {
            return;
        };
        if let Some(cat_row) = self.clean_category_rows.get(idx) {
            self.clean_selected_category = cat_row.category;
            self.render_clean_panel();
            self.details();
            self.actions();
        }
    }

    fn render_clean_panel(&mut self) {
        if self.mode != Mode::SmartClean {
            return;
        }
        if self.smart_scan_worker.is_some() {
            self.apply_scan_stage_visibility(true);
            self.update_clean_buttons();
            self.redraw();
            return;
        }
        self.apply_scan_stage_visibility(false);
        self.clean_visible.clear();
        for (idx, item) in self.clean_items.iter().enumerate() {
            if self
                .clean_selected_category
                .is_none_or(|cat| item.category == cat)
            {
                self.clean_visible.push(idx);
            }
        }
        populate_owner_listbox(self.controls.clean_list, self.clean_visible.len());

        let has_rows = !self.clean_visible.is_empty();
        self.controls.clean_list.show(has_rows);
        self.controls.review_help.show(has_rows);
        self.controls.empty_title.show(!has_rows);
        self.controls.empty_help.show(!has_rows);
        self.controls.review_label.text(copy::CLEAN_ITEMS_TITLE);
        self.controls.review_help.text(copy::CLEAN_ITEMS_HELP);
        if !self.clean_scanned {
            self.controls.empty_title.text(copy::CLEAN_EMPTY_TITLE);
            self.controls.empty_help.text(copy::CLEAN_EMPTY_HELP);
        } else if !has_rows {
            self.controls.empty_title.text(copy::CLEAN_NONE_TITLE);
            self.controls.empty_help.text(copy::CLEAN_NONE_HELP);
        }
        self.sync_hero_cta();
        self.update_clean_buttons();
        self.layout();
    }

    fn toggle_clean_item(&mut self, index: Option<usize>) {
        if self.smart_scan_worker.is_some()
            || self.action_worker.is_some()
            || self.pending.is_some()
        {
            return;
        }
        let Some(row) = index.or_else(|| listbox_selected(self.controls.clean_list)) else {
            return;
        };
        let Some(&item_idx) = self.clean_visible.get(row) else {
            return;
        };
        let id = self.clean_items[item_idx].id.clone();
        if !self.clean_checked.remove(&id) {
            self.clean_checked.insert(id);
        }
        unsafe { InvalidateRect(self.controls.clean_list.0, std::ptr::null(), 0) };
        self.update_clean_buttons();
        self.details();
        self.actions();
    }

    fn update_clean_buttons(&self) {
        let count = self.clean_checked.len();
        self.controls
            .clean_run
            .text(&copy::smart_clean_button(count));
        self.controls
            .clean_mode
            .text(copy::delete_mode_label(self.clean_mode));
        self.controls
            .clean_scan
            .text(if self.smart_scan_worker.is_some() {
                copy::CANCEL_SCAN
            } else {
                copy::SCAN_PC
            });
    }

    fn toggle_clean_mode(&mut self) {
        if self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        self.clean_mode = match self.clean_mode {
            DeleteMode::RecycleBin => DeleteMode::Permanent,
            DeleteMode::Permanent => DeleteMode::RecycleBin,
        };
        self.update_clean_buttons();
        self.details();
        unsafe { InvalidateRect(self.controls.clean_mode.0, std::ptr::null(), 0) };
    }

    fn select_safe_clean_items(&mut self) {
        if self.smart_scan_worker.is_some()
            || self.action_worker.is_some()
            || self.pending.is_some()
        {
            return;
        }
        for &item_idx in &self.clean_visible {
            let item = &self.clean_items[item_idx];
            if item.safety == cleaner::SafetyLevel::Safe {
                self.clean_checked.insert(item.id.clone());
            }
        }
        unsafe { InvalidateRect(self.controls.clean_list.0, std::ptr::null(), 0) };
        self.update_clean_buttons();
        self.details();
        self.actions();
    }

    fn clear_clean_selection(&mut self) {
        if self.smart_scan_worker.is_some()
            || self.action_worker.is_some()
            || self.pending.is_some()
        {
            return;
        }
        self.clean_checked.clear();
        unsafe { InvalidateRect(self.controls.clean_list.0, std::ptr::null(), 0) };
        self.update_clean_buttons();
        self.details();
        self.actions();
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
            .filter(|item| self.clean_checked.contains(&item.id))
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
            .retain(|item| !outcome.removed_ids.contains(&item.id));
        self.clean_checked
            .retain(|id| !outcome.removed_ids.contains(id));
        self.populate_clean_categories();
        self.render_clean_panel();
        self.details();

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
            let mut body = summary.clone();
            if outcome.needs_admin {
                body.push_str("\n\n");
                body.push_str(copy::ADMIN_NEEDED_HINT);
            }
            if !outcome.failures.is_empty() {
                let details: Vec<_> = outcome
                    .failures
                    .iter()
                    .take(6)
                    .map(|(path, err)| format!("{path}\n{err}"))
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
        let Some(row) = listbox_selected(self.controls.clean_list) else {
            return;
        };
        let Some(&item_idx) = self.clean_visible.get(row) else {
            return;
        };
        let Some(path) = self.clean_items[item_idx]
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
        populate_owner_listbox(self.controls.disk_drives, self.drives.len());
        if !self.drives.is_empty() {
            self.controls
                .disk_drives
                .send(0x0186, self.selected_drive, 0);
        }
        self.controls.count.text(&format!("{}", self.drives.len()));
    }

    fn toggle_or_start_disk_scan(&mut self) {
        if let Some((flag, _)) = self.disk_scan_worker.take() {
            flag.store(true, Ordering::Relaxed);
            self.set_mode_status(Mode::DiskAnalyzer, copy::SCAN_CANCELED);
            self.render_analyzer_panel();
            self.set_motion();
            self.actions();
            return;
        }
        self.start_disk_scan_selected();
    }

    fn start_disk_scan_selected(&mut self) {
        let Some(drive) = self.drives.get(self.selected_drive) else {
            return;
        };
        let root = drive.root.clone();
        self.start_disk_scan(root);
    }

    fn start_disk_scan(&mut self, root: PathBuf) {
        if self.disk_scan_worker.is_some() || self.action_worker.is_some() || self.pending.is_some()
        {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let (tx, rx) = mpsc::channel();
        match thread::Builder::new()
            .name("disk-scan".into())
            .spawn(move || {
                let res = analyzer::scan_path(&root, &worker_cancel);
                if !worker_cancel.load(Ordering::Relaxed) {
                    drop(tx.send(res));
                }
            }) {
            Ok(_) => {
                self.disk_scan_worker = Some((cancel, rx));
                self.set_mode_status(Mode::DiskAnalyzer, copy::SCANNING_DISK);
                self.render_analyzer_panel();
                self.set_motion();
                self.actions();
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn disk_scanned(&mut self, result: io::Result<AnalyzerSnapshot>) {
        match result {
            Ok(snapshot) => {
                let status = format!(
                    "Analyzed {}: {}",
                    snapshot.root.display(),
                    copy::format_bytes(snapshot.total_bytes)
                );
                self.snapshot = Some(snapshot);
                self.render_analyzer_panel();
                self.details();
                self.set_mode_status(Mode::DiskAnalyzer, &status);
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn analyzer_rows(&self) -> &[AnalyzerEntry] {
        let Some(snapshot) = &self.snapshot else {
            return &[];
        };
        if self.showing_files {
            &snapshot.large_files
        } else {
            &snapshot.entries
        }
    }

    fn render_analyzer_panel(&mut self) {
        if self.mode != Mode::DiskAnalyzer {
            return;
        }
        self.controls
            .disk_scan
            .text(if self.disk_scan_worker.is_some() {
                copy::CANCEL_SCAN
            } else {
                copy::SCAN_DRIVE
            });
        if self.disk_scan_worker.is_some() {
            self.apply_scan_stage_visibility(true);
            unsafe {
                InvalidateRect(self.controls.disk_folders.0, std::ptr::null(), 0);
                InvalidateRect(self.controls.disk_files.0, std::ptr::null(), 0);
            }
            self.redraw();
            return;
        }
        self.apply_scan_stage_visibility(false);
        let count = self.analyzer_rows().len();
        populate_owner_listbox(self.controls.disk_list, count);
        let has_rows = count > 0;
        self.controls.disk_list.show(has_rows);
        self.controls.review_help.show(has_rows);
        self.controls.empty_title.show(!has_rows);
        self.controls.empty_help.show(!has_rows);
        self.controls.review_label.text(copy::ANALYZER_TITLE);
        self.controls.review_help.text(copy::ANALYZER_HELP);
        if !has_rows {
            self.controls.empty_title.text(copy::ANALYZER_EMPTY_TITLE);
            self.controls.empty_help.text(copy::ANALYZER_EMPTY_HELP);
        }
        self.sync_hero_cta();
        unsafe {
            InvalidateRect(self.controls.disk_folders.0, std::ptr::null(), 0);
            InvalidateRect(self.controls.disk_files.0, std::ptr::null(), 0);
        }
        self.layout();
    }

    fn set_analyzer_view(&mut self, files: bool) {
        if self.showing_files == files {
            return;
        }
        self.showing_files = files;
        self.render_analyzer_panel();
        self.details();
        self.actions();
    }

    fn analyzer_open_selected(&mut self) {
        if self.disk_scan_worker.is_some() || self.action_worker.is_some() || self.pending.is_some()
        {
            return;
        }
        let Some(idx) = listbox_selected(self.controls.disk_list) else {
            return;
        };
        let Some(entry) = self.analyzer_rows().get(idx) else {
            return;
        };
        if entry.is_dir {
            let path = entry.path.clone();
            self.start_disk_scan(path);
        } else {
            let path = entry.path.clone();
            self.spawn_tool(move || shell::reveal_in_explorer(&path));
        }
    }

    fn analyzer_up(&mut self) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        if let Some(parent) = snapshot.root.parent() {
            let parent = parent.to_path_buf();
            self.start_disk_scan(parent);
        }
    }

    fn analyzer_explore_selected(&self) {
        let path = listbox_selected(self.controls.disk_list)
            .and_then(|idx| self.analyzer_rows().get(idx))
            .map(|entry| entry.path.clone())
            .or_else(|| self.snapshot.as_ref().map(|s| s.root.clone()));
        if let Some(path) = path {
            self.spawn_tool(move || shell::reveal_in_explorer(&path));
        }
    }

    fn selected_disk_entry(&self) -> Option<&AnalyzerEntry> {
        listbox_selected(self.controls.disk_list).and_then(|idx| self.analyzer_rows().get(idx))
    }

    fn disk_selection_changed(&mut self) {
        if let Some(entry) = self.selected_disk_entry() {
            match entry.protection {
                PathProtection::SystemLocked => {
                    self.set_mode_status(Mode::DiskAnalyzer, copy::DISK_PROTECTED_STATUS);
                }
                PathProtection::ContainerOnly => {
                    self.set_mode_status(Mode::DiskAnalyzer, copy::DISK_CONTAINER_STATUS);
                }
                PathProtection::Deletable => {
                    if let Some(snapshot) = &self.snapshot {
                        let status = format!(
                            "Analyzed {}: {}",
                            snapshot.root.display(),
                            copy::format_bytes(snapshot.total_bytes)
                        );
                        self.set_mode_status(Mode::DiskAnalyzer, &status);
                    }
                }
            }
        }
        self.actions();
    }

    fn analyzer_recycle_selected(&mut self) {
        if self.disk_scan_worker.is_some() || self.action_worker.is_some() || self.pending.is_some()
        {
            return;
        }
        let Some(entry) = self.selected_disk_entry() else {
            self.set_mode_status(Mode::DiskAnalyzer, copy::ANALYZER_NO_SELECTION);
            return;
        };
        match entry.protection {
            PathProtection::SystemLocked => {
                self.set_mode_status(Mode::DiskAnalyzer, copy::DISK_PROTECTED_STATUS);
                return;
            }
            PathProtection::ContainerOnly => {
                self.set_mode_status(Mode::DiskAnalyzer, copy::DISK_CONTAINER_STATUS);
                return;
            }
            PathProtection::Deletable => {}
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
                if let Some(snapshot) = &mut self.snapshot {
                    let removed_bytes = snapshot
                        .entries
                        .iter()
                        .chain(snapshot.large_files.iter())
                        .find(|e| e.path == path)
                        .map_or(0, |e| e.bytes);
                    snapshot.entries.retain(|e| e.path != path);
                    snapshot.large_files.retain(|e| e.path != path);
                    snapshot.total_bytes = snapshot.total_bytes.saturating_sub(removed_bytes);
                }
                self.refresh_drives();
                self.render_analyzer_panel();
                self.details();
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
        let (tx, rx) = mpsc::channel();
        match thread::Builder::new()
            .name("repair-scan".into())
            .spawn(move || {
                drop(tx.send(repair::scan_system()));
            }) {
            Ok(_) => {
                self.repair_scan_worker = Some(rx);
                self.set_mode_status(Mode::SystemRepair, copy::REPAIR_SCANNING);
                self.render_repair_panel();
                self.set_motion();
                self.actions();
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn repair_scanned(&mut self, report: RepairScanReport) {
        let mut merged = report.issues;
        // Keep any user-added AppScan items across re-scans unless fixed.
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
            .retain(|id| self.repair_items.iter().any(|item| &item.id == id));
        self.repair_scanned = true;
        self.populate_repair_categories();
        self.render_repair_panel();
        self.details();
        let issues = self.repair_items.len();
        let status = if issues == 0 {
            format!(
                "Scan complete: verified {} components — no missing DLLs or runtimes",
                report.scanned_count
            )
        } else {
            format!(
                "Scan complete: {issues} issue(s) found across {} checks",
                report.scanned_count
            )
        };
        self.set_mode_status(Mode::SystemRepair, &status);
    }

    fn populate_repair_categories(&mut self) {
        self.repair_category_rows.clear();
        let total_all = self.repair_items.len();
        self.repair_category_rows.push(RepairCategoryRow {
            category: None,
            total: total_all,
            issues: total_all,
        });
        for category in RepairCategory::ALL {
            let count = self
                .repair_items
                .iter()
                .filter(|item| item.category == category)
                .count();
            self.repair_category_rows.push(RepairCategoryRow {
                category: Some(category),
                total: count,
                issues: count,
            });
        }
        populate_owner_listbox(self.controls.repair_cats, self.repair_category_rows.len());
        let select_idx = self
            .repair_selected_category
            .and_then(|cat| {
                self.repair_category_rows
                    .iter()
                    .position(|r| r.category == Some(cat))
            })
            .unwrap_or(0);
        self.controls.repair_cats.send(0x0186, select_idx, 0);
        if self.mode == Mode::SystemRepair {
            self.controls
                .count
                .text(&format!("{}", self.repair_items.len()));
        }
    }

    fn repair_category_changed(&mut self) {
        let Some(idx) = listbox_selected(self.controls.repair_cats) else {
            return;
        };
        if let Some(row) = self.repair_category_rows.get(idx) {
            self.repair_selected_category = row.category;
            self.render_repair_panel();
            self.details();
            self.actions();
        }
    }

    fn render_repair_panel(&mut self) {
        if self.mode != Mode::SystemRepair {
            return;
        }
        if self.repair_busy() {
            self.apply_scan_stage_visibility(true);
            self.controls
                .repair_run
                .text(&copy::repair_button(self.repair_checked.len()));
            self.redraw();
            return;
        }
        self.apply_scan_stage_visibility(false);
        self.repair_visible.clear();
        for (idx, item) in self.repair_items.iter().enumerate() {
            if self
                .repair_selected_category
                .is_none_or(|cat| item.category == cat)
            {
                self.repair_visible.push(idx);
            }
        }
        populate_owner_listbox(self.controls.repair_list, self.repair_visible.len());
        let has_rows = !self.repair_visible.is_empty();
        self.controls.repair_list.show(has_rows);
        self.controls.review_help.show(has_rows);
        self.controls.empty_title.show(!has_rows);
        self.controls.empty_help.show(!has_rows);
        self.controls.review_label.text(copy::REPAIR_ITEMS_TITLE);
        self.controls.review_help.text(copy::REPAIR_ITEMS_HELP);
        if self.repair_scanned && !has_rows && self.repair_selected_category.is_none() {
            self.controls.empty_title.text(copy::REPAIR_HEALTHY_TITLE);
            self.controls.empty_help.text(copy::REPAIR_HEALTHY_HELP);
        } else if !has_rows {
            self.controls.empty_title.text(copy::REPAIR_EMPTY_TITLE);
            self.controls.empty_help.text(copy::REPAIR_EMPTY_HELP);
        }
        self.sync_hero_cta();
        self.controls
            .repair_run
            .text(&copy::repair_button(self.repair_checked.len()));
        self.layout();
    }

    fn toggle_repair_item(&mut self, index: Option<usize>) {
        if self.repair_busy() || self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        let Some(row) = index.or_else(|| listbox_selected(self.controls.repair_list)) else {
            return;
        };
        let Some(&item_idx) = self.repair_visible.get(row) else {
            return;
        };
        let id = self.repair_items[item_idx].id.clone();
        if !self.repair_checked.remove(&id) {
            self.repair_checked.insert(id);
        }
        unsafe { InvalidateRect(self.controls.repair_list.0, std::ptr::null(), 0) };
        self.controls
            .repair_run
            .text(&copy::repair_button(self.repair_checked.len()));
        self.details();
        self.actions();
    }

    fn select_missing_repairs(&mut self) {
        if self.repair_busy() || self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        for &idx in &self.repair_visible {
            if let Some(item) = self.repair_items.get(idx) {
                self.repair_checked.insert(item.id.clone());
            }
        }
        unsafe { InvalidateRect(self.controls.repair_list.0, std::ptr::null(), 0) };
        self.controls
            .repair_run
            .text(&copy::repair_button(self.repair_checked.len()));
        self.details();
        self.actions();
    }

    fn clear_repair_selection(&mut self) {
        if self.repair_busy() || self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        self.repair_checked.clear();
        unsafe { InvalidateRect(self.controls.repair_list.0, std::ptr::null(), 0) };
        self.controls.repair_run.text(&copy::repair_button(0));
        self.details();
        self.actions();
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
        let query = self.controls.repair_dll_input.read_text();
        let result = repair::lookup_dll(&query);
        if let Some(item) = result.repair_item.clone() {
            let check = item.action != repair::RepairAction::InfoOnly;
            self.add_repair_item(item, check);
            self.repair_selected_category = None;
            self.populate_repair_categories();
            self.render_repair_panel();
            self.details();
            self.actions();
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
                let res = repair::scan_folder_for_missing_dlls(&folder, &worker_cancel);
                if !worker_cancel.load(Ordering::Relaxed) {
                    drop(tx.send(res));
                }
            }) {
            Ok(_) => {
                self.folder_scan_worker = Some((cancel, rx));
                self.set_mode_status(Mode::SystemRepair, copy::SCANNING_FOLDER);
                self.render_repair_panel();
                self.set_motion();
                self.actions();
            }
            Err(error) => self.show_error(&error),
        }
    }

    fn folder_dll_scanned(&mut self, result: io::Result<FolderScanResult>) {
        match result {
            Ok(report) => {
                let mut added = 0_usize;
                for item in report.repair_items.clone() {
                    let check = item.action != repair::RepairAction::InfoOnly;
                    if self.add_repair_item(item, check) {
                        added += 1;
                    }
                }
                if !report.repair_items.is_empty() {
                    self.repair_selected_category = None;
                    self.populate_repair_categories();
                }
                self.render_repair_panel();
                self.details();
                self.actions();
                self.set_mode_status(
                    Mode::SystemRepair,
                    &format!(
                        "Scanned {} executable(s) in {}: {} missing DLL(s)",
                        report.files_scanned,
                        report.folder_name,
                        report.missing_dlls.len()
                    ),
                );
                message(
                    self.window,
                    copy::FOLDER_SCAN_TITLE,
                    &copy::folder_scan_message(&report, added),
                );
            }
            Err(error) => {
                self.render_repair_panel();
                self.show_error(&error);
            }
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
                                detail: format!(
                                    "Missing dependency required by {}",
                                    report.file_name
                                ),
                                status_note: "Reinstall the app or game to restore safely"
                                    .to_owned(),
                                requires_admin: false,
                                action: repair::RepairAction::InfoOnly,
                            },
                            false,
                        );
                    }
                }
                if !report.missing_dlls.is_empty() {
                    self.repair_selected_category = None;
                    self.populate_repair_categories();
                    self.render_repair_panel();
                    self.details();
                    self.actions();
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
                self.render_repair_panel();
                self.set_motion();
                self.actions();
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
                    self.populate_repair_categories();
                }
                self.render_repair_panel();
                self.details();
                self.actions();
                self.set_mode_status(Mode::SystemRepair, &copy::sfc_verify_status(&report));
                message(
                    self.window,
                    copy::SFC_RESULT_TITLE,
                    &copy::sfc_verify_message(&report),
                );
            }
            Err(error) => {
                self.render_repair_panel();
                self.show_error(&error);
            }
        }
    }

    fn request_system_repair(&mut self) {
        if self.repair_busy() || self.action_worker.is_some() || self.pending.is_some() {
            return;
        }
        let items: Vec<RepairItem> = self
            .repair_items
            .iter()
            .filter(|item| self.repair_checked.contains(&item.id))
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
            let mut body = summary.clone();
            if outcome.needs_admin {
                body.push_str("\n\n");
                body.push_str(copy::ADMIN_NEEDED_HINT);
            }
            if !outcome.failures.is_empty() {
                let details: Vec<_> = outcome
                    .failures
                    .iter()
                    .take(6)
                    .map(|(title, err)| format!("{title}\n{err}"))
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
    // Shared hero / confirmation / actions
    // -------------------------------------------------------------------------

    fn details(&self) {
        let confirming = self.pending.is_some();
        self.controls.confirm.show(confirming);
        self.controls.cancel.show(confirming);

        self.controls
            .uninstall
            .show(self.mode == Mode::Apps && !confirming);
        for ctrl in [
            self.controls.clean_run,
            self.controls.clean_mode,
            self.controls.clean_safe,
            self.controls.clean_tool,
        ] {
            ctrl.show(self.mode == Mode::SmartClean && !confirming);
        }
        for ctrl in [
            self.controls.disk_up,
            self.controls.disk_open,
            self.controls.disk_folders,
            self.controls.disk_files,
            self.controls.disk_explore,
            self.controls.disk_recycle,
        ] {
            ctrl.show(self.mode == Mode::DiskAnalyzer && !confirming);
        }
        for ctrl in [
            self.controls.repair_run,
            self.controls.repair_missing,
            self.controls.repair_exe,
            self.controls.repair_folder,
        ] {
            ctrl.show(self.mode == Mode::SystemRepair && !confirming);
        }

        if let Some(pending) = &self.pending {
            match pending {
                Pending::Uninstall(app) => {
                    self.controls.app_name.text(copy::CONFIRM_UNINSTALL);
                    self.controls.details.text(&copy::uninstall_warning(app));
                }
                Pending::Cleanup { choices, .. } => {
                    let android = choices.iter().any(|item| item.kind() == Kind::AndroidData);
                    let settings = choices
                        .iter()
                        .any(|item| item.kind() == Kind::RegistrySettings);
                    self.controls.app_name.text(copy::CONFIRM_CLEANUP);
                    self.controls.details.text(&copy::removal_warning(
                        choices.len(),
                        android,
                        settings,
                    ));
                }
                Pending::SmartClean { items, mode } => {
                    let total_bytes: u64 = items.iter().map(|item| item.bytes).sum();
                    let has_tool = items
                        .iter()
                        .any(|item| matches!(item.action, CleanAction::WindowsDiskCleanup(_)));
                    self.controls.app_name.text(copy::CONFIRM_SMART_CLEAN);
                    self.controls.details.text(&copy::smart_clean_warning(
                        items.len(),
                        total_bytes,
                        *mode,
                        has_tool,
                    ));
                }
                Pending::RecyclePath { path, bytes } => {
                    self.controls.app_name.text(copy::CONFIRM_RECYCLE_PATH);
                    self.controls
                        .details
                        .text(&copy::recycle_path_warning(&path.to_string_lossy(), *bytes));
                }
                Pending::SystemRepair(items) => {
                    let needs_admin = items.iter().any(|item| item.requires_admin);
                    self.controls.app_name.text(copy::CONFIRM_REPAIR);
                    self.controls
                        .details
                        .text(&copy::repair_warning(items.len(), needs_admin));
                }
            }
            return;
        }

        match self.mode {
            Mode::Apps => {
                let app = self
                    .review
                    .as_ref()
                    .map(|review| &review.app)
                    .or_else(|| self.selected());
                if let Some(app) = app {
                    self.controls.app_name.text(&app.name);
                    let meta = [copy::app_type(app), &app.version, &app.publisher]
                        .into_iter()
                        .filter(|value| !value.is_empty())
                        .collect::<Vec<_>>()
                        .join("  |  ");
                    let size_line = if let Some(report) =
                        self.app_sizes.get(&app.id).or_else(|| {
                            self.preview_report
                                .as_ref()
                                .filter(|_| self.preview_app.as_ref() == Some(&app.id))
                        }) {
                        copy::app_size_summary(report)
                    } else if self.preview_loading || self.size_worker.is_some() {
                        copy::SIZE_LOADING.to_owned()
                    } else {
                        copy::SIZE_UNAVAILABLE.to_owned()
                    };
                    let details = format!("{meta}\n{size_line}");
                    self.controls.details.text(&details);
                    self.controls
                        .uninstall
                        .text(if app.uninstaller == Uninstaller::Settings {
                            copy::UNINSTALL_SETTINGS
                        } else {
                            copy::UNINSTALL
                        });
                } else {
                    self.controls.app_name.text(copy::APP_PROMPT);
                    self.controls.details.text(copy::PICK_APP);
                    self.controls.uninstall.text(copy::UNINSTALL);
                }
            }
            Mode::SmartClean => {
                let total_bytes: u64 = self.clean_items.iter().map(|item| item.bytes).sum();
                let selected_count = self.clean_checked.len();
                let selected_bytes: u64 = self
                    .clean_items
                    .iter()
                    .filter(|item| self.clean_checked.contains(&item.id))
                    .map(|item| item.bytes)
                    .sum();
                if self.clean_scanned {
                    self.controls
                        .app_name
                        .text(&copy::smart_summary_title(total_bytes));
                    self.controls.details.text(&copy::smart_summary_details(
                        selected_count,
                        selected_bytes,
                        self.clean_items.len(),
                        self.clean_mode,
                    ));
                } else {
                    self.controls.app_name.text(copy::MODE_CLEAN);
                    self.controls.details.text(copy::CLEAN_EMPTY_HELP);
                }
            }
            Mode::DiskAnalyzer => {
                if let Some(snapshot) = &self.snapshot {
                    let free = self.drives.iter().find_map(|d| {
                        let root_str = d.root.to_string_lossy().to_ascii_lowercase();
                        snapshot
                            .root
                            .to_string_lossy()
                            .to_ascii_lowercase()
                            .starts_with(&root_str)
                            .then_some(d.free_bytes)
                    });
                    self.controls
                        .app_name
                        .text(&snapshot.root.to_string_lossy());
                    self.controls.details.text(&copy::analyzer_details(
                        snapshot.total_bytes,
                        free,
                        self.analyzer_rows().len(),
                        self.showing_files,
                    ));
                } else {
                    self.controls.app_name.text(copy::MODE_ANALYZER);
                    self.controls.details.text(copy::ANALYZER_EMPTY_HELP);
                }
            }
            Mode::SystemRepair => {
                if self.repair_scanned {
                    self.controls.app_name.text(&copy::repair_summary_title(
                        self.repair_items.len(),
                        self.repair_scanned_count,
                    ));
                    self.controls.details.text(&copy::repair_summary_details(
                        self.repair_checked.len(),
                        self.repair_items.len(),
                        self.repair_scanned_count,
                    ));
                } else {
                    self.controls.app_name.text(copy::MODE_REPAIR);
                    self.controls.details.text(copy::REPAIR_EMPTY_HELP);
                }
            }
        }
    }

    fn actions(&self) {
        let no_action = self.action_worker.is_none() && self.pending.is_none();
        let can_switch_tabs = no_action && self.review.is_none();

        // Tabs remain interactive even while background scans run!
        for ctrl in self.controls.mode_tabs {
            ctrl.enable(can_switch_tabs);
        }
        self.controls
            .admin
            .enable(can_switch_tabs && !self.elevated);
        self.controls.settings.enable(true);

        // Apps mode
        let apps_idle = no_action && self.catalog_worker.is_none();
        let apps_browsing = apps_idle && self.review.is_none();
        self.controls.apps.enable(apps_browsing);
        self.controls.search.enable(apps_browsing);
        self.controls.clear.enable(apps_browsing);
        for control in self.controls.filters {
            control.enable(apps_browsing);
        }
        self.controls
            .uninstall
            .enable(apps_browsing && self.selected().is_some());
        self.controls.refresh.enable(apps_browsing);
        self.controls.sort_apps.enable(apps_browsing);
        let reviewing = apps_idle && self.review.is_some();
        let has_candidates = reviewing
            && self
                .review
                .as_ref()
                .is_some_and(|review| !review.candidates.is_empty());
        self.controls.clean.enable(
            has_candidates
                && self
                    .review
                    .as_ref()
                    .is_some_and(|review| !review.checked.is_empty()),
        );
        self.controls
            .leftovers
            .enable(has_candidates || (apps_browsing && !self.preview_items.is_empty()));
        self.controls.done.enable(reviewing);

        // Smart Clean mode (Scan button stays enabled to act as Cancel scan!)
        let clean_scanning = self.smart_scan_worker.is_some();
        let clean_idle = no_action && !clean_scanning;
        self.controls.clean_cats.enable(clean_idle);
        self.controls.clean_scan.enable(no_action);
        self.controls
            .clean_list
            .enable(clean_idle && !self.clean_visible.is_empty());
        self.controls
            .clean_run
            .enable(clean_idle && !self.clean_checked.is_empty());
        self.controls.clean_mode.enable(no_action);
        self.controls
            .clean_safe
            .enable(clean_idle && self.clean_scanned);
        self.controls
            .clean_clear
            .enable(clean_idle && !self.clean_checked.is_empty());
        self.controls
            .clean_explore
            .enable(clean_idle && listbox_selected(self.controls.clean_list).is_some());
        self.controls.clean_tool.enable(true);

        // Disk Analyzer mode (Scan button stays enabled to act as Cancel scan!)
        let disk_scanning = self.disk_scan_worker.is_some();
        let disk_idle = no_action && !disk_scanning;
        let selected_disk = self.selected_disk_entry();
        let has_disk_sel = selected_disk.is_some();
        let can_recycle =
            disk_idle && selected_disk.is_some_and(|e| e.protection == PathProtection::Deletable);
        let has_parent = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.root.parent().is_some());
        self.controls.disk_drives.enable(disk_idle);
        self.controls
            .disk_scan
            .enable(no_action && (!self.drives.is_empty() || disk_scanning));
        self.controls
            .disk_list
            .enable(disk_idle && !self.analyzer_rows().is_empty());
        self.controls.disk_up.enable(disk_idle && has_parent);
        self.controls.disk_open.enable(disk_idle && has_disk_sel);
        self.controls
            .disk_folders
            .enable(disk_idle && self.snapshot.is_some());
        self.controls
            .disk_files
            .enable(disk_idle && self.snapshot.is_some());
        self.controls
            .disk_explore
            .enable(disk_idle && (has_disk_sel || self.snapshot.is_some()));
        self.controls.disk_recycle.enable(can_recycle);

        // System Repair mode
        let repair_scanning = self.repair_busy();
        let repair_idle = no_action && !repair_scanning;
        self.controls.repair_dll_input.enable(repair_idle);
        self.controls.repair_dll_btn.enable(repair_idle);
        self.controls.repair_cats.enable(repair_idle);
        self.controls.repair_scan.enable(repair_idle);
        self.controls
            .repair_list
            .enable(repair_idle && !self.repair_visible.is_empty());
        self.controls
            .repair_run
            .enable(repair_idle && !self.repair_checked.is_empty());
        self.controls
            .repair_missing
            .enable(repair_idle && !self.repair_visible.is_empty());
        self.controls.repair_exe.enable(repair_idle);
        self.controls.repair_folder.enable(repair_idle);
        self.controls
            .repair_clear
            .enable(repair_idle && !self.repair_checked.is_empty());
        self.controls.repair_sfc.enable(repair_idle);
    }

    fn ask(&mut self, pending: Pending) {
        self.pending = Some(pending);
        self.sync_hero_cta();
        self.details();
        self.actions();
        self.motion.reveal();
        self.set_motion();
        self.controls.cancel.focus();
    }

    fn answer(&mut self, proceed: bool) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        self.sync_hero_cta();
        self.details();
        self.actions();
        self.motion.reveal();
        self.set_motion();
        if !proceed {
            match pending {
                Pending::Uninstall(_) => self.controls.uninstall.focus(),
                Pending::Cleanup { .. } => self.controls.clean.focus(),
                Pending::SmartClean { .. } => self.controls.clean_run.focus(),
                Pending::RecyclePath { .. } => self.controls.disk_recycle.focus(),
                Pending::SystemRepair(_) => self.controls.repair_run.focus(),
            }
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

    fn show_error(&mut self, error: &io::Error) {
        self.set_status(copy::ERROR);
        message(self.window, copy::ERROR, &error.to_string());
    }
}

unsafe extern "system" fn window_procedure(window: Handle, msg: u32, w: usize, l: isize) -> isize {
    if msg == DESTROY {
        // The message loop owns the thread state until all child windows are destroyed.
        unsafe { PostQuitMessage(0) };
        return 0;
    }

    // Handle WM_CTLCOLOR* via dedicated COLORS storage so nested paint messages
    // never collide with STATE borrows and ListBoxes never flash white.
    if matches!(msg, COLOR_EDIT | COLOR_LIST | COLOR_BTN | COLOR_STATIC) {
        let brush = COLORS.with(|slot| {
            let guard = slot.borrow();
            let c = guard.as_ref()?;
            let target = l as Handle;
            if c.edits.contains(&target) {
                apply_dc_colors(w as Handle, c.text, c.field);
                Some(c.field_brush)
            } else if c.rail_lists.contains(&target) {
                apply_dc_colors(w as Handle, c.text, c.rail);
                Some(c.rail_brush)
            } else if c.surface_lists.contains(&target) {
                apply_dc_colors(w as Handle, c.text, c.surface);
                Some(c.surface_brush)
            } else if msg == COLOR_BTN {
                Some(c.hollow_brush)
            } else if msg == COLOR_STATIC {
                apply_dc_colors(w as Handle, c.text, c.surface);
                Some(c.hollow_brush)
            } else {
                None
            }
        });
        if let Some(brush) = brush {
            return brush as isize;
        }
    }

    if msg == ERASE {
        return 1;
    }

    // Handle read-only paint and geometry messages with an immutable borrow so
    // they never contend with each other or fall back to DefWindowProcW's white fill.
    if matches!(msg, PAINT | DRAW_ITEM | MIN_MAX) {
        let handled = STATE.with(|state| {
            let Ok(guard) = state.try_borrow() else {
                return None;
            };
            let state = guard.as_ref()?;
            match msg {
                PAINT => {
                    let has_rows = state.active_has_rows();
                    state.appearance().paint(
                        window,
                        &state.motion,
                        has_rows,
                        state.review.is_some(),
                        state.active_status(),
                    );
                    Some(0)
                }
                DRAW_ITEM if l != 0 => {
                    state.draw_item(unsafe { &*(l as *const DrawItem) });
                    Some(1)
                }
                MIN_MAX if l != 0 => {
                    let limits = unsafe { &mut *(l as *mut MinMax) };
                    limits.min_track.x = 980 * state.dpi / 96;
                    limits.min_track.y = 660 * state.dpi / 96;
                    Some(0)
                }
                _ => None,
            }
        });
        if let Some(result) = handled {
            return result;
        }
    }

    if msg == CLOSE {
        let busy = STATE.with(|state| {
            state
                .borrow()
                .as_ref()
                .is_some_and(State::has_any_background_work)
        });
        if busy {
            if confirm_dialog(window, copy::CONFIRM_CLOSE_TITLE, copy::CONFIRM_CLOSE_BUSY) {
                STATE.with(|state| {
                    if let Some(st) = state.borrow().as_ref() {
                        if let Some((flag, _)) = &st.smart_scan_worker {
                            flag.store(true, Ordering::Relaxed);
                        }
                        if let Some((flag, _)) = &st.disk_scan_worker {
                            flag.store(true, Ordering::Relaxed);
                        }
                        if let Some((flag, _)) = &st.folder_scan_worker {
                            flag.store(true, Ordering::Relaxed);
                        }
                        if let Some((flag, _)) = &st.size_worker {
                            flag.store(true, Ordering::Relaxed);
                        }
                        if let Some((_, flag, _)) = &st.preview_worker {
                            flag.store(true, Ordering::Relaxed);
                        }
                    }
                });
                unsafe { DestroyWindow(window) };
            }
            return 0;
        }
    }

    let handled = STATE.with(|state| {
        // Native controls can synchronously notify their parent during layout or updates.
        let Ok(mut state) = state.try_borrow_mut() else {
            return None;
        };
        let state = state.as_mut()?;
        match msg {
            SIZE => {
                state.layout();
                state.set_motion();
            }
            SETTINGS_CHANGED => state.theme_changed(),
            TIMER if w == WORK_TIMER => {
                state.poll_all();
                state.poll_icons();
                state.poll_sizes();
                state.poll_preview();
                state.telemetry_tick = state.telemetry_tick.wrapping_add(1);
                if state.telemetry_tick >= 18 {
                    state.telemetry_tick = 0;
                    state.telemetry = state.telemetry_sampler.sample(&state.drives);
                    let layout = state.appearance().layout;
                    unsafe { InvalidateRect(state.window, &layout.footer, 0) };
                    if state.should_show_hero_cta() {
                        unsafe { InvalidateRect(state.window, &layout.review, 0) };
                    }
                }
            }
            TIMER if w == FRAME_TIMER => state.frame(),
            TIMER if w == HOVER_TIMER => state.hover(),
            COMMAND => match (w as u16, (w >> 16) as u16) {
                (MODE_APPS_ID, BUTTON_CLICKED) => state.switch_mode(Mode::Apps),
                (MODE_CLEAN_ID, BUTTON_CLICKED) => state.switch_mode(Mode::SmartClean),
                (MODE_ANALYZER_ID, BUTTON_CLICKED) => state.switch_mode(Mode::DiskAnalyzer),
                (MODE_REPAIR_ID, BUTTON_CLICKED) => state.switch_mode(Mode::SystemRepair),
                (HERO_SCAN_ID, BUTTON_CLICKED) => match state.mode {
                    Mode::SmartClean => state.start_smart_scan(),
                    Mode::DiskAnalyzer => {
                        if state.drives.is_empty() {
                            state.refresh_drives();
                        }
                        state.start_disk_scan_selected();
                    }
                    Mode::SystemRepair => state.start_repair_scan(),
                    Mode::Apps => state.start_catalog_scan(),
                },
                (ADMIN_ID, BUTTON_CLICKED) => state.restart_as_admin(),
                (SEARCH_ID, EDIT_CHANGED) => {
                    state.populate_apps();
                    state.actions();
                }
                (APPS_ID, LIST_CHANGED) => {
                    state.details();
                    state.request_preview();
                    state.motion.reveal();
                    state.set_motion();
                    state.actions();
                }
                (ALL_ID, BUTTON_CLICKED) => state.filter(Filter::All),
                (DESKTOP_ID, BUTTON_CLICKED) => state.filter(Filter::Desktop),
                (STORE_ID, BUTTON_CLICKED) => state.filter(Filter::Store),
                (CLEAR_ID, BUTTON_CLICKED) => {
                    state.controls.search.text("");
                    state.populate_apps();
                    state.actions();
                    state.controls.search.focus();
                }
                (REFRESH_ID, BUTTON_CLICKED) => state.refresh(),
                (SORT_APPS_ID, BUTTON_CLICKED) => state.toggle_sort(),
                (SETTINGS_ID, BUTTON_CLICKED) => state.settings(),
                (UNINSTALL_ID, BUTTON_CLICKED) => state.uninstall(),
                (CLEAN_ID, BUTTON_CLICKED) => state.cleanup(),
                (DONE_ID, BUTTON_CLICKED) => state.finish_review(),
                (CONFIRM_ID, BUTTON_CLICKED) => state.answer(true),
                (CANCEL_ID, BUTTON_CLICKED) => state.answer(false),
                (TOGGLE_LEFTOVER_ID, _) => state.toggle_leftover(usize::try_from(l).ok()),
                (LEFTOVERS_ID, LIST_DBLCLK) => state.toggle_leftover(None),
                (CLEAN_CATS_ID, LIST_CHANGED) => state.clean_category_changed(),
                (CLEAN_LIST_ID, LIST_CHANGED) => state.actions(),
                (CLEAN_LIST_ID, LIST_DBLCLK) => state.toggle_clean_item(None),
                (TOGGLE_CLEAN_ID, _) => state.toggle_clean_item(usize::try_from(l).ok()),
                (CLEAN_SCAN_ID, BUTTON_CLICKED) => state.toggle_or_start_smart_scan(),
                (CLEAN_RUN_ID, BUTTON_CLICKED) => state.request_smart_clean(),
                (CLEAN_MODE_ID, BUTTON_CLICKED) => state.toggle_clean_mode(),
                (CLEAN_SAFE_ID, BUTTON_CLICKED) => state.select_safe_clean_items(),
                (CLEAN_CLEAR_ID, BUTTON_CLICKED) => state.clear_clean_selection(),
                (CLEAN_EXPLORE_ID, BUTTON_CLICKED) => state.explore_selected_clean_item(),
                (CLEAN_TOOL_ID, BUTTON_CLICKED) => state.open_disk_cleanup_tool(),
                (DISK_DRIVES_ID, LIST_CHANGED) => {
                    if let Some(idx) = listbox_selected(state.controls.disk_drives) {
                        state.selected_drive = idx;
                    }
                    state.actions();
                }
                (DISK_LIST_ID, LIST_CHANGED) => state.disk_selection_changed(),
                (DISK_LIST_ID, LIST_DBLCLK) | (DISK_ENTER_ID, _) => {
                    state.analyzer_open_selected();
                }
                (DISK_SCAN_ID, BUTTON_CLICKED) => state.toggle_or_start_disk_scan(),
                (DISK_UP_ID, BUTTON_CLICKED) => state.analyzer_up(),
                (DISK_OPEN_ID, BUTTON_CLICKED) => state.analyzer_open_selected(),
                (DISK_FOLDERS_ID, BUTTON_CLICKED) => state.set_analyzer_view(false),
                (DISK_FILES_ID, BUTTON_CLICKED) => state.set_analyzer_view(true),
                (DISK_EXPLORE_ID, BUTTON_CLICKED) => state.analyzer_explore_selected(),
                (DISK_RECYCLE_ID, BUTTON_CLICKED) => state.analyzer_recycle_selected(),
                (REPAIR_CATS_ID, LIST_CHANGED) => state.repair_category_changed(),
                (REPAIR_LIST_ID, LIST_CHANGED) => state.actions(),
                (REPAIR_LIST_ID, LIST_DBLCLK) => state.toggle_repair_item(None),
                (TOGGLE_REPAIR_ID, _) => state.toggle_repair_item(usize::try_from(l).ok()),
                (REPAIR_SCAN_ID, BUTTON_CLICKED) => state.start_repair_scan(),
                (REPAIR_RUN_ID, BUTTON_CLICKED) => state.request_system_repair(),
                (REPAIR_MISSING_ID, BUTTON_CLICKED) => state.select_missing_repairs(),
                (REPAIR_EXE_ID, BUTTON_CLICKED) => state.check_exe_dlls(),
                (REPAIR_FOLDER_ID, BUTTON_CLICKED) => state.start_folder_dll_scan(),
                (REPAIR_DLL_BTN_ID, BUTTON_CLICKED) => state.lookup_dll_from_input(),
                (REPAIR_CLEAR_ID, BUTTON_CLICKED) => state.clear_repair_selection(),
                (REPAIR_SFC_ID, BUTTON_CLICKED) => state.start_sfc_verify(),
                (SEARCH_SHORTCUT, BUTTON_CLICKED)
                    if state.mode == Mode::Apps
                        && state.catalog_worker.is_none()
                        && state.action_worker.is_none()
                        && state.review.is_none()
                        && state.pending.is_none() =>
                {
                    state.controls.search.focus();
                    state.controls.search.send(0x00b1, 0, -1);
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
    let controls = match Controls::new(window, &fonts, &theme, dpi) {
        Ok(controls) => controls,
        Err(error) => {
            unsafe { DestroyWindow(window) };
            return Err(error);
        }
    };
    COLORS.with(|slot| {
        *slot.borrow_mut() = Some(ControlColors::from_state(&controls, &theme));
    });
    let elevated = storage::is_elevated();
    controls.admin.text(if elevated {
        copy::ADMIN_BADGE
    } else {
        copy::RESTART_ADMIN
    });
    if unsafe { SetTimer(window, WORK_TIMER, 80, null_mut()) } == 0
        || unsafe { SetTimer(window, HOVER_TIMER, 45, null_mut()) } == 0
    {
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
        controls,
        fonts,
        theme,
        motion: Motion::default(),
        mode: Mode::Apps,
        elevated,
        filter: Filter::All,
        hovered: null_mut(),
        previous_hovered: null_mut(),
        fallback_icons: FallbackIcons::new(icon_size(dpi)),
        apps_status: String::new(),
        clean_status: String::new(),
        disk_status: String::new(),
        repair_status: String::new(),
        catalog_worker: None,
        smart_scan_worker: None,
        disk_scan_worker: None,
        repair_scan_worker: None,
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
        sort_by_size: false,
        filtered: Vec::new(),
        preview_app: None,
        preview_report: None,
        preview_items: Vec::new(),
        preview_loading: false,
        preview_worker: None,
        review: None,
        clean_items: Vec::new(),
        clean_checked: HashSet::new(),
        clean_category_rows: Vec::new(),
        clean_selected_category: None,
        clean_visible: Vec::new(),
        clean_scanned: false,
        clean_mode: DeleteMode::RecycleBin,
        drives: initial_drives,
        selected_drive: 0,
        snapshot: None,
        showing_files: false,
        repair_items: Vec::new(),
        repair_checked: HashSet::new(),
        repair_category_rows: Vec::new(),
        repair_selected_category: None,
        repair_visible: Vec::new(),
        repair_scanned: false,
        repair_scanned_count: 0,
        telemetry_sampler,
        telemetry: initial_telemetry,
        telemetry_tick: 0,
        pending: None,
    };
    STATE.with(|storage| {
        let mut slot = storage.borrow_mut();
        *slot = Some(state);
        if let Some(state) = slot.as_mut() {
            state.controls.show_mode(Mode::Apps);
            state.layout();
            state.render_panel();
            state.details();
            state.controls.search_empty.show(false);
            state.controls.clear.show(false);
            state.start_catalog_scan();
        }
    });
    redraw_all(window);
    event_loop(window, SEARCH_SHORTCUT, REFRESH_ID, CANCEL_ID);
    STATE.with(|storage| {
        if let Some(state) = storage.borrow_mut().take() {
            if let Some((flag, _)) = &state.smart_scan_worker {
                flag.store(true, Ordering::Relaxed);
            }
            if let Some((flag, _)) = &state.disk_scan_worker {
                flag.store(true, Ordering::Relaxed);
            }
            if let Some((flag, _)) = &state.folder_scan_worker {
                flag.store(true, Ordering::Relaxed);
            }
            if let Some((flag, _)) = &state.size_worker {
                flag.store(true, Ordering::Relaxed);
            }
            if let Some((_, flag, _)) = &state.preview_worker {
                flag.store(true, Ordering::Relaxed);
            }
        }
    });
    COLORS.with(|slot| *slot.borrow_mut() = None);
    Ok(())
}
