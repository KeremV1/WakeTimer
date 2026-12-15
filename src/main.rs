#![windows_subsystem = "windows"]

mod canvas;
mod overlays;
mod prefs;
mod tray;

use canvas::{
    DARK, Fonts, LIGHT, Painter, Palette, RectI, TrayVisual, apply_window_frame, paint_buffered,
    scale_px,
};
use prefs::{
    Language, MAX_MINUTES, PRESET_CHIPS, Settings, Theme, WakeMode, autostart_enabled, chip_label,
    set_autostart, wide,
};
use std::{
    cell::{Cell, RefCell},
    mem::zeroed,
    ptr::{null, null_mut},
    result::Result::Ok,
};
use tray::{Tray, TrayEvent};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Gdi::*, GdiPlus::*},
    System::{
        Diagnostics::Debug::MessageBeep,
        LibraryLoader::GetModuleHandleW,
        Power::*,
        SystemInformation::{GetLocalTime, GetTickCount64},
        Threading::CreateMutexW,
    },
    UI::{
        Controls::WM_MOUSELEAVE,
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
            SetProcessDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::{
            ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
        },
        WindowsAndMessaging::*,
    },
};
use windows_sys::core::{PCWSTR, w};

pub const TITLE: &str = "WakeTimer";
pub const MAIN_CLASS: PCWSTR = w!("WakeTimerWindow");
pub const MAIN_W: i32 = 368;
pub const MAIN_H: i32 = 352;

const TICK_TIMER: usize = 1;
const ANIM_TIMER: usize = 2;
pub const WM_ACTIVATE_EXISTING: u32 = WM_APP + 10;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Idle,
    Running,
    Paused,
    Finished,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MainHit {
    ChromePill,
    ChromeSettings,
    ChromeMinimize,
    ChromeClose,
    RingAdd,
    ModeDisplay,
    ModeSystem,
    Chip(usize),
    StepMinus,
    StepPlus,
    PrimaryAction,
    ResetAction,
    ThemeSeg(usize),
    LangSeg(usize),
    ToggleNotify,
    ToggleSound,
    ToggleAutostart,
}

pub struct App {
    pub instance: HINSTANCE,
    pub app_icon: HICON,
    pub main_hwnd: Cell<HWND>,
    pub pill_hwnd: Cell<HWND>,
    pub flyout_hwnd: Cell<HWND>,
    pub dpi: Cell<i32>,
    pub fonts: RefCell<Fonts>,
    pub settings: Cell<Settings>,
    pub autostart: Cell<bool>,
    pub dark: Cell<bool>,
    pub main_has_dwm: Cell<bool>,
    pub flyout_has_dwm: Cell<bool>,
    pub settings_open: Cell<bool>,
    pub pill_mode: Cell<bool>,
    pub state: Cell<RunState>,
    pub indefinite: Cell<bool>,
    pub selected_minutes: Cell<u32>,
    pub total_ms: Cell<u64>,
    pub deadline_ms: Cell<u64>,
    pub started_ms: Cell<u64>,
    pub paused_ms: Cell<u64>,
    pub shown_seconds: Cell<u64>,
    pub ring_visual: Cell<f32>,
    pub pulse_bright: Cell<bool>,
    pub main_hover: Cell<Option<MainHit>>,
    pub main_pressed: Cell<Option<MainHit>>,
    pub main_focus: Cell<Option<MainHit>>,
    pub main_tracking: Cell<bool>,
    pub pill_hover: Cell<Option<overlays::PillHit>>,
    pub pill_tracking: Cell<bool>,
    pub flyout_hover: Cell<Option<overlays::FlyoutHit>>,
    pub flyout_pressed: Cell<Option<overlays::FlyoutHit>>,
    pub flyout_tracking: Cell<bool>,
    pub flyout_closed_at: Cell<u64>,
    pub tray: Tray,
}

