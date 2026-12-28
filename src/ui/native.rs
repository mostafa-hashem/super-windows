use std::io;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use crate::win::{Handle, from_wide, icons, wide};

pub const CLOSE: u32 = 0x0010;
pub const DESTROY: u32 = 0x0002;
pub const SIZE: u32 = 0x0005;
pub const MIN_MAX: u32 = 0x0024;
pub const PAINT: u32 = 0x000f;
pub const ERASE: u32 = 0x0014;
pub const SETTINGS_CHANGED: u32 = 0x001a;
pub const DRAW_ITEM: u32 = 0x002b;
pub const COLOR_EDIT: u32 = 0x0133;
pub const COLOR_LIST: u32 = 0x0134;
pub const COLOR_BTN: u32 = 0x0135;
pub const COLOR_STATIC: u32 = 0x0138;
pub const COMMAND: u32 = 0x0111;
pub const TIMER: u32 = 0x0113;
pub const FONT: u32 = 0x0030;
pub const TAB: u32 = 0x0001_0000;
pub const SCROLL_Y: u32 = 0x0020_0000;
pub const LIST_NOTIFY: u32 = 1;
pub const LIST_CHANGED: u16 = 1;
pub const LIST_DBLCLK: u16 = 2;
pub const EDIT_CHANGED: u16 = 0x0300;
pub const BUTTON_CLICKED: u16 = 0;
pub const SELECTED: u32 = 1;
pub const DISABLED: u32 = 4;
pub const FOCUSED: u32 = 0x10;

#[repr(C)]
pub struct DrawItem {
    kind: u32,
    pub id: u32,
    pub index: u32,
    action: u32,
    pub state: u32,
    pub control: Handle,
    pub dc: Handle,
    pub bounds: super::glass::Rect,
    data: usize,
}

#[repr(C)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
pub struct MinMax {
    reserved: Point,
    max_size: Point,
    max_pos: Point,
    pub min_track: Point,
    max_track: Point,
}

#[repr(C)]
struct WindowClass {
    style: u32,
    procedure: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    name: *const u16,
}

#[repr(C)]
struct Message {
    window: Handle,
    msg: u32,
    w: usize,
    l: isize,
    time: u32,
    point: Point,
    private: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        parameter: Handle,
    ) -> Handle;
    fn ShowWindow(window: Handle, show: i32) -> i32;
    fn IsIconic(window: Handle) -> i32;
    pub fn DestroyWindow(window: Handle) -> i32;
    fn GetMessageW(message: *mut Message, window: Handle, first: u32, last: u32) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn IsDialogMessageW(window: Handle, message: *mut Message) -> i32;
    pub fn DefWindowProcW(window: Handle, message: u32, w: usize, l: isize) -> isize;
    pub fn PostQuitMessage(code: i32);
    pub fn SetTimer(window: Handle, id: usize, interval: u32, callback: Handle) -> usize;
    pub fn KillTimer(window: Handle, id: usize) -> i32;
    fn SetWindowTextW(window: Handle, text: *const u16) -> i32;
    fn GetWindowTextW(window: Handle, text: *mut u16, length: i32) -> i32;
    fn MoveWindow(window: Handle, x: i32, y: i32, w: i32, h: i32, repaint: i32) -> i32;
    fn EnableWindow(window: Handle, enable: i32) -> i32;
    fn IsWindowEnabled(window: Handle) -> i32;
    fn LoadCursorW(instance: Handle, cursor: *const u16) -> Handle;
    fn MessageBoxW(window: Handle, message: *const u16, caption: *const u16, style: u32) -> i32;
    fn SetProcessDPIAware() -> i32;
    fn GetDpiForSystem() -> u32;
    fn SetFocus(window: Handle) -> Handle;
    fn SendMessageW(window: Handle, message: u32, w: usize, l: isize) -> isize;
    fn GetClientRect(window: Handle, rectangle: *mut [i32; 4]) -> i32;
    fn GetCursorPos(point: *mut Point) -> i32;
    fn WindowFromPoint(point: Point) -> Handle;
    fn GetWindowTextLengthW(window: Handle) -> i32;
    fn ShowScrollBar(window: Handle, bar: i32, show: i32) -> i32;
    fn GetKeyState(key: i32) -> i16;
    fn GetParent(window: Handle) -> Handle;
    fn FillRect(dc: Handle, rect: *const super::glass::Rect, brush: Handle) -> i32;
    fn RedrawWindow(
        window: Handle,
        rect: *const super::glass::Rect,
        region: Handle,
        flags: u32,
    ) -> i32;
}

