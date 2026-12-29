use std::io;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use crate::win::{Handle, from_wide, icons, wide};

pub const CLOSE: u32 = 0x0010;
pub const DESTROY: u32 = 0x0002;
pub const SIZE: u32 = 0x0005;
pub const MIN_MAX: u32 = 0x0024;
pub const PAINT: u32 = 0x000f;
pub const ERASE: u32 = 0x0014;
pub const SETTINGS_CHANGED: u32 = 0x001a;
pub const COLOR_EDIT: u32 = 0x0133;
pub const COMMAND: u32 = 0x0111;
pub const TIMER: u32 = 0x0113;
pub const FONT: u32 = 0x0030;
pub const TAB: u32 = 0x0001_0000;
pub const EDIT_SETFOCUS: u16 = 0x0100;
pub const EDIT_KILLFOCUS: u16 = 0x0200;
pub const EDIT_CHANGED: u16 = 0x0300;
pub const SETCURSOR: u32 = 0x0020;
pub const KEYDOWN: u32 = 0x0100;
pub const MOUSEMOVE: u32 = 0x0200;
pub const LBUTTONDOWN: u32 = 0x0201;
pub const LBUTTONUP: u32 = 0x0202;
pub const LBUTTONDBLCLK: u32 = 0x0203;
pub const MOUSEWHEEL: u32 = 0x020a;
pub const MOUSELEAVE: u32 = 0x02a3;
pub const CAPTURECHANGED: u32 = 0x0215;

const TME_LEAVE: u32 = 0x0000_0002;
const IDC_ARROW: usize = 32512;
const IDC_HAND: usize = 32649;
const PM_REMOVE: u32 = 0x0001;
const WM_QUIT: u32 = 0x0012;
const SPI_GETWORKAREA: u32 = 0x0030;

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

#[repr(C)]
struct TrackMouseEventInfo {
    cb_size: u32,
    dw_flags: u32,
    hwnd_track: Handle,
    dw_hover_time: u32,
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
    fn PeekMessageW(
        message: *mut Message,
        window: Handle,
        first: u32,
        last: u32,
        remove: u32,
    ) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    pub fn DefWindowProcW(window: Handle, message: u32, w: usize, l: isize) -> isize;
    pub fn PostQuitMessage(code: i32);
    pub fn SetTimer(window: Handle, id: usize, interval: u32, callback: Handle) -> usize;
    fn GetDC(window: Handle) -> Handle;
    fn ReleaseDC(window: Handle, dc: Handle) -> i32;
    fn ValidateRect(window: Handle, rect: *const [i32; 4]) -> i32;
    fn SystemParametersInfoW(action: u32, parameter: u32, value: Handle, win_ini: u32) -> i32;
    fn SetWindowTextW(window: Handle, text: *const u16) -> i32;
    fn GetWindowTextW(window: Handle, text: *mut u16, length: i32) -> i32;
    fn MoveWindow(window: Handle, x: i32, y: i32, w: i32, h: i32, repaint: i32) -> i32;
    fn LoadCursorW(instance: Handle, cursor: *const u16) -> Handle;
    fn SetCursor(cursor: Handle) -> Handle;
    fn MessageBoxW(window: Handle, message: *const u16, caption: *const u16, style: u32) -> i32;
    fn SetProcessDPIAware() -> i32;
    fn GetDpiForSystem() -> u32;
    fn SetFocus(window: Handle) -> Handle;
    fn SendMessageW(window: Handle, message: u32, w: usize, l: isize) -> isize;
    fn GetClientRect(window: Handle, rectangle: *mut [i32; 4]) -> i32;
    fn GetWindowTextLengthW(window: Handle) -> i32;
    fn GetKeyState(key: i32) -> i16;
    fn GetParent(window: Handle) -> Handle;
    fn TrackMouseEvent(info: *mut TrackMouseEventInfo) -> i32;
    fn SetCapture(window: Handle) -> Handle;
    fn ReleaseCapture() -> i32;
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
    fn EnumFontFamiliesExW(
        hdc: Handle,
        logfont: *const LogFontW,
        callback: unsafe extern "system" fn(*const LogFontW, Handle, u32, isize) -> i32,
        lparam: isize,
        flags: u32,
    ) -> i32;
    pub fn DeleteObject(object: Handle) -> i32;
}

#[repr(C)]
struct LogFontW {
    lf_height: i32,
    lf_width: i32,
    lf_escapement: i32,
    lf_orientation: i32,
    lf_weight: i32,
    lf_italic: u8,
    lf_underline: u8,
    lf_strike_out: u8,
    lf_char_set: u8,
    lf_out_precision: u8,
    lf_clip_precision: u8,
    lf_quality: u8,
    lf_pitch_and_family: u8,
    lf_face_name: [u16; 32],
}

