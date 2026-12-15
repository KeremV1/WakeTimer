use crate::{
    App, RunState,
    canvas::{
        Painter, RectI, apply_window_frame, paint_buffered, present_layered_window, rgb,
    },
    prefs::{WakeMode, wide},
};
use std::{
    mem::zeroed,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::SystemInformation::GetTickCount64,
    UI::{
        Controls::WM_MOUSELEAVE,
        Input::KeyboardAndMouse::{
            ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
        },
        WindowsAndMessaging::*,
    },
};
use windows_sys::core::{PCWSTR, w};

pub const PILL_CLASS: PCWSTR = w!("WakeTimerMiniPill");
pub const FLYOUT_CLASS: PCWSTR = w!("WakeTimerTrayFlyout");

pub const PILL_W: i32 = 248;
pub const PILL_H: i32 = 46;

pub const FLYOUT_W: i32 = 288;
pub const FLYOUT_H: i32 = 204;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PillHit {
    ModeToggle,
    Add15,
    PlayPause,
    Expand,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlyoutHit {
    Add15,
    Add30,
    Indefinite,
    Primary,
    Reset,
    OpenMain,
    OpenPill,
    Exit,
}

pub unsafe fn register_classes(instance: HINSTANCE) -> Result<(), ()> {
    unsafe {
        let pill_wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(pill_window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: PILL_CLASS,
            ..zeroed()
        };
        if RegisterClassW(&pill_wc) == 0 {
            return Err(());
        }

        let flyout_wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(flyout_window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: FLYOUT_CLASS,
            ..zeroed()
        };
        if RegisterClassW(&flyout_wc) == 0 {
            return Err(());
        }
        Ok(())
    }
}

// ============================================================================
// A) Floating Always-on-Top Mini Pill Window (`UpdateLayeredWindow` capsule)
// ============================================================================

unsafe fn ensure_pill_window(app: &App) -> HWND {
    unsafe {
        let existing = app.pill_hwnd.get();
        if !existing.is_null() {
            return existing;
        }

        let mut work = RECT::default();
        let has_work =
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) != 0;
        let w = app.px(PILL_W);
        let h = app.px(PILL_H);
        let (x, y) = if has_work {
            (work.right - w - app.px(24), work.top + app.px(24))
        } else {
            (100, 100)
        };

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            PILL_CLASS,
            wide("WakeTimer Mini").as_ptr(),
            WS_POPUP,
            x,
            y,
            w,
            h,
            null_mut(),
            null_mut(),
            app.instance,
            null(),
        );
        if !hwnd.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (app as *const App) as isize);
            app.pill_hwnd.set(hwnd);
            render_pill(app, hwnd, Some(POINT { x, y }));
        }
        hwnd
    }
}