#[link(name = "uxtheme")]
unsafe extern "system" {
    fn SetWindowTheme(window: Handle, application: *const u16, sublist: *const u16) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn LoadLibraryW(name: *const u16) -> Handle;
    fn GetProcAddress(module: Handle, proc_name: *const u8) -> Handle;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        output_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch: u32,
        family: *const u16,
    ) -> Handle;
    fn CreateSolidBrush(color: super::glass::Color) -> Handle;
    fn GetStockObject(index: i32) -> Handle;
    pub fn DeleteObject(object: Handle) -> i32;
}

type SubclassProc = unsafe extern "system" fn(Handle, u32, usize, isize, usize, usize) -> isize;

#[link(name = "comctl32")]
unsafe extern "system" {
    fn InitCommonControlsEx(controls: *const CommonControls) -> i32;
    fn SetWindowSubclass(
        window: Handle,
        subclass_proc: SubclassProc,
        id: usize,
        ref_data: usize,
    ) -> i32;
    fn DefSubclassProc(window: Handle, msg: u32, w: usize, l: isize) -> isize;
}

#[repr(C)]
struct CommonControls {
    size: u32,
    classes: u32,
}

pub fn enable_dark_mode_app() {
    // Windows 10 1903+ exposes SetPreferredAppMode at uxtheme.dll ordinal 135.
    // Value 2 (ForceDark) keeps native scrollbars dark on dark-mode apps.
    unsafe {
        let module = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if module.is_null() {
            return;
        }
        let proc = GetProcAddress(module, std::ptr::without_provenance(135));
        if !proc.is_null() {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(proc);
            set_mode(2);
        }
    }
}

pub fn set_list_background(control: Control, color: super::glass::Color) {
    // Subclass ID 1 stores the exact COLORREF directly in ref_data so WM_ERASEBKGND
    // never depends on RefCell borrows and can never flash white.
    unsafe {
        SetWindowSubclass(control.0, dark_bg_subclass, 1, color as usize);
    }
}

pub fn set_list_input(control: Control, check_cmd: u16, enter_cmd: u16, hit_width: i32) {
    // Pack check command (bits 0..16), enter command (bits 16..32), and hit width (bits 32..48).
    let packed =
        (check_cmd as usize) | ((enter_cmd as usize) << 16) | ((hit_width.max(0) as usize) << 32);
    unsafe {
        SetWindowSubclass(control.0, list_input_subclass, 2, packed);
    }
}

unsafe extern "system" fn dark_bg_subclass(
    window: Handle,
    msg: u32,
    w: usize,
    l: isize,
    _id: usize,
    ref_data: usize,
) -> isize {
    if msg == ERASE {
        let color = ref_data as super::glass::Color;
        let mut rect = super::glass::Rect::new(0, 0, 0, 0);
        // Fill the entire client area directly with the theme brush.
        unsafe {
            let mut raw = [0_i32; 4];
            if GetClientRect(window, &mut raw) != 0 {
                rect.left = raw[0];
                rect.top = raw[1];
                rect.right = raw[2];
                rect.bottom = raw[3];
            }
            let brush = CreateSolidBrush(color);
            FillRect(w as Handle, &rect, brush);
            DeleteObject(brush);
        }
        return 1;
    }
    unsafe { DefSubclassProc(window, msg, w, l) }
}

unsafe extern "system" fn list_input_subclass(
    window: Handle,
    msg: u32,
    w: usize,
    l: isize,
    _id: usize,
    ref_data: usize,
) -> isize {
    const WM_KEYDOWN: u32 = 0x0100;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const LB_GETCURSEL: u32 = 0x0188;
    const LB_SETCURSEL: u32 = 0x0186;
    const LB_ITEMFROMPOINT: u32 = 0x01a9;
    let check_cmd = (ref_data & 0xffff) as u16;
    let enter_cmd = ((ref_data >> 16) & 0xffff) as u16;
    let hit_width = ((ref_data >> 32) & 0xffff) as i32;

    if msg == WM_LBUTTONDOWN && check_cmd != 0 {
        let x = (l as i16) as i32;
        if x <= hit_width {
            unsafe {
                let res = SendMessageW(window, LB_ITEMFROMPOINT, 0, l) as u32;
                let outside = (res >> 16) != 0;
                let idx = (res & 0xffff) as usize;
                if !outside {
                    SetFocus(window);
                    SendMessageW(window, LB_SETCURSEL, idx, 0);
                    let parent = GetParent(window);
                    SendMessageW(parent, COMMAND, check_cmd as usize, idx as isize);
                    return 0;
                }
            }
        }
    } else if msg == WM_KEYDOWN {
        if w == 0x20 && check_cmd != 0 {
            unsafe {
                let idx = SendMessageW(window, LB_GETCURSEL, 0, 0);
                if idx >= 0 {
                    let parent = GetParent(window);
                    SendMessageW(parent, COMMAND, check_cmd as usize, idx);
                    return 0;
                }
            }
        } else if w == 0x0d && enter_cmd != 0 {
            unsafe {
                let idx = SendMessageW(window, LB_GETCURSEL, 0, 0);
                if idx >= 0 {
                    let parent = GetParent(window);
                    SendMessageW(parent, COMMAND, enter_cmd as usize, idx);
                    return 0;
                }
            }
        }
    }
    unsafe { DefSubclassProc(window, msg, w, l) }
}

