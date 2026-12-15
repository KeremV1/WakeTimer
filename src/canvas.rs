use crate::prefs::wide;
use std::{
    ffi::c_void,
    mem::zeroed,
    ptr::{null, null_mut},
    slice,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Dwm::{
            DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
            DwmSetWindowAttribute,
        },
        Gdi::*,
        GdiPlus::*,
    },
    UI::WindowsAndMessaging::*,
};

const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;

pub const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

pub const fn argb(color: u32, alpha: u8) -> u32 {
    ((alpha as u32) << 24)
        | ((color & 0xff) << 16)
        | (color & 0xff00)
        | ((color >> 16) & 0xff)
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub card: u32,
    pub well: u32,
    pub elevated: u32,
    pub border: u32,
    pub subtle_border: u32,
    pub text: u32,
    pub muted: u32,
    pub disabled: u32,
    pub cyan: u32,
    pub cyan_bright: u32,
    pub cyan_hover: u32,
    pub amber: u32,
    pub amber_hover: u32,
    pub on_bright: u32,
    pub danger: u32,
}

pub const DARK: Palette = Palette {
    card: rgb(19, 25, 38),
    well: rgb(11, 15, 25),
    elevated: rgb(29, 38, 57),
    border: rgb(44, 57, 82),
    subtle_border: rgb(30, 40, 60),
    text: rgb(243, 246, 252),
    muted: rgb(148, 163, 189),
    disabled: rgb(88, 102, 128),
    cyan: rgb(6, 182, 212),
    cyan_bright: rgb(34, 211, 238),
    cyan_hover: rgb(74, 224, 246),
    amber: rgb(245, 158, 11),
    amber_hover: rgb(251, 191, 36),
    on_bright: rgb(8, 20, 32),
    danger: rgb(239, 68, 68),
};

pub const LIGHT: Palette = Palette {
    card: rgb(255, 255, 255),
    well: rgb(242, 245, 250),
    elevated: rgb(255, 255, 255),
    border: rgb(210, 219, 233),
    subtle_border: rgb(225, 232, 242),
    text: rgb(15, 23, 42),
    muted: rgb(100, 116, 139),
    disabled: rgb(160, 174, 196),
    cyan: rgb(8, 145, 178),
    cyan_bright: rgb(6, 182, 212),
    cyan_hover: rgb(34, 211, 238),
    amber: rgb(234, 138, 4),
    amber_hover: rgb(245, 158, 11),
    on_bright: rgb(6, 18, 28),
    danger: rgb(220, 38, 38),
};

#[derive(Clone, Copy, Default)]
pub struct RectI {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl RectI {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn right(self) -> i32 {
        self.x + self.w
    }

    pub const fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub const fn cx(self) -> i32 {
        self.x + self.w / 2
    }

    pub const fn cy(self) -> i32 {
        self.y + self.h / 2
    }

    pub const fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub const fn inset(self, d: i32) -> Self {
        Self {
            x: self.x + d,
            y: self.y + d,
            w: self.w - 2 * d,
            h: self.h - 2 * d,
        }
    }

