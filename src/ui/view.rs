use std::io;

use super::glass::{Canvas, Color, InvalidateRect, Motion, Rect, Theme, mix};
use super::native::*;
use crate::analyzer::AnalyzerEntry;
use crate::cleaner::{CleanCategory, CleanItem, DeleteMode, PathProtection, SafetyLevel};
use crate::cleanup::Kind;
use crate::inventory::App;
use crate::repair::{RepairAction, RepairCategory, RepairItem, RepairStatus};
use crate::strings as copy;
use crate::win::storage::DriveInfo;
use crate::win::{Handle, icons, wide};

// Mode tabs
pub const MODE_APPS_ID: u16 = 301;
pub const MODE_CLEAN_ID: u16 = 302;
pub const MODE_ANALYZER_ID: u16 = 303;
pub const MODE_REPAIR_ID: u16 = 305;
pub const ADMIN_ID: u16 = 304;

// Apps mode controls
pub const SEARCH_ID: u16 = 101;
pub const APPS_ID: u16 = 102;
pub const REFRESH_ID: u16 = 103;
pub const SETTINGS_ID: u16 = 104;
pub const UNINSTALL_ID: u16 = 105;
pub const CLEAN_ID: u16 = 106;
pub const DONE_ID: u16 = 107;
pub const ALL_ID: u16 = 108;
pub const DESKTOP_ID: u16 = 109;
pub const STORE_ID: u16 = 110;
pub const LEFTOVERS_ID: u16 = 111;
pub const CLEAR_ID: u16 = 112;
pub const CONFIRM_ID: u16 = 113;
pub const CANCEL_ID: u16 = 114;
pub const SORT_APPS_ID: u16 = 116;

// Smart Clean mode controls
pub const CLEAN_CATS_ID: u16 = 401;
pub const CLEAN_SCAN_ID: u16 = 402;
pub const CLEAN_LIST_ID: u16 = 403;
pub const CLEAN_RUN_ID: u16 = 404;
pub const CLEAN_MODE_ID: u16 = 405;
pub const CLEAN_SAFE_ID: u16 = 406;
pub const CLEAN_CLEAR_ID: u16 = 407;
pub const CLEAN_EXPLORE_ID: u16 = 408;
pub const CLEAN_TOOL_ID: u16 = 409;

// Disk Analyzer mode controls
pub const DISK_DRIVES_ID: u16 = 501;
pub const DISK_SCAN_ID: u16 = 502;
pub const DISK_LIST_ID: u16 = 503;
pub const DISK_UP_ID: u16 = 504;
pub const DISK_OPEN_ID: u16 = 505;
pub const DISK_FOLDERS_ID: u16 = 506;
pub const DISK_FILES_ID: u16 = 507;
pub const DISK_EXPLORE_ID: u16 = 508;
pub const DISK_RECYCLE_ID: u16 = 509;

// System Repair mode controls
pub const REPAIR_CATS_ID: u16 = 701;
pub const REPAIR_SCAN_ID: u16 = 702;
pub const REPAIR_LIST_ID: u16 = 703;
pub const REPAIR_RUN_ID: u16 = 704;
pub const REPAIR_MISSING_ID: u16 = 705;
pub const REPAIR_EXE_ID: u16 = 706;
pub const REPAIR_CLEAR_ID: u16 = 707;
pub const REPAIR_DLL_INPUT_ID: u16 = 708;
pub const REPAIR_DLL_BTN_ID: u16 = 709;
pub const REPAIR_FOLDER_ID: u16 = 710;
pub const REPAIR_SFC_ID: u16 = 711;

// Subclass input command IDs
pub const TOGGLE_LEFTOVER_ID: u16 = 601;
pub const TOGGLE_CLEAN_ID: u16 = 602;
pub const DISK_ENTER_ID: u16 = 603;
pub const TOGGLE_REPAIR_ID: u16 = 604;

// Label IDs
const APPS_LABEL_ID: u16 = 202;
const COUNT_ID: u16 = 203;
const NAME_ID: u16 = 204;
const DETAILS_ID: u16 = 205;
const REVIEW_ID: u16 = 206;
const REVIEW_HELP_ID: u16 = 207;
const EMPTY_TITLE_ID: u16 = 209;
const EMPTY_HELP_ID: u16 = 210;
const SEARCH_EMPTY_ID: u16 = 211;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Apps,
    SmartClean,
    DiskAnalyzer,
    SystemRepair,
}