impl App {
    pub fn palette(&self) -> &'static Palette {
        if self.dark.get() { &DARK } else { &LIGHT }
    }

    pub fn px(&self, v: i32) -> i32 {
        scale_px(v, self.dpi.get())
    }

    pub fn r(&self, x: i32, y: i32, w: i32, h: i32) -> RectI {
        RectI::new(self.px(x), self.px(y), self.px(w), self.px(h))
    }

    pub fn language(&self) -> Language {
        self.settings.get().language
    }

    pub fn tray_visual(&self) -> TrayVisual {
        match self.state.get() {
            RunState::Running => TrayVisual::Running,
            RunState::Paused => TrayVisual::Paused,
            RunState::Idle | RunState::Finished => TrayVisual::Idle,
        }
    }

    pub fn target_ring_fraction(&self) -> f32 {
        if self.indefinite.get() {
            return 1.0;
        }
        match self.state.get() {
            RunState::Running | RunState::Paused => {
                let total_sec = (self.total_ms.get() / 1000).max(1);
                (self.shown_seconds.get() as f32 / total_sec as f32).clamp(0.0, 1.0)
            }
            RunState::Idle | RunState::Finished => 1.0,
        }
    }

    unsafe fn apply_power_request(&self) -> bool {
        let flags = if self.settings.get().mode.keep_display() {
            ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
        } else {
            ES_CONTINUOUS | ES_SYSTEM_REQUIRED
        };
        unsafe { SetThreadExecutionState(flags) != 0 }
    }

    unsafe fn clear_power_request(&self) {
        unsafe {
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }

    unsafe fn start_anim(&self) {
        unsafe {
            let hwnd = self.main_hwnd.get();
            if !hwnd.is_null() {
                SetTimer(hwnd, ANIM_TIMER, 16, None);
            }
        }
    }

    pub unsafe fn sync_tray(&self) {
        unsafe {
            let s = self.settings.get();
            self.tray.ensure_added(
                self.main_hwnd.get(),
                self.tray_visual(),
                self.shown_seconds.get(),
                self.indefinite.get(),
                s.mode,
                s.language,
            );
        }
    }

    pub unsafe fn repaint_all(&self) {
        unsafe {
            let main = self.main_hwnd.get();
            if !main.is_null() && IsWindowVisible(main) != 0 {
                InvalidateRect(main, null(), 0);
            }
            let flyout = self.flyout_hwnd.get();
            if !flyout.is_null() && IsWindowVisible(flyout) != 0 {
                InvalidateRect(flyout, null(), 0);
            }
            if self.pill_mode.get() {
                overlays::repaint_pill(self);
            }
        }
    }

    pub unsafe fn toggle_start_pause(&self) {
        unsafe {
            match self.state.get() {
                RunState::Running => self.pause(),
                RunState::Paused => self.resume(),
                RunState::Idle | RunState::Finished => self.start_fresh(),
            }
        }
    }

    unsafe fn start_fresh(&self) {
        unsafe {
            let hwnd = self.main_hwnd.get();
            if SetTimer(hwnd, TICK_TIMER, 250, None) == 0 {
                return;
            }
            if !self.apply_power_request() {
                KillTimer(hwnd, TICK_TIMER);
                return;
            }
            let now = GetTickCount64();
            if self.indefinite.get() {
                self.started_ms.set(now);
                self.total_ms.set(0);
                self.shown_seconds.set(0);
            } else {
                let mins = self.selected_minutes.get().clamp(1, MAX_MINUTES);
                let ms = u64::from(mins) * 60_000;
                self.total_ms.set(ms);
                self.deadline_ms.set(now + ms);
                self.shown_seconds.set(u64::from(mins) * 60);
            }
            self.paused_ms.set(0);
            self.state.set(RunState::Running);
            self.pulse_bright.set(true);
            self.sync_tray();
            self.start_anim();
            self.repaint_all();
        }
    }

    unsafe fn pause(&self) {
        unsafe {
            if self.state.get() != RunState::Running {
                return;
            }
            let now = GetTickCount64();
            if self.indefinite.get() {
                self.paused_ms.set(now.saturating_sub(self.started_ms.get()));
            } else {
                let rem = self.deadline_ms.get().saturating_sub(now);
                if rem == 0 {
                    self.complete_timer();
                    return;
                }
                self.paused_ms.set(rem);
                self.shown_seconds.set(rem.div_ceil(1000));
            }
            self.clear_power_request();
            KillTimer(self.main_hwnd.get(), TICK_TIMER);
            self.state.set(RunState::Paused);
            self.sync_tray();
            self.start_anim();
            self.repaint_all();
        }
    }

    unsafe fn resume(&self) {
        unsafe {
            if self.state.get() != RunState::Paused {
                return;
            }
            let hwnd = self.main_hwnd.get();
            if SetTimer(hwnd, TICK_TIMER, 250, None) == 0 {
                return;
            }
            if !self.apply_power_request() {
                KillTimer(hwnd, TICK_TIMER);
                return;
            }
            let now = GetTickCount64();
            let saved = self.paused_ms.get();
            if self.indefinite.get() {
                self.started_ms.set(now.saturating_sub(saved));
            } else {
                let ms = saved.max(1000);
                self.deadline_ms.set(now + ms);
                self.shown_seconds.set(ms.div_ceil(1000));
            }
            self.state.set(RunState::Running);
            self.sync_tray();
            self.start_anim();
            self.repaint_all();
        }
    }

    pub unsafe fn stop_reset(&self) {
        unsafe {
            if matches!(self.state.get(), RunState::Idle) {
                return;
            }
            self.clear_power_request();
            KillTimer(self.main_hwnd.get(), TICK_TIMER);
            self.state.set(RunState::Idle);
            self.paused_ms.set(0);
            if self.indefinite.get() {
                self.shown_seconds.set(0);
            } else {
                self.shown_seconds
                    .set(u64::from(self.selected_minutes.get()) * 60);
            }
            self.sync_tray();
            self.start_anim();
            self.repaint_all();
        }
    }

    unsafe fn complete_timer(&self) {
        unsafe {
            self.clear_power_request();
            KillTimer(self.main_hwnd.get(), TICK_TIMER);
            self.state.set(RunState::Finished);
            self.paused_ms.set(0);
            self.shown_seconds
                .set(u64::from(self.selected_minutes.get()) * 60);
            let s = self.settings.get();
            if s.sound_on_finish {
                MessageBeep(MB_ICONASTERISK);
            }
            self.sync_tray();
            if s.notify_on_finish {
                self.tray
                    .notify_finished(self.main_hwnd.get(), s.language, !s.sound_on_finish);
            }
            self.start_anim();
            self.repaint_all();
        }
    }

    pub unsafe fn select_preset(&self, minutes: u32) {
        unsafe {
            let mut s = self.settings.get();
            if minutes == 0 {
                self.indefinite.set(true);
                s.last_minutes = 0;
                let _ = s.save();
                self.settings.set(s);
                match self.state.get() {
                    RunState::Running => {
                        self.started_ms.set(GetTickCount64());
                        self.shown_seconds.set(0);
                    }
                    RunState::Paused => {
                        self.paused_ms.set(0);
                        self.shown_seconds.set(0);
                    }
                    RunState::Idle | RunState::Finished => {
                        self.state.set(RunState::Idle);
                        self.shown_seconds.set(0);
                    }
                }
            } else {
                let clamped = minutes.clamp(1, MAX_MINUTES);
                self.indefinite.set(false);
                self.selected_minutes.set(clamped);
                s.last_minutes = clamped;
                let _ = s.save();
                self.settings.set(s);
                let ms = u64::from(clamped) * 60_000;
                self.total_ms.set(ms);
                match self.state.get() {
                    RunState::Running => {
                        self.deadline_ms.set(GetTickCount64() + ms);
                        self.shown_seconds.set(u64::from(clamped) * 60);
                    }
                    RunState::Paused => {
                        self.paused_ms.set(ms);
                        self.shown_seconds.set(u64::from(clamped) * 60);
                    }
                    RunState::Idle | RunState::Finished => {
                        self.state.set(RunState::Idle);
                        self.shown_seconds.set(u64::from(clamped) * 60);
                    }
                }
            }
            self.sync_tray();
            self.start_anim();
            self.repaint_all();
        }
    }

    pub unsafe fn adjust_minutes(&self, delta_min: i32) {
        unsafe {
            if delta_min == 0 {
                return;
            }
            if self.indefinite.get() {
                if delta_min > 0 {
                    self.select_preset(delta_min as u32);
                }
                return;
            }
            let max_ms = u64::from(MAX_MINUTES) * 60_000;
            match self.state.get() {
                RunState::Running => {
                    let now = GetTickCount64();
                    let cur_ms = self.deadline_ms.get().saturating_sub(now);
                    let next_ms = if delta_min > 0 {
                        (cur_ms + (delta_min as u64) * 60_000).min(max_ms)
                    } else {
                        cur_ms
                            .saturating_sub((-delta_min as u64) * 60_000)
                            .max(60_000)
                    };
                    self.deadline_ms.set(now + next_ms);
                    self.total_ms.set(self.total_ms.get().max(next_ms));
                    self.shown_seconds.set(next_ms.div_ceil(1000));
                }
                RunState::Paused => {
                    let cur_ms = self.paused_ms.get();
                    let next_ms = if delta_min > 0 {
                        (cur_ms + (delta_min as u64) * 60_000).min(max_ms)
                    } else {
                        cur_ms
                            .saturating_sub((-delta_min as u64) * 60_000)
                            .max(60_000)
                    };
                    self.paused_ms.set(next_ms);
                    self.total_ms.set(self.total_ms.get().max(next_ms));
                    self.shown_seconds.set(next_ms.div_ceil(1000));
                }
                RunState::Idle | RunState::Finished => {
                    self.state.set(RunState::Idle);
                    let cur = self.selected_minutes.get() as i32;
                    let next = (cur + delta_min).clamp(1, MAX_MINUTES as i32) as u32;
                    self.selected_minutes.set(next);
                    self.total_ms.set(u64::from(next) * 60_000);
                    self.shown_seconds.set(u64::from(next) * 60);
                    let mut s = self.settings.get();
                    s.last_minutes = next;
                    self.settings.set(s);
                    let _ = s.save();
                }
            }
            self.sync_tray();
            self.start_anim();
            self.repaint_all();
        }
    }

    pub unsafe fn set_wake_mode(&self, mode: WakeMode) {
        unsafe {
            let mut s = self.settings.get();
            if s.mode == mode {
                return;
            }
            s.mode = mode;
            self.settings.set(s);
            let _ = s.save();
            if self.state.get() == RunState::Running {
                let _ = self.apply_power_request();
            }
            self.sync_tray();
            self.repaint_all();
        }
    }

    unsafe fn set_theme(&self, theme: Theme) {
        unsafe {
            let mut s = self.settings.get();
            s.theme = theme;
            self.settings.set(s);
            let _ = s.save();
            self.refresh_theme(true);
        }
    }

    unsafe fn set_language(&self, lang: Language) {
        unsafe {
            let mut s = self.settings.get();
            s.language = lang;
            self.settings.set(s);
            let _ = s.save();
            self.sync_tray();
            self.repaint_all();
        }
    }

    pub unsafe fn refresh_theme(&self, force: bool) {
        unsafe {
            let is_dark = self.settings.get().theme.is_dark();
            if force || self.dark.replace(is_dark) != is_dark {
                self.dark.set(is_dark);
                let main = self.main_hwnd.get();
                if !main.is_null() {
                    let has_dwm = apply_window_frame(
                        main,
                        self.px(MAIN_W),
                        self.px(MAIN_H),
                        self.dpi.get(),
                        is_dark,
                        self.palette(),
                    );
                    self.main_has_dwm.set(has_dwm);
                }
                let flyout = self.flyout_hwnd.get();
                if !flyout.is_null() {
                    let has_dwm = apply_window_frame(
                        flyout,
                        self.px(overlays::FLYOUT_W),
                        self.px(overlays::FLYOUT_H),
                        self.dpi.get(),
                        is_dark,
                        self.palette(),
                    );
                    self.flyout_has_dwm.set(has_dwm);
                }
                self.repaint_all();
            }
        }
    }

    unsafe fn tick(&self) {
        unsafe {
            if self.state.get() != RunState::Running {
                return;
            }
            let now = GetTickCount64();
            self.pulse_bright.set((now / 750) % 2 == 0);
            if self.indefinite.get() {
                let elapsed = now.saturating_sub(self.started_ms.get()) / 1000;
                if elapsed != self.shown_seconds.get() {
                    self.shown_seconds.set(elapsed);
                    self.sync_tray();
                }
                self.repaint_all();
            } else {
                let rem_ms = self.deadline_ms.get().saturating_sub(now);
                if rem_ms == 0 {
                    self.complete_timer();
                } else {
                    let rem_sec = rem_ms.div_ceil(1000);
                    if rem_sec != self.shown_seconds.get() {
                        self.shown_seconds.set(rem_sec);
                        self.ring_visual.set(self.target_ring_fraction());
                        self.sync_tray();
                    }
                    self.repaint_all();
                }
            }
        }
    }

    unsafe fn step_anim(&self) {
        unsafe {
            let target = self.target_ring_fraction();
            let cur = self.ring_visual.get();
            let diff = target - cur;
            if diff.abs() < 0.006 {
                self.ring_visual.set(target);
                KillTimer(self.main_hwnd.get(), ANIM_TIMER);
            } else {
                self.ring_visual.set(cur + diff * 0.28);
            }
            self.repaint_all();
        }
    }

    pub unsafe fn enter_pill_mode(&self) {
        unsafe {
            overlays::hide_flyout(self);
            self.pill_mode.set(true);
            ShowWindow(self.main_hwnd.get(), SW_HIDE);
            overlays::show_pill(self);
        }
    }

    pub unsafe fn show_main_window(&self) {
        unsafe {
            overlays::hide_flyout(self);
            if self.pill_mode.replace(false) {
                overlays::hide_pill(self);
            }
            let hwnd = self.main_hwnd.get();
            ShowWindow(
                hwnd,
                if IsIconic(hwnd) != 0 {
                    SW_RESTORE
                } else {
                    SW_SHOW
                },
            );
            SetForegroundWindow(hwnd);
            InvalidateRect(hwnd, null(), 0);
        }
    }

    pub unsafe fn hide_to_tray(&self) {
        unsafe {
            overlays::hide_flyout(self);
            if self.tray.registered() {
                if self.pill_mode.get() {
                    overlays::hide_pill(self);
                    self.pill_mode.set(false);
                }
                ShowWindow(self.main_hwnd.get(), SW_HIDE);
            } else {
                ShowWindow(self.main_hwnd.get(), SW_MINIMIZE);
            }
        }
    }

    pub unsafe fn close_main(&self) {
        unsafe {
            if matches!(self.state.get(), RunState::Running | RunState::Paused) {
                self.hide_to_tray();
            } else {
                self.exit_app();
            }
        }
    }

    pub unsafe fn exit_app(&self) {
        unsafe {
            overlays::hide_flyout(self);
            overlays::hide_pill(self);
            DestroyWindow(self.main_hwnd.get());
        }
    }

    // ---- Layout & Hit Testing for Fluent Main Window ----

    fn hit_test_main(&self, x: i32, y: i32) -> Option<MainHit> {
        for (rect, hit) in self.chrome_rects() {
            if rect.contains(x, y) {
                return Some(hit);
            }
        }
        if self.settings_open.get() {
            for i in 0..Theme::OPTIONS.len() {
                if self.theme_seg_rect(i).contains(x, y) {
                    return Some(MainHit::ThemeSeg(i));
                }
            }
            for i in 0..Language::OPTIONS.len() {
                if self.lang_seg_rect(i).contains(x, y) {
                    return Some(MainHit::LangSeg(i));
                }
            }
            if self.r(16, 178, 336, 44).contains(x, y) {
                return Some(MainHit::ToggleNotify);
            }
            if self.r(16, 228, 336, 44).contains(x, y) {
                return Some(MainHit::ToggleSound);
            }
            if self.r(16, 278, 336, 44).contains(x, y) {
                return Some(MainHit::ToggleAutostart);
            }
            None
        } else {
            if self.r(30, 68, 72, 72).contains(x, y) {
                return Some(MainHit::RingAdd);
            }
            if self.r(20, 170, 162, 30).contains(x, y) {
                return Some(MainHit::ModeDisplay);
            }
            if self.r(186, 170, 162, 30).contains(x, y) {
                return Some(MainHit::ModeSystem);
            }
            for (i, rect) in self.chip_rects().into_iter().enumerate() {
                if rect.contains(x, y) {
                    return Some(MainHit::Chip(i));
                }
            }
            if self.r(282, 214, 33, 32).contains(x, y) {
                return Some(MainHit::StepMinus);
            }
            if self.r(319, 214, 33, 32).contains(x, y) {
                return Some(MainHit::StepPlus);
            }
            if self.r(16, 288, 238, 46).contains(x, y) {
                return Some(MainHit::PrimaryAction);
            }
            let can_reset = matches!(self.state.get(), RunState::Running | RunState::Paused);
            if can_reset && self.r(262, 288, 90, 46).contains(x, y) {
                return Some(MainHit::ResetAction);
            }
            None
        }
    }

    fn chrome_rects(&self) -> [(RectI, MainHit); 4] {
        [
            (self.r(244, 8, 26, 26), MainHit::ChromePill),
            (self.r(273, 8, 26, 26), MainHit::ChromeSettings),
            (self.r(302, 8, 26, 26), MainHit::ChromeMinimize),
            (self.r(331, 8, 26, 26), MainHit::ChromeClose),
        ]
    }

    fn chip_rects(&self) -> [RectI; 5] {
        [
            self.r(16, 214, 46, 32),
            self.r(66, 214, 46, 32),
            self.r(116, 214, 42, 32),
            self.r(162, 214, 42, 32),
            self.r(208, 214, 68, 32),
        ]
    }

    fn theme_seg_rect(&self, idx: usize) -> RectI {
        let x = 128 + (idx as i32) * 74;
        self.r(x, 82, 70, 28)
    }

    fn lang_seg_rect(&self, idx: usize) -> RectI {
        let x = 128 + (idx as i32) * 111;
        self.r(x, 128, 107, 28)
    }

    unsafe fn activate_main_hit(&self, hit: MainHit) {
        unsafe {
            match hit {
                MainHit::ChromePill => self.enter_pill_mode(),
                MainHit::ChromeSettings => {
                    self.settings_open.set(!self.settings_open.get());
                    self.main_hover.set(None);
                    self.main_focus.set(None);
                    if self.settings_open.get() {
                        self.autostart.set(autostart_enabled());
                    }
                    self.repaint_all();
                }
                MainHit::ChromeMinimize => self.hide_to_tray(),
                MainHit::ChromeClose => self.close_main(),
                MainHit::RingAdd | MainHit::StepPlus => self.adjust_minutes(15),
                MainHit::StepMinus => self.adjust_minutes(-15),
                MainHit::ModeDisplay => self.set_wake_mode(WakeMode::DisplayAndSystem),
                MainHit::ModeSystem => self.set_wake_mode(WakeMode::SystemOnly),
                MainHit::Chip(i) => self.select_preset(PRESET_CHIPS[i]),
                MainHit::PrimaryAction => self.toggle_start_pause(),
                MainHit::ResetAction => self.stop_reset(),
                MainHit::ThemeSeg(i) => self.set_theme(Theme::OPTIONS[i]),
                MainHit::LangSeg(i) => self.set_language(Language::OPTIONS[i]),
                MainHit::ToggleNotify => {
                    let mut s = self.settings.get();
                    s.notify_on_finish = !s.notify_on_finish;
                    self.settings.set(s);
                    let _ = s.save();
                    self.repaint_all();
                }
                MainHit::ToggleSound => {
                    let mut s = self.settings.get();
                    s.sound_on_finish = !s.sound_on_finish;
                    self.settings.set(s);
                    let _ = s.save();
                    self.repaint_all();
                }
                MainHit::ToggleAutostart => {
                    let next = !self.autostart.get();
                    if set_autostart(next) {
                        self.autostart.set(next);
                    } else {
                        self.autostart.set(autostart_enabled());
                    }
                    self.repaint_all();
                }
            }
        }
    }

    unsafe fn focus_order(&self) -> Vec<MainHit> {
        if self.settings_open.get() {
            vec![
                MainHit::ThemeSeg(0),
                MainHit::ThemeSeg(1),
                MainHit::ThemeSeg(2),
                MainHit::LangSeg(0),
                MainHit::LangSeg(1),
                MainHit::ToggleNotify,
                MainHit::ToggleSound,
                MainHit::ToggleAutostart,
                MainHit::ChromeSettings,
            ]
        } else {
            let mut items = vec![
                MainHit::PrimaryAction,
                MainHit::ModeDisplay,
                MainHit::ModeSystem,
                MainHit::Chip(0),
                MainHit::Chip(1),
                MainHit::Chip(2),
                MainHit::Chip(3),
                MainHit::Chip(4),
                MainHit::StepMinus,
                MainHit::StepPlus,
            ];
            if matches!(self.state.get(), RunState::Running | RunState::Paused) {
                items.insert(1, MainHit::ResetAction);
            }
            items.extend([MainHit::ChromePill, MainHit::ChromeSettings]);
            items
        }
    }

    // ---- Painting Fluent Main Window ----

    unsafe fn paint_main(&self, hwnd: HWND) {
        unsafe {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            let w = self.px(MAIN_W);
            let h = self.px(MAIN_H);
            paint_buffered(dc, w, h, self.dpi.get(), |p| {
                let pal = self.palette();
                let fonts = self.fonts.borrow();
                p.fill_solid_bg(w, h, pal.card);
                if !self.main_has_dwm.get() {
                    p.stroke_round(RectI::new(0, 0, w, h), p.pf(14.0), pal.border, 255, 1.0);
                }
                self.draw_titlebar(p, pal, &fonts);
                if self.settings_open.get() {
                    self.draw_settings_view(p, pal, &fonts);
                } else {
                    self.draw_timer_view(p, pal, &fonts);
                }
            });
            EndPaint(hwnd, &ps);
        }
    }

    fn draw_titlebar(&self, p: &Painter, pal: &Palette, fonts: &Fonts) {
        let lang = self.language();
        p.draw_title_badge(self.r(15, 10, 22, 22));
        p.text(fonts.semi, pal.text, self.r(41, 0, 82, 42), TITLE, DT_LEFT);

        // Live status badge pill
        let (badge_text, fill_col, fill_a, brd_col, brd_a, txt_col, dot_col) =
            match self.state.get() {
                RunState::Running => (
                    lang.text("Keeping Awake", "Uyanık Tutuluyor"),
                    pal.cyan,
                    38,
                    pal.cyan,
                    140,
                    pal.text,
                    Some(if self.pulse_bright.get() {
                        pal.cyan_bright
                    } else {
                        pal.cyan
                    }),
                ),
                RunState::Paused => (
                    lang.text("Paused", "Duraklatıldı"),
                    pal.amber,
                    38,
                    pal.amber,
                    140,
                    pal.text,
                    Some(pal.amber),
                ),
                RunState::Finished => (
                    lang.text("Time's up", "Süre Doldu"),
                    pal.cyan,
                    24,
                    pal.border,
                    220,
                    pal.text,
                    None,
                ),
                RunState::Idle => (
                    lang.text("Ready", "Hazır"),
                    pal.well,
                    255,
                    pal.subtle_border,
                    255,
                    pal.muted,
                    None,
                ),
            };

        let dot_extra = if dot_col.is_some() { self.px(11) } else { 0 };
        let text_w = p.measure_text(fonts.xs_semi, badge_text);
        let pill_w = (text_w + self.px(15) + dot_extra).min(self.px(126));
        let badge_r = RectI::new(self.px(116), self.px(11), pill_w, self.px(20));
        p.card(
            badge_r,
            p.pf(10.0),
            fill_col,
            fill_a,
            brd_col,
            brd_a,
            1.0,
        );
        if let Some(dc) = dot_col {
            p.fill_circle(
                badge_r.x as f32 + p.pf(9.5),
                badge_r.cy() as f32,
                p.pf(3.2),
                dc,
                255,
            );
            p.text(
                fonts.xs_semi,
                txt_col,
                RectI::new(
                    badge_r.x + self.px(16),
                    badge_r.y,
                    badge_r.w - self.px(19),
                    badge_r.h,
                ),
                badge_text,
                DT_LEFT,
            );
        } else {
            p.text(fonts.xs_semi, txt_col, badge_r, badge_text, DT_CENTER);
        }

        // Right chrome buttons: Mini Pill, Settings/Back, Minimize, Close
        for (rect, hit) in self.chrome_rects() {
            let hovered = self.main_hover.get() == Some(hit);
            let focused = self.main_focus.get() == Some(hit);
            if hovered {
                let bg = if hit == MainHit::ChromeClose {
                    pal.danger
                } else {
                    pal.elevated
                };
                p.fill_round(rect, p.pf(6.0), bg, 255);
            }
            if focused {
                p.stroke_round(rect, p.pf(6.0), pal.cyan, 220, p.pf(1.4));
            }
            let fg = if hovered && hit == MainHit::ChromeClose {
                canvas::rgb(255, 255, 255)
            } else if hovered || (hit == MainHit::ChromeSettings && self.settings_open.get()) {
                pal.text
            } else {
                pal.muted
            };
            let cx = rect.cx() as f32;
            let cy = rect.cy() as f32;
            match hit {
                MainHit::ChromePill => p.draw_pill_icon(cx, cy, p.pf(14.0), p.pf(8.0), fg),
                MainHit::ChromeSettings if self.settings_open.get() => {
                    p.draw_back_icon(cx, cy, p.pf(6.0), fg);
                }
                MainHit::ChromeSettings => p.draw_gear_icon(cx, cy, p.pf(6.5), fg),
                MainHit::ChromeMinimize => {
                    p.line(cx - p.pf(4.8), cy + p.pf(1.0), cx + p.pf(4.8), cy + p.pf(1.0), fg, 255, p.pf(1.6));
                }
                MainHit::ChromeClose => {
                    let d = p.pf(4.2);
                    p.line(cx - d, cy - d, cx + d, cy + d, fg, 255, p.pf(1.6));
                    p.line(cx + d, cy - d, cx - d, cy + d, fg, 255, p.pf(1.6));
                }
                _ => {}
            }
        }
    }

    fn draw_timer_view(&self, p: &Painter, pal: &Palette, fonts: &Fonts) {
        let lang = self.language();
        let s = self.settings.get();

        // 1. Hero Card (Radial Ring + ETA + Aligned 3-Column Digital Clock)
        let hero = self.r(16, 46, 336, 110);
        let hero_border = match self.state.get() {
            RunState::Running => (pal.cyan, 110u8),
            RunState::Paused => (pal.amber, 110u8),
            _ => (pal.subtle_border, 255u8),
        };
        p.card(
            hero,
            p.pf(14.0),
            pal.well,
            255,
            hero_border.0,
            hero_border.1,
            1.0,
        );

        // Radial Progress Ring
        let rcx = p.pf(66.0);
        let rcy = p.pf(101.0);
        let rad = p.pf(33.0);
        let sw = p.pf(5.6);
        p.arc(rcx, rcy, rad, 0.0, 360.0, pal.border, 190, sw);
        let arc_color = match self.state.get() {
            RunState::Paused => pal.amber,
            RunState::Running => pal.cyan_bright,
            _ => pal.cyan,
        };
        let sweep = (self.ring_visual.get() * 360.0).clamp(2.0, 360.0);
        p.arc(rcx, rcy, rad, -90.0, sweep, arc_color, 255, sw);

        if self.main_hover.get() == Some(MainHit::RingAdd) {
            p.fill_circle(rcx, rcy, p.pf(25.0), pal.elevated, 200);
        }
        let ring_center_label = if self.main_hover.get() == Some(MainHit::RingAdd) {
            lang.text("+15m", "+15dk").to_owned()
        } else if self.state.get() == RunState::Running {
            if self.indefinite.get() {
                "∞".to_owned()
            } else {
                format!("{}%", (self.target_ring_fraction() * 100.0).round() as u32)
            }
        } else {
            lang.text("+15m", "+15dk").to_owned()
        };
        p.text(
            fonts.xs_semi,
            pal.text,
            self.r(38, 88, 56, 26),
            &ring_center_label,
            DT_CENTER,
        );

        // ETA / Status subline
        let eta = self.eta_caption(lang, s.mode);
        p.text(
            fonts.xs,
            pal.muted,
            self.r(118, 58, 224, 18),
            &eta,
            DT_LEFT,
        );

        // Aligned 3-Column Digital Clock (`HH : MM : SS` + `Saat / Dk / Sn`)
        let secs = self.shown_seconds.get();
        let (hh, mm, ss) =
            if self.indefinite.get() && matches!(self.state.get(), RunState::Idle | RunState::Finished)
            {
                ("--".to_owned(), "∞".to_owned(), "--".to_owned())
            } else {
                (
                    format!("{:02}", secs / 3600),
                    format!("{:02}", (secs / 60) % 60),
                    format!("{:02}", secs % 60),
                )
            };

        let col_hh = self.r(116, 79, 56, 38);
        let sep_1 = self.r(172, 77, 14, 38);
        let col_mm = self.r(186, 79, 56, 38);
        let sep_2 = self.r(242, 77, 14, 38);
        let col_ss = self.r(256, 79, 56, 38);

        p.text(fonts.clock, pal.text, col_hh, &hh, DT_CENTER);
        p.text(fonts.title, pal.muted, sep_1, ":", DT_CENTER);
        p.text(fonts.clock, pal.text, col_mm, &mm, DT_CENTER);
        p.text(fonts.title, pal.muted, sep_2, ":", DT_CENTER);
        p.text(fonts.clock, pal.text, col_ss, &ss, DT_CENTER);

        p.text(
            fonts.xs,
            pal.muted,
            self.r(116, 120, 56, 18),
            lang.text("Hours", "Saat"),
            DT_CENTER,
        );
        p.text(
            fonts.xs,
            pal.muted,
            self.r(186, 120, 56, 18),
            lang.text("Min", "Dk"),
            DT_CENTER,
        );
        p.text(
            fonts.xs,
            pal.muted,
            self.r(256, 120, 56, 18),
            lang.text("Sec", "Sn"),
            DT_CENTER,
        );

        // 2. Power Mode Segmented Control (`Ekran + Sistem Açık` | `Sadece Uyku Engeli`)
        let seg_outer = self.r(16, 166, 336, 38);
        p.card(seg_outer, p.pf(11.0), pal.well, 255, pal.subtle_border, 255, 1.0);

        for (hit, active, rect, label, is_sun) in [
            (
                MainHit::ModeDisplay,
                s.mode == WakeMode::DisplayAndSystem,
                self.r(20, 170, 162, 30),
                lang.text("Display + System", "Ekran + Sistem Açık"),
                true,
            ),
            (
                MainHit::ModeSystem,
                s.mode == WakeMode::SystemOnly,
                self.r(186, 170, 162, 30),
                lang.text("Sleep Block Only", "Sadece Uyku Engeli"),
                false,
            ),
        ] {
            let hovered = self.main_hover.get() == Some(hit);
            let focused = self.main_focus.get() == Some(hit);
            if active {
                p.card(
                    rect,
                    p.pf(8.0),
                    pal.elevated,
                    255,
                    if focused { pal.cyan } else { pal.border },
                    255,
                    1.0,
                );
            } else if hovered {
                p.fill_round(rect, p.pf(8.0), pal.elevated, 110);
            }
            if focused && !active {
                p.stroke_round(rect, p.pf(8.0), pal.cyan, 200, 1.0);
            }
            let fg = if active || hovered { pal.text } else { pal.muted };
            let icon_col = if active {
                if is_sun { pal.amber } else { pal.cyan_bright }
            } else {
                fg
            };
            let icx = rect.x as f32 + p.pf(15.0);
            let icy = rect.cy() as f32;
            if is_sun {
                p.draw_sun_icon(icx, icy, p.pf(5.5), icon_col);
            } else {
                p.draw_moon_icon(icx, icy, p.pf(5.5), icon_col);
            }
            p.text(
                if active { fonts.xs_semi } else { fonts.xs },
                fg,
                RectI::new(rect.x + self.px(25), rect.y, rect.w - self.px(29), rect.h),
                label,
                DT_LEFT,
            );
        }

        // 3. Quick Duration Chips + `−15` / `+15` Steppers
        for (i, rect) in self.chip_rects().into_iter().enumerate() {
            let mins = PRESET_CHIPS[i];
            let hit = MainHit::Chip(i);
            let selected = if mins == 0 {
                self.indefinite.get()
            } else {
                !self.indefinite.get()
                    && matches!(self.state.get(), RunState::Idle | RunState::Finished)
                    && self.selected_minutes.get() == mins
            };
            let hovered = self.main_hover.get() == Some(hit);
            let focused = self.main_focus.get() == Some(hit);
            if selected {
                p.card(rect, p.pf(8.0), pal.cyan, 38, pal.cyan, 220, p.pf(1.2));
            } else {
                p.card(
                    rect,
                    p.pf(8.0),
                    if hovered { pal.elevated } else { pal.well },
                    255,
                    if focused {
                        pal.cyan
                    } else if hovered {
                        pal.border
                    } else {
                        pal.subtle_border
                    },
                    255,
                    1.0,
                );
            }
            let label = if mins == 0 {
                lang.text("∞ Endless", "∞ Süresiz").to_owned()
            } else {
                chip_label(mins, lang)
            };
            let fg = if selected || hovered { pal.text } else { pal.muted };
            p.text(
                if selected { fonts.xs_semi } else { fonts.xs },
                fg,
                rect,
                &label,
                DT_CENTER,
            );
        }

        for (rect, hit, txt) in [
            (self.r(282, 214, 33, 32), MainHit::StepMinus, "−15"),
            (self.r(319, 214, 33, 32), MainHit::StepPlus, "+15"),
        ] {
            let hovered = self.main_hover.get() == Some(hit);
            let focused = self.main_focus.get() == Some(hit);
            p.card(
                rect,
                p.pf(8.0),
                if hovered { pal.elevated } else { pal.well },
                255,
                if focused {
                    pal.cyan
                } else if hovered {
                    pal.border
                } else {
                    pal.subtle_border
                },
                255,
                1.0,
            );
            p.text(
                fonts.mono_sm,
                if hovered { pal.text } else { pal.muted },
                rect,
                txt,
                DT_CENTER,
            );
        }

        // 4. Contextual Hint Bar
        let hint = match self.state.get() {
            RunState::Running => lang.text(
                "Closes to system tray while active · Scroll wheel adjusts time",
                "Aktifken kapatınca tepsiye küçülür · Tekerlek süreyi ayarlar",
            ),
            RunState::Paused => lang.text(
                "Timer paused · Automatic sleep is currently allowed",
                "Sayaç duraklatıldı · Otomatik uyku şu an serbest",
            ),
            RunState::Finished => lang.text(
                "Timer completed · Ready to start a new session",
                "Süre tamamlandı · Yeni oturum başlatmaya hazır",
            ),
            RunState::Idle => lang.text(
                "Scroll mouse wheel over clock or ring for 5-min steps",
                "Saat veya halka üzerinde fare tekerleği 5'er dk ayarlar",
            ),
        };
        p.text(fonts.xs, pal.muted, self.r(18, 256, 332, 20), hint, DT_LEFT);

        // 5. Primary Action Bar (`▶ Başlat / ⏸ Duraklat` + `⏹ Sıfırla`)
        let primary_rect = self.r(16, 288, 238, 46);
        let p_hover = self.main_hover.get() == Some(MainHit::PrimaryAction);
        let p_focus = self.main_focus.get() == Some(MainHit::PrimaryAction);
        let is_running = self.state.get() == RunState::Running;
        let p_bg = if is_running {
            if p_hover { pal.amber_hover } else { pal.amber }
        } else if p_hover {
            pal.cyan_hover
        } else {
            pal.cyan_bright
        };
        p.fill_round(primary_rect, p.pf(12.0), p_bg, 255);
        if p_focus {
            p.stroke_round(primary_rect.inset(self.px(2)), p.pf(10.0), pal.on_bright, 180, p.pf(1.5));
        }

        let p_label = match self.state.get() {
            RunState::Running => lang.text("Pause", "Duraklat"),
            RunState::Paused => lang.text("Resume", "Devam Et"),
            RunState::Idle | RunState::Finished => {
                lang.text("Start Keep-Awake", "Uyanık Tutmayı Başlat")
            }
        };
        let label_w = p.measure_text(fonts.semi, p_label);
        let group_w = self.px(16) + label_w;
        let start_x = primary_rect.cx() - group_w / 2;
        if is_running {
            p.draw_pause_icon(
                start_x as f32 + p.pf(5.0),
                primary_rect.cy() as f32,
                p.pf(5.2),
                pal.on_bright,
            );
        } else {
            p.draw_play_icon(
                start_x as f32 + p.pf(5.0),
                primary_rect.cy() as f32,
                p.pf(5.5),
                pal.on_bright,
            );
        }
        p.text(
            fonts.semi,
            pal.on_bright,
            RectI::new(
                start_x + self.px(15),
                primary_rect.y,
                label_w + self.px(6),
                primary_rect.h,
            ),
            p_label,
            DT_LEFT,
        );

        let reset_rect = self.r(262, 288, 90, 46);
        let can_reset = matches!(self.state.get(), RunState::Running | RunState::Paused);
        let r_hover = can_reset && self.main_hover.get() == Some(MainHit::ResetAction);
        let r_focus = can_reset && self.main_focus.get() == Some(MainHit::ResetAction);
        p.card(
            reset_rect,
            p.pf(12.0),
            if r_hover { pal.elevated } else { pal.well },
            255,
            if r_focus {
                pal.cyan
            } else if r_hover {
                pal.border
            } else {
                pal.subtle_border
            },
            255,
            1.0,
        );
        let r_fg = if !can_reset {
            pal.disabled
        } else if r_hover {
            pal.text
        } else {
            pal.muted
        };
        let r_label = lang.text("Reset", "Sıfırla");
        let rw = p.measure_text(fonts.body, r_label);
        let rx = reset_rect.cx() - (self.px(13) + rw) / 2;
        p.draw_stop_icon(rx as f32 + p.pf(4.0), reset_rect.cy() as f32, p.pf(4.4), r_fg);
        p.text(
            fonts.body,
            r_fg,
            RectI::new(rx + self.px(13), reset_rect.y, rw + self.px(6), reset_rect.h),
            r_label,
            DT_LEFT,
        );
    }

    fn draw_settings_view(&self, p: &Painter, pal: &Palette, fonts: &Fonts) {
        let lang = self.language();
        let s = self.settings.get();

        p.text(
            fonts.title,
            pal.text,
            self.r(18, 46, 220, 26),
            lang.text("Settings", "Ayarlar"),
            DT_LEFT,
        );

        // Theme Row
        p.text(
            fonts.body,
            pal.text,
            self.r(18, 79, 104, 34),
            lang.text("Theme", "Tema"),
            DT_LEFT,
        );
        p.card(self.r(124, 79, 228, 34), p.pf(10.0), pal.well, 255, pal.subtle_border, 255, 1.0);
        for (i, opt) in Theme::OPTIONS.into_iter().enumerate() {
            let rect = self.theme_seg_rect(i);
            let active = s.theme == opt;
            let hovered = self.main_hover.get() == Some(MainHit::ThemeSeg(i));
            let focused = self.main_focus.get() == Some(MainHit::ThemeSeg(i));
            if active {
                p.card(
                    rect,
                    p.pf(7.0),
                    pal.elevated,
                    255,
                    if focused { pal.cyan } else { pal.border },
                    255,
                    1.0,
                );
            } else if hovered {
                p.fill_round(rect, p.pf(7.0), pal.elevated, 110);
            }
            p.text(
                if active { fonts.xs_semi } else { fonts.xs },
                if active || hovered { pal.text } else { pal.muted },
                rect,
                opt.label(lang),
                DT_CENTER,
            );
        }

        // Language Row
        p.text(
            fonts.body,
            pal.text,
            self.r(18, 125, 104, 34),
            lang.text("Language", "Dil"),
            DT_LEFT,
        );
        p.card(self.r(124, 125, 228, 34), p.pf(10.0), pal.well, 255, pal.subtle_border, 255, 1.0);
        for (i, opt) in Language::OPTIONS.into_iter().enumerate() {
            let rect = self.lang_seg_rect(i);
            let active = s.language == opt;
            let hovered = self.main_hover.get() == Some(MainHit::LangSeg(i));
            let focused = self.main_focus.get() == Some(MainHit::LangSeg(i));
            if active {
                p.card(
                    rect,
                    p.pf(7.0),
                    pal.elevated,
                    255,
                    if focused { pal.cyan } else { pal.border },
                    255,
                    1.0,
                );
            } else if hovered {
                p.fill_round(rect, p.pf(7.0), pal.elevated, 110);
            }
            p.text(
                if active { fonts.xs_semi } else { fonts.xs },
                if active || hovered { pal.text } else { pal.muted },
                rect,
                opt.label(),
                DT_CENTER,
            );
        }

        p.hline(self.px(18), self.px(169), self.px(332), pal.subtle_border);

        // Toggle Rows
        for (y, hit, enabled, title) in [
            (
                178,
                MainHit::ToggleNotify,
                s.notify_on_finish,
                lang.text("Tray notification when timer ends", "Süre dolduğunda tepsi bildirimi"),
            ),
            (
                228,
                MainHit::ToggleSound,
                s.sound_on_finish,
                lang.text("Gentle chime when timer ends", "Süre dolduğunda uyarı sesi"),
            ),
            (
                278,
                MainHit::ToggleAutostart,
                self.autostart.get(),
                lang.text("Launch WakeTimer at Windows startup", "Windows açılışında otomatik başlat"),
            ),
        ] {
            let card = self.r(16, y, 336, 44);
            let hovered = self.main_hover.get() == Some(hit);
            let focused = self.main_focus.get() == Some(hit);
            p.card(
                card,
                p.pf(11.0),
                if hovered { pal.elevated } else { pal.well },
                255,
                if focused {
                    pal.cyan
                } else if hovered {
                    pal.border
                } else {
                    pal.subtle_border
                },
                255,
                1.0,
            );
            p.text(
                fonts.body,
                pal.text,
                self.r(28, y, 266, 44),
                title,
                DT_LEFT,
            );
            // Switch pill
            let sw = self.r(302, y + 11, 38, 22);
            if enabled {
                p.fill_round(sw, p.pf(11.0), pal.cyan_bright, 255);
                p.fill_circle(
                    (sw.right() - self.px(11)) as f32,
                    sw.cy() as f32,
                    p.pf(7.5),
                    pal.on_bright,
                    255,
                );
            } else {
                p.card(sw, p.pf(11.0), pal.card, 255, pal.border, 255, 1.0);
                p.fill_circle(
                    (sw.x + self.px(11)) as f32,
                    sw.cy() as f32,
                    p.pf(6.5),
                    pal.muted,
                    255,
                );
            }
        }

        p.text(
            fonts.xs,
            pal.muted,
            self.r(18, 326, 332, 20),
            lang.text(
                "WakeTimer v2.0 · Changes save automatically",
                "WakeTimer v2.0 · Değişiklikler otomatik kaydedilir",
            ),
            DT_CENTER,
        );
    }

    pub fn eta_caption(&self, lang: Language, mode: WakeMode) -> String {
        let mode_str = mode.short_label(lang);
        match self.state.get() {
            RunState::Paused => lang
                .text(
                    "Paused · Automatic sleep allowed",
                    "Duraklatıldı · Otomatik uyku serbest",
                )
                .to_owned(),
            RunState::Running if self.indefinite.get() => format!(
                "{} · {mode_str}",
                lang.text("Endless active", "Süresiz aktif")
            ),
            RunState::Running => {
                let eta = end_clock_str(self.shown_seconds.get());
                match lang {
                    Language::Turkish => format!("{eta}'e kadar açık · {mode_str}"),
                    Language::English => format!("Awake until {eta} · {mode_str}"),
                }
            }
            RunState::Idle | RunState::Finished if self.indefinite.get() => format!(
                "{} · {mode_str}",
                lang.text("Until stopped", "Kapatana kadar")
            ),
            RunState::Idle | RunState::Finished => {
                let eta = end_clock_str(self.shown_seconds.get());
                format!(
                    "{}: ~{eta} · {mode_str}",
                    lang.text("Ends", "Bitiş")
                )
            }
        }
    }
}