    pub const fn to_win(self) -> RECT {
        RECT {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
}

pub fn scale_px(value: i32, dpi: i32) -> i32 {
    (value * dpi + 48) / 96
}

pub fn scale_f(value: f32, dpi: i32) -> f32 {
    value * (dpi as f32) / 96.0
}

pub struct Fonts {
    pub xs: HFONT,
    pub xs_semi: HFONT,
    pub body: HFONT,
    pub semi: HFONT,
    pub title: HFONT,
    pub clock: HFONT,
    pub pill_clock: HFONT,
    pub mono_sm: HFONT,
}

impl Fonts {
    pub unsafe fn new(dpi: i32) -> Self {
        unsafe {
            Self {
                xs: create_font(dpi, 12, FW_NORMAL, "Segoe UI"),
                xs_semi: create_font(dpi, 12, FW_SEMIBOLD, "Segoe UI"),
                body: create_font(dpi, 13, FW_NORMAL, "Segoe UI"),
                semi: create_font(dpi, 13, FW_SEMIBOLD, "Segoe UI"),
                title: create_font(dpi, 16, FW_BOLD, "Segoe UI"),
                clock: create_font(dpi, 28, FW_SEMIBOLD, "Bahnschrift"),
                pill_clock: create_font(dpi, 14, FW_SEMIBOLD, "Bahnschrift"),
                mono_sm: create_font(dpi, 13, FW_SEMIBOLD, "Consolas"),
            }
        }
    }

    pub unsafe fn destroy(&mut self) {
        unsafe {
            for f in [
                self.xs,
                self.xs_semi,
                self.body,
                self.semi,
                self.title,
                self.clock,
                self.pill_clock,
                self.mono_sm,
            ] {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            self.destroy();
        }
    }
}

unsafe fn create_font(dpi: i32, size: i32, weight: u32, family: &str) -> HFONT {
    unsafe {
        CreateFontW(
            -scale_px(size, dpi),
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            DEFAULT_PITCH as u32,
            wide(family).as_ptr(),
        )
    }
}

/// Applies Windows 11 native DWM rounded corners, border color, and dark mode frame.
/// Returns `true` if DWM rounded corners are active; on Windows 10 falls back to region clipping and returns `false`.
pub unsafe fn apply_window_frame(
    hwnd: HWND,
    width: i32,
    height: i32,
    dpi: i32,
    dark: bool,
    palette: &Palette,
) -> bool {
    unsafe {
        let dark_flag: i32 = i32::from(dark);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark_flag as *const i32).cast::<c_void>(),
            size_of::<i32>() as u32,
        );
        let corner = DWMWCP_ROUND;
        let hr = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&corner as *const i32).cast::<c_void>(),
            size_of::<i32>() as u32,
        );
        let border_color = palette.border;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            (&border_color as *const u32).cast::<c_void>(),
            size_of::<u32>() as u32,
        );
        if hr >= 0 {
            SetWindowRgn(hwnd, null_mut(), 0);
            true
        } else {
            let d = 2 * scale_px(14, dpi);
            let rgn = CreateRoundRectRgn(0, 0, width + 1, height + 1, d, d);
            if !rgn.is_null() && SetWindowRgn(hwnd, rgn, IsWindowVisible(hwnd)) == 0 {
                DeleteObject(rgn);
            }
            false
        }
    }
}

pub struct Painter {
    pub dc: HDC,
    pub gp: *mut GpGraphics,
    pub dpi: i32,
}

impl Painter {
    pub fn pf(&self, v: f32) -> f32 {
        scale_f(v, self.dpi)
    }

    pub fn fill_solid_bg(&self, w: i32, h: i32, color: u32) {
        unsafe {
            let brush = CreateSolidBrush(color);
            let rc = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            FillRect(self.dc, &rc, brush);
            DeleteObject(brush);
        }
    }

    pub fn fill_round(&self, r: RectI, radius: f32, color: u32, alpha: u8) {
        if r.w <= 0 || r.h <= 0 || self.gp.is_null() {
            return;
        }
        unsafe {
            let path = round_path(r.x as f32, r.y as f32, r.w as f32, r.h as f32, radius);
            if path.is_null() {
                return;
            }
            let mut brush = null_mut();
            if GdipCreateSolidFill(argb(color, alpha), &mut brush) == 0 {
                GdipFillPath(self.gp, brush.cast(), path);
                GdipDeleteBrush(brush.cast());
            }
            GdipDeletePath(path);
        }
    }

