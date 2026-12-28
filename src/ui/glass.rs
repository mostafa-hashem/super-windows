use std::ffi::c_void;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use super::gdiplus::{self, Graphics};
use crate::win::{Handle, wide};

pub type Color = u32;

pub const fn rgb(red: u8, green: u8, blue: u8) -> Color {
    red as u32 | ((green as u32) << 8) | ((blue as u32) << 16)
}

pub fn mix(start: Color, end: Color, amount: f32) -> Color {
    let channel = |shift| {
        let a = ((start >> shift) as u8) as f32;
        let b = ((end >> shift) as u8) as f32;
        (a + (b - a) * amount).round() as u32
    };
    channel(0) | channel(8) << 8 | channel(16) << 16
}

pub struct Theme {
    pub background: Color,
    pub glow: Color,
    pub rail: Color,
    pub surface: Color,
    pub raised: Color,
    pub field: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub ink: Color,
    pub danger: Color,
    pub success: Color,
    pub warning: Color,
    pub info: Color,
    pub contrast: bool,
    pub motion_enabled: bool,
    pub field_brush: Handle,
    pub rail_brush: Handle,
    pub surface_brush: Handle,
}

impl Theme {
    pub fn system() -> Self {
        // These SPI queries only read the current user's visual preferences.
        let mut contrast = HighContrast {
            size: std::mem::size_of::<HighContrast>() as u32,
            flags: 0,
            scheme: null_mut(),
        };
        let high_contrast = unsafe {
            SystemParametersInfoW(
                0x0042,
                contrast.size,
                (&mut contrast as *mut HighContrast).cast(),
                0,
            )
        } != 0
            && contrast.flags & 1 != 0;
        let mut animation = 0_i32;
        let animation_enabled =
            unsafe { SystemParametersInfoW(0x1042, 0, (&mut animation as *mut i32).cast(), 0) }
                != 0
                && animation != 0;
        let system = |role| unsafe { GetSysColor(role) };
        let color = |role, fallback| {
            if high_contrast {
                system(role)
            } else {
                fallback
            }
        };
        let rail = color(5, rgb(20, 18, 33));
        let field = color(5, rgb(15, 14, 27));
        let surface = color(5, rgb(22, 20, 38));
        Self {
            background: color(5, rgb(11, 10, 20)),
            glow: color(5, rgb(64, 34, 118)),
            rail,
            surface,
            raised: color(15, rgb(36, 32, 60)),
            field,
            border: color(8, rgb(68, 64, 102)),
            text: color(8, rgb(244, 246, 255)),
            muted: color(8, rgb(164, 168, 198)),
            accent: color(13, rgb(168, 85, 247)),
            ink: color(14, rgb(255, 255, 255)),
            danger: color(13, rgb(248, 113, 133)),
            success: color(13, rgb(38, 212, 152)),
            warning: color(13, rgb(251, 176, 64)),
            info: color(13, rgb(56, 189, 248)),
            contrast: high_contrast,
            motion_enabled: animation_enabled && !high_contrast,
            field_brush: unsafe { CreateSolidBrush(field) },
            rail_brush: unsafe { CreateSolidBrush(rail) },
            surface_brush: unsafe { CreateSolidBrush(surface) },
        }
    }

    pub fn mode_accents(&self, mode_index: usize) -> (Color, Color) {
        if self.contrast {
            return (self.accent, self.accent);
        }
        match mode_index {
            0 => (rgb(92, 112, 250), rgb(146, 98, 255)),
            1 => (rgb(174, 88, 252), rgb(236, 78, 174)),
            2 => (rgb(38, 212, 236), rgb(192, 116, 252)),
            _ => (rgb(56, 189, 248), rgb(38, 212, 152)),
        }
    }

    pub fn apply_caption(&self, window: Handle) {
        let dark = i32::from(!self.contrast);
        let background = if self.contrast {
            u32::MAX
        } else {
            self.background
        };
        let text = if self.contrast { u32::MAX } else { self.text };
        unsafe {
            DwmSetWindowAttribute(window, 20, (&dark as *const i32).cast(), 4);
            DwmSetWindowAttribute(window, 35, (&background as *const Color).cast(), 4);
            DwmSetWindowAttribute(window, 36, (&text as *const Color).cast(), 4);
        }
    }
}