fn end_clock_str(add_seconds: u64) -> String {
    unsafe {
        let mut st: SYSTEMTIME = zeroed();
        GetLocalTime(&mut st);
        let cur_sec =
            u64::from(st.wHour) * 3600 + u64::from(st.wMinute) * 60 + u64::from(st.wSecond);
        let end_total = (cur_sec + add_seconds) % 86_400;
        let eh = end_total / 3600;
        let em = (end_total / 60) % 60;
        format!("{eh:02}:{em:02}")
    }
}

unsafe extern "system" fn main_window_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    unsafe {
        if msg == WM_NCCALCSIZE && wp != 0 {
            return 0;
        }
        if msg == WM_NCACTIVATE {
            return DefWindowProcW(hwnd, msg, wp, -1);
        }
        let app = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const App).as_ref();
        let Some(app) = app else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };

        match msg {
            WM_PAINT => app.paint_main(hwnd),
            WM_ERASEBKGND => return 1,
            WM_NCHITTEST => {
                let mut pt = POINT {
                    x: lp as i16 as i32,
                    y: (lp >> 16) as i16 as i32,
                };
                ScreenToClient(hwnd, &mut pt);
                if pt.y >= 0 && pt.y < app.px(42) && app.hit_test_main(pt.x, pt.y).is_none() {
                    return HTCAPTION as LRESULT;
                }
                return HTCLIENT as LRESULT;
            }
            WM_SETCURSOR => {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                ScreenToClient(hwnd, &mut pt);
                let cursor = if app.hit_test_main(pt.x, pt.y).is_some() {
                    IDC_HAND
                } else {
                    IDC_ARROW
                };
                SetCursor(LoadCursorW(null_mut(), cursor));
                return 1;
            }
            WM_MOUSEMOVE => {
                if !app.main_tracking.get() {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut tme) != 0 {
                        app.main_tracking.set(true);
                    }
                }
                let x = lp as i16 as i32;
                let y = (lp >> 16) as i16 as i32;
                let hit = app.hit_test_main(x, y);
                if app.main_hover.replace(hit) != hit {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            WM_MOUSELEAVE => {
                app.main_tracking.set(false);
                if app.main_hover.replace(None).is_some() {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            WM_LBUTTONDOWN => {
                let x = lp as i16 as i32;
                let y = (lp >> 16) as i16 as i32;
                let hit = app.hit_test_main(x, y);
                app.main_pressed.set(hit);
                if hit.is_some() {
                    SetCapture(hwnd);
                    app.main_focus.set(None);
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            WM_LBUTTONUP => {
                if app.main_pressed.get().is_some() {
                    ReleaseCapture();
                }
                let pressed = app.main_pressed.replace(None);
                let x = lp as i16 as i32;
                let y = (lp >> 16) as i16 as i32;
                let hit = app.hit_test_main(x, y);
                if let (Some(p), Some(h)) = (pressed, hit) {
                    if p == h {
                        app.activate_main_hit(h);
                    }
                }
                InvalidateRect(hwnd, null(), 0);
            }
            WM_MOUSEWHEEL => {
                if !app.settings_open.get() {
                    let delta = ((wp >> 16) as i16) as i32;
                    if delta != 0 {
                        let mut pt = POINT {
                            x: lp as i16 as i32,
                            y: (lp >> 16) as i16 as i32,
                        };
                        ScreenToClient(hwnd, &mut pt);
                        // Scroll over hours column = ±60m; elsewhere on window = ±5m
                        let step = if app.r(116, 72, 60, 68).contains(pt.x, pt.y) {
                            60
                        } else {
                            5
                        };
                        app.adjust_minutes(if delta > 0 { step } else { -step });
                    }
                }
            }
            WM_KEYDOWN => match wp as u32 {
                0x1B => {
                    // VK_ESCAPE
                    if app.settings_open.get() {
                        app.settings_open.set(false);
                        app.main_focus.set(None);
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
                0x09 => {
                    // VK_TAB
                    let order = app.focus_order();
                    if !order.is_empty() {
                        let next = match app.main_focus.get() {
                            Some(cur) => {
                                let idx = order.iter().position(|&x| x == cur).unwrap_or(0);
                                order[(idx + 1) % order.len()]
                            }
                            None => order[0],
                        };
                        app.main_focus.set(Some(next));
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
                0x20 | 0x0D => {
                    // VK_SPACE / VK_RETURN
                    if let Some(focused) = app.main_focus.get() {
                        app.activate_main_hit(focused);
                    } else if !app.settings_open.get() {
                        app.toggle_start_pause();
                    }
                }
                0x26 | 0xBB | 0x6B if !app.settings_open.get() => {
                    // Up / +
                    app.adjust_minutes(5);
                }
                0x28 | 0xBD | 0x6D if !app.settings_open.get() => {
                    // Down / -
                    app.adjust_minutes(-5);
                }
                0x4D if !app.settings_open.get() => {
                    // 'M' -> Mini Pill shortcut
                    app.enter_pill_mode();
                }
                _ => {}
            },
            WM_DPICHANGED => {
                let new_dpi = (wp & 0xffff) as i32;
                if new_dpi > 0 && new_dpi != app.dpi.get() {
                    app.dpi.set(new_dpi);
                    *app.fonts.borrow_mut() = Fonts::new(new_dpi);
                    app.tray.rebuild_icons();
                    let suggested = *(lp as *const RECT);
                    let w = app.px(MAIN_W);
                    let h = app.px(MAIN_H);
                    SetWindowPos(
                        hwnd,
                        null_mut(),
                        suggested.left,
                        suggested.top,
                        w,
                        h,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    app.refresh_theme(true);
                    app.sync_tray();
                }
            }
            WM_TIMER if wp == TICK_TIMER => app.tick(),
            WM_TIMER if wp == ANIM_TIMER => app.step_anim(),
            WM_CLOSE => app.close_main(),
            WM_ACTIVATE_EXISTING => {
                if app.pill_mode.get() {
                    overlays::show_pill(app);
                } else {
                    app.show_main_window();
                }
            }
            tray::CALLBACK => {
                if let Some(ev) = app.tray.handle_event(wp, lp) {
                    match ev {
                        TrayEvent::OpenMain => app.show_main_window(),
                        TrayEvent::ToggleFlyout(pt) => overlays::toggle_flyout(app, pt),
                    }
                }
            }
            _ if msg == app.tray.taskbar_created => {
                app.tray.rebuild_icons();
                app.sync_tray();
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED => {
                app.refresh_theme(false);
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_DESTROY => {
                app.tray.remove(hwnd);
                KillTimer(hwnd, TICK_TIMER);
                KillTimer(hwnd, ANIM_TIMER);
                app.clear_power_request();
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}

fn main() {
    unsafe {
        // Single-instance check: activate existing WakeTimer instance if already running
        let mutex = CreateMutexW(null(), 0, w!("Local\\WakeTimer_SingleInstance_v2"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let existing = FindWindowW(MAIN_CLASS, null());
            if !existing.is_null() {
                PostMessageW(existing, WM_ACTIVATE_EXISTING, 0, 0);
            }
            if !mutex.is_null() {
                CloseHandle(mutex);
            }
            return;
        }

        let mut token = 0;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..zeroed()
        };
        let result = if GdiplusStartup(&mut token, &input, null_mut()) == 0 {
            let res = run();
            GdiplusShutdown(token);
            res
        } else {
            Err(())
        };

        if !mutex.is_null() {
            CloseHandle(mutex);
        }

        if result.is_err() {
            MessageBoxW(
                null_mut(),
                w!("WakeTimer couldn’t open."),
                wide(TITLE).as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

unsafe fn run() -> Result<(), ()> {
    unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) == 0 {
            SetProcessDPIAware();
        }

        let screen_dc = GetDC(null_mut());
        let initial_dpi = if screen_dc.is_null() {
            96
        } else {
            GetDeviceCaps(screen_dc, LOGPIXELSX as i32).max(96)
        };
        ReleaseDC(null_mut(), screen_dc);

        let instance = GetModuleHandleW(null());
        let icon = LoadIconW(instance, 101 as PCWSTR);

        let main_wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(main_window_proc),
            hInstance: instance,
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: MAIN_CLASS,
            ..zeroed()
        };
        if RegisterClassW(&main_wc) == 0 {
            return Err(());
        }
        overlays::register_classes(instance)?;

        let mut work = RECT::default();
        let has_work =
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) != 0;
        let width = scale_px(MAIN_W, initial_dpi);
        let height = scale_px(MAIN_H, initial_dpi);
        let (x, y) = if has_work {
            (
                work.left + (work.right - work.left - width) / 2,
                work.top + (work.bottom - work.top - height) / 2,
            )
        } else {
            (CW_USEDEFAULT, CW_USEDEFAULT)
        };

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let hwnd = CreateWindowExW(
            0,
            MAIN_CLASS,
            wide(TITLE).as_ptr(),
            style,
            x,
            y,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return Err(());
        }

        let win_dpi = (GetDpiForWindow(hwnd) as i32).max(96);
        let settings = Settings::load();
        let is_indef = settings.last_minutes == 0;
        let sel_mins = if is_indef {
            60
        } else {
            settings.last_minutes.clamp(1, MAX_MINUTES)
        };
        let init_secs = if is_indef { 0 } else { u64::from(sel_mins) * 60 };
        let is_dark = settings.theme.is_dark();

        let app = Box::new(App {
            instance,
            app_icon: icon,
            main_hwnd: Cell::new(hwnd),
            pill_hwnd: Cell::new(null_mut()),
            flyout_hwnd: Cell::new(null_mut()),
            dpi: Cell::new(win_dpi),
            fonts: RefCell::new(Fonts::new(win_dpi)),
            settings: Cell::new(settings),
            autostart: Cell::new(autostart_enabled()),
            dark: Cell::new(is_dark),
            main_has_dwm: Cell::new(false),
            flyout_has_dwm: Cell::new(false),
            settings_open: Cell::new(false),
            pill_mode: Cell::new(false),
            state: Cell::new(RunState::Idle),
            indefinite: Cell::new(is_indef),
            selected_minutes: Cell::new(sel_mins),
            total_ms: Cell::new(u64::from(sel_mins) * 60_000),
            deadline_ms: Cell::new(0),
            started_ms: Cell::new(0),
            paused_ms: Cell::new(0),
            shown_seconds: Cell::new(init_secs),
            ring_visual: Cell::new(1.0),
            pulse_bright: Cell::new(true),
            main_hover: Cell::new(None),
            main_pressed: Cell::new(None),
            main_focus: Cell::new(None),
            main_tracking: Cell::new(false),
            pill_hover: Cell::new(None),
            pill_tracking: Cell::new(false),
            flyout_hover: Cell::new(None),
            flyout_pressed: Cell::new(None),
            flyout_tracking: Cell::new(false),
            flyout_closed_at: Cell::new(0),
            tray: Tray::new(),
        });

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&*app as *const App) as isize);

        let final_w = app.px(MAIN_W);
        let final_h = app.px(MAIN_H);
        SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            final_w,
            final_h,
            SWP_NOMOVE | SWP_NOZORDER | SWP_FRAMECHANGED,
        );
        app.refresh_theme(true);
        app.sync_tray();

        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);

        let mut msg: MSG = zeroed();
        loop {
            let res = GetMessageW(&mut msg, null_mut(), 0, 0);
            if res <= 0 {
                if res < 0 {
                    DestroyWindow(hwnd);
                }
                return if res < 0 { Err(()) } else { Ok(()) };
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