pub unsafe fn show_pill(app: &App) {
    unsafe {
        let hwnd = ensure_pill_window(app);
        if !hwnd.is_null() {
            render_pill(app, hwnd, None);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

pub unsafe fn hide_pill(app: &App) {
    unsafe {
        let hwnd = app.pill_hwnd.get();
        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
}

pub unsafe fn repaint_pill(app: &App) {
    unsafe {
        let hwnd = app.pill_hwnd.get();
        if !hwnd.is_null() && IsWindowVisible(hwnd) != 0 {
            render_pill(app, hwnd, None);
        }
    }
}

fn pill_rects(app: &App) -> [(RectI, PillHit); 4] {
    [
        (app.r(108, 9, 26, 26), PillHit::ModeToggle),
        (app.r(137, 9, 43, 26), PillHit::Add15),
        (app.r(183, 9, 26, 26), PillHit::PlayPause),
        (app.r(212, 9, 26, 26), PillHit::Expand),
    ]
}

fn hit_test_pill(app: &App, x: i32, y: i32) -> Option<PillHit> {
    for (rect, hit) in pill_rects(app) {
        if rect.contains(x, y) {
            return Some(hit);
        }
    }
    None
}

unsafe fn render_pill(app: &App, hwnd: HWND, pos: Option<POINT>) {
    unsafe {
        let w = app.px(PILL_W);
        let h = app.px(PILL_H);
        let dpi = app.dpi.get();
        present_layered_window(hwnd, pos, w, h, dpi, |p| {
            draw_pill_contents(app, p, w, h);
        });
    }
}

fn draw_pill_contents(app: &App, p: &Painter, w: i32, h: i32) {
    let pal = app.palette();
    let lang = app.language();
    let s = app.settings.get();

    // Subtle soft drop shadow under the stadium capsule
    let pad = app.px(2);
    let cap_h = h - app.px(5);
    let radius = cap_h as f32 * 0.5;
    p.fill_round(
        RectI::new(pad, pad + app.px(2), w - 2 * pad, cap_h),
        radius,
        rgb(0, 0, 0),
        70,
    );

    let capsule = RectI::new(pad, pad, w - 2 * pad, cap_h);
    let (brd_col, brd_a) = match app.state.get() {
        RunState::Running => (pal.cyan, 195u8),
        RunState::Paused => (pal.amber, 195u8),
        _ => (pal.border, 255u8),
    };
    p.card(
        capsule,
        radius,
        pal.card,
        248,
        brd_col,
        brd_a,
        p.pf(1.3),
    );

    let cy = capsule.cy() as f32;

    // Live pulsing status dot
    let dot_x = p.pf(17.5);
    match app.state.get() {
        RunState::Running => {
            if app.pulse_bright.get() {
                p.fill_circle(dot_x, cy, p.pf(6.5), pal.cyan_bright, 55);
            }
            p.fill_circle(dot_x, cy, p.pf(3.8), pal.cyan_bright, 255);
        }
        RunState::Paused => {
            p.fill_circle(dot_x, cy, p.pf(3.8), pal.amber, 255);
        }
        _ => {
            p.fill_circle(dot_x, cy, p.pf(3.4), pal.muted, 210);
        }
    }

    // Tabular Clock Readout (draggable area)
    let secs = app.shown_seconds.get();
    let time_str =
        if app.indefinite.get() && matches!(app.state.get(), RunState::Idle | RunState::Finished) {
            lang.text("∞ Endless", "∞ Süresiz").to_owned()
        } else if app.indefinite.get() {
            format!("∞ {:02}:{:02}", (secs / 60) % 60, secs % 60)
        } else {
            format!(
                "{:02}:{:02}:{:02}",
                secs / 3600,
                (secs / 60) % 60,
                secs % 60
            )
        };
    p.gp_text(
        "Bahnschrift",
        p.pf(14.0),
        true,
        pal.text,
        255,
        app.r(27, 4, 79, 39),
        &time_str,
        false,
    );

    // Interactive Pill Controls: [☀/🌙] [+15d] [▶/⏸] [↗]
    for (rect, hit) in pill_rects(app) {
        let hovered = app.pill_hover.get() == Some(hit);
        let rcx = rect.cx() as f32;
        let rcy = rect.cy() as f32;
        match hit {
            PillHit::ModeToggle => {
                if hovered {
                    p.fill_round(rect, p.pf(8.0), pal.elevated, 255);
                }
                if s.mode.keep_display() {
                    p.draw_sun_icon(rcx, rcy, p.pf(5.6), pal.amber);
                } else {
                    p.draw_moon_icon(rcx, rcy, p.pf(5.6), pal.cyan_bright);
                }
            }
            PillHit::Add15 => {
                p.card(
                    rect,
                    p.pf(8.0),
                    if hovered { pal.elevated } else { pal.well },
                    255,
                    if hovered { pal.cyan } else { pal.subtle_border },
                    255,
                    1.0,
                );
                p.gp_text(
                    "Segoe UI",
                    p.pf(11.5),
                    true,
                    if hovered { pal.text } else { pal.muted },
                    255,
                    rect,
                    lang.text("+15m", "+15d"),
                    true,
                );
            }
            PillHit::PlayPause => {
                let is_running = app.state.get() == RunState::Running;
                let bg = if is_running {
                    if hovered { pal.amber_hover } else { pal.amber }
                } else if hovered {
                    pal.cyan_hover
                } else {
                    pal.cyan_bright
                };
                p.fill_round(rect, p.pf(8.0), bg, 255);
                if is_running {
                    p.draw_pause_icon(rcx, rcy, p.pf(4.6), pal.on_bright);
                } else {
                    p.draw_play_icon(rcx, rcy, p.pf(4.8), pal.on_bright);
                }
            }
            PillHit::Expand => {
                if hovered {
                    p.fill_round(rect, p.pf(8.0), pal.elevated, 255);
                }
                p.draw_expand_icon(
                    rcx,
                    rcy,
                    p.pf(5.2),
                    if hovered { pal.text } else { pal.muted },
                );
            }
        }
    }
}

unsafe extern "system" fn pill_window_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    unsafe {
        let app = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const App).as_ref();
        let Some(app) = app else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };

        match msg {
            WM_NCHITTEST => {
                let mut pt = POINT {
                    x: lp as i16 as i32,
                    y: (lp >> 16) as i16 as i32,
                };
                ScreenToClient(hwnd, &mut pt);
                if hit_test_pill(app, pt.x, pt.y).is_some() {
                    return HTCLIENT as LRESULT;
                }
                return HTCAPTION as LRESULT;
            }
            WM_NCLBUTTONDBLCLK | WM_LBUTTONDBLCLK => {
                app.show_main_window();
            }
            WM_SETCURSOR => {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                ScreenToClient(hwnd, &mut pt);
                let cursor = if hit_test_pill(app, pt.x, pt.y).is_some() {
                    IDC_HAND
                } else {
                    IDC_SIZEALL
                };
                SetCursor(LoadCursorW(null_mut(), cursor));
                return 1;
            }
            WM_MOUSEMOVE => {
                if !app.pill_tracking.get() {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut tme) != 0 {
                        app.pill_tracking.set(true);
                    }
                }
                let x = lp as i16 as i32;
                let y = (lp >> 16) as i16 as i32;
                let hit = hit_test_pill(app, x, y);
                if app.pill_hover.replace(hit) != hit {
                    render_pill(app, hwnd, None);
                }
            }
            WM_MOUSELEAVE => {
                app.pill_tracking.set(false);
                if app.pill_hover.replace(None).is_some() {
                    render_pill(app, hwnd, None);
                }
            }
            WM_LBUTTONUP => {
                let x = lp as i16 as i32;
                let y = (lp >> 16) as i16 as i32;
                if let Some(hit) = hit_test_pill(app, x, y) {
                    match hit {
                        PillHit::ModeToggle => {
                            let next = if app.settings.get().mode.keep_display() {
                                WakeMode::SystemOnly
                            } else {
                                WakeMode::DisplayAndSystem
                            };
                            app.set_wake_mode(next);
                        }
                        PillHit::Add15 => app.adjust_minutes(15),
                        PillHit::PlayPause => app.toggle_start_pause(),
                        PillHit::Expand => app.show_main_window(),
                    }
                }
            }
            WM_MOUSEWHEEL => {
                let delta = ((wp >> 16) as i16) as i32;
                if delta != 0 {
                    app.adjust_minutes(if delta > 0 { 5 } else { -5 });
                }
            }
            WM_NCRBUTTONUP | WM_RBUTTONUP => {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                toggle_flyout(app, pt);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}

// ============================================================================
// B) Custom System Tray Flyout Card Window (`WakeTimerTrayFlyout`)
// ============================================================================

unsafe fn ensure_flyout_window(app: &App) -> HWND {
    unsafe {
        let existing = app.flyout_hwnd.get();
        if !existing.is_null() {
            return existing;
        }
        let w = app.px(FLYOUT_W);
        let h = app.px(FLYOUT_H);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            FLYOUT_CLASS,
            wide("WakeTimer Tray").as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            w,
            h,
            null_mut(),
            null_mut(),
            app.instance,
            null(),
        );
        if !hwnd.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (app as *const App) as isize);
            let has_dwm = apply_window_frame(
                hwnd,
                w,
                h,
                app.dpi.get(),
                app.dark.get(),
                app.palette(),
            );
            app.flyout_has_dwm.set(has_dwm);
            app.flyout_hwnd.set(hwnd);
        }
        hwnd
    }
}

