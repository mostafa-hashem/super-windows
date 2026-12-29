use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::time::Instant;

use super::gdiplus::{self, Graphics};
use crate::win::{Handle, wide};

pub type Color = u32;

pub const fn rgb(red: u8, green: u8, blue: u8) -> Color {
    red as u32 | ((green as u32) << 8) | ((blue as u32) << 16)
}

pub fn mix(start: Color, end: Color, amount: f32) -> Color {
    let t = amount.clamp(0.0, 1.0);
    let channel = |shift| {
        let a = ((start >> shift) as u8) as f32;
        let b = ((end >> shift) as u8) as f32;
        (a + (b - a) * t).round() as u32
    };
    channel(0) | channel(8) << 8 | channel(16) << 16
}

pub struct Theme {
    pub background: Color,
    pub sidebar: Color,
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
        let field = color(5, rgb(18, 16, 32));
        Self {
            background: color(5, rgb(11, 10, 20)),
            sidebar: color(5, rgb(21, 19, 34)),
            surface: color(5, rgb(25, 22, 41)),
            raised: color(15, rgb(42, 37, 68)),
            field,
            border: color(8, rgb(74, 68, 108)),
            text: color(8, rgb(246, 247, 255)),
            muted: color(8, rgb(156, 162, 192)),
            accent: color(13, rgb(174, 88, 252)),
            ink: color(14, rgb(255, 255, 255)),
            danger: color(13, rgb(248, 113, 133)),
            success: color(13, rgb(38, 212, 152)),
            warning: color(13, rgb(251, 176, 64)),
            info: color(13, rgb(56, 189, 248)),
            contrast: high_contrast,
            motion_enabled: animation_enabled && !high_contrast,
            field_brush: unsafe { CreateSolidBrush(field) },
        }
    }

    /// Mode order: 0 = SmartClean, 1 = Apps, 2 = DiskAnalyzer, 3 = SystemRepair.
    pub fn mode_accents(&self, mode_idx: usize) -> (Color, Color) {
        if self.contrast {
            return (self.accent, self.accent);
        }
        match mode_idx {
            0 => (rgb(176, 88, 252), rgb(236, 78, 174)),
            1 => (rgb(92, 124, 250), rgb(146, 98, 255)),
            2 => (rgb(38, 212, 236), rgb(192, 116, 252)),
            _ => (rgb(56, 189, 248), rgb(38, 212, 152)),
        }
    }

    pub fn apply_caption(&self, window: Handle) {
        let dark = i32::from(!self.contrast);
        let round_corners = 2_i32; // DWMWCP_ROUND on Windows 11 (ignored safely on Windows 10).
        let border = if self.contrast {
            u32::MAX
        } else {
            rgb(38, 35, 58)
        };
        let caption = if self.contrast {
            u32::MAX
        } else {
            rgb(14, 12, 25)
        };
        let text = if self.contrast {
            u32::MAX
        } else {
            rgb(244, 246, 255)
        };
        unsafe {
            DwmSetWindowAttribute(window, 20, (&dark as *const i32).cast(), 4);
            DwmSetWindowAttribute(window, 33, (&round_corners as *const i32).cast(), 4);
            DwmSetWindowAttribute(window, 34, (&border as *const Color).cast(), 4);
            DwmSetWindowAttribute(window, 35, (&caption as *const Color).cast(), 4);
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
        unsafe { DeleteObject(self.field_brush) };
    }
}