pub fn apply_dc_colors(dc: Handle, ink: Color, background: Color) {
    unsafe {
        SetTextColor(dc, ink);
        SetBkColor(dc, background);
        SetBkMode(dc, 1);
    }
}

impl Drop for Theme {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.field_brush);
            DeleteObject(self.rail_brush);
            DeleteObject(self.surface_brush);
        }
    }
}

#[repr(C)]
struct HighContrast {
    size: u32,
    flags: u32,
    scheme: *mut u16,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn new(left: i32, top: i32, width: i32, height: i32) -> Self {
        Self {
            left,
            top,
            right: left + width.max(0),
            bottom: top + height.max(0),
        }
    }

    pub fn width(self) -> i32 {
        self.right - self.left
    }
    pub fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub fn inset(self, pad: i32) -> Self {
        Self::new(
            self.left + pad,
            self.top + pad,
            self.width() - 2 * pad,
            self.height() - 2 * pad,
        )
    }
}

#[repr(C)]
struct Paint {
    dc: Handle,
    erase: i32,
    rect: Rect,
    restore: i32,
    update: i32,
    reserved: [u8; 32],
}

#[repr(C)]
struct Vertex {
    x: i32,
    y: i32,
    r: u16,
    g: u16,
    b: u16,
    a: u16,
}

impl Vertex {
    fn new(x: i32, y: i32, color: Color) -> Self {
        Self {
            x,
            y,
            r: ((color as u8) as u16) << 8,
            g: (((color >> 8) as u8) as u16) << 8,
            b: (((color >> 16) as u8) as u16) << 8,
            a: 0,
        }
    }
}

#[link(name = "user32")]
unsafe extern "system" {
    fn BeginPaint(window: Handle, paint: *mut Paint) -> Handle;
    fn EndPaint(window: Handle, paint: *const Paint) -> i32;
    fn GetSysColor(role: i32) -> Color;
    fn SystemParametersInfoW(action: u32, parameter: u32, value: Handle, win_ini: u32) -> i32;
    fn FillRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, count: i32, rect: *mut Rect, format: u32) -> i32;
    pub fn InvalidateRect(window: Handle, rect: *const Rect, erase: i32) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(source: Handle) -> Handle;
    fn CreateCompatibleBitmap(dc: Handle, width: i32, height: i32) -> Handle;
    fn DeleteDC(dc: Handle) -> i32;
    fn DeleteObject(object: Handle) -> i32;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn SetTextColor(dc: Handle, color: Color) -> Color;
    fn SetBkColor(dc: Handle, color: Color) -> Color;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
    fn BitBlt(
        target: Handle,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        source: Handle,
        sx: i32,
        sy: i32,
        rop: u32,
    ) -> i32;
    fn CreateSolidBrush(color: Color) -> Handle;
    fn CreateRoundRectRgn(
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        width: i32,
        height: i32,
    ) -> Handle;
    fn FillRgn(dc: Handle, region: Handle, brush: Handle) -> i32;
    fn ExtSelectClipRgn(dc: Handle, region: Handle, mode: i32) -> i32;
    fn SaveDC(dc: Handle) -> i32;
    fn RestoreDC(dc: Handle, saved: i32) -> i32;
    fn CreatePen(style: i32, width: i32, color: Color) -> Handle;
    fn MoveToEx(dc: Handle, x: i32, y: i32, old: Handle) -> i32;
    fn LineTo(dc: Handle, x: i32, y: i32) -> i32;
}

#[link(name = "msimg32")]
unsafe extern "system" {
    fn GradientFill(
        dc: Handle,
        points: *const Vertex,
        count: u32,
        mesh: *const u32,
        shapes: u32,
        mode: u32,
    ) -> i32;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(
        window: Handle,
        attribute: u32,
        value: *const c_void,
        size: u32,
    ) -> i32;
}

#[derive(Clone, Copy)]
pub struct Canvas(pub Handle);