    pub fn stroke_round(&self, r: RectI, radius: f32, color: u32, alpha: u8, width: f32) {
        if r.w <= 1 || r.h <= 1 || self.gp.is_null() {
            return;
        }
        unsafe {
            let half = width * 0.5;
            let path = round_path(
                r.x as f32 + half,
                r.y as f32 + half,
                r.w as f32 - width,
                r.h as f32 - width,
                (radius - half).max(1.0),
            );
            if path.is_null() {
                return;
            }
            let mut pen = null_mut();
            if GdipCreatePen1(argb(color, alpha), width, UnitPixel, &mut pen) == 0 {
                GdipDrawPath(self.gp, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }

    pub fn card(
        &self,
        r: RectI,
        radius: f32,
        fill: u32,
        fill_alpha: u8,
        border: u32,
        border_alpha: u8,
        border_width: f32,
    ) {
        self.fill_round(r, radius, fill, fill_alpha);
        if border_alpha > 0 && border_width > 0.0 {
            self.stroke_round(r, radius, border, border_alpha, border_width);
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, radius: f32, color: u32, alpha: u8) {
        if self.gp.is_null() {
            return;
        }
        unsafe {
            let mut brush = null_mut();
            if GdipCreateSolidFill(argb(color, alpha), &mut brush) == 0 {
                GdipFillEllipse(
                    self.gp,
                    brush.cast(),
                    cx - radius,
                    cy - radius,
                    radius * 2.0,
                    radius * 2.0,
                );
                GdipDeleteBrush(brush.cast());
            }
        }
    }

    pub fn arc(
        &self,
        cx: f32,
        cy: f32,
        radius: f32,
        start_deg: f32,
        sweep_deg: f32,
        color: u32,
        alpha: u8,
        width: f32,
    ) {
        if self.gp.is_null() || sweep_deg.abs() < 0.2 {
            return;
        }
        unsafe {
            let mut pen = null_mut();
            if GdipCreatePen1(argb(color, alpha), width, UnitPixel, &mut pen) == 0 {
                GdipSetPenStartCap(pen, LineCapRound);
                GdipSetPenEndCap(pen, LineCapRound);
                GdipDrawArc(
                    self.gp,
                    pen,
                    cx - radius,
                    cy - radius,
                    radius * 2.0,
                    radius * 2.0,
                    start_deg,
                    sweep_deg,
                );
                GdipDeletePen(pen);
            }
        }
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: u32, alpha: u8, width: f32) {
        if self.gp.is_null() {
            return;
        }
        unsafe {
            let mut pen = null_mut();
            if GdipCreatePen1(argb(color, alpha), width, UnitPixel, &mut pen) == 0 {
                GdipSetPenStartCap(pen, LineCapRound);
                GdipSetPenEndCap(pen, LineCapRound);
                GdipDrawLine(self.gp, pen, x1, y1, x2, y2);
                GdipDeletePen(pen);
            }
        }
    }

    pub fn polyline(&self, pts: &[(f32, f32)], color: u32, alpha: u8, width: f32) {
        if self.gp.is_null() || pts.len() < 2 {
            return;
        }
        unsafe {
            let gp_pts: Vec<PointF> = pts.iter().map(|&(x, y)| PointF { X: x, Y: y }).collect();
            let mut pen = null_mut();
            if GdipCreatePen1(argb(color, alpha), width, UnitPixel, &mut pen) == 0 {
                GdipSetPenStartCap(pen, LineCapRound);
                GdipSetPenEndCap(pen, LineCapRound);
                GdipSetPenLineJoin(pen, LineJoinRound);
                GdipDrawLines(self.gp, pen, gp_pts.as_ptr(), gp_pts.len() as i32);
                GdipDeletePen(pen);
            }
        }
    }

    pub fn fill_polygon(&self, pts: &[(f32, f32)], color: u32, alpha: u8) {
        if self.gp.is_null() || pts.len() < 3 {
            return;
        }
        unsafe {
            let gp_pts: Vec<PointF> = pts.iter().map(|&(x, y)| PointF { X: x, Y: y }).collect();
            let mut brush = null_mut();
            if GdipCreateSolidFill(argb(color, alpha), &mut brush) == 0 {
                GdipFillPolygon(
                    self.gp,
                    brush.cast(),
                    gp_pts.as_ptr(),
                    gp_pts.len() as i32,
                    FillModeWinding,
                );
                GdipDeleteBrush(brush.cast());
            }
        }
    }

    pub fn hline(&self, x: i32, y: i32, w: i32, color: u32) {
        unsafe {
            let brush = CreateSolidBrush(color);
            let rc = RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + 1,
            };
            FillRect(self.dc, &rc, brush);
            DeleteObject(brush);
        }
    }

    pub fn text(&self, font: HFONT, color: u32, r: RectI, text: &str, align: u32) {
        if self.dc.is_null() || text.is_empty() {
            return;
        }
        unsafe {
            let old = SelectObject(self.dc, font);
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, color);
            let mut rc = r.to_win();
            let mut buf = wide(text);
            DrawTextW(
                self.dc,
                buf.as_mut_ptr(),
                -1,
                &mut rc,
                align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            SelectObject(self.dc, old);
        }
    }

    pub fn measure_text(&self, font: HFONT, text: &str) -> i32 {
        if self.dc.is_null() || text.is_empty() {
            return 0;
        }
        unsafe {
            let old = SelectObject(self.dc, font);
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 1000,
                bottom: 100,
            };
            let mut buf = wide(text);
            DrawTextW(
                self.dc,
                buf.as_mut_ptr(),
                -1,
                &mut rc,
                DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(self.dc, old);
            rc.right - rc.left
        }
    }

    /// GDI+ anti-aliased text with alpha preservation (used for layered per-pixel alpha capsule window).
    pub fn gp_text(
        &self,
        family: &str,
        px_size: f32,
        bold: bool,
        color: u32,
        alpha: u8,
        r: RectI,
        text: &str,
        center: bool,
    ) {
        if self.gp.is_null() || text.is_empty() {
            return;
        }
        unsafe {
            let mut fam = null_mut();
            if GdipCreateFontFamilyFromName(wide(family).as_ptr(), null_mut(), &mut fam) != 0 {
                return;
            }
            let style = if bold { FontStyleBold } else { FontStyleRegular };
            let mut font = null_mut();
            if GdipCreateFont(fam, px_size, style, UnitPixel, &mut font) == 0 {
                let mut fmt = null_mut();
                if GdipCreateStringFormat(0, 0, &mut fmt) == 0 {
                    // StringAlignmentCenter = 1, StringAlignmentNear = 0
                    GdipSetStringFormatAlign(fmt, if center { 1 } else { 0 });
                    GdipSetStringFormatLineAlign(fmt, 1);
                    let mut brush = null_mut();
                    if GdipCreateSolidFill(argb(color, alpha), &mut brush) == 0 {
                        let layout = RectF {
                            X: r.x as f32,
                            Y: r.y as f32,
                            Width: r.w as f32,
                            Height: r.h as f32,
                        };
                        let wtext: Vec<u16> = text.encode_utf16().collect();
                        GdipSetTextRenderingHint(self.gp, TextRenderingHintAntiAliasGridFit);
                        GdipDrawString(
                            self.gp,
                            wtext.as_ptr(),
                            wtext.len() as i32,
                            font,
                            &layout,
                            fmt,
                            brush.cast(),
                        );
                        GdipDeleteBrush(brush.cast());
                    }
                    GdipDeleteStringFormat(fmt);
                }
                GdipDeleteFont(font);
            }
            GdipDeleteFontFamily(fam);
        }
    }

    // ---- Vector Brand & UI Icons ----

    /// Draws a sculpted curved-waist 4-point Bezier spark star matching WakeTimer.ico.
    pub fn fill_spark(&self, cx: f32, cy: f32, outer: f32, color: u32, alpha: u8) {
        if self.gp.is_null() || outer <= 0.5 {
            return;
        }
        unsafe {
            let mut path = null_mut();
            if GdipCreatePath(FillModeWinding, &mut path) != 0 {
                return;
            }
            let w = outer * 0.24;
            GdipAddPathBezier(path, cx, cy - outer, cx + w, cy - w, cx + w, cy - w, cx + outer, cy);
            GdipAddPathBezier(path, cx + outer, cy, cx + w, cy + w, cx + w, cy + w, cx, cy + outer);
            GdipAddPathBezier(path, cx, cy + outer, cx - w, cy + w, cx - w, cy + w, cx - outer, cy);
            GdipAddPathBezier(path, cx - outer, cy, cx - w, cy - w, cx - w, cy - w, cx, cy - outer);
            GdipClosePathFigure(path);
            let mut brush = null_mut();
            if GdipCreateSolidFill(argb(color, alpha), &mut brush) == 0 {
                GdipFillPath(self.gp, brush.cast(), path);
                GdipDeleteBrush(brush.cast());
            }
            GdipDeletePath(path);
        }
    }

    /// Draws the WakeTimer vector brand mark: luminous open arc + two-tone hands + center jewel + curved sun-spark.
    pub fn draw_brand_icon(&self, cx: f32, cy: f32, radius: f32, dial_color: u32, star_color: u32) {
        let stroke = (radius * 0.25).max(1.5);
        // Soft neon bloom + open chronometer arc (14..280 deg)
        self.arc(cx, cy, radius, 14.0, 266.0, dial_color, 55, stroke * 1.55);
        self.arc(cx, cy, radius, 14.0, 266.0, dial_color, 255, stroke);

        // Upward ice-white minute hand & cyan hour hand
        let hand_sw = (stroke * 0.86).max(1.3);
        self.line(cx, cy, cx, cy - radius * 0.53, rgb(240, 253, 255), 255, hand_sw);
        self.line(
            cx,
            cy,
            cx + radius * 0.43,
            cy + radius * 0.27,
            dial_color,
            255,
            hand_sw * 0.94,
        );
        // Center jewel pivot
        self.fill_circle(cx, cy, (stroke * 0.58).max(1.2), rgb(240, 253, 255), 255);

        // Curved Bezier sun-spark + golden aura in open top-right gap
        let sx = cx + radius * 0.80;
        let sy = cy - radius * 0.77;
        let outer = radius * 0.50;
        self.fill_circle(sx, sy, outer * 1.15, star_color, 55);
        self.fill_spark(sx, sy, outer, star_color, 255);
    }

    /// Draws the titlebar miniature squircle app tile containing the brand mark (high contrast in both Dark & Light themes).
    pub fn draw_title_badge(&self, r: RectI) {
        let rad = r.h as f32 * 0.25;
        self.card(
            r,
            rad,
            rgb(14, 23, 43),
            255,
            rgb(56, 189, 248),
            85,
            1.0,
        );
        let cx = r.cx() as f32 - r.w as f32 * 0.03;
        let cy = r.cy() as f32 + r.h as f32 * 0.03;
        self.draw_brand_icon(
            cx,
            cy,
            r.w as f32 * 0.30,
            rgb(34, 211, 238),
            rgb(251, 191, 36),
        );
    }

    pub fn draw_sun_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let sw = (r * 0.26).max(1.3);
        self.arc(cx, cy, r * 0.46, 0.0, 360.0, color, 255, sw);
        for i in 0..8 {
            let a = (i as f32) * std::f32::consts::TAU / 8.0;
            let r1 = r * 0.72;
            let r2 = r;
            self.line(
                cx + a.cos() * r1,
                cy + a.sin() * r1,
                cx + a.cos() * r2,
                cy + a.sin() * r2,
                color,
                255,
                sw * 0.85,
            );
        }
    }

    pub fn draw_moon_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let sw = (r * 0.28).max(1.3);
        self.arc(cx, cy, r * 0.78, 35.0, 255.0, color, 255, sw);
        self.arc(
            cx + r * 0.34,
            cy - r * 0.26,
            r * 0.62,
            70.0,
            190.0,
            color,
            255,
            sw * 0.85,
        );
    }

    pub fn draw_gear_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let sw = (r * 0.22).max(1.2);
        self.arc(cx, cy, r * 0.38, 0.0, 360.0, color, 255, sw);
        self.arc(cx, cy, r * 0.72, 0.0, 360.0, color, 180, sw * 0.85);
        for i in 0..8 {
            let a = (i as f32) * std::f32::consts::TAU / 8.0;
            self.line(
                cx + a.cos() * (r * 0.70),
                cy + a.sin() * (r * 0.70),
                cx + a.cos() * r,
                cy + a.sin() * r,
                color,
                255,
                sw,
            );
        }
    }