pub unsafe fn hide_flyout(app: &App) {
    unsafe {
        let hwnd = app.flyout_hwnd.get();
        if !hwnd.is_null() && IsWindowVisible(hwnd) != 0 {
            ShowWindow(hwnd, SW_HIDE);
            app.flyout_closed_at.set(GetTickCount64());
        }
    }
}

pub unsafe fn toggle_flyout(app: &App, anchor: POINT) {
    unsafe {
        let hwnd = ensure_flyout_window(app);
        if hwnd.is_null() {
            return;
        }
        if IsWindowVisible(hwnd) != 0 {
            hide_flyout(app);
            return;
        }
        // Debounce click-outside close immediately followed by tray icon click
        if GetTickCount64().saturating_sub(app.flyout_closed_at.get()) < 220 {
            return;
        }

        let w = app.px(FLYOUT_W);
        let h = app.px(FLYOUT_H);
        let mon = MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..zeroed()
        };
        let (mut x, mut y) = (anchor.x - w / 2, anchor.y - h - app.px(10));
        if GetMonitorInfoW(mon, &mut mi) != 0 {
            let margin = app.px(8);
            x = x
                .max(mi.rcWork.left + margin)
                .min(mi.rcWork.right - w - margin);
            if anchor.y < (mi.rcWork.top + mi.rcWork.bottom) / 2 {
                // Top taskbar placement
                y = (anchor.y + app.px(12)).max(mi.rcWork.top + margin);
            } else {
                y = y
                    .min(mi.rcWork.bottom - h - margin)
                    .max(mi.rcWork.top + margin);
            }
        }

        let has_dwm = apply_window_frame(
            hwnd,
            w,
            h,
            app.dpi.get(),
            app.dark.get(),
            app.palette(),
        );
        app.flyout_has_dwm.set(has_dwm);
        app.flyout_hover.set(None);
        app.flyout_pressed.set(None);

        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            w,
            h,
            SWP_SHOWWINDOW,
        );
        SetForegroundWindow(hwnd);
        InvalidateRect(hwnd, null(), 0);
    }
}