impl Canvas {
    pub fn paint(window: Handle, width: i32, height: i32, draw: impl FnOnce(Self)) {
        // The paint structure and temporary bitmap remain valid until EndPaint.
        unsafe {
            let mut paint: Paint = std::mem::zeroed();
            let target = BeginPaint(window, &mut paint);
            if !target.is_null() {
                let buffer = CreateCompatibleDC(target);
                let bitmap = CreateCompatibleBitmap(target, width.max(1), height.max(1));
                if buffer.is_null() || bitmap.is_null() {
                    draw(Self(target));
                } else {
                    let old = SelectObject(buffer, bitmap);
                    draw(Self(buffer));
                    let region = paint.rect;
                    BitBlt(
                        target,
                        region.left,
                        region.top,
                        region.width(),
                        region.height(),
                        buffer,
                        region.left,
                        region.top,
                        0x00cc_0020,
                    );
                    SelectObject(buffer, old);
                }
                DeleteObject(bitmap);
                DeleteDC(buffer);
                EndPaint(window, &paint);
            }
        }
    }

    pub fn buffered(self, bounds: Rect, draw: impl FnOnce(Self, Rect)) {
        let w = bounds.width().max(1);
        let h = bounds.height().max(1);
        let local = Rect::new(0, 0, w, h);
        // Temporary compatible DC/bitmap isolate GDI+ and GDI text draws before a single BitBlt.
        unsafe {
            let buffer = CreateCompatibleDC(self.0);
            let bitmap = CreateCompatibleBitmap(self.0, w, h);
            if buffer.is_null() || bitmap.is_null() {
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
                if !buffer.is_null() {
                    DeleteDC(buffer);
                }
                draw(self, bounds);
                return;
            }
            let old = SelectObject(buffer, bitmap);
            draw(Self(buffer), local);
            BitBlt(
                self.0,
                bounds.left,
                bounds.top,
                w,
                h,
                buffer,
                0,
                0,
                0x00cc_0020,
            );
            SelectObject(buffer, old);
            DeleteObject(bitmap);
            DeleteDC(buffer);
        }
    }

    pub fn fill(self, bounds: Rect, color: Color) {
        unsafe {
            let brush = CreateSolidBrush(color);
            FillRect(self.0, &bounds, brush);
            DeleteObject(brush);
        }
    }

    pub fn round(self, bounds: Rect, radius: i32, color: Color) {
        if let Some(g) = Graphics::from_hdc(self.0) {
            g.fill_round_rect(bounds, radius.max(0) as f32, gdiplus::argb(255, color));
            return;
        }
        unsafe {
            let region = region(bounds, radius);
            let brush = CreateSolidBrush(color);
            FillRgn(self.0, region, brush);
            DeleteObject(brush);
            DeleteObject(region);
        }
    }

    pub fn glass(self, bounds: Rect, radius: i32, rim: Color, from: Color, to: Color) {
        if let Some(g) = Graphics::from_hdc(self.0) {
            let highlight = if from != to || rim != from { 28 } else { 0 };
            g.glass_card(
                bounds,
                radius.max(0) as f32,
                gdiplus::argb(255, from),
                gdiplus::argb(255, to),
                gdiplus::argb(255, rim),
                highlight,
            );
            return;
        }
        self.round(bounds, radius, rim);
        let surface = bounds.inset(1);
        unsafe {
            let saved = SaveDC(self.0);
            if saved != 0 {
                let mask = region(surface, radius.saturating_sub(1));
                ExtSelectClipRgn(self.0, mask, 1);
                self.gradient(surface, from, to, true);
                RestoreDC(self.0, saved);
                DeleteObject(mask);
            } else {
                self.round(surface, radius, from);
            }
        }
    }

    pub fn gradient(self, bounds: Rect, from: Color, to: Color, vertical: bool) {
        let vertices = [
            Vertex::new(bounds.left, bounds.top, from),
            Vertex::new(bounds.right, bounds.bottom, to),
        ];
        let indices = [0_u32, 1];
        unsafe {
            GradientFill(
                self.0,
                vertices.as_ptr(),
                2,
                indices.as_ptr(),
                1,
                u32::from(vertical),
            );
        }
    }

    pub fn text(self, area: Rect, text: &str, font: Handle, color: Color, center: bool) {
        let mut area = area;
        let text = wide(text);
        unsafe {
            let old = SelectObject(self.0, font);
            SetBkMode(self.0, 1);
            SetTextColor(self.0, color);
            DrawTextW(
                self.0,
                text.as_ptr(),
                (text.len() - 1) as i32,
                &mut area,
                0x20 | 0x4 | 0x800 | 0x8000 | u32::from(center),
            );
            SelectObject(self.0, old);
        }
    }