    pub fn draw_pill_icon(&self, cx: f32, cy: f32, w: f32, h: f32, color: u32) {
        let r = RectI::new(
            (cx - w * 0.5).round() as i32,
            (cy - h * 0.5).round() as i32,
            w.round() as i32,
            h.round() as i32,
        );
        self.stroke_round(r, h * 0.5, color, 255, self.pf(1.5));
        self.fill_circle(cx - w * 0.2, cy, h * 0.16, color, 255);
    }

    pub fn draw_back_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let sw = self.pf(1.7);
        self.line(cx + r * 0.8, cy, cx - r * 0.8, cy, color, 255, sw);
        self.polyline(
            &[
                (cx - r * 0.15, cy - r * 0.65),
                (cx - r * 0.8, cy),
                (cx - r * 0.15, cy + r * 0.65),
            ],
            color,
            255,
            sw,
        );
    }

    pub fn draw_expand_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let sw = self.pf(1.5);
        self.line(cx - r * 0.65, cy + r * 0.65, cx + r * 0.65, cy - r * 0.65, color, 255, sw);
        self.polyline(
            &[
                (cx - r * 0.05, cy - r * 0.65),
                (cx + r * 0.65, cy - r * 0.65),
                (cx + r * 0.65, cy + r * 0.05),
            ],
            color,
            255,
            sw,
        );
    }

    pub fn draw_play_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let pts = [
            (cx - r * 0.55, cy - r * 0.78),
            (cx + r * 0.82, cy),
            (cx - r * 0.55, cy + r * 0.78),
        ];
        self.fill_polygon(&pts, color, 255);
    }

    pub fn draw_pause_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let sw = (r * 0.42).max(1.8);
        let dx = r * 0.44;
        let dy = r * 0.68;
        self.line(cx - dx, cy - dy, cx - dx, cy + dy, color, 255, sw);
        self.line(cx + dx, cy - dy, cx + dx, cy + dy, color, 255, sw);
    }

    pub fn draw_stop_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        let s = (r * 1.7).round().max(7.0) as i32;
        let box_r = RectI::new(
            (cx - s as f32 * 0.5).round() as i32,
            (cy - s as f32 * 0.5).round() as i32,
            s,
            s,
        );
        self.fill_round(box_r, self.pf(1.3), color, 255);
    }
}