pub fn create_window(
    title: &str,
    class_name: &str,
    procedure: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
) -> io::Result<(Handle, i32)> {
    let class_name = wide(class_name);
    let title = wide(title);
    // The message loop and all window handles are owned by this thread.
    unsafe {
        SetProcessDPIAware();
        let dpi = GetDpiForSystem().max(96) as i32;
        let controls = CommonControls {
            size: std::mem::size_of::<CommonControls>() as u32,
            classes: 1,
        };
        if InitCommonControlsEx(&controls) == 0 {
            return Err(io::Error::last_os_error());
        }
        let instance = GetModuleHandleW(null());
        let class = WindowClass {
            style: 0x0003,
            procedure,
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: icons::brand(32 * dpi / 96),
            cursor: LoadCursorW(null_mut(), std::ptr::without_provenance(32512)),
            background: null_mut(),
            menu: null(),
            name: class_name.as_ptr(),
        };
        if RegisterClassW(&class) == 0 {
            return Err(io::Error::last_os_error());
        }
        let window = CreateWindowExW(
            0x1_0000,
            class_name.as_ptr(),
            title.as_ptr(),
            0x02cf_0000,
            i32::MIN,
            i32::MIN,
            1160 * dpi / 96,
            788 * dpi / 96,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        );
        if window.is_null() {
            return Err(io::Error::last_os_error());
        }
        SendMessageW(window, 0x0080, 0, icons::brand(16 * dpi / 96) as isize);
        Ok((window, dpi))
    }
}

pub fn event_loop(window: Handle, search: u16, refresh: u16, cancel: u16) {
    // GetMessageW initializes the structure before IsDialogMessageW can handle Tab navigation.
    unsafe {
        ShowWindow(window, 1);
        let mut message = std::mem::MaybeUninit::<Message>::uninit();
        while GetMessageW(message.as_mut_ptr(), null_mut(), 0, 0) > 0 {
            let key = &*message.as_ptr();
            if key.msg == 0x0100 {
                let shortcut = match key.w {
                    0x46 if GetKeyState(0x11) < 0 => Some(search),
                    0x74 => Some(refresh),
                    0x1b => Some(cancel),
                    _ => None,
                };
                if let Some(id) = shortcut {
                    SendMessageW(window, COMMAND, id as usize, 0);
                    continue;
                }
            }
            if IsDialogMessageW(window, message.as_mut_ptr()) == 0 {
                TranslateMessage(message.as_ptr());
                DispatchMessageW(message.as_ptr());
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Control(pub Handle);

impl Control {
    pub fn new(
        window: Handle,
        class: &str,
        text: &str,
        style: u32,
        ex: u32,
        id: u16,
    ) -> io::Result<Self> {
        // Creation copies both strings; the parent owns the child HWND lifetime.
        let handle = unsafe {
            CreateWindowExW(
                ex,
                wide(class).as_ptr(),
                wide(text).as_ptr(),
                0x5000_0000 | style,
                0,
                0,
                0,
                0,
                window,
                id as usize as Handle,
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        if handle.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(handle))
        }
    }

    pub fn send(self, message: u32, w: usize, l: isize) -> isize {
        // SendMessageW uses passed pointers synchronously for the control messages here.
        unsafe { SendMessageW(self.0, message, w, l) }
    }

    pub fn place(self, x: i32, y: i32, width: i32, height: i32) {
        unsafe { MoveWindow(self.0, x, y, width.max(1), height.max(1), 0) };
    }

    pub fn text(self, text: &str) {
        unsafe {
            SetWindowTextW(self.0, wide(text).as_ptr());
            super::glass::InvalidateRect(self.0, null(), 0);
        }
    }

    pub fn read_text(self) -> String {
        let length = unsafe { GetWindowTextLengthW(self.0) }.clamp(0, 32_767) as usize;
        let mut buffer = vec![0; length + 1];
        unsafe { GetWindowTextW(self.0, buffer.as_mut_ptr(), buffer.len() as i32) };
        from_wide(&buffer).to_string_lossy().into_owned()
    }

    pub fn enable(self, enabled: bool) {
        unsafe {
            if (IsWindowEnabled(self.0) != 0) != enabled {
                EnableWindow(self.0, i32::from(enabled));
                super::glass::InvalidateRect(self.0, null(), 0);
            }
        }
    }

    pub fn focus(self) {
        unsafe { SetFocus(self.0) };
    }

    pub fn show(self, visible: bool) {
        unsafe { ShowWindow(self.0, if visible { 5 } else { 0 }) };
    }

    pub fn dark_scrollbar(self, dark: bool) {
        let theme = wide(if dark {
            "DarkMode_Explorer"
        } else {
            "Explorer"
        });
        unsafe { SetWindowTheme(self.0, theme.as_ptr(), null()) };
    }

    pub fn hide_horizontal_bar(self) {
        unsafe { ShowScrollBar(self.0, 0, 0) };
    }
}

pub fn hovered_window() -> Handle {
    let mut point = Point { x: 0, y: 0 };
    unsafe {
        if GetCursorPos(&mut point) == 0 {
            return null_mut();
        }
        WindowFromPoint(point)
    }
}

pub fn is_minimized(window: Handle) -> bool {
    unsafe { IsIconic(window) != 0 }
}

pub fn client_size(window: Handle) -> (i32, i32) {
    let mut rectangle = [0; 4];
    unsafe { GetClientRect(window, &mut rectangle) };
    (rectangle[2], rectangle[3])
}

pub fn font(dpi: i32, points: i32, weight: i32) -> Handle {
    unsafe {
        CreateFontW(
            -points * dpi / 72,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Segoe UI").as_ptr(),
        )
    }
}

pub fn message(owner: Handle, heading: &str, text: &str) {
    unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide(heading).as_ptr(), 0x0030) };
}

pub fn confirm_dialog(owner: Handle, heading: &str, text: &str) -> bool {
    // MB_YESNO (0x04) | MB_ICONWARNING (0x30) | MB_DEFBUTTON2 (0x100); returns IDYES (6).
    unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide(heading).as_ptr(), 0x0134) == 6 }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThreeWay {
    Yes,
    No,
    Cancel,
}

pub fn confirm_yes_no_cancel(owner: Handle, heading: &str, text: &str) -> ThreeWay {
    // MB_YESNOCANCEL (0x03) | MB_ICONQUESTION (0x20); returns IDYES (6) or IDNO (7).
    match unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide(heading).as_ptr(), 0x0023) } {
        6 => ThreeWay::Yes,
        7 => ThreeWay::No,
        _ => ThreeWay::Cancel,
    }
}