#[repr(C)]
struct HighContrast {
    size: u32,
    flags: u32,
    scheme: *mut u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, width: i32, height: i32) -> Self {
        let w = if width > 0 { width } else { 0 };
        let h = if height > 0 { height } else { 0 };
        Self {
            left,
            top,
            right: left + w,
            bottom: top + h,
        }
    }

    pub const fn width(self) -> i32 {
        self.right - self.left
    }

    pub const fn height(self) -> i32 {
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

    pub const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub const fn center(self) -> (i32, i32) {
        (self.left + self.width() / 2, self.top + self.height() / 2)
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
    fn DeleteObject(object: Handle) -> i32;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn SetTextColor(dc: Handle, color: Color) -> Color;
    fn SetBkColor(dc: Handle, color: Color) -> Color;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
    fn CreateSolidBrush(color: Color) -> Handle;
    fn SaveDC(dc: Handle) -> i32;
    fn RestoreDC(dc: Handle, saved: i32) -> i32;
    fn IntersectClipRect(dc: Handle, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn GdiFlush() -> i32;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(
        window: Handle,
        attribute: u32,
        value: *const c_void,
        size: u32,
    ) -> i32;
    fn DwmFlush() -> i32;
}

/// Blocks until the Desktop Window Manager completes its next composition VSync.
pub fn flush_dwm() -> bool {
    unsafe { DwmFlush() == 0 }
}

/// Flushes pending GDI calls before writing to a shared DIB via GDI+.
pub fn gdi_flush() {
    unsafe { GdiFlush() };
}

pub struct ClipGuard {
    dc: Handle,
    saved: i32,
}

impl Drop for ClipGuard {
    fn drop(&mut self) {
        if self.saved != 0 {
            unsafe { RestoreDC(self.dc, self.saved) };
        }
    }
}

#[derive(Clone, Copy)]
pub struct Canvas(pub Handle);

impl Canvas {
    /// Begins a Win32 paint transaction and passes the target DC and dirty rect to `draw`.
    pub fn begin_paint(window: Handle, draw: impl FnOnce(Handle, Rect)) {
        // The Paint struct stays alive and valid until EndPaint completes.
        unsafe {
            let mut paint: Paint = std::mem::zeroed();
            let target = BeginPaint(window, &mut paint);
            if !target.is_null() {
                draw(target, paint.rect);
                EndPaint(window, &paint);
            }
        }
    }

    pub fn begin_clip(self, rect: Rect) -> ClipGuard {
        let saved = unsafe { SaveDC(self.0) };
        if saved != 0 {
            unsafe { IntersectClipRect(self.0, rect.left, rect.top, rect.right, rect.bottom) };
        }
        ClipGuard { dc: self.0, saved }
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
        self.fill(bounds, color);
    }

    pub fn glass(self, bounds: Rect, radius: i32, rim: Color, from: Color, to: Color) {
        if let Some(g) = Graphics::from_hdc(self.0) {
            let hi = if from != to || rim != from { 30 } else { 0 };
            g.glass_card(
                bounds,
                radius.max(0) as f32,
                gdiplus::argb(255, from),
                gdiplus::argb(255, to),
                gdiplus::argb(255, rim),
                hi,
            );
            return;
        }
        self.fill(bounds, rim);
        self.fill(bounds.inset(1), from);
    }

    pub fn text(self, area: Rect, text: &str, font: Handle, color: Color, center: bool) {
        let mut area = area;
        let text = wide(text);
        if text.len() <= 1 {
            return;
        }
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

    pub fn text_wrap_center(self, mut area: Rect, text: &str, font: Handle, color: Color) {
        let text = wide(text);
        if text.len() <= 1 {
            return;
        }
        unsafe {
            let old = SelectObject(self.0, font);
            SetBkMode(self.0, 1);
            SetTextColor(self.0, color);
            DrawTextW(
                self.0,
                text.as_ptr(),
                (text.len() - 1) as i32,
                &mut area,
                0x01 | 0x10 | 0x800 | 0x40000,
            );
            SelectObject(self.0, old);
        }
    }

    pub fn text_right(self, mut area: Rect, text: &str, font: Handle, color: Color) {
        let text = wide(text);
        if text.len() <= 1 {
            return;
        }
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
        if text.len() <= 1 {
            return;
        }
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
}

/// Inputs sampled once per frame by `Animator::tick`.
#[derive(Clone, Copy, Debug)]
pub struct TickInput {
    pub enabled: bool,
    pub hovered: Option<u64>,
    pub pressed: Option<u64>,
    pub target_sidebar_y: f32,
    pub cta_hover: bool,
    pub cta_press: bool,
    pub cta_mag_target: (f32, f32),
}

/// Frame-delta damped spring and exponential smoothing engine for high-refresh UI motion.
pub struct Animator {
    started: Instant,
    last_tick: Instant,
    pub sidebar_y: f32,
    sidebar_vel: f32,
    sidebar_init: bool,
    pub mode_fade: f32,
    pub view_fade: f32,
    pub scroll_y: f32,
    pub scroll_target: f32,
    cursor_x: f32,
    cursor_y: f32,
    cursor_inside: bool,
    cursor_smooth_x: f32,
    cursor_smooth_y: f32,
    cursor_init: bool,
    cta_scale: f32,
    cta_vel: f32,
    cta_mag_x: f32,
    cta_mag_y: f32,
    scan_start: Option<Instant>,
    hover_levels: HashMap<u64, f32>,
    press_levels: HashMap<u64, f32>,
    settling: bool,
}

impl Default for Animator {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            last_tick: now,
            sidebar_y: 0.0,
            sidebar_vel: 0.0,
            sidebar_init: false,
            mode_fade: 1.0,
            view_fade: 1.0,
            scroll_y: 0.0,
            scroll_target: 0.0,
            cursor_x: 0.0,
            cursor_y: 0.0,
            cursor_inside: false,
            cursor_smooth_x: 0.0,
            cursor_smooth_y: 0.0,
            cursor_init: false,
            cta_scale: 1.0,
            cta_vel: 0.0,
            cta_mag_x: 0.0,
            cta_mag_y: 0.0,
            scan_start: None,
            hover_levels: HashMap::new(),
            press_levels: HashMap::new(),
            settling: false,
        }
    }
}

impl Animator {
    pub fn reset_clock(&mut self) {
        self.last_tick = Instant::now();
    }

    pub fn wake(&mut self) {
        self.settling = true;
    }

    pub fn is_settling(&self) -> bool {
        self.settling
    }

    pub fn set_cursor(&mut self, x: f32, y: f32) {
        self.cursor_x = x;
        self.cursor_y = y;
        self.cursor_inside = true;
        if !self.cursor_init {
            self.cursor_smooth_x = x;
            self.cursor_smooth_y = y;
            self.cursor_init = true;
        }
    }

    pub fn clear_cursor(&mut self) {
        self.cursor_inside = false;
    }

    pub fn cursor_smooth(&self) -> Option<(f32, f32)> {
        (self.cursor_inside && self.cursor_init)
            .then_some((self.cursor_smooth_x, self.cursor_smooth_y))
    }

    pub fn cta_scale(&self) -> f32 {
        self.cta_scale
    }

    pub fn cta_magnet(&self) -> (f32, f32) {
        (self.cta_mag_x, self.cta_mag_y)
    }

    pub fn sidebar_velocity(&self) -> f32 {
        self.sidebar_vel
    }

    pub fn trigger_mode_switch(&mut self) {
        self.mode_fade = 0.0;
        self.view_fade = 0.0;
        self.scroll_y = 0.0;
        self.scroll_target = 0.0;
        self.settling = true;
    }

    pub fn trigger_view_reveal(&mut self) {
        self.view_fade = 0.0;
        self.settling = true;
    }

    pub fn set_scan(&mut self, scanning: bool) {
        if scanning {
            self.scan_start.get_or_insert_with(Instant::now);
        } else {
            self.scan_start = None;
        }
    }

    pub fn scan_elapsed(&self, enabled: bool) -> Option<f32> {
        self.scan_start.map(|s| {
            if enabled {
                s.elapsed().as_secs_f32()
            } else {
                0.0
            }
        })
    }

    pub fn elapsed_secs(&self, enabled: bool) -> f32 {
        if enabled {
            self.started.elapsed().as_secs_f32()
        } else {
            0.0
        }
    }

    pub fn hover(&self, key: u64) -> f32 {
        self.hover_levels.get(&key).copied().unwrap_or(0.0)
    }

    pub fn press(&self, key: u64) -> f32 {
        self.press_levels.get(&key).copied().unwrap_or(0.0)
    }

    pub fn mode_crossfade(&self) -> f32 {
        1.0 - (1.0 - self.mode_fade.clamp(0.0, 1.0)).powi(3)
    }

    pub fn view_reveal(&self) -> f32 {
        1.0 - (1.0 - self.view_fade.clamp(0.0, 1.0)).powi(3)
    }

    pub fn view_reveal_stagger(&self, delay_frac: f32) -> f32 {
        let d = delay_frac.clamp(0.0, 0.9);
        let t = ((self.view_fade - d) / (1.0 - d)).clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }

    pub fn snap_scroll(&mut self, value: f32) {
        let v = value.max(0.0);
        self.scroll_y = v;
        self.scroll_target = v;
    }

    pub fn add_scroll(&mut self, delta: f32, max_scroll: f32) {
        self.scroll_target = (self.scroll_target + delta).clamp(0.0, max_scroll.max(0.0));
        self.settling = true;
    }

    pub fn clamp_scroll(&mut self, max_scroll: f32) {
        let max_s = max_scroll.max(0.0);
        self.scroll_target = self.scroll_target.clamp(0.0, max_s);
        self.scroll_y = self.scroll_y.clamp(0.0, max_s);
    }

    /// Advances all active springs and fades by real `dt`. Returns true if more frames are needed.
    pub fn tick(&mut self, input: TickInput) -> bool {
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_tick)
            .as_secs_f32()
            .clamp(0.0005, 0.05);
        self.last_tick = now;

        if !input.enabled {
            self.sidebar_y = input.target_sidebar_y;
            self.sidebar_vel = 0.0;
            self.sidebar_init = true;
            self.mode_fade = 1.0;
            self.view_fade = 1.0;
            self.scroll_y = self.scroll_target;
            self.cta_scale = 1.0;
            self.cta_vel = 0.0;
            self.cta_mag_x = 0.0;
            self.cta_mag_y = 0.0;
            self.hover_levels.clear();
            if let Some(k) = input.hovered {
                self.hover_levels.insert(k, 1.0);
            }
            self.press_levels.clear();
            if let Some(k) = input.pressed {
                self.press_levels.insert(k, 1.0);
            }
            self.settling = false;
            return false;
        }

        let mut moving = false;

        // Gentle damped spring for the floating sidebar active pill.
        if !self.sidebar_init {
            self.sidebar_y = input.target_sidebar_y;
            self.sidebar_vel = 0.0;
            self.sidebar_init = true;
        } else {
            let steps = if dt > 0.016 { 2 } else { 1 };
            let h = dt / steps as f32;
            const STIFFNESS: f32 = 340.0;
            const DAMPING: f32 = 25.0;
            for _ in 0..steps {
                let disp = input.target_sidebar_y - self.sidebar_y;
                let accel = disp * STIFFNESS - self.sidebar_vel * DAMPING;
                self.sidebar_vel += accel * h;
                self.sidebar_y += self.sidebar_vel * h;
            }
            if (input.target_sidebar_y - self.sidebar_y).abs() > 0.2 || self.sidebar_vel.abs() > 1.5
            {
                moving = true;
            } else {
                self.sidebar_y = input.target_sidebar_y;
                self.sidebar_vel = 0.0;
            }
        }

        // Elastic tactile spring for the circular Hero Scan/Map CTA button.
        let target_scale = if input.cta_press {
            0.94
        } else if input.cta_hover {
            1.08
        } else {
            1.0
        };
        {
            let steps = if dt > 0.016 { 2 } else { 1 };
            let h = dt / steps as f32;
            const CTA_STIFF: f32 = 320.0;
            const CTA_DAMP: f32 = 22.0;
            for _ in 0..steps {
                let disp = target_scale - self.cta_scale;
                let accel = disp * CTA_STIFF - self.cta_vel * CTA_DAMP;
                self.cta_vel += accel * h;
                self.cta_scale += self.cta_vel * h;
            }
            if (target_scale - self.cta_scale).abs() > 0.002 || self.cta_vel.abs() > 0.01 {
                moving = true;
            } else {
                self.cta_scale = target_scale;
                self.cta_vel = 0.0;
            }
        }

        // Smooth magnetic pull offset on the circular Scan/Map CTA.
        let mag_k = 1.0 - (-18.0 * dt).exp();
        let (tx, ty) = input.cta_mag_target;
        self.cta_mag_x += (tx - self.cta_mag_x) * mag_k;
        self.cta_mag_y += (ty - self.cta_mag_y) * mag_k;
        if (tx - self.cta_mag_x).abs() > 0.08 || (ty - self.cta_mag_y).abs() > 0.08 {
            moving = true;
        } else {
            self.cta_mag_x = tx;
            self.cta_mag_y = ty;
        }

        // Silky cursor smoothing for hero 3D parallax.
        if self.cursor_inside && self.cursor_init {
            let cur_k = 1.0 - (-12.0 * dt).exp();
            self.cursor_smooth_x += (self.cursor_x - self.cursor_smooth_x) * cur_k;
            self.cursor_smooth_y += (self.cursor_y - self.cursor_smooth_y) * cur_k;
        }

        if self.mode_fade < 1.0 {
            self.mode_fade = (self.mode_fade + dt / 0.24).min(1.0);
            moving = true;
        }

        if self.view_fade < 1.0 {
            self.view_fade = (self.view_fade + dt / 0.34).min(1.0);
            moving = true;
        }

        // Silky macOS-like inertial scrolling deceleration.
        let scroll_diff = self.scroll_target - self.scroll_y;
        if scroll_diff.abs() > 0.2 {
            let k = 1.0 - (-13.5 * dt).exp();
            self.scroll_y += scroll_diff * k;
            moving = true;
        } else {
            self.scroll_y = self.scroll_target;
        }

        if let Some(k) = input.hovered {
            self.hover_levels.entry(k).or_insert(0.0);
        }
        let hover_k = 1.0 - (-22.0 * dt).exp();
        self.hover_levels.retain(|&key, val| {
            let target = if input.hovered == Some(key) { 1.0 } else { 0.0 };
            *val += (target - *val) * hover_k;
            if (target - *val).abs() > 0.005 {
                moving = true;
                true
            } else {
                target > 0.0
            }
        });

        if let Some(k) = input.pressed {
            self.press_levels.entry(k).or_insert(0.0);
        }
        let press_k = 1.0 - (-34.0 * dt).exp();
        self.press_levels.retain(|&key, val| {
            let target = if input.pressed == Some(key) { 1.0 } else { 0.0 };
            *val += (target - *val) * press_k;
            if (target - *val).abs() > 0.008 {
                moving = true;
                true
            } else {
                target > 0.0
            }
        });

        self.settling = moving;
        moving
    }
}

#[cfg(test)]
mod tests {
    use super::{Animator, TickInput};

    #[test]
    fn animator_spring_and_reveal_settle_cleanly() {
        let mut anim = Animator::default();
        anim.tick(TickInput {
            enabled: true,
            hovered: None,
            pressed: None,
            target_sidebar_y: 100.0,
            cta_hover: false,
            cta_press: false,
            cta_mag_target: (0.0, 0.0),
        });
        assert_eq!(anim.sidebar_y, 100.0);
        assert_eq!(anim.cta_scale(), 1.0);
        assert!(!anim.is_settling());

        anim.trigger_mode_switch();
        assert!(anim.is_settling());
        assert_eq!(anim.view_reveal(), 0.0);
        assert_eq!(anim.view_reveal_stagger(0.25), 0.0);
        assert_eq!(anim.mode_crossfade(), 0.0);

        // Advance with disabled motion to confirm instant settle.
        assert!(!anim.tick(TickInput {
            enabled: false,
            hovered: Some(42),
            pressed: None,
            target_sidebar_y: 220.0,
            cta_hover: true,
            cta_press: false,
            cta_mag_target: (4.0, -3.0),
        }));
        assert_eq!(anim.sidebar_y, 220.0);
        assert_eq!(anim.cta_scale(), 1.0);
        assert_eq!(anim.cta_magnet(), (0.0, 0.0));
        assert_eq!(anim.view_reveal(), 1.0);
        assert_eq!(anim.view_reveal_stagger(0.25), 1.0);
        assert_eq!(anim.mode_crossfade(), 1.0);
        assert_eq!(anim.hover(42), 1.0);
        assert!(!anim.is_settling());
    }
}