unsafe fn round_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> *mut GpPath {
    unsafe {
        let mut path = null_mut();
        if GdipCreatePath(FillModeAlternate, &mut path) != 0 {
            return null_mut();
        }
        let r = radius.min(w * 0.5).min(h * 0.5).max(0.5);
        let d = r * 2.0;
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        path
    }
}

/// Offscreen double-buffered WM_PAINT presenter (zero flicker).
pub unsafe fn paint_buffered(
    target_dc: HDC,
    width: i32,
    height: i32,
    dpi: i32,
    draw: impl FnOnce(&Painter),
) {
    if width <= 0 || height <= 0 {
        return;
    }
    unsafe {
        let mem_dc = CreateCompatibleDC(target_dc);
        if mem_dc.is_null() {
            return;
        }
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut c_void = null_mut();
        let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !dib.is_null() {
            let old_bmp = SelectObject(mem_dc, dib);
            let mut gp = null_mut();
            if GdipCreateFromHDC(mem_dc, &mut gp) == 0 {
                GdipSetSmoothingMode(gp, SmoothingModeAntiAlias8x8);
                GdipSetPixelOffsetMode(gp, PixelOffsetModeHighQuality);
            }
            let painter = Painter {
                dc: mem_dc,
                gp,
                dpi,
            };
            draw(&painter);
            if !gp.is_null() {
                GdipDeleteGraphics(gp);
            }
            BitBlt(target_dc, 0, 0, width, height, mem_dc, 0, 0, SRCCOPY);
            SelectObject(mem_dc, old_bmp);
            DeleteObject(dib);
        }
        DeleteDC(mem_dc);
    }
}