fn flyout_rects(app: &App) -> [(RectI, FlyoutHit); 8] {
    [
        (app.r(12, 58, 84, 34), FlyoutHit::Add15),
        (app.r(102, 58, 84, 34), FlyoutHit::Add30),
        (app.r(192, 58, 84, 34), FlyoutHit::Indefinite),
        (app.r(12, 100, 174, 38), FlyoutHit::Primary),
        (app.r(192, 100, 84, 38), FlyoutHit::Reset),
        (app.r(12, 156, 98, 36), FlyoutHit::OpenMain),
        (app.r(116, 156, 82, 36), FlyoutHit::OpenPill),
        (app.r(204, 156, 72, 36), FlyoutHit::Exit),
    ]
}

fn hit_test_flyout(app: &App, x: i32, y: i32) -> Option<FlyoutHit> {
    let can_reset = matches!(app.state.get(), RunState::Running | RunState::Paused);
    for (rect, hit) in flyout_rects(app) {
        if hit == FlyoutHit::Reset && !can_reset {
            continue;
        }
        if rect.contains(x, y) {
            return Some(hit);
        }
    }
    None
}

unsafe fn paint_flyout(app: &App, hwnd: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        let w = app.px(FLYOUT_W);
        let h = app.px(FLYOUT_H);
        paint_buffered(dc, w, h, app.dpi.get(), |p| {
            let pal = app.palette();
            let fonts = app.fonts.borrow();
            let lang = app.language();
            let s = app.settings.get();

            p.fill_solid_bg(w, h, pal.card);
            if !app.flyout_has_dwm.get() {
                p.stroke_round(RectI::new(0, 0, w, h), p.pf(14.0), pal.border, 255, 1.0);
            }

            // 1. Header Status Row (`🟢 Aktif · Ekran + sistem   01:00:00`)
            let header = app.r(12, 12, 264, 38);
            p.card(header, p.pf(10.0), pal.well, 255, pal.subtle_border, 255, 1.0);
            let (dot_col, status_txt) = match app.state.get() {
                RunState::Running => (
                    pal.cyan_bright,
                    format!(
                        "{} · {}",
                        lang.text("Active", "Aktif"),
                        s.mode.short_label(lang)
                    ),
                ),
                RunState::Paused => (
                    pal.amber,
                    lang.text("Paused", "Duraklatıldı").to_owned(),
                ),
                RunState::Finished => (
                    pal.cyan,
                    lang.text("Time's up", "Süre doldu").to_owned(),
                ),
                RunState::Idle => (
                    pal.muted,
                    format!(
                        "{} · {}",
                        lang.text("Ready", "Hazır"),
                        s.mode.short_label(lang)
                    ),
                ),
            };
            p.fill_circle(
                header.x as f32 + p.pf(13.0),
                header.cy() as f32,
                p.pf(3.8),
                dot_col,
                255,
            );
            p.text(
                fonts.xs_semi,
                pal.muted,
                app.r(33, 12, 160, 38),
                &status_txt,
                DT_LEFT,
            );

            let secs = app.shown_seconds.get();
            let clock_txt = if app.indefinite.get()
                && matches!(app.state.get(), RunState::Idle | RunState::Finished)
            {
                lang.text("∞ Endless", "∞ Süresiz").to_owned()
            } else {
                format!(
                    "{:02}:{:02}:{:02}",
                    secs / 3600,
                    (secs / 60) % 60,
                    secs % 60
                )
            };
            p.text(
                fonts.pill_clock,
                pal.text,
                app.r(194, 12, 74, 38),
                &clock_txt,
                DT_RIGHT,
            );

            // 2. 3-Column Quick Duration Grid (`[+15 dk] [+30 dk] [∞ Süresiz]`)
            for (rect, hit, label, active) in [
                (
                    app.r(12, 58, 84, 34),
                    FlyoutHit::Add15,
                    lang.text("+15 min", "+15 dk"),
                    false,
                ),
                (
                    app.r(102, 58, 84, 34),
                    FlyoutHit::Add30,
                    lang.text("+30 min", "+30 dk"),
                    false,
                ),
                (
                    app.r(192, 58, 84, 34),
                    FlyoutHit::Indefinite,
                    lang.text("∞ Endless", "∞ Süresiz"),
                    app.indefinite.get(),
                ),
            ] {
                let hovered = app.flyout_hover.get() == Some(hit);
                if active {
                    p.card(rect, p.pf(8.0), pal.cyan, 38, pal.cyan, 210, p.pf(1.2));
                } else {
                    p.card(
                        rect,
                        p.pf(8.0),
                        if hovered { pal.elevated } else { pal.well },
                        255,
                        if hovered { pal.cyan } else { pal.subtle_border },
                        255,
                        1.0,
                    );
                }
                p.text(
                    if active { fonts.xs_semi } else { fonts.xs },
                    if active || hovered { pal.text } else { pal.muted },
                    rect,
                    label,
                    DT_CENTER,
                );
            }

            // 3. Primary Start/Pause & Reset Row
            let p_rect = app.r(12, 100, 174, 38);
            let p_hover = app.flyout_hover.get() == Some(FlyoutHit::Primary);
            let is_running = app.state.get() == RunState::Running;
            let p_bg = if is_running {
                if p_hover { pal.amber_hover } else { pal.amber }
            } else if p_hover {
                pal.cyan_hover
            } else {
                pal.cyan_bright
            };
            p.fill_round(p_rect, p.pf(10.0), p_bg, 255);
            let p_txt = match app.state.get() {
                RunState::Running => lang.text("Pause", "Duraklat"),
                RunState::Paused => lang.text("Resume", "Devam Et"),
                _ => lang.text("Start", "Başlat"),
            };
            let tw = p.measure_text(fonts.semi, p_txt);
            let sx = p_rect.cx() - (app.px(15) + tw) / 2;
            if is_running {
                p.draw_pause_icon(sx as f32 + p.pf(4.5), p_rect.cy() as f32, p.pf(4.8), pal.on_bright);
            } else {
                p.draw_play_icon(sx as f32 + p.pf(4.5), p_rect.cy() as f32, p.pf(5.0), pal.on_bright);
            }
            p.text(
                fonts.semi,
                pal.on_bright,
                RectI::new(sx + app.px(14), p_rect.y, tw + app.px(6), p_rect.h),
                p_txt,
                DT_LEFT,
            );

            let r_rect = app.r(192, 100, 84, 38);
            let can_reset = matches!(app.state.get(), RunState::Running | RunState::Paused);
            let r_hover = can_reset && app.flyout_hover.get() == Some(FlyoutHit::Reset);
            p.card(
                r_rect,
                p.pf(10.0),
                if r_hover { pal.elevated } else { pal.well },
                255,
                if r_hover { pal.border } else { pal.subtle_border },
                255,
                1.0,
            );
            p.text(
                fonts.xs_semi,
                if !can_reset {
                    pal.disabled
                } else if r_hover {
                    pal.text
                } else {
                    pal.muted
                },
                r_rect,
                lang.text("Reset", "Sıfırla"),
                DT_CENTER,
            );

            // 4. Divider + Window Mode / Exit Row
            p.hline(app.px(12), app.px(147), app.px(264), pal.subtle_border);

            for (rect, hit, label) in [
                (
                    app.r(12, 156, 98, 36),
                    FlyoutHit::OpenMain,
                    lang.text("Main Window", "Ana Pencere"),
                ),
                (
                    app.r(116, 156, 82, 36),
                    FlyoutHit::OpenPill,
                    lang.text("Mini Pill", "Mini Hap"),
                ),
                (
                    app.r(204, 156, 72, 36),
                    FlyoutHit::Exit,
                    lang.text("Exit", "Çıkış"),
                ),
            ] {
                let hovered = app.flyout_hover.get() == Some(hit);
                if hovered && hit == FlyoutHit::Exit {
                    p.fill_round(rect, p.pf(8.0), pal.danger, 220);
                } else {
                    p.card(
                        rect,
                        p.pf(8.0),
                        if hovered { pal.elevated } else { pal.well },
                        255,
                        if hovered { pal.border } else { pal.subtle_border },
                        255,
                        1.0,
                    );
                }
                let fg = if hovered && hit == FlyoutHit::Exit {
                    rgb(255, 255, 255)
                } else if hovered {
                    pal.text
                } else {
                    pal.muted
                };
                p.text(fonts.xs_semi, fg, rect, label, DT_CENTER);
            }
        });
        EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn flyout_window_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    unsafe {
        let app = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const App).as_ref();
        let Some(app) = app else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };

        match msg {
            WM_PAINT => paint_flyout(app, hwnd),
            WM_ERASEBKGND => return 1,
            WM_ACTIVATE => {
                if (wp & 0xffff) == 0 {
                    hide_flyout(app);
                }
            }
            WM_KEYDOWN if wp as u32 == 0x1B => {
                hide_flyout(app);
            }
            WM_SETCURSOR => {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                ScreenToClient(hwnd, &mut pt);
                let cursor = if hit_test_flyout(app, pt.x, pt.y).is_some() {
                    IDC_HAND
                } else {
                    IDC_ARROW
                };
                SetCursor(LoadCursorW(null_mut(), cursor));
                return 1;
            }
            WM_MOUSEMOVE => {
                if !app.flyout_tracking.get() {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut tme) != 0 {
                        app.flyout_tracking.set(true);
                    }
                }
                let x = lp as i16 as i32;
                let y = (lp >> 16) as i16 as i32;
                let hit = hit_test_flyout(app, x, y);
                if app.flyout_hover.replace(hit) != hit {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            WM_MOUSELEAVE => {
                app.flyout_tracking.set(false);
                if app.flyout_hover.replace(None).is_some() {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            WM_LBUTTONDOWN => {
                let x = lp as i16 as i32;
                let y = (lp >> 16) as i16 as i32;
                let hit = hit_test_flyout(app, x, y);
                app.flyout_pressed.set(hit);
                if hit.is_some() {
                    SetCapture(hwnd);
                }
            }
            WM_LBUTTONUP => {
                if app.flyout_pressed.get().is_some() {
                    ReleaseCapture();
                }
                let pressed = app.flyout_pressed.replace(None);
                let x = lp as i16 as i32;
                let y = (lp >> 16) as i16 as i32;
                let hit = hit_test_flyout(app, x, y);
                if let (Some(p), Some(h)) = (pressed, hit) {
                    if p == h {
                        match h {
                            FlyoutHit::Add15 => app.adjust_minutes(15),
                            FlyoutHit::Add30 => app.adjust_minutes(30),
                            FlyoutHit::Indefinite => app.select_preset(0),
                            FlyoutHit::Primary => app.toggle_start_pause(),
                            FlyoutHit::Reset => app.stop_reset(),
                            FlyoutHit::OpenMain => app.show_main_window(),
                            FlyoutHit::OpenPill => app.enter_pill_mode(),
                            FlyoutHit::Exit => app.exit_app(),
                        }
                    }
                }
                InvalidateRect(hwnd, null(), 0);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}