    pub fn description(self, mut area: Rect, text: &str, font: Handle, color: Color) {
        let text = wide(text);
        unsafe {
            let old = SelectObject(self.0, font);
            SetBkMode(self.0, 1);
            SetTextColor(self.0, color);
            DrawTextW(
                self.0,
                text.as_ptr(),
                (text.len() - 1) as i32,
                &mut area,
                0x10 | 0x800 | 0x40000,
            );
            SelectObject(self.0, old);
        }
    }

    pub fn text_right(self, mut area: Rect, text: &str, font: Handle, color: Color) {
        let text = wide(text);
        unsafe {
            let old = SelectObject(self.0, font);
            SetBkMode(self.0, 1);
            SetTextColor(self.0, color);
            DrawTextW(
                self.0,
                text.as_ptr(),
                (text.len() - 1) as i32,
                &mut area,
                0x02 | 0x04 | 0x20 | 0x800 | 0x8000,
            );
            SelectObject(self.0, old);
        }
    }

    pub fn path_text(self, mut area: Rect, text: &str, font: Handle, color: Color) {
        let text = wide(text);
        unsafe {
            let old = SelectObject(self.0, font);
            SetBkMode(self.0, 1);
            SetTextColor(self.0, color);
            DrawTextW(
                self.0,
                text.as_ptr(),
                (text.len() - 1) as i32,
                &mut area,
                0x4000 | 0x04 | 0x20 | 0x800,
            );
            SelectObject(self.0, old);
        }
    }

    pub fn pill(self, area: Rect, text: &str, font: Handle, bg: Color, border: Color, ink: Color) {
        let radius = (area.height() / 2).max(4);
        self.glass(area, radius, border, bg, bg);
        self.text(area, text, font, ink, true);
    }

    pub fn checkbox(self, area: Rect, checked: bool, theme: &Theme) {
        let radius = (area.width() / 4).clamp(3, 6);
        if !theme.contrast
            && let Some(g) = Graphics::from_hdc(self.0)
        {
            if checked {
                g.draw_glow_pill(
                    area,
                    radius as f32,
                    gdiplus::GlowStyle {
                        start: theme.accent,
                        end: mix(theme.accent, theme.info, 0.35),
                        glow_strength: 0.45,
                        rim: gdiplus::white_argb(120),
                    },
                );
                let w = area.width() as f32;
                let h = area.height() as f32;
                let x1 = area.left as f32 + w * 0.24;
                let y1 = area.top as f32 + h * 0.52;
                let x2 = area.left as f32 + w * 0.43;
                let y2 = area.top as f32 + h * 0.72;
                let x3 = area.left as f32 + w * 0.77;
                let y3 = area.top as f32 + h * 0.30;
                let pen_w = (w * 0.14).clamp(1.8, 2.8);
                g.draw_line(x1, y1, x2, y2, gdiplus::argb(255, theme.ink), pen_w);
                g.draw_line(x2, y2, x3, y3, gdiplus::argb(255, theme.ink), pen_w);
            } else {
                g.glass_card(
                    area,
                    radius as f32,
                    gdiplus::argb(240, theme.field),
                    gdiplus::argb(240, mix(theme.field, theme.raised, 0.35)),
                    gdiplus::argb(200, theme.border),
                    18,
                );
            }
            return;
        }
        if checked {
            self.glass(area, radius, theme.accent, theme.accent, theme.accent);
            let w = area.width();
            let h = area.height();
            let x1 = area.left + w * 23 / 100;
            let y1 = area.top + h * 52 / 100;
            let x2 = area.left + w * 43 / 100;
            let y2 = area.top + h * 72 / 100;
            let x3 = area.left + w * 78 / 100;
            let y3 = area.top + h * 30 / 100;
            let pen_w = (w / 8).clamp(2, 3);
            // Draw a crisp checkmark inside the checked box.
            unsafe {
                let pen = CreatePen(0, pen_w, theme.ink);
                let old = SelectObject(self.0, pen);
                MoveToEx(self.0, x1, y1, std::ptr::null_mut());
                LineTo(self.0, x2, y2);
                LineTo(self.0, x3, y3);
                SelectObject(self.0, old);
                DeleteObject(pen);
            }
        } else {
            self.glass(area, radius, theme.border, theme.field, theme.field);
        }
    }
}