impl Mode {
    pub fn control(self) -> u16 {
        match self {
            Self::Apps => MODE_APPS_ID,
            Self::SmartClean => MODE_CLEAN_ID,
            Self::DiskAnalyzer => MODE_ANALYZER_ID,
            Self::SystemRepair => MODE_REPAIR_ID,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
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

    pub fn control(self) -> u16 {
        match self {
            Self::All => ALL_ID,
            Self::Desktop => DESKTOP_ID,
            Self::Store => STORE_ID,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CleanCategoryRow {
    pub category: Option<CleanCategory>,
    pub bytes: u64,
    pub count: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct RepairCategoryRow {
    pub category: Option<RepairCategory>,
    pub total: usize,
    pub issues: usize,
}

pub struct Fonts {
    pub body: Handle,
    pub body_bold: Handle,
    pub small: Handle,
    pub heading: Handle,
    pub app_title: Handle,
}

impl Fonts {
    pub fn new(dpi: i32) -> Self {
        Self {
            body: font(dpi, 10, 400),
            body_bold: font(dpi, 10, 600),
            small: font(dpi, 9, 400),
            heading: font(dpi, 12, 600),
            app_title: font(dpi, 21, 600),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for font in [
            self.body,
            self.body_bold,
            self.small,
            self.heading,
            self.app_title,
        ] {
            unsafe { DeleteObject(font) };
        }
    }
}

#[derive(Clone, Copy)]
pub struct Layout {
    dpi: i32,
    pub canvas: Rect,
    pub rail: Rect,
    pub hero: Rect,
    pub review: Rect,
    pub header: Rect,
    pub footer: Rect,
    pub mode_track: Rect,
    pub table_header: Rect,
}

impl Layout {
    pub fn new(width: i32, height: i32, dpi: i32) -> Self {
        let s = |v| v * dpi / 96;
        let margin = s(22);
        let gap = s(14);
        let header_h = s(64);
        let footer_h = s(36);
        let left_width = (width * 28 / 100).clamp(s(280), s(370));
        let top = header_h;
        let bottom = height - footer_h - s(6);
        let right = margin + left_width + gap;
        let right_width = (width - right - margin).max(s(200));
        let hero_h = s(156);
        let review_top = top + hero_h + gap;
        let tabs_left = margin;
        let right_btns_w = s(144) + s(8) + s(136) + s(16);
        let max_track_w = (width - margin - right_btns_w - tabs_left).max(s(320));
        let tab_w = ((max_track_w - s(20)) / 4).clamp(s(88), s(126));
        let tab_gap = s(4);
        let mode_track = Rect::new(tabs_left, s(11), tab_w * 4 + tab_gap * 3 + s(8), s(42));
        let table_header = Rect::new(
            right + s(18),
            review_top + s(70),
            (right_width - s(36)).max(s(120)),
            s(28),
        );
        Self {
            dpi,
            canvas: Rect::new(0, 0, width, height),
            rail: Rect::new(margin, top, left_width, (bottom - top).max(s(120))),
            hero: Rect::new(right, top, right_width, hero_h),
            review: Rect::new(
                right,
                review_top,
                right_width,
                (bottom - review_top).max(s(120)),
            ),
            header: Rect::new(margin, 0, (width - margin * 2).max(s(200)), header_h),
            footer: Rect::new(
                margin,
                height - footer_h - s(4),
                (width - margin * 2).max(s(200)),
                footer_h,
            ),
            mode_track,
            table_header,
        }
    }

    pub fn s(self, number: i32) -> i32 {
        number * self.dpi / 96
    }

    fn safe_area(self, card: Rect, x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect::new(
            card.left + self.s(x),
            card.top + self.s(y),
            width,
            self.s(height),
        )
    }
}

pub struct Controls {
    // Shared chrome
    pub mode_tabs: [Control; 4],
    pub admin: Control,
    pub settings: Control,

    // Shared rail header & hero/review labels
    pub rail_label: Control,
    pub count: Control,
    pub app_name: Control,
    pub details: Control,
    pub confirm: Control,
    pub cancel: Control,
    pub review_label: Control,
    pub review_help: Control,
    pub empty_title: Control,
    pub empty_help: Control,

    // Apps mode controls
    pub search: Control,
    pub clear: Control,
    pub filters: [Control; 3],
    pub apps: Control,
    pub search_empty: Control,
    pub refresh: Control,
    pub sort_apps: Control,
    pub uninstall: Control,
    pub leftovers: Control,
    pub clean: Control,
    pub done: Control,

    // Smart Clean mode controls
    pub clean_cats: Control,
    pub clean_scan: Control,
    pub clean_list: Control,
    pub clean_run: Control,
    pub clean_mode: Control,
    pub clean_safe: Control,
    pub clean_clear: Control,
    pub clean_explore: Control,
    pub clean_tool: Control,

    // Disk Analyzer mode controls
    pub disk_drives: Control,
    pub disk_scan: Control,
    pub disk_list: Control,
    pub disk_up: Control,
    pub disk_open: Control,
    pub disk_folders: Control,
    pub disk_files: Control,
    pub disk_explore: Control,
    pub disk_recycle: Control,

    // System Repair mode controls
    pub repair_dll_input: Control,
    pub repair_dll_btn: Control,
    pub repair_cats: Control,
    pub repair_scan: Control,
    pub repair_list: Control,
    pub repair_run: Control,
    pub repair_missing: Control,
    pub repair_exe: Control,
    pub repair_folder: Control,
    pub repair_clear: Control,
    pub repair_sfc: Control,
}

impl Controls {
    pub fn new(window: Handle, fonts: &Fonts, theme: &Theme, dpi: i32) -> io::Result<Self> {
        let create = |class, text, style, id, font: Handle| {
            let control = Control::new(window, class, text, style, 0, id)?;
            control.send(FONT, font as usize, 1);
            Ok::<_, io::Error>(control)
        };
        let label = |text, id| create("Static", text, 0x000d, id, fonts.body);
        let button = |text, id| create("Button", text, TAB | 0x000b, id, fonts.body);
        let listbox = |id, row_h: i32| -> io::Result<Control> {
            let lb = create(
                "ListBox",
                "",
                TAB | SCROLL_Y | LIST_NOTIFY | 0x0150,
                id,
                fonts.body,
            )?;
            lb.send(0x01a0, 0, (row_h * dpi / 96) as isize);
            Ok(lb)
        };

        let mode_tabs = [
            button(copy::MODE_APPS, MODE_APPS_ID)?,
            button(copy::MODE_CLEAN, MODE_CLEAN_ID)?,
            button(copy::MODE_ANALYZER, MODE_ANALYZER_ID)?,
            button(copy::MODE_REPAIR, MODE_REPAIR_ID)?,
        ];
        let admin = button(copy::RESTART_ADMIN, ADMIN_ID)?;
        let settings = button(copy::SETTINGS, SETTINGS_ID)?;

        let rail_label = label(copy::INSTALLED, APPS_LABEL_ID)?;
        let count = label("", COUNT_ID)?;
        let app_name = label(copy::APP_PROMPT, NAME_ID)?;
        let details = label(copy::PICK_APP, DETAILS_ID)?;
        let confirm = button(copy::CONFIRM, CONFIRM_ID)?;
        let cancel = button(copy::CANCEL, CANCEL_ID)?;
        let review_label = label(copy::REVIEW, REVIEW_ID)?;
        let review_help = label(copy::REVIEW_PENDING, REVIEW_HELP_ID)?;
        let empty_title = label(copy::REVIEW_WAIT_TITLE, EMPTY_TITLE_ID)?;
        let empty_help = label(copy::REVIEW_PENDING, EMPTY_HELP_ID)?;

        // Apps mode
        let search = create("Edit", "", TAB | 0x0080, SEARCH_ID, fonts.body)?;
        search.send(0x1501, 1, wide(copy::SEARCH).as_ptr() as isize);
        search.send(0x00d3, 3, ((8_u32 << 16) | 8) as isize);
        let clear = button(copy::CLEAR_SEARCH, CLEAR_ID)?;
        let filters = [
            button(copy::ALL, ALL_ID)?,
            button(copy::DESKTOP, DESKTOP_ID)?,
            button(copy::STORE, STORE_ID)?,
        ];
        let apps = listbox(APPS_ID, 56)?;
        let search_empty = label(copy::NO_APPS, SEARCH_EMPTY_ID)?;
        let refresh = button(copy::REFRESH, REFRESH_ID)?;
        let sort_apps = button(copy::SORT_NAME, SORT_APPS_ID)?;
        let uninstall = button(copy::UNINSTALL, UNINSTALL_ID)?;
        let leftovers = listbox(LEFTOVERS_ID, 50)?;
        set_list_input(leftovers, TOGGLE_LEFTOVER_ID, 0, 48 * dpi / 96);
        let clean = button(copy::CLEAN, CLEAN_ID)?;
        let done = button(copy::DONE, DONE_ID)?;

        // Smart Clean mode
        let clean_cats = listbox(CLEAN_CATS_ID, 58)?;
        let clean_scan = button(copy::SCAN_PC, CLEAN_SCAN_ID)?;
        let clean_list = listbox(CLEAN_LIST_ID, 58)?;
        set_list_input(clean_list, TOGGLE_CLEAN_ID, 0, 48 * dpi / 96);
        let clean_run = button(copy::CLEAN_SELECTED, CLEAN_RUN_ID)?;
        let clean_mode = button(
            copy::delete_mode_label(DeleteMode::RecycleBin),
            CLEAN_MODE_ID,
        )?;
        let clean_safe = button(copy::SELECT_SAFE, CLEAN_SAFE_ID)?;
        let clean_clear = button(copy::CLEAR_SELECTION, CLEAN_CLEAR_ID)?;
        let clean_explore = button(copy::SHOW_IN_EXPLORER, CLEAN_EXPLORE_ID)?;
        let clean_tool = button(copy::DISK_CLEANUP, CLEAN_TOOL_ID)?;

        // Disk Analyzer mode
        let disk_drives = listbox(DISK_DRIVES_ID, 74)?;
        let disk_scan = button(copy::SCAN_DRIVE, DISK_SCAN_ID)?;
        let disk_list = listbox(DISK_LIST_ID, 58)?;
        set_list_input(disk_list, 0, DISK_ENTER_ID, 0);
        let disk_up = button(copy::UP_FOLDER, DISK_UP_ID)?;
        let disk_open = button(copy::OPEN_FOLDER, DISK_OPEN_ID)?;
        let disk_folders = button(copy::VIEW_FOLDERS, DISK_FOLDERS_ID)?;
        let disk_files = button(copy::VIEW_FILES, DISK_FILES_ID)?;
        let disk_explore = button(copy::SHOW_IN_EXPLORER, DISK_EXPLORE_ID)?;
        let disk_recycle = button(copy::RECYCLE_ITEM, DISK_RECYCLE_ID)?;

        // System Repair mode
        let repair_dll_input = create("Edit", "", TAB | 0x0080, REPAIR_DLL_INPUT_ID, fonts.body)?;
        repair_dll_input.send(0x1501, 1, wide(copy::REPAIR_SEARCH_DLL).as_ptr() as isize);
        repair_dll_input.send(0x00d3, 3, ((8_u32 << 16) | 8) as isize);
        let repair_dll_btn = button(copy::REPAIR_FIND_DLL, REPAIR_DLL_BTN_ID)?;
        let repair_cats = listbox(REPAIR_CATS_ID, 58)?;
        let repair_scan = button(copy::SCAN_SYSTEM, REPAIR_SCAN_ID)?;
        let repair_list = listbox(REPAIR_LIST_ID, 58)?;
        set_list_input(repair_list, TOGGLE_REPAIR_ID, 0, 48 * dpi / 96);
        let repair_run = button(copy::REPAIR_SELECTED, REPAIR_RUN_ID)?;
        let repair_missing = button(copy::SELECT_MISSING, REPAIR_MISSING_ID)?;
        let repair_exe = button(copy::CHECK_EXE_DLLS, REPAIR_EXE_ID)?;
        let repair_folder = button(copy::SCAN_FOLDER, REPAIR_FOLDER_ID)?;
        let repair_clear = button(copy::CLEAR_SELECTION, REPAIR_CLEAR_ID)?;
        let repair_sfc = button(copy::VERIFY_WINDOWS_SFC, REPAIR_SFC_ID)?;

        let result = Self {
            mode_tabs,
            admin,
            settings,
            rail_label,
            count,
            app_name,
            details,
            confirm,
            cancel,
            review_label,
            review_help,
            empty_title,
            empty_help,
            search,
            clear,
            filters,
            apps,
            search_empty,
            refresh,
            sort_apps,
            uninstall,
            leftovers,
            clean,
            done,
            clean_cats,
            clean_scan,
            clean_list,
            clean_run,
            clean_mode,
            clean_safe,
            clean_clear,
            clean_explore,
            clean_tool,
            disk_drives,
            disk_scan,
            disk_list,
            disk_up,
            disk_open,
            disk_folders,
            disk_files,
            disk_explore,
            disk_recycle,
            repair_dll_input,
            repair_dll_btn,
            repair_cats,
            repair_scan,
            repair_list,
            repair_run,
            repair_missing,
            repair_exe,
            repair_folder,
            repair_clear,
            repair_sfc,
        };
        result.apply_theme(theme);
        Ok(result)
    }

    pub fn apply_theme(&self, theme: &Theme) {
        let dark = !theme.contrast;
        for lb in [
            self.apps,
            self.clean_cats,
            self.disk_drives,
            self.repair_cats,
        ] {
            lb.dark_scrollbar(dark);
            set_list_background(lb, theme.rail);
        }
        for lb in [
            self.leftovers,
            self.clean_list,
            self.disk_list,
            self.repair_list,
        ] {
            lb.dark_scrollbar(dark);
            set_list_background(lb, theme.surface);
        }
    }

    pub fn show_mode(&self, mode: Mode) {
        let is_apps = mode == Mode::Apps;
        let is_clean = mode == Mode::SmartClean;
        let is_disk = mode == Mode::DiskAnalyzer;
        let is_repair = mode == Mode::SystemRepair;

        for ctrl in [
            self.search,
            self.apps,
            self.refresh,
            self.sort_apps,
            self.uninstall,
            self.filters[0],
            self.filters[1],
            self.filters[2],
        ] {
            ctrl.show(is_apps);
        }
        if !is_apps {
            self.clear.show(false);
            self.search_empty.show(false);
            self.leftovers.show(false);
            self.clean.show(false);
            self.done.show(false);
        }

        for ctrl in [
            self.clean_cats,
            self.clean_scan,
            self.clean_list,
            self.clean_run,
            self.clean_mode,
            self.clean_safe,
            self.clean_clear,
            self.clean_explore,
            self.clean_tool,
        ] {
            ctrl.show(is_clean);
        }

        for ctrl in [
            self.disk_drives,
            self.disk_scan,
            self.disk_list,
            self.disk_up,
            self.disk_open,
            self.disk_folders,
            self.disk_files,
            self.disk_explore,
            self.disk_recycle,
        ] {
            ctrl.show(is_disk);
        }

        for ctrl in [
            self.repair_dll_input,
            self.repair_dll_btn,
            self.repair_cats,
            self.repair_scan,
            self.repair_list,
            self.repair_run,
            self.repair_missing,
            self.repair_exe,
            self.repair_folder,
            self.repair_clear,
            self.repair_sfc,
        ] {
            ctrl.show(is_repair);
        }
    }

    pub fn layout(&self, layout: Layout, mode: Mode, reviewing: bool) {
        let Layout {
            rail,
            hero,
            review,
            header,
            mode_track,
            table_header,
            ..
        } = layout;
        let s = |v| layout.s(v);
        let place = |control: Control, area: Rect| {
            control.place(area.left, area.top, area.width(), area.height())
        };
        let inside = |card, x, y, width, height| layout.safe_area(card, x, y, width, height);

        // Header
        let tab_gap = s(4);
        let tab_w = ((mode_track.width() - s(8) - tab_gap * 3) / 4).max(s(60));
        for (idx, ctrl) in self.mode_tabs.iter().enumerate() {
            place(
                *ctrl,
                Rect::new(
                    mode_track.left + s(4) + idx as i32 * (tab_w + tab_gap),
                    mode_track.top + s(4),
                    tab_w,
                    s(34),
                ),
            );
        }
        place(
            self.settings,
            Rect::new(header.right - s(144), s(13), s(144), s(38)),
        );
        place(
            self.admin,
            Rect::new(header.right - s(144) - s(144), s(13), s(136), s(38)),
        );

        let place_row =
            |left: i32, top: i32, max_w: i32, height: i32, gap: i32, items: &[(Control, i32)]| {
                let total_gaps = gap * (items.len().saturating_sub(1) as i32);
                let avail = (max_w - total_gaps).max(items.len() as i32 * 40);
                let preferred: i32 = items.iter().map(|(_, w)| *w).sum();
                let scale = if preferred > avail && preferred > 0 {
                    avail as f32 / preferred as f32
                } else {
                    1.0
                };
                let mut x = left;
                for (idx, &(ctrl, pref_w)) in items.iter().enumerate() {
                    let w = if idx + 1 == items.len() && scale < 1.0 {
                        (left + max_w - x).max(40)
                    } else {
                        ((pref_w as f32) * scale).round().max(40.0) as i32
                    };
                    place(ctrl, Rect::new(x, top, w, height));
                    x += w + gap;
                }
            };

        // Shared rail header
        place(
            self.rail_label,
            inside(rail, 18, 12, rail.width() - s(88), 28),
        );
        place(
            self.count,
            Rect::new(rail.right - s(76), rail.top + s(16), s(58), s(20)),
        );

        // Shared hero labels
        let hero_width = hero.width() - s(44);
        let hero_btn_left = hero.left + s(22);
        let hero_btn_top = hero.top + s(106);
        let hero_btn_h = s(36);
        let hero_gap = s(8);
        place(self.app_name, inside(hero, 22, 14, hero_width, 36));
        place(self.details, inside(hero, 23, 52, hero_width, 44));
        place_row(
            hero_btn_left,
            hero_btn_top,
            hero_width,
            hero_btn_h,
            hero_gap,
            &[(self.confirm, s(176)), (self.cancel, s(96))],
        );

        // Shared bottom card headers & empty state
        place(
            self.review_label,
            inside(review, 22, 12, review.width() - s(44), 26),
        );
        place(
            self.review_help,
            inside(review, 22, 40, review.width() - s(44), 22),
        );

        let bottom_pad = match mode {
            Mode::Apps if reviewing => s(58),
            Mode::SmartClean | Mode::SystemRepair => s(56),
            _ => s(16),
        };
        let list_top = table_header.bottom + s(4);
        let middle = review.top + s(62) + (review.height() - s(62) - bottom_pad) / 2;
        place(
            self.empty_title,
            Rect::new(
                review.left + s(24),
                middle + s(18),
                review.width() - s(48),
                s(28),
            ),
        );
        place(
            self.empty_help,
            Rect::new(
                review.left + s(28),
                middle + s(48),
                review.width() - s(56),
                s(34),
            ),
        );

        // Apps mode layout
        place(self.search, inside(rail, 22, 60, rail.width() - s(98), 22));
        place(
            self.clear,
            Rect::new(rail.right - s(68), rail.top + s(54), s(48), s(32)),
        );
        let tab_width = (rail.width() - s(40)) / 3;
        for (index, control) in self.filters.iter().enumerate() {
            place(
                *control,
                Rect::new(
                    rail.left + s(14) + index as i32 * (tab_width + s(6)),
                    rail.top + s(98),
                    tab_width,
                    s(34),
                ),
            );
        }
        let apps_list_top = rail.top + s(142);
        place(
            self.apps,
            Rect::new(
                rail.left + s(8),
                apps_list_top,
                rail.width() - s(16),
                rail.bottom - apps_list_top - s(58),
            ),
        );
        place(
            self.search_empty,
            Rect::new(
                rail.left + s(24),
                apps_list_top + s(12),
                rail.width() - s(48),
                s(38),
            ),
        );
        let rail_btn_w = rail.width() - s(28);
        let sort_w = s(112).min((rail_btn_w - s(8)) / 2);
        place_row(
            rail.left + s(14),
            rail.bottom - s(48),
            rail_btn_w,
            s(36),
            s(8),
            &[
                (self.refresh, rail_btn_w - s(8) - sort_w),
                (self.sort_apps, sort_w),
            ],
        );
        place(self.uninstall, inside(hero, 22, 106, s(184), 36));

        let list_height = (review.bottom - list_top - bottom_pad).max(s(60));
        place(
            self.leftovers,
            Rect::new(
                review.left + s(14),
                list_top,
                review.width() - s(28),
                list_height,
            ),
        );
        place(
            self.clean,
            Rect::new(review.right - s(196), review.bottom - s(48), s(176), s(36)),
        );
        place(
            self.done,
            Rect::new(review.right - s(300), review.bottom - s(48), s(96), s(36)),
        );

        // Smart Clean mode layout
        let cat_top = rail.top + s(50);
        place(
            self.clean_cats,
            Rect::new(
                rail.left + s(8),
                cat_top,
                rail.width() - s(16),
                rail.bottom - cat_top - s(58),
            ),
        );
        place(
            self.clean_scan,
            Rect::new(
                rail.left + s(14),
                rail.bottom - s(48),
                rail.width() - s(28),
                s(36),
            ),
        );
        place_row(
            hero_btn_left,
            hero_btn_top,
            hero_width,
            hero_btn_h,
            hero_gap,
            &[
                (self.clean_run, s(166)),
                (self.clean_mode, s(156)),
                (self.clean_safe, s(108)),
                (self.clean_tool, s(122)),
            ],
        );
        place(
            self.clean_list,
            Rect::new(
                review.left + s(14),
                list_top,
                review.width() - s(28),
                (review.bottom - list_top - s(56)).max(s(60)),
            ),
        );
        place(
            self.clean_clear,
            Rect::new(review.left + s(18), review.bottom - s(46), s(138), s(34)),
        );
        place(
            self.clean_explore,
            Rect::new(review.right - s(162), review.bottom - s(46), s(144), s(34)),
        );

        // Disk Analyzer mode layout
        place(
            self.disk_drives,
            Rect::new(
                rail.left + s(8),
                cat_top,
                rail.width() - s(16),
                rail.bottom - cat_top - s(58),
            ),
        );
        place(
            self.disk_scan,
            Rect::new(
                rail.left + s(14),
                rail.bottom - s(48),
                rail.width() - s(28),
                s(36),
            ),
        );
        place_row(
            hero_btn_left,
            hero_btn_top,
            hero_width,
            hero_btn_h,
            hero_gap,
            &[
                (self.disk_up, s(62)),
                (self.disk_open, s(100)),
                (self.disk_folders, s(118)),
                (self.disk_files, s(108)),
                (self.disk_explore, s(130)),
                (self.disk_recycle, s(108)),
            ],
        );
        place(
            self.disk_list,
            Rect::new(
                review.left + s(14),
                list_top,
                review.width() - s(28),
                (review.bottom - list_top - s(16)).max(s(60)),
            ),
        );

        // System Repair mode layout
        place(
            self.repair_dll_input,
            inside(rail, 22, 60, rail.width() - s(98), 22),
        );
        place(
            self.repair_dll_btn,
            Rect::new(rail.right - s(68), rail.top + s(54), s(48), s(32)),
        );
        let repair_cat_top = rail.top + s(102);
        place(
            self.repair_cats,
            Rect::new(
                rail.left + s(8),
                repair_cat_top,
                rail.width() - s(16),
                rail.bottom - repair_cat_top - s(58),
            ),
        );
        place(
            self.repair_scan,
            Rect::new(
                rail.left + s(14),
                rail.bottom - s(48),
                rail.width() - s(28),
                s(36),
            ),
        );
        place_row(
            hero_btn_left,
            hero_btn_top,
            hero_width,
            hero_btn_h,
            hero_gap,
            &[
                (self.repair_run, s(164)),
                (self.repair_missing, s(104)),
                (self.repair_exe, s(132)),
                (self.repair_folder, s(112)),
            ],
        );
        place(
            self.repair_list,
            Rect::new(
                review.left + s(14),
                list_top,
                review.width() - s(28),
                (review.bottom - list_top - s(56)).max(s(60)),
            ),
        );
        place(
            self.repair_clear,
            Rect::new(review.left + s(18), review.bottom - s(46), s(138), s(34)),
        );
        place(
            self.repair_sfc,
            Rect::new(review.right - s(194), review.bottom - s(46), s(176), s(34)),
        );

        for lb in [
            self.apps,
            self.clean_cats,
            self.disk_drives,
            self.repair_cats,
            self.leftovers,
            self.clean_list,
            self.disk_list,
            self.repair_list,
        ] {
            lb.hide_horizontal_bar();
        }
    }

    pub fn invalidate_buttons(&self, before: Handle, after: Handle) {
        for button in self.buttons() {
            if button.0 == before || button.0 == after {
                unsafe { InvalidateRect(button.0, std::ptr::null(), 0) };
            }
        }
    }

    pub fn known_button(&self, window: Handle) -> Handle {
        if self.buttons().iter().any(|button| button.0 == window) {
            window
        } else {
            std::ptr::null_mut()
        }
    }

    fn buttons(&self) -> [Control; 39] {
        [
            self.mode_tabs[0],
            self.mode_tabs[1],
            self.mode_tabs[2],
            self.mode_tabs[3],
            self.admin,
            self.settings,
            self.refresh,
            self.sort_apps,
            self.uninstall,
            self.clean,
            self.done,
            self.clear,
            self.confirm,
            self.cancel,
            self.filters[0],
            self.filters[1],
            self.filters[2],
            self.clean_scan,
            self.clean_run,
            self.clean_mode,
            self.clean_safe,
            self.clean_clear,
            self.clean_explore,
            self.clean_tool,
            self.disk_scan,
            self.disk_up,
            self.disk_open,
            self.disk_folders,
            self.disk_files,
            self.disk_explore,
            self.disk_recycle,
            self.repair_dll_btn,
            self.repair_scan,
            self.repair_run,
            self.repair_missing,
            self.repair_exe,
            self.repair_folder,
            self.repair_clear,
            self.repair_sfc,
        ]
    }

    pub fn is_owner_drawn_button(id: u16) -> bool {
        matches!(
            id,
            MODE_APPS_ID
                | MODE_CLEAN_ID
                | MODE_ANALYZER_ID
                | MODE_REPAIR_ID
                | ADMIN_ID
                | REFRESH_ID
                | SORT_APPS_ID
                | SETTINGS_ID
                | UNINSTALL_ID
                | CLEAN_ID
                | DONE_ID
                | CLEAR_ID
                | ALL_ID
                | DESKTOP_ID
                | STORE_ID
                | CONFIRM_ID
                | CANCEL_ID
                | CLEAN_SCAN_ID
                | CLEAN_RUN_ID
                | CLEAN_MODE_ID
                | CLEAN_SAFE_ID
                | CLEAN_CLEAR_ID
                | CLEAN_EXPLORE_ID
                | CLEAN_TOOL_ID
                | DISK_SCAN_ID
                | DISK_UP_ID
                | DISK_OPEN_ID
                | DISK_FOLDERS_ID
                | DISK_FILES_ID
                | DISK_EXPLORE_ID
                | DISK_RECYCLE_ID
                | REPAIR_SCAN_ID
                | REPAIR_RUN_ID
                | REPAIR_MISSING_ID
                | REPAIR_EXE_ID
                | REPAIR_FOLDER_ID
                | REPAIR_DLL_BTN_ID
                | REPAIR_CLEAR_ID
                | REPAIR_SFC_ID
        )
    }
}

pub struct Appearance<'a> {
    pub theme: &'a Theme,
    pub fonts: &'a Fonts,
    pub layout: Layout,
    pub mode: Mode,
    pub filter: Filter,
    pub showing_files: bool,
    pub delete_mode: DeleteMode,
    pub elevated: bool,
    pub hovered: Handle,
    pub previous_hovered: Handle,
}

impl Appearance<'_> {
    fn hero_colors(&self) -> (Color, Color) {
        let t = self.theme;
        (mix(t.surface, t.glow, 0.50), t.surface)
    }

    pub fn paint(
        &self,
        window: Handle,
        motion: &Motion,
        has_rows: bool,
        reviewing: bool,
        status_text: &str,
    ) {
        let Layout {
            canvas,
            rail,
            hero,
            review,
            footer,
            mode_track,
            table_header,
            ..
        } = self.layout;
        let s = |v| self.layout.s(v);
        let t = self.theme;
        Canvas::paint(window, canvas.width(), canvas.height(), |c| {
            c.gradient(canvas, mix(t.background, t.glow, 0.64), t.background, true);

            // Segmented mode tab track
            c.glass(mode_track, s(12), t.border, t.field, t.field);

            // Main cards
            c.glass(rail, s(20), t.border, t.rail, t.rail);
            let (hero_top, hero_bottom) = self.hero_colors();
            let reveal = motion.lift(t.motion_enabled);
            c.glass(
                hero,
                s(20),
                mix(t.border, t.accent, reveal * 0.55),
                mix(hero_top, t.accent, reveal * 0.12),
                hero_bottom,
            );
            c.glass(review, s(20), t.border, t.surface, t.surface);

            if matches!(self.mode, Mode::Apps | Mode::SystemRepair) {
                c.glass(
                    Rect::new(
                        rail.left + s(14),
                        rail.top + s(48),
                        rail.width() - s(28),
                        s(44),
                    ),
                    s(12),
                    t.border,
                    t.field,
                    t.field,
                );
            }

            if has_rows {
                self.paint_table_header(c, table_header);
            } else {
                let bottom_pad = match self.mode {
                    Mode::Apps if reviewing => s(58),
                    Mode::SmartClean | Mode::SystemRepair => s(56),
                    _ => s(16),
                };
                let center = review.left + review.width() / 2;
                let middle = review.top + s(62) + (review.height() - s(62) - bottom_pad) / 2;
                let mark = Rect::new(center - s(25), middle - s(40), s(50), s(50));
                c.glass(mark, s(15), t.border, t.raised, t.surface);
                self.paint_checklist(c, mark);
            }

            // Footer divider, status text, and progress indicator
            let divider = Rect::new(footer.left, footer.top, footer.width(), 1);
            c.fill(divider, mix(t.background, t.border, 0.55));
            let text_area = Rect::new(
                footer.left + s(6),
                footer.top + s(5),
                footer.width() - s(12),
                s(20),
            );
            c.text(text_area, status_text, self.fonts.small, t.muted, false);

            if let Some(progress) = motion.progress(t.motion_enabled) {
                let bar_rail = Rect::new(
                    footer.left + s(6),
                    footer.bottom - s(6),
                    footer.width() - s(12),
                    s(3),
                );
                c.round(bar_rail, s(2), t.border);
                let bar = (bar_rail.width() / 4).max(1);
                c.round(
                    Rect::new(
                        bar_rail.left + ((bar_rail.width() - bar) as f32 * progress) as i32,
                        bar_rail.top,
                        bar,
                        bar_rail.height(),
                    ),
                    s(2),
                    t.accent,
                );
            }
        });
    }

    fn paint_table_header(&self, c: Canvas, rect: Rect) {
        let t = self.theme;
        let s = |v| self.layout.s(v);
        c.glass(
            rect,
            s(8),
            mix(t.surface, t.border, 0.7),
            mix(t.surface, t.field, 0.65),
            mix(t.surface, t.field, 0.65),
        );
        match self.mode {
            Mode::SmartClean => {
                c.text(
                    Rect::new(
                        rect.left + s(46),
                        rect.top,
                        rect.width() - s(280),
                        rect.height(),
                    ),
                    "ITEM & LOCATION",
                    self.fonts.small,
                    t.muted,
                    false,
                );
                c.text(
                    Rect::new(rect.right - s(230), rect.top, s(112), rect.height()),
                    "SAFETY",
                    self.fonts.small,
                    t.muted,
                    true,
                );
                c.text_right(
                    Rect::new(rect.right - s(114), rect.top, s(100), rect.height()),
                    "SIZE",
                    self.fonts.small,
                    t.muted,
                );
            }
            Mode::DiskAnalyzer => {
                c.text(
                    Rect::new(
                        rect.left + s(48),
                        rect.top,
                        rect.width() - s(270),
                        rect.height(),
                    ),
                    "NAME & PATH",
                    self.fonts.small,
                    t.muted,
                    false,
                );
                c.text(
                    Rect::new(rect.right - s(220), rect.top, s(106), rect.height()),
                    "SHARE",
                    self.fonts.small,
                    t.muted,
                    true,
                );
                c.text_right(
                    Rect::new(rect.right - s(112), rect.top, s(98), rect.height()),
                    "SIZE",
                    self.fonts.small,
                    t.muted,
                );
            }
            Mode::Apps => {
                c.text(
                    Rect::new(
                        rect.left + s(16),
                        rect.top,
                        rect.width() - s(130),
                        rect.height(),
                    ),
                    "CATEGORY & LOCATION",
                    self.fonts.small,
                    t.muted,
                    false,
                );
                c.text_right(
                    Rect::new(rect.right - s(112), rect.top, s(98), rect.height()),
                    "SIZE",
                    self.fonts.small,
                    t.muted,
                );
            }
            Mode::SystemRepair => {
                c.text(
                    Rect::new(
                        rect.left + s(46),
                        rect.top,
                        rect.width() - s(220),
                        rect.height(),
                    ),
                    "COMPONENT & DIAGNOSTICS",
                    self.fonts.small,
                    t.muted,
                    false,
                );
                c.text_right(
                    Rect::new(rect.right - s(156), rect.top, s(142), rect.height()),
                    "STATUS",
                    self.fonts.small,
                    t.muted,
                );
            }
        }
    }

    fn paint_checklist(&self, canvas: Canvas, box_: Rect) {
        let s = |v| self.layout.s(v);
        for y in [14, 23, 32] {
            canvas.round(
                Rect::new(box_.left + s(13), box_.top + s(y), s(4), s(4)),
                s(2),
                self.theme.accent,
            );
            canvas.round(
                Rect::new(box_.left + s(21), box_.top + s(y), s(16), s(3)),
                s(2),
                self.theme.muted,
            );
        }
    }

    pub fn draw_label(&self, item: &DrawItem, motion: &Motion) {
        let t = self.theme;
        let id = item.id as u16;
        let canvas = Canvas(item.dc);
        let main = matches!(id, NAME_ID | APPS_LABEL_ID | REVIEW_ID | EMPTY_TITLE_ID);
        let font = match id {
            NAME_ID => self.fonts.app_title,
            APPS_LABEL_ID | REVIEW_ID | EMPTY_TITLE_ID => self.fonts.heading,
            COUNT_ID => self.fonts.small,
            _ => self.fonts.body,
        };
        let color = if main { t.text } else { t.muted };
        let backdrop = self.backdrop(id, item.bounds.height(), motion);
        canvas.gradient(item.bounds, backdrop.0, backdrop.1, true);
        let mut bounds = item.bounds;
        if matches!(id, NAME_ID | DETAILS_ID) {
            let offset = (self.layout.s(7) as f32 * motion.lift(t.motion_enabled)).round() as i32;
            bounds.left += offset;
        }
        let label = Control(item.control).read_text();
        if id == DETAILS_ID {
            canvas.description(bounds, &label, font, color);
        } else {
            canvas.text(
                bounds,
                &label,
                font,
                color,
                matches!(
                    id,
                    COUNT_ID | EMPTY_TITLE_ID | EMPTY_HELP_ID | SEARCH_EMPTY_ID
                ),
            );
        }
    }

    fn backdrop(&self, id: u16, height: i32, motion: &Motion) -> (Color, Color) {
        let t = self.theme;
        let s = |v| self.layout.s(v);
        let segment = |start, end, y: i32, total: i32| {
            let stop = |n| mix(start, end, (n as f32 / total.max(1) as f32).clamp(0.0, 1.0));
            (stop(y), stop(y + height))
        };
        match id {
            MODE_APPS_ID | MODE_CLEAN_ID | MODE_ANALYZER_ID | MODE_REPAIR_ID => (t.field, t.field),
            SETTINGS_ID | ADMIN_ID => segment(
                mix(t.background, t.glow, 0.64),
                t.background,
                s(13),
                self.layout.canvas.height(),
            ),
            NAME_ID | DETAILS_ID | UNINSTALL_ID | CONFIRM_ID | CANCEL_ID | CLEAN_RUN_ID
            | CLEAN_MODE_ID | CLEAN_SAFE_ID | CLEAN_TOOL_ID | DISK_UP_ID | DISK_OPEN_ID
            | DISK_FOLDERS_ID | DISK_FILES_ID | DISK_EXPLORE_ID | DISK_RECYCLE_ID
            | REPAIR_RUN_ID | REPAIR_MISSING_ID | REPAIR_EXE_ID | REPAIR_FOLDER_ID => {
                let (start, end) = self.hero_colors();
                let y = match id {
                    NAME_ID => 14,
                    DETAILS_ID => 52,
                    _ => 106,
                };
                segment(
                    mix(start, t.accent, motion.lift(t.motion_enabled) * 0.12),
                    end,
                    s(y),
                    self.layout.hero.height(),
                )
            }
            REVIEW_ID | REVIEW_HELP_ID | EMPTY_TITLE_ID | EMPTY_HELP_ID | CLEAN_ID | DONE_ID
            | CLEAN_CLEAR_ID | CLEAN_EXPLORE_ID | REPAIR_CLEAR_ID | REPAIR_SFC_ID => {
                (t.surface, t.surface)
            }
            CLEAR_ID | REPAIR_DLL_BTN_ID => (t.field, t.field),
            _ => (t.rail, t.rail),
        }
    }

    pub fn draw_button(&self, item: &DrawItem, motion: &Motion) {
        let t = self.theme;
        let canvas = Canvas(item.dc);
        let id = item.id as u16;
        let inactive = item.state & DISABLED != 0;
        let pressed = item.state & SELECTED != 0;
        let progress = motion.hover_progress(t.motion_enabled);
        let hot = if inactive {
            0.0
        } else if self.hovered == item.control {
            progress
        } else if self.previous_hovered == item.control {
            1.0 - progress
        } else {
            0.0
        };
        let focused = item.state & FOCUSED != 0;
        let active_pill = (self.mode == Mode::Apps && self.filter.control() == id)
            || self.mode.control() == id
            || (id == DISK_FOLDERS_ID && !self.showing_files)
            || (id == DISK_FILES_ID && self.showing_files);
        let is_primary_scan = matches!(
            id,
            CLEAN_SCAN_ID | DISK_SCAN_ID | REFRESH_ID | REPAIR_SCAN_ID | REPAIR_RUN_ID
        );
        let destructive = matches!(
            id,
            UNINSTALL_ID | CLEAN_ID | CONFIRM_ID | CLEAN_RUN_ID | DISK_RECYCLE_ID
        ) || (id == CLEAN_MODE_ID && self.delete_mode == DeleteMode::Permanent);
        let admin_highlight = id == ADMIN_ID && self.elevated;
        let colors = self.backdrop(id, item.bounds.height(), motion);
        canvas.gradient(item.bounds, colors.0, colors.1, true);
        let is_mode_tab = matches!(
            id,
            MODE_APPS_ID | MODE_CLEAN_ID | MODE_ANALYZER_ID | MODE_REPAIR_ID
        );
        let base = if inactive && active_pill {
            mix(t.surface, t.accent, 0.30)
        } else if inactive {
            mix(t.surface, t.raised, 0.18)
        } else if active_pill {
            t.accent
        } else if admin_highlight {
            mix(t.surface, t.success, 0.22)
        } else if destructive {
            mix(t.surface, t.danger, 0.20 + hot * 0.22)
        } else if is_primary_scan {
            mix(t.raised, t.accent, 0.18 + hot * 0.24)
        } else if is_mode_tab {
            mix(t.field, t.raised, hot * 0.85)
        } else {
            mix(t.raised, t.accent, hot * 0.24)
        };
        let base = if pressed {
            mix(base, t.background, 0.24)
        } else {
            base
        };
        let rim = if inactive && active_pill {
            mix(t.border, t.accent, 0.72)
        } else if inactive {
            mix(t.surface, t.border, 0.45)
        } else if focused || active_pill {
            t.accent
        } else if admin_highlight {
            t.success
        } else if destructive {
            mix(t.border, t.danger, 0.55)
        } else if is_primary_scan {
            mix(t.border, t.accent, 0.5)
        } else if is_mode_tab && hot < 0.05 {
            t.field
        } else {
            t.border
        };
        let color = if inactive && active_pill {
            t.text
        } else if inactive {
            t.muted
        } else if active_pill {
            t.ink
        } else {
            t.text
        };
        let margin = self.layout.s(2).max(1);
        let area = item.bounds.inset(margin);
        let radius = if matches!(id, CLEAR_ID | REPAIR_DLL_BTN_ID) || is_mode_tab {
            self.layout.s(9)
        } else {
            self.layout.s(10)
        };
        canvas.glass(
            area,
            radius,
            mix(rim, t.accent, hot * 0.5),
            base,
            mix(base, t.background, if active_pill { 0.05 } else { 0.12 }),
        );
        if focused {
            canvas.glass(
                area.inset(self.layout.s(3)),
                radius.saturating_sub(3),
                t.accent,
                base,
                base,
            );
        }
        let title = Control(item.control).read_text();
        let font = if active_pill || is_primary_scan {
            self.fonts.body_bold
        } else {
            self.fonts.body
        };
        canvas.text(
            item.bounds.inset(margin + 2),
            &title.replace('&', ""),
            font,
            color,
            true,
        );
    }

    pub fn draw_app(
        &self,
        item: &DrawItem,
        app: Option<&App>,
        icon: Option<&icons::Icon>,
        size: Option<(u64, bool)>,
        sizing: bool,
    ) {
        let t = self.theme;
        let canvas = Canvas(item.dc);
        let s = |v| self.layout.s(v);
        canvas.fill(item.bounds, t.rail);
        let Some(app) = app else { return };
        let selected = item.state & SELECTED != 0;
        let focused = item.state & FOCUSED != 0;
        let card = item.bounds.inset(s(4));
        if selected || focused {
            let rim = if focused { t.accent } else { t.border };
            canvas.glass(card, s(12), rim, mix(t.raised, t.accent, 0.16), t.raised);
            canvas.round(
                Rect::new(
                    card.left + s(2),
                    card.top + s(11),
                    s(3),
                    card.height() - s(22),
                ),
                s(2),
                t.accent,
            );
        }
        let icon_rect = Rect::new(card.left + s(11), card.top + s(8), s(32), s(32));
        if let Some(icon) = icon {
            icons::draw(icon.raw(), canvas.0, icon_rect.left, icon_rect.top, s(32));
        } else {
            canvas.glass(icon_rect, s(9), t.border, t.raised, t.surface);
            let badge: String = app
                .name
                .chars()
                .find(|ch| ch.is_alphanumeric())
                .map(|ch| ch.to_uppercase().collect())
                .unwrap_or_else(|| "A".to_owned());
            canvas.text(icon_rect, &badge, self.fonts.heading, t.accent, true);
        }
        let size_w = s(82);
        let text_left = card.left + s(54);
        let right_edge = card.right - s(10);
        let text_w = (right_edge - size_w - s(6) - text_left).max(s(60));
        let label = Rect::new(text_left, card.top + s(4), text_w, s(20));
        canvas.text(label, &app.name, self.fonts.body_bold, t.text, false);
        canvas.text(
            Rect::new(label.left, label.bottom, label.width(), s(17)),
            copy::app_type(app),
            self.fonts.small,
            t.muted,
            false,
        );
        let size_rect = Rect::new(
            right_edge - size_w,
            card.top + (card.height() - s(20)) / 2,
            size_w,
            s(20),
        );
        match size {
            Some((bytes, is_estimate)) if bytes > 0 => {
                let text = if is_estimate {
                    format!("~{}", copy::format_bytes(bytes))
                } else {
                    copy::format_bytes(bytes)
                };
                let color = if bytes >= 1024 * 1024 * 1024 {
                    t.accent
                } else {
                    t.text
                };
                canvas.text_right(size_rect, &text, self.fonts.small, color);
            }
            Some(_) => {
                canvas.text_right(size_rect, "—", self.fonts.small, t.muted);
            }
            None if sizing => {
                canvas.text_right(size_rect, "…", self.fonts.small, t.muted);
            }
            None => {
                canvas.text_right(size_rect, "—", self.fonts.small, t.muted);
            }
        }
    }

    pub fn draw_category(&self, item: &DrawItem, row: Option<&CleanCategoryRow>) {
        let t = self.theme;
        let canvas = Canvas(item.dc);
        let s = |v| self.layout.s(v);
        canvas.fill(item.bounds, t.rail);
        let Some(row) = row else { return };
        let selected = item.state & SELECTED != 0;
        let focused = item.state & FOCUSED != 0;
        let card = item.bounds.inset(s(3));
        if selected || focused {
            let rim = if focused { t.accent } else { t.border };
            canvas.glass(card, s(12), rim, mix(t.raised, t.accent, 0.16), t.raised);
            canvas.round(
                Rect::new(
                    card.left + s(2),
                    card.top + s(11),
                    s(3),
                    card.height() - s(22),
                ),
                s(2),
                t.accent,
            );
        }
        let dot_color = match row.category {
            None => t.accent,
            Some(CleanCategory::System) => t.info,
            Some(CleanCategory::AppCache) => t.success,
            Some(CleanCategory::DevCache) => t.warning,
            Some(CleanCategory::ProjectBuild) => t.accent,
            Some(CleanCategory::Duplicates) => t.danger,
        };
        let dot = Rect::new(card.left + s(12), card.top + s(16), s(8), s(8));
        canvas.round(dot, s(4), dot_color);

        let title = row
            .category
            .map_or(copy::CLEAN_ALL_CATEGORIES, copy::clean_category);
        let size_str = copy::format_bytes(row.bytes);
        let subtitle = format!("{} item(s)", row.count);
        let size_w = s(78);
        let label = Rect::new(
            card.left + s(28),
            card.top + s(7),
            (card.width() - s(40) - size_w).max(s(60)),
            s(20),
        );
        canvas.text(
            label,
            title,
            if selected {
                self.fonts.body_bold
            } else {
                self.fonts.body
            },
            t.text,
            false,
        );
        canvas.text(
            Rect::new(label.left, label.bottom, label.width(), s(16)),
            &subtitle,
            self.fonts.small,
            t.muted,
            false,
        );
        canvas.text_right(
            Rect::new(card.right - s(12) - size_w, card.top + s(7), size_w, s(20)),
            &size_str,
            self.fonts.body_bold,
            if row.bytes > 0 { dot_color } else { t.muted },
        );
    }

    pub fn draw_drive(&self, item: &DrawItem, drive: Option<&DriveInfo>) {
        let t = self.theme;
        let canvas = Canvas(item.dc);
        let s = |v| self.layout.s(v);
        canvas.fill(item.bounds, t.rail);
        let Some(drive) = drive else { return };
        let selected = item.state & SELECTED != 0;
        let focused = item.state & FOCUSED != 0;
        let card = item.bounds.inset(s(4));
        let rim = if focused {
            t.accent
        } else if selected {
            mix(t.border, t.accent, 0.55)
        } else {
            mix(t.rail, t.border, 0.45)
        };
        let top = if selected || focused {
            mix(t.raised, t.accent, 0.16)
        } else {
            t.surface
        };
        canvas.glass(card, s(12), rim, top, t.surface);
        if selected || focused {
            canvas.round(
                Rect::new(
                    card.left + s(2),
                    card.top + s(12),
                    s(3),
                    card.height() - s(24),
                ),
                s(2),
                t.accent,
            );
        }
        let ratio = drive.used_ratio();
        let accent = if ratio >= 0.85 { t.danger } else { t.accent };
        let badge = Rect::new(card.left + s(12), card.top + s(10), s(34), s(28));
        canvas.glass(
            badge,
            s(8),
            mix(t.border, accent, 0.5),
            mix(t.field, accent, 0.16),
            t.field,
        );
        canvas.text(
            badge,
            &format!("{}:", drive.letter),
            self.fonts.body_bold,
            accent,
            true,
        );
        let heading = if drive.label.is_empty() {
            "Local Disk"
        } else {
            &drive.label
        };
        let pct = format!("{}%", (ratio * 100.0).round() as i32);
        let label_left = badge.right + s(10);
        let pct_w = s(40);
        let label = Rect::new(
            label_left,
            card.top + s(7),
            (card.right - s(12) - pct_w - label_left).max(s(40)),
            s(19),
        );
        canvas.text(label, heading, self.fonts.body_bold, t.text, false);
        canvas.text_right(
            Rect::new(card.right - s(12) - pct_w, card.top + s(7), pct_w, s(19)),
            &pct,
            self.fonts.small,
            accent,
        );
        let metrics = format!(
            "{} / {} ({} free)",
            copy::format_bytes(drive.used_bytes()),
            copy::format_bytes(drive.total_bytes),
            copy::format_bytes(drive.free_bytes)
        );
        canvas.text(
            Rect::new(
                label_left,
                label.bottom,
                card.right - s(12) - label_left,
                s(15),
            ),
            &metrics,
            self.fonts.small,
            t.muted,
            false,
        );
        let bar_bg = Rect::new(
            card.left + s(12),
            card.bottom - s(13),
            card.width() - s(24),
            s(6),
        );
        canvas.round(bar_bg, s(3), t.field);
        let fill_w = ((bar_bg.width() as f32) * ratio).round() as i32;
        if fill_w > 0 {
            canvas.round(
                Rect::new(bar_bg.left, bar_bg.top, fill_w.max(s(6)), bar_bg.height()),
                s(3),
                accent,
            );
        }
    }

    pub fn draw_clean_item(&self, item: &DrawItem, entry: Option<&CleanItem>, checked: bool) {
        let t = self.theme;
        let canvas = Canvas(item.dc);
        let s = |v| self.layout.s(v);
        canvas.fill(item.bounds, t.surface);
        let Some(entry) = entry else { return };
        let selected = item.state & SELECTED != 0;
        let focused = item.state & FOCUSED != 0;
        let card = item.bounds.inset(s(3));
        let bg = if selected || focused {
            mix(t.raised, t.accent, 0.14)
        } else {
            mix(t.surface, t.raised, 0.28)
        };
        let rim = if focused {
            t.accent
        } else if checked {
            mix(t.border, t.accent, 0.55)
        } else {
            mix(t.surface, t.border, 0.55)
        };
        canvas.glass(card, s(10), rim, bg, bg);

        let cb_size = s(18);
        let cb = Rect::new(
            card.left + s(12),
            card.top + (card.height() - cb_size) / 2,
            cb_size,
            cb_size,
        );
        canvas.checkbox(cb, checked, t);

        let size_w = s(92);
        let pill_w = s(104);
        let text_left = cb.right + s(12);
        let right_edge = card.right - s(14);
        let text_w = (right_edge - size_w - pill_w - s(24) - text_left).max(s(80));

        canvas.text(
            Rect::new(text_left, card.top + s(7), text_w, s(20)),
            &entry.title,
            self.fonts.body_bold,
            t.text,
            false,
        );
        canvas.path_text(
            Rect::new(text_left, card.top + s(27), text_w, s(16)),
            &entry.path_display,
            self.fonts.small,
            t.muted,
        );

        let pill_color = match entry.safety {
            SafetyLevel::Safe => t.success,
            SafetyLevel::Review => t.warning,
            SafetyLevel::SystemTool => t.info,
        };
        let pill_text = if entry.requires_admin && entry.safety != SafetyLevel::SystemTool {
            format!("{} · Admin", copy::safety_label(entry.safety))
        } else {
            copy::safety_label(entry.safety).to_owned()
        };
        let pill_rect = Rect::new(
            right_edge - size_w - pill_w - s(10),
            card.top + (card.height() - s(24)) / 2,
            pill_w,
            s(24),
        );
        canvas.pill(
            pill_rect,
            &pill_text,
            self.fonts.small,
            mix(t.surface, pill_color, 0.16),
            mix(t.surface, pill_color, 0.55),
            pill_color,
        );

        canvas.text_right(
            Rect::new(
                right_edge - size_w,
                card.top + (card.height() - s(22)) / 2,
                size_w,
                s(22),
            ),
            &copy::format_bytes(entry.bytes),
            self.fonts.body_bold,
            t.text,
        );
    }

    pub fn draw_disk_entry(&self, item: &DrawItem, entry: Option<&AnalyzerEntry>) {
        let t = self.theme;
        let canvas = Canvas(item.dc);
        let s = |v| self.layout.s(v);
        canvas.fill(item.bounds, t.surface);
        let Some(entry) = entry else { return };
        let selected = item.state & SELECTED != 0;
        let focused = item.state & FOCUSED != 0;
        let card = item.bounds.inset(s(3));
        let bg = if selected || focused {
            mix(t.raised, t.accent, 0.14)
        } else {
            mix(t.surface, t.raised, 0.28)
        };
        let rim = if focused {
            t.accent
        } else if selected {
            t.border
        } else {
            mix(t.surface, t.border, 0.55)
        };
        canvas.glass(card, s(10), rim, bg, bg);

        let (badge_color, badge_text) = match entry.protection {
            PathProtection::SystemLocked => (t.danger, "!"),
            PathProtection::ContainerOnly => (t.warning, "D"),
            PathProtection::Deletable if entry.is_dir => (t.info, "D"),
            PathProtection::Deletable => (t.warning, "F"),
        };
        let badge = Rect::new(
            card.left + s(12),
            card.top + (card.height() - s(28)) / 2,
            s(28),
            s(28),
        );
        canvas.glass(
            badge,
            s(8),
            mix(t.surface, badge_color, 0.55),
            mix(t.surface, badge_color, 0.16),
            mix(t.surface, badge_color, 0.10),
        );
        canvas.text(badge, badge_text, self.fonts.body_bold, badge_color, true);

        let size_w = s(92);
        let share_w = s(96);
        let pill_w = if entry.protection == PathProtection::Deletable {
            0
        } else {
            s(92)
        };
        let pill_gap = if pill_w > 0 { s(10) } else { 0 };
        let right_edge = card.right - s(14);
        let text_left = badge.right + s(12);
        let text_w =
            (right_edge - size_w - share_w - pill_w - pill_gap - s(24) - text_left).max(s(80));

        canvas.text(
            Rect::new(text_left, card.top + s(7), text_w, s(20)),
            &entry.name,
            self.fonts.body_bold,
            t.text,
            false,
        );
        canvas.path_text(
            Rect::new(text_left, card.top + s(27), text_w, s(16)),
            &entry.path.to_string_lossy(),
            self.fonts.small,
            t.muted,
        );

        let share_left = right_edge - size_w - share_w - s(10);
        if pill_w > 0 {
            let (pill_label, pill_color) = match entry.protection {
                PathProtection::SystemLocked => (copy::BADGE_PROTECTED, t.danger),
                PathProtection::ContainerOnly => (copy::BADGE_OPEN_ONLY, t.warning),
                PathProtection::Deletable => ("", t.muted),
            };
            let pill_rect = Rect::new(
                share_left - pill_gap - pill_w,
                card.top + (card.height() - s(24)) / 2,
                pill_w,
                s(24),
            );
            canvas.pill(
                pill_rect,
                pill_label,
                self.fonts.small,
                mix(t.surface, pill_color, 0.16),
                mix(t.surface, pill_color, 0.55),
                pill_color,
            );
        }
        let share_str = format!("{:.1}%", entry.share_percent);
        canvas.text_right(
            Rect::new(share_left, card.top + s(10), share_w, s(16)),
            &share_str,
            self.fonts.small,
            t.muted,
        );
        let bar_bg = Rect::new(share_left, card.top + s(30), share_w, s(6));
        canvas.round(bar_bg, s(3), t.field);
        let ratio = (entry.share_percent / 100.0).clamp(0.0, 1.0);
        let fill_w = ((bar_bg.width() as f32) * ratio).round() as i32;
        if fill_w > 0 {
            let fill_color = if ratio >= 0.4 { t.danger } else { t.accent };
            canvas.round(
                Rect::new(bar_bg.left, bar_bg.top, fill_w.max(s(4)), bar_bg.height()),
                s(3),
                fill_color,
            );
        }

        canvas.text_right(
            Rect::new(
                right_edge - size_w,
                card.top + (card.height() - s(22)) / 2,
                size_w,
                s(22),
            ),
            &copy::format_bytes(entry.bytes),
            self.fonts.body_bold,
            t.text,
        );
    }

    pub fn draw_leftover_item(
        &self,
        item: &DrawItem,
        kind: Kind,
        location: &str,
        bytes: Option<u64>,
        show_checkbox: bool,
        checked: bool,
    ) {
        let t = self.theme;
        let canvas = Canvas(item.dc);
        let s = |v| self.layout.s(v);
        canvas.fill(item.bounds, t.surface);
        let selected = item.state & SELECTED != 0;
        let focused = item.state & FOCUSED != 0;
        let card = item.bounds.inset(s(3));
        let bg = if selected || focused {
            mix(t.raised, t.accent, 0.14)
        } else {
            mix(t.surface, t.raised, 0.28)
        };
        let rim = if focused {
            t.accent
        } else if show_checkbox && checked {
            mix(t.border, t.accent, 0.55)
        } else {
            mix(t.surface, t.border, 0.55)
        };
        canvas.glass(card, s(10), rim, bg, bg);

        let mut left = card.left + s(12);
        if show_checkbox {
            let cb_size = s(18);
            let cb = Rect::new(
                left,
                card.top + (card.height() - cb_size) / 2,
                cb_size,
                cb_size,
            );
            canvas.checkbox(cb, checked, t);
            left = cb.right + s(12);
        }

        let pill_w = s(142);
        let pill_color = match kind {
            Kind::Cache => t.success,
            Kind::AndroidData => t.warning,
            Kind::RegistrySettings => t.info,
            Kind::Shortcut => t.accent,
            Kind::InstalledFiles => t.danger,
            Kind::AppData => t.muted,
        };
        let pill_rect = Rect::new(left, card.top + (card.height() - s(24)) / 2, pill_w, s(24));
        canvas.pill(
            pill_rect,
            copy::category(kind),
            self.fonts.small,
            mix(t.surface, pill_color, 0.16),
            mix(t.surface, pill_color, 0.55),
            pill_color,
        );
        let size_w = s(92);
        let right_edge = card.right - s(14);
        let path_left = pill_rect.right + s(12);
        canvas.path_text(
            Rect::new(
                path_left,
                card.top + (card.height() - s(20)) / 2,
                (right_edge - size_w - s(10) - path_left).max(s(80)),
                s(20),
            ),
            location,
            self.fonts.small,
            t.text,
        );
        let size_rect = Rect::new(
            right_edge - size_w,
            card.top + (card.height() - s(20)) / 2,
            size_w,
            s(20),
        );
        match bytes {
            Some(value) if value > 0 => {
                let color = if value >= 1024 * 1024 * 1024 {
                    t.accent
                } else {
                    t.text
                };
                canvas.text_right(
                    size_rect,
                    &copy::format_bytes(value),
                    self.fonts.body_bold,
                    color,
                );
            }
            _ => {
                canvas.text_right(size_rect, "—", self.fonts.small, t.muted);
            }
        }
    }

    pub fn draw_repair_category(&self, item: &DrawItem, row: Option<&RepairCategoryRow>) {
        let t = self.theme;
        let canvas = Canvas(item.dc);
        let s = |v| self.layout.s(v);
        canvas.fill(item.bounds, t.rail);
        let Some(row) = row else { return };
        let selected = item.state & SELECTED != 0;
        let focused = item.state & FOCUSED != 0;
        let card = item.bounds.inset(s(3));
        if selected || focused {
            let rim = if focused { t.accent } else { t.border };
            canvas.glass(card, s(12), rim, mix(t.raised, t.accent, 0.16), t.raised);
            canvas.round(
                Rect::new(
                    card.left + s(2),
                    card.top + s(11),
                    s(3),
                    card.height() - s(22),
                ),
                s(2),
                t.accent,
            );
        }
        let dot_color = match row.category {
            None => t.accent,
            Some(RepairCategory::Runtimes) => t.info,
            Some(RepairCategory::DirectX) => t.warning,
            Some(RepairCategory::SystemDlls) => t.danger,
            Some(RepairCategory::AppScan) => t.success,
        };
        let dot = Rect::new(card.left + s(12), card.top + s(16), s(8), s(8));
        canvas.round(dot, s(4), dot_color);

        let title = row
            .category
            .map_or(copy::REPAIR_ALL_CATEGORIES, copy::repair_category);
        let subtitle = if row.issues > 0 {
            format!("{} item(s) • {} need action", row.total, row.issues)
        } else {
            format!("{} item(s)", row.total)
        };
        let badge_w = s(44);
        let label = Rect::new(
            card.left + s(28),
            card.top + s(7),
            (card.width() - s(40) - badge_w).max(s(60)),
            s(20),
        );
        canvas.text(
            label,
            title,
            if selected {
                self.fonts.body_bold
            } else {
                self.fonts.body
            },
            t.text,
            false,
        );
        canvas.text(
            Rect::new(label.left, label.bottom, label.width(), s(16)),
            &subtitle,
            self.fonts.small,
            if row.issues > 0 { t.warning } else { t.muted },
            false,
        );
        let count_text = if row.issues > 0 {
            row.issues.to_string()
        } else {
            row.total.to_string()
        };
        canvas.text_right(
            Rect::new(
                card.right - s(12) - badge_w,
                card.top + s(7),
                badge_w,
                s(20),
            ),
            &count_text,
            self.fonts.body_bold,
            if row.issues > 0 { t.danger } else { t.muted },
        );
    }

    pub fn draw_repair_item(&self, item: &DrawItem, entry: Option<&RepairItem>, checked: bool) {
        let t = self.theme;
        let canvas = Canvas(item.dc);
        let s = |v| self.layout.s(v);
        canvas.fill(item.bounds, t.surface);
        let Some(entry) = entry else { return };
        let selected = item.state & SELECTED != 0;
        let focused = item.state & FOCUSED != 0;
        let card = item.bounds.inset(s(3));
        let bg = if selected || focused {
            mix(t.raised, t.accent, 0.14)
        } else {
            mix(t.surface, t.raised, 0.28)
        };
        let rim = if focused {
            t.accent
        } else if checked {
            mix(t.border, t.accent, 0.55)
        } else {
            mix(t.surface, t.border, 0.55)
        };
        canvas.glass(card, s(10), rim, bg, bg);

        let cb_size = s(18);
        let cb = Rect::new(
            card.left + s(12),
            card.top + (card.height() - cb_size) / 2,
            cb_size,
            cb_size,
        );
        canvas.checkbox(cb, checked, t);

        let pill_w = s(138);
        let right_edge = card.right - s(14);
        let text_left = cb.right + s(12);
        let text_w = (right_edge - pill_w - s(14) - text_left).max(s(80));

        canvas.text(
            Rect::new(text_left, card.top + s(7), text_w, s(20)),
            &entry.title,
            self.fonts.body_bold,
            t.text,
            false,
        );
        let sub = format!("{}  •  {}", entry.status_note, entry.detail);
        canvas.text(
            Rect::new(text_left, card.top + s(27), text_w, s(16)),
            &sub,
            self.fonts.small,
            t.muted,
            false,
        );

        let pill_color = match entry.action {
            RepairAction::InfoOnly => t.muted,
            _ => match entry.status {
                RepairStatus::Missing => t.danger,
                RepairStatus::Incomplete => t.warning,
            },
        };
        let pill_text = if entry.action == RepairAction::InfoOnly {
            "Manual · Info".to_owned()
        } else if entry.requires_admin {
            format!("{} · Admin", copy::repair_status_label(entry.status))
        } else {
            copy::repair_status_label(entry.status).to_owned()
        };
        let pill_rect = Rect::new(
            right_edge - pill_w,
            card.top + (card.height() - s(24)) / 2,
            pill_w,
            s(24),
        );
        canvas.pill(
            pill_rect,
            &pill_text,
            self.fonts.small,
            mix(t.surface, pill_color, 0.16),
            mix(t.surface, pill_color, 0.55),
            pill_color,
        );
    }
}