unsafe extern "system" fn font_enum_cb(
    _lpelfe: *const LogFontW,
    _lpntme: Handle,
    _font_type: u32,
    lparam: isize,
) -> i32 {
    if lparam != 0 {
        unsafe { *(lparam as *mut bool) = true };
    }
    0
}

pub fn has_font_family(name: &str) -> bool {
    let mut lf: LogFontW = unsafe { std::mem::zeroed() };
    // DEFAULT_CHARSET (1) enumerates matching family names across scripts.
    lf.lf_char_set = 1;
    let encoded = wide(name);
    let len = encoded.len().min(32);
    lf.lf_face_name[..len].copy_from_slice(&encoded[..len]);
    let mut found = false;
    unsafe {
        let dc = GetDC(null_mut());
        if !dc.is_null() {
            EnumFontFamiliesExW(dc, &lf, font_enum_cb, (&mut found as *mut bool) as isize, 0);
            ReleaseDC(null_mut(), dc);
        }
    }
    found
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

pub fn set_edit_input(control: Control, enter_cmd: u16, esc_cmd: u16) {
    let packed = (enter_cmd as usize) | ((esc_cmd as usize) << 16);
    unsafe {
        SetWindowSubclass(control.0, edit_input_subclass, 1, packed);
    }
}

unsafe extern "system" fn edit_input_subclass(
    window: Handle,
    msg: u32,
    w: usize,
    l: isize,
    _id: usize,
    ref_data: usize,
) -> isize {
    let enter_cmd = (ref_data & 0xffff) as u16;
    let esc_cmd = ((ref_data >> 16) & 0xffff) as u16;
    if msg == KEYDOWN {
        if w == 0x0d && enter_cmd != 0 {
            unsafe {
                let parent = GetParent(window);
                SendMessageW(parent, COMMAND, enter_cmd as usize, 0);
            }
            return 0;
        }
        if w == 0x1b && esc_cmd != 0 {
            unsafe {
                let parent = GetParent(window);
                SendMessageW(parent, COMMAND, esc_cmd as usize, 0);
            }
            return 0;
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
    // The message loop and window handle are owned exclusively by this thread.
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
        // CS_DBLCLKS (0x0008) enables WM_LBUTTONDBLCLK on the unified canvas.
        let class = WindowClass {
            style: 0x000b,
            procedure,
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: icons::brand(32 * dpi / 96),
            cursor: LoadCursorW(null_mut(), std::ptr::without_provenance(IDC_ARROW)),
            background: null_mut(),
            menu: null(),
            name: class_name.as_ptr(),
        };
        if RegisterClassW(&class) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut work = [0_i32; 4];
        let min_w = 980 * dpi / 96;
        let min_h = 660 * dpi / 96;
        let (win_w, win_h, win_x, win_y) =
            if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut [i32; 4]).cast(), 0)
                != 0
            {
                let work_w = (work[2] - work[0]).max(min_w);
                let work_h = (work[3] - work[1]).max(min_h);
                let w = (1240 * dpi / 96).min((work_w - 40).max(min_w));
                let h = (800 * dpi / 96).min((work_h - 40).max(min_h));
                let x = work[0] + (work_w - w) / 2;
                let y = work[1] + (work_h - h) / 2;
                (w, h, x, y)
            } else {
                (1240 * dpi / 96, 800 * dpi / 96, i32::MIN, i32::MIN)
            };
        // WS_CLIPCHILDREN (0x0200_0000) prevents the canvas from painting over native Edit boxes.
        let window = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            0x02cf_0000,
            win_x,
            win_y,
            win_w,
            win_h,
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

unsafe fn dispatch_msg(window: Handle, msg: &Message, search: u16, refresh: u16, cancel: u16) {
    if msg.msg == KEYDOWN {
        let shortcut = match msg.w {
            0x46 if unsafe { GetKeyState(0x11) } < 0 => Some(search),
            0x74 => Some(refresh),
            0x1b => Some(cancel),
            _ => None,
        };
        if let Some(id) = shortcut {
            unsafe { SendMessageW(window, COMMAND, id as usize, 0) };
            return;
        }
    }
    unsafe {
        TranslateMessage(msg);
        DispatchMessageW(msg);
    }
}

/// Adaptive VSync message loop: blocks in `GetMessageW` at 0% CPU when idle,
/// and paces frames via `DwmFlush()` when animations are active.
/// Passes `waking = true` only on the idle -> active transition so `dt` never clamps during motion.
pub fn event_loop(
    window: Handle,
    search: u16,
    refresh: u16,
    cancel: u16,
    mut wants_frame: impl FnMut() -> bool,
    mut render_frame: impl FnMut(bool),
) {
    unsafe {
        ShowWindow(window, 1);
        let mut message = std::mem::MaybeUninit::<Message>::uninit();
        let mut was_animating = false;
        loop {
            if !wants_frame() {
                was_animating = false;
                if GetMessageW(message.as_mut_ptr(), null_mut(), 0, 0) <= 0 {
                    break;
                }
                let msg = message.assume_init_ref();
                dispatch_msg(window, msg, search, refresh, cancel);
                continue;
            }
            let mut quit = false;
            while PeekMessageW(message.as_mut_ptr(), null_mut(), 0, 0, PM_REMOVE) != 0 {
                let msg = message.assume_init_ref();
                if msg.msg == WM_QUIT {
                    quit = true;
                    break;
                }
                dispatch_msg(window, msg, search, refresh, cancel);
            }
            if quit {
                break;
            }
            if wants_frame() {
                let waking = !was_animating;
                was_animating = true;
                render_frame(waking);
                let t0 = Instant::now();
                let synced = super::glass::flush_dwm();
                // Safety guard for RDP / headless environments where DwmFlush returns instantly.
                if !synced || t0.elapsed() < Duration::from_millis(2) {
                    std::thread::sleep(Duration::from_millis(8));
                }
            } else {
                was_animating = false;
            }
        }
    }
}

/// Acquires the client window DC for direct VSync presentation and marks the window valid.
pub fn with_window_dc(window: Handle, draw: impl FnOnce(Handle)) {
    unsafe {
        let dc = GetDC(window);
        if !dc.is_null() {
            draw(dc);
            ReleaseDC(window, dc);
            ValidateRect(window, null());
        }
    }
}

#[derive(Clone, Copy)]
pub struct Control(pub Handle);

impl Control {
    pub fn new(window: Handle, class: &str, style: u32, id: u16) -> io::Result<Self> {
        let handle = unsafe {
            CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide("").as_ptr(),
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
        unsafe { SendMessageW(self.0, message, w, l) }
    }

    pub fn place(self, x: i32, y: i32, width: i32, height: i32) {
        unsafe { MoveWindow(self.0, x, y, width.max(1), height.max(1), 1) };
    }

    pub fn text(self, text: &str) {
        unsafe { SetWindowTextW(self.0, wide(text).as_ptr()) };
    }

    pub fn read_text(self) -> String {
        let length = unsafe { GetWindowTextLengthW(self.0) }.clamp(0, 32_767) as usize;
        let mut buffer = vec![0; length + 1];
        unsafe { GetWindowTextW(self.0, buffer.as_mut_ptr(), buffer.len() as i32) };
        from_wide(&buffer).to_string_lossy().into_owned()
    }

    pub fn focus(self) {
        unsafe { SetFocus(self.0) };
    }

    pub fn show(self, visible: bool) {
        unsafe { ShowWindow(self.0, if visible { 5 } else { 0 }) };
    }
}

pub fn set_window_focus(window: Handle) {
    unsafe { SetFocus(window) };
}

pub fn track_mouse_leave(window: Handle) {
    let mut info = TrackMouseEventInfo {
        cb_size: std::mem::size_of::<TrackMouseEventInfo>() as u32,
        dw_flags: TME_LEAVE,
        hwnd_track: window,
        dw_hover_time: 0,
    };
    unsafe { TrackMouseEvent(&mut info) };
}

pub fn set_cursor_hand(hand: bool) {
    let id = if hand { IDC_HAND } else { IDC_ARROW };
    unsafe {
        let cursor = LoadCursorW(null_mut(), std::ptr::without_provenance(id));
        if !cursor.is_null() {
            SetCursor(cursor);
        }
    }
}

pub fn set_capture(window: Handle) {
    unsafe { SetCapture(window) };
}

pub fn release_capture() {
    unsafe { ReleaseCapture() };
}

pub fn is_minimized(window: Handle) -> bool {
    unsafe { IsIconic(window) != 0 }
}

pub fn client_size(window: Handle) -> (i32, i32) {
    let mut rectangle = [0; 4];
    unsafe { GetClientRect(window, &mut rectangle) };
    (rectangle[2], rectangle[3])
}

pub fn font_with_face(dpi: i32, points: i32, weight: i32, face: &str) -> Handle {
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
            wide(face).as_ptr(),
        )
    }
}

pub fn message(owner: Handle, heading: &str, text: &str) {
    unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide(heading).as_ptr(), 0x0030) };
}

pub fn confirm_dialog(owner: Handle, heading: &str, text: &str) -> bool {
    unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide(heading).as_ptr(), 0x0134) == 6 }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThreeWay {
    Yes,
    No,
    Cancel,
}

pub fn confirm_yes_no_cancel(owner: Handle, heading: &str, text: &str) -> ThreeWay {
    match unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide(heading).as_ptr(), 0x0023) } {
        6 => ThreeWay::Yes,
        7 => ThreeWay::No,
        _ => ThreeWay::Cancel,
    }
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