unsafe fn region(bounds: Rect, radius: i32) -> Handle {
    // The radius is centered on the material edge on both axes.
    unsafe {
        CreateRoundRectRgn(
            bounds.left,
            bounds.top,
            bounds.right,
            bounds.bottom,
            radius * 2,
            radius * 2,
        )
    }
}

pub struct Motion {
    started: Instant,
    reveal: Option<Instant>,
    work: Option<Instant>,
    hover: Option<Instant>,
    mode_switch: Option<(usize, usize, Instant)>,
    scan_start: Option<Instant>,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            reveal: None,
            work: None,
            hover: None,
            mode_switch: None,
            scan_start: None,
        }
    }
}

impl Motion {
    const REVEAL: Duration = Duration::from_millis(280);
    const HOVER: Duration = Duration::from_millis(160);
    const MODE_SWITCH: Duration = Duration::from_millis(320);

    pub fn reveal(&mut self) {
        self.reveal = Some(Instant::now());
    }

    pub fn switch_mode(&mut self, from: usize, to: usize) {
        if from != to {
            self.mode_switch = Some((from, to, Instant::now()));
        }
    }

    pub fn set_scan(&mut self, scanning: bool) {
        if scanning {
            self.scan_start.get_or_insert_with(Instant::now);
        } else {
            self.scan_start = None;
        }
    }

    pub fn work(&mut self, busy: bool) {
        if busy {
            self.work.get_or_insert_with(Instant::now);
        } else {
            self.work = None;
        }
    }

    pub fn active(&self) -> bool {
        self.work.is_some()
            || self.scan_start.is_some()
            || self.recent_reveal()
            || self.recent_hover()
            || self.recent_mode_switch()
    }

    pub fn recent_reveal(&self) -> bool {
        self.reveal
            .is_some_and(|start| start.elapsed() < Self::REVEAL + Duration::from_millis(32))
    }

    pub fn recent_hover(&self) -> bool {
        self.hover
            .is_some_and(|start| start.elapsed() < Self::HOVER + Duration::from_millis(32))
    }

    pub fn recent_mode_switch(&self) -> bool {
        self.mode_switch.is_some_and(|(_, _, start)| {
            start.elapsed() < Self::MODE_SWITCH + Duration::from_millis(32)
        })
    }

    pub fn hover(&mut self) {
        self.hover = Some(Instant::now());
    }

    pub fn elapsed_secs(&self, enabled: bool) -> f32 {
        if enabled {
            self.started.elapsed().as_secs_f32()
        } else {
            0.0
        }
    }

    pub fn scan_elapsed(&self, enabled: bool) -> Option<f32> {
        self.scan_start
            .map(|start| if enabled { start.elapsed().as_secs_f32() } else { 0.0 })
    }

    /// Returns `(from_mode_index, to_mode_index, eased_progress)` for smooth crossfades.
    pub fn mode_transition(&self, enabled: bool, current: usize) -> (usize, usize, f32) {
        let Some((from, to, start)) = self.mode_switch else {
            return (current, current, 1.0);
        };
        if !enabled {
            return (to, to, 1.0);
        }
        let raw = (start.elapsed().as_secs_f32() / Self::MODE_SWITCH.as_secs_f32()).min(1.0);
        let eased = 1.0 - (1.0 - raw).powi(3);
        (from, to, eased)
    }

    pub fn hover_progress(&self, enabled: bool) -> f32 {
        if !enabled {
            return 1.0;
        }
        let time = self.hover.map_or(1.0, |start| {
            (start.elapsed().as_secs_f32() / Self::HOVER.as_secs_f32()).min(1.0)
        });
        1.0 - (1.0 - time).powi(2)
    }

    pub fn lift(&self, enabled: bool) -> f32 {
        if !enabled {
            return 0.0;
        }
        let progress = self.reveal.map_or(1.0, |start| {
            (start.elapsed().as_secs_f32() / Self::REVEAL.as_secs_f32()).min(1.0)
        });
        (1.0 - progress).powi(3)
    }

    pub fn progress(&self, enabled: bool) -> Option<f32> {
        self.work.map(|start| {
            if enabled {
                let t = (start.elapsed().as_secs_f32() / 2.2).fract();
                (1.0 - (std::f32::consts::TAU * t).cos()) * 0.5
            } else {
                0.0
            }
        })
    }
}