/// Per-pixel premultiplied alpha presenter for the floating Always-on-Top Mini Pill window.
pub unsafe fn present_layered_window(
    hwnd: HWND,
    pos: Option<POINT>,
    width: i32,
    height: i32,
    dpi: i32,
    draw: impl FnOnce(&Painter),
) {
    if width <= 0 || height <= 0 {
        return;
    }
    unsafe {
        let screen_dc = GetDC(null_mut());
        if screen_dc.is_null() {
            return;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(null_mut(), screen_dc);
            return;
        }

        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut c_void = null_mut();
        let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !dib.is_null() && !bits.is_null() {
            let old_bmp = SelectObject(mem_dc, dib);
            let count = (width * height) as usize;
            let pixels = slice::from_raw_parts_mut(bits.cast::<u32>(), count);
            pixels.fill(0);

            let mut gp_bmp = null_mut();
            let mut gp = null_mut();
            if GdipCreateBitmapFromScan0(
                width,
                height,
                width * 4,
                PIXEL_FORMAT_32BPP_ARGB,
                bits.cast::<u8>(),
                &mut gp_bmp,
            ) == 0
            {
                if GdipGetImageGraphicsContext(gp_bmp.cast(), &mut gp) == 0 {
                    GdipSetSmoothingMode(gp, SmoothingModeAntiAlias8x8);
                    GdipSetPixelOffsetMode(gp, PixelOffsetModeHighQuality);
                    let painter = Painter {
                        dc: null_mut(),
                        gp,
                        dpi,
                    };
                    draw(&painter);
                    GdipDeleteGraphics(gp);
                }
                GdipDisposeImage(gp_bmp.cast());
            }

            // Premultiply RGB channels by alpha for UpdateLayeredWindow(AC_SRC_ALPHA)
            for px in pixels.iter_mut() {
                let p = *px;
                let a = (p >> 24) & 0xff;
                if a == 0 {
                    *px = 0;
                } else if a < 255 {
                    let r = (((p >> 16) & 0xff) * a + 127) / 255;
                    let g = (((p >> 8) & 0xff) * a + 127) / 255;
                    let b = ((p & 0xff) * a + 127) / 255;
                    *px = (a << 24) | (r << 16) | (g << 8) | b;
                }
            }

            let size = SIZE {
                cx: width,
                cy: height,
            };
            let src_pt = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let dst_ptr = pos.as_ref().map_or(null(), |p| p as *const POINT);
            UpdateLayeredWindow(
                hwnd,
                screen_dc,
                dst_ptr,
                &size,
                mem_dc,
                &src_pt,
                0,
                &blend,
                ULW_ALPHA,
            );

            SelectObject(mem_dc, old_bmp);
            DeleteObject(dib);
        }
        DeleteDC(mem_dc);
        ReleaseDC(null_mut(), screen_dc);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrayVisual {
    Idle,
    Running,
    Paused,
}

/// Generates a crisp vector HICON in memory for the system tray matching the live timer state.
pub unsafe fn create_tray_icon(size: i32, visual: TrayVisual) -> HICON {
    let size = size.max(16);
    unsafe {
        let screen_dc = GetDC(null_mut());
        if screen_dc.is_null() {
            return null_mut();
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size;
        bmi.bmiHeader.biHeight = -size;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut c_void = null_mut();
        let color_bmp = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mask_bmp = CreateBitmap(size, size, 1, 1, null());
        let mut icon: HICON = null_mut();

        if !color_bmp.is_null() && !mask_bmp.is_null() && !bits.is_null() {
            let pixels = slice::from_raw_parts_mut(bits.cast::<u32>(), (size * size) as usize);
            pixels.fill(0);

            let mut gp_bmp = null_mut();
            let mut gp = null_mut();
            if GdipCreateBitmapFromScan0(
                size,
                size,
                size * 4,
                PIXEL_FORMAT_32BPP_ARGB,
                bits.cast::<u8>(),
                &mut gp_bmp,
            ) == 0
            {
                if GdipGetImageGraphicsContext(gp_bmp.cast(), &mut gp) == 0 {
                    GdipSetSmoothingMode(gp, SmoothingModeAntiAlias8x8);
                    GdipSetPixelOffsetMode(gp, PixelOffsetModeHighQuality);
                    let painter = Painter {
                        dc: null_mut(),
                        gp,
                        dpi: 96,
                    };
                    let c = size as f32 * 0.5;
                    let r = size as f32 * 0.37;
                    match visual {
                        TrayVisual::Running => {
                            painter.draw_brand_icon(
                                c - size as f32 * 0.04,
                                c + size as f32 * 0.04,
                                r,
                                rgb(34, 211, 238),
                                rgb(245, 158, 11),
                            );
                        }
                        TrayVisual::Paused => {
                            painter.arc(c, c, r, 0.0, 360.0, rgb(245, 158, 11), 255, (r * 0.28).max(1.6));
                            painter.draw_pause_icon(c, c, r * 0.48, rgb(251, 191, 36));
                        }
                        TrayVisual::Idle => {
                            painter.draw_brand_icon(
                                c - size as f32 * 0.04,
                                c + size as f32 * 0.04,
                                r,
                                rgb(148, 163, 189),
                                rgb(6, 182, 212),
                            );
                        }
                    }
                    GdipDeleteGraphics(gp);
                }
                GdipDisposeImage(gp_bmp.cast());
            }

            let info = ICONINFO {
                fIcon: 1,
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: mask_bmp,
                hbmColor: color_bmp,
            };
            icon = CreateIconIndirect(&info);
        }

        if !color_bmp.is_null() {
            DeleteObject(color_bmp);
        }
        if !mask_bmp.is_null() {
            DeleteObject(mask_bmp);
        }
        if !mem_dc.is_null() {
            DeleteDC(mem_dc);
        }
        ReleaseDC(null_mut(), screen_dc);
        icon
    }
}