pub fn hollow_brush() -> Handle {
    // Stock object 5 is NULL_BRUSH (HOLLOW_BRUSH), valid for the process lifetime.
    unsafe { GetStockObject(5) }
}

pub fn redraw_all(window: Handle) {
    // RDW_INVALIDATE (0x01) | RDW_ALLCHILDREN (0x80), strictly asynchronous so
    // WM_PAINT and WM_DRAWITEM never fire re-entrantly while STATE is mutably borrowed.
    unsafe { RedrawWindow(window, null(), null_mut(), 0x0081) };
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
}

#[repr(C)]
struct OpenFileNameW {
    struct_size: u32,
    hwnd_owner: Handle,
    h_instance: Handle,
    filter: *const u16,
    custom_filter: *mut u16,
    max_cust_filter: u32,
    filter_index: u32,
    file: *mut u16,
    max_file: u32,
    file_title: *mut u16,
    max_file_title: u32,
    initial_dir: *const u16,
    title: *const u16,
    flags: u32,
    file_offset: u16,
    file_extension: u16,
    def_ext: *const u16,
    cust_data: isize,
    fn_hook: Handle,
    template_name: *const u16,
    pv_reserved: Handle,
    dw_reserved: u32,
    flags_ex: u32,
}

pub fn pick_executable(owner: Handle) -> Option<PathBuf> {
    let mut file_buf = vec![0_u16; 32768];
    let filter: Vec<u16> = "Programs & DLLs (*.exe;*.dll)\0*.exe;*.dll\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title = wide("Select a program or DLL to inspect");
    let mut ofn: OpenFileNameW = unsafe { std::mem::zeroed() };
    ofn.struct_size = std::mem::size_of::<OpenFileNameW>() as u32;
    ofn.hwnd_owner = owner;
    ofn.filter = filter.as_ptr();
    ofn.file = file_buf.as_mut_ptr();
    ofn.max_file = file_buf.len() as u32;
    ofn.title = title.as_ptr();
    // OFN_FILEMUSTEXIST (0x1000) | OFN_PATHMUSTEXIST (0x0800) | OFN_NOCHANGEDIR (0x0008).
    ofn.flags = 0x1808;
    // Buffers live until GetOpenFileNameW returns synchronously.
    if unsafe { GetOpenFileNameW(&mut ofn) } != 0 {
        let path = PathBuf::from(from_wide(&file_buf));
        (!path.as_os_str().is_empty()).then_some(path)
    } else {
        None
    }
}

pub fn listbox_selected(list: Control) -> Option<usize> {
    let row = list.send(0x0188, 0, 0);
    usize::try_from(row).ok()
}
