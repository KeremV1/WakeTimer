#![windows_subsystem = "windows"]

mod prefs;
mod tray;

use prefs::{DEFAULT_PRESETS, Duration, Language, Settings, Theme};
use std::{
    cell::Cell,
    mem::zeroed,
    ptr::{null, null_mut},
    result::Result::Ok,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Gdi::*, GdiPlus::*},
    System::{LibraryLoader::GetModuleHandleW, Power::*, SystemInformation::GetTickCount64},
    UI::{
        Controls::*,
        Input::KeyboardAndMouse::{
            EnableWindow, GetFocus, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
        },
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
use windows_sys::core::{PCWSTR, w};

const TITLE: &str = "WakeTimer";
const WIDTH: i32 = 556;
const HOME_HEIGHT: i32 = 471;
const SETTINGS_HEIGHT: i32 = 616;
const WINDOW_CORNER_RADIUS: i32 = 16;
const TIMER: usize = 1;
const START: usize = 10;
const STOP: usize = 11;
const GEAR: usize = 12;
const MINIMIZE: usize = 13;
const CLOSE: usize = 14;
const SAVE: usize = 15;
const USE_CUSTOM: usize = 16;
const PAUSE: usize = 17;
const PRESET: usize = 20;
const STEP: usize = 30;
const THEME_CHOICE: usize = 40;
const LANGUAGE_CHOICE: usize = 50;
const PRESET_EDIT: usize = 120;
const SS_NOPREFIX: u32 = 0x80;
const PANEL: u32 = rgb(25, 32, 63);
const WHITE: u32 = rgb(255, 255, 255);
const ON_PANEL: u32 = rgb(205, 214, 241);
const ON_PANEL_ACCENT: u32 = rgb(154, 230, 248);

const fn rgb(red: u32, green: u32, blue: u32) -> u32 {
    red | green << 8 | blue << 16
}

struct Palette {
    bg: u32,
    surface: u32,
    subdued: u32,
    border: u32,
    text: u32,
    muted: u32,
    disabled: u32,
    accent: u32,
    accent_bg: u32,
    on_accent: u32,
    accent_hover: u32,
    danger: u32,
}

const DARK: Palette = Palette {
    bg: rgb(16, 21, 34),
    surface: rgb(25, 34, 52),
    subdued: rgb(21, 28, 44),
    border: rgb(49, 63, 88),
    text: rgb(240, 243, 255),
    muted: rgb(164, 177, 204),
    disabled: rgb(129, 143, 170),
    accent: rgb(170, 157, 255),
    accent_bg: rgb(46, 43, 79),
    on_accent: rgb(20, 15, 55),
    accent_hover: rgb(190, 177, 255),
    danger: rgb(255, 169, 181),
};

const LIGHT: Palette = Palette {
    bg: rgb(245, 247, 252),
    surface: WHITE,
    subdued: rgb(235, 239, 247),
    border: rgb(213, 220, 237),
    text: rgb(26, 32, 54),
    muted: rgb(78, 89, 115),
    disabled: rgb(105, 118, 144),
    accent: rgb(77, 63, 205),
    accent_bg: rgb(237, 234, 255),
    on_accent: WHITE,
    accent_hover: rgb(94, 80, 221),
    danger: rgb(167, 42, 67),
};

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

struct Fonts {
    body: HFONT,
    medium: HFONT,
    title: HFONT,
    clock: HFONT,
    number: HFONT,
    small: HFONT,
}

struct Brushes {
    bg: HBRUSH,
    surface: HBRUSH,
}

impl Brushes {
    unsafe fn new(palette: &Palette) -> Self {
        unsafe {
            Self {
                bg: CreateSolidBrush(palette.bg),
                surface: CreateSolidBrush(palette.surface),
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Fields {
    hours: HWND,
    minutes: HWND,
}

impl Fields {
    const EMPTY: Self = Self {
        hours: null_mut(),
        minutes: null_mut(),
    };
}

#[derive(Clone, Copy)]
enum Status {
    Ready,
    Custom,
    Running,
    Paused,
    Stopped,
    Finished,
    TimerError,
    SleepError,
    ReleaseError,
}

impl Status {
    fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Ready => lang.text("Choose a duration and start", "Süre seç ve başlat"),
            Self::Custom => lang.text("Custom duration selected", "Özel süre seçildi"),
            Self::Running => lang.text("Keeping your PC awake", "Otomatik uyku engelleniyor"),
            Self::Paused => lang.text(
                "Paused · Automatic sleep allowed",
                "Duraklatıldı · Otomatik uyku serbest",
            ),
            Self::Stopped => lang.text(
                "Stopped · Automatic sleep allowed",
                "Durduruldu · Otomatik uyku serbest",
            ),
            Self::Finished => lang.text(
                "Time’s up · Automatic sleep allowed",
                "Süre doldu · Otomatik uyku serbest",
            ),
            Self::TimerError => lang.text("Couldn’t start the timer", "Zamanlayıcı başlatılamadı"),
            Self::SleepError => lang.text(
                "Windows couldn’t block automatic sleep",
                "Windows otomatik uykuyu engelleyemedi",
            ),
            Self::ReleaseError => lang.text(
                "Couldn’t release the sleep request",
                "Uyku engeli kaldırılamadı",
            ),
        }
    }
}

struct App {
    scale: i32,
    fonts: Fonts,
    icon: HICON,
    dark_brushes: Brushes,
    light_brushes: Brushes,
    panel: HBRUSH,
    clock: HWND,
    status: HWND,
    settings_status: HWND,
    start: HWND,
    pause_button: HWND,
    stop: HWND,
    gear: HWND,
    preset_buttons: [HWND; DEFAULT_PRESETS.len()],
    theme_buttons: [HWND; Theme::OPTIONS.len()],
    language_buttons: [HWND; Language::OPTIONS.len()],
    units: Vec<(HWND, bool)>,
    preset_fields: [Fields; DEFAULT_PRESETS.len()],
    custom: Fields,
    steps: [HWND; 4],
    use_custom: HWND,
    home_controls: Vec<HWND>,
    settings_controls: Vec<HWND>,
    settings: Cell<Settings>,
    settings_open: Cell<bool>,
    draft_theme: Cell<Theme>,
    draft_language: Cell<Language>,
    dark: Cell<bool>,
    deadline: Cell<Option<u64>>,
    paused_ms: Cell<Option<u64>>,
    current_status: Cell<Status>,
    tray: tray::Tray,
    total_seconds: Cell<u64>,
    selected: Cell<Option<usize>>,
    selected_duration: Cell<Duration>,
    seconds_shown: Cell<u64>,
}

unsafe fn font(scale: i32, size: i32, weight: u32, family: &str) -> HFONT {
    unsafe {
        CreateFontW(
            -scale_px(size, scale),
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

fn scale_px(value: i32, dpi: i32) -> i32 {
    (value * dpi + 48) / 96
}

impl App {
    fn px(&self, value: i32) -> i32 {
        scale_px(value, self.scale)
    }

    fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.px(x),
            top: self.px(y),
            right: self.px(x + w),
            bottom: self.px(y + h),
        }
    }

    fn point(&self, x: i32, y: i32) -> Point {
        Point {
            X: self.px(x),
            Y: self.px(y),
        }
    }

    fn palette(&self) -> (&Palette, &Brushes) {
        if self.dark.get() {
            (&DARK, &self.dark_brushes)
        } else {
            (&LIGHT, &self.light_brushes)
        }
    }

    unsafe fn control(
        &self,
        parent: HWND,
        class: PCWSTR,
        label: &str,
        style: u32,
        id: usize,
        bounds: RECT,
        font: HFONT,
    ) -> HWND {
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                class,
                wide(label).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                parent,
                id as HMENU,
                GetModuleHandleW(null()),
                null(),
            );
            SendMessageW(hwnd, WM_SETFONT, font as usize, 0);
            hwnd
        }
    }

    unsafe fn button(&self, hwnd: HWND, title: &str, id: usize, bounds: RECT) -> HWND {
        unsafe {
            let button = self.control(
                hwnd,
                w!("BUTTON"),
                title,
                WS_TABSTOP | BS_OWNERDRAW as u32,
                id,
                bounds,
                self.fonts.body,
            );
            SetWindowSubclass(button, Some(button_proc), 1, 0);
            button
        }
    }

    unsafe fn build_controls(&mut self, hwnd: HWND) {
        unsafe {
            self.button(hwnd, "", MINIMIZE, self.rect(420, 6, 42, 32));
            self.gear = self.button(hwnd, "", GEAR, self.rect(464, 6, 42, 32));
            self.button(hwnd, "", CLOSE, self.rect(508, 6, 42, 32));
            self.status = self.control(
                hwnd,
                w!("STATIC"),
                "",
                SS_NOPREFIX,
                110,
                self.rect(69, 85, 329, 22),
                self.fonts.body,
            );
            self.clock = self.control(
                hwnd,
                w!("STATIC"),
                "",
                SS_NOPREFIX,
                111,
                self.rect(51, 106, 309, 61),
                self.fonts.clock,
            );
            self.home_controls.extend([self.status, self.clock]);
            self.show_time(prefs::seconds(self.selected_duration.get()));

            for index in 0..self.preset_buttons.len() {
                let x = 28 + (index % 3) as i32 * 170;
                let y = 269 + (index / 3) as i32 * 54;
                let button = self.button(hwnd, "", PRESET + index, self.rect(x, y, 160, 46));
                self.preset_buttons[index] = button;
                self.home_controls.push(button);
            }
            self.start = self.button(hwnd, "", START, self.rect(28, 402, 232, 46));
            self.pause_button = self.button(hwnd, "", PAUSE, self.rect(271, 402, 123, 46));
            self.stop = self.button(hwnd, "", STOP, self.rect(405, 402, 123, 46));
            self.home_controls
                .extend([self.start, self.pause_button, self.stop]);
            EnableWindow(self.pause_button, 0);
            EnableWindow(self.stop, 0);

            for index in 0..self.theme_buttons.len() {
                let button = self.button(
                    hwnd,
                    "",
                    THEME_CHOICE + index,
                    self.rect(28 + index as i32 * 94, 137, 85, 42),
                );
                self.theme_buttons[index] = button;
                self.settings_controls.push(button);
            }
            for (index, language) in Language::OPTIONS.into_iter().enumerate() {
                let button = self.button(
                    hwnd,
                    language.label(),
                    LANGUAGE_CHOICE + index,
                    self.rect(329 + index as i32 * 104, 137, 95, 42),
                );
                self.language_buttons[index] = button;
                self.settings_controls.push(button);
            }
            for index in 0..self.preset_fields.len() {
                let x = 28 + (index % 3) as i32 * 170;
                let y = 239 + (index / 3) as i32 * 73;
                self.preset_fields[index] = Fields {
                    hours: self.edit(hwnd, false, PRESET_EDIT + index * 2, x + 13, y, 54),
                    minutes: self.edit(hwnd, true, PRESET_EDIT + index * 2 + 1, x + 89, y, 62),
                };
            }
            self.custom = Fields {
                hours: self.edit(hwnd, false, 101, 44, 430, 128),
                minutes: self.edit(hwnd, true, 102, 300, 430, 128),
            };
            Self::set_duration(self.custom, self.selected_duration.get());
            for index in 0..self.steps.len() {
                let x = 185 + (index / 2) as i32 * 256 + (index % 2) as i32 * 39;
                let button = self.button(hwnd, "", STEP + index, self.rect(x, 438, 34, 34));
                self.steps[index] = button;
                self.settings_controls.push(button);
            }
            self.settings_status = self.control(
                hwnd,
                w!("STATIC"),
                "",
                SS_NOPREFIX,
                112,
                self.rect(28, 508, 500, 23),
                self.fonts.body,
            );
            let save = self.button(hwnd, "", SAVE, self.rect(28, 546, 252, 46));
            self.use_custom = self.button(hwnd, "", USE_CUSTOM, self.rect(292, 546, 236, 46));
            self.settings_controls
                .extend([self.settings_status, save, self.use_custom]);
            for &control in &self.settings_controls {
                ShowWindow(control, SW_HIDE);
            }
            self.refresh_language(hwnd);
        }
    }

    unsafe fn edit(
        &mut self,
        hwnd: HWND,
        minute: bool,
        id: usize,
        x: i32,
        y: i32,
        width: i32,
    ) -> HWND {
        unsafe {
            let caption = self.control(
                hwnd,
                w!("STATIC"),
                "",
                SS_NOPREFIX,
                0,
                self.rect(x + 1, y, width, 18),
                self.fonts.small,
            );
            SetWindowLongPtrW(caption, GWLP_USERDATA, 1);
            self.units.push((caption, minute));
            let edit = self.control(
                hwnd,
                w!("EDIT"),
                "",
                WS_TABSTOP | ES_NUMBER as u32 | ES_AUTOHSCROLL as u32,
                id,
                self.rect(x, y + 19, width, 28),
                self.fonts.number,
            );
            SendMessageW(edit, EM_SETLIMITTEXT, 2, 0);
            self.settings_controls.extend([caption, edit]);
            edit
        }
    }

    unsafe fn field_number(hwnd: HWND) -> Option<u32> {
        unsafe {
            let mut value = [0u16; 4];
            let len = GetWindowTextW(hwnd, value.as_mut_ptr(), value.len() as i32) as usize;
            if len == 0 {
                return Some(0);
            }
            String::from_utf16_lossy(&value[..len]).parse().ok()
        }
    }

    unsafe fn read_duration(fields: Fields) -> Option<Duration> {
        unsafe {
            let duration = (
                Self::field_number(fields.hours)?,
                Self::field_number(fields.minutes)?,
            );
            prefs::valid(duration).then_some(duration)
        }
    }

    unsafe fn set_duration(fields: Fields, (hours, minutes): Duration) {
        unsafe {
            Self::set_text(fields.hours, &hours.to_string());
            Self::set_text(fields.minutes, &minutes.to_string());
        }
    }

    unsafe fn set_text(hwnd: HWND, text: &str) {
        unsafe {
            SetWindowTextW(hwnd, wide(text).as_ptr());
        }
    }

    unsafe fn adjust_custom(&self, step: usize) {
        unsafe {
            if self.deadline.get().is_some() {
                return;
            }
            let (field, limit) = if step < 2 {
                (self.custom.hours, 99)
            } else {
                (self.custom.minutes, 59)
            };
            let value = Self::field_number(field).unwrap_or(0);
            let value = if step.is_multiple_of(2) {
                value.saturating_sub(1)
            } else {
                value + 1
            };
            Self::set_text(field, &value.min(limit).to_string());
        }
    }

    unsafe fn choose_preset(&self, hwnd: HWND, index: usize) {
        unsafe {
            if self.deadline.get().is_some() {
                return;
            }
            self.selected.set(Some(index));
            self.selected_duration
                .set(self.settings.get().presets[index]);
            self.paused_ms.set(None);
            self.sync_controls(hwnd);
            self.preview(hwnd);
        }
    }

    unsafe fn preview(&self, hwnd: HWND) {
        unsafe {
            self.show_time(prefs::seconds(self.selected_duration.get()));
            let prompt = if self.selected.get().is_some() {
                Status::Ready
            } else {
                Status::Custom
            };
            self.message(hwnd, prompt);
            for button in self.preset_buttons {
                InvalidateRect(button, null(), 0);
            }
        }
    }

    fn language(&self) -> Language {
        if self.settings_open.get() {
            self.draft_language.get()
        } else {
            self.settings.get().language
        }
    }

    fn start_label(&self, lang: Language) -> &'static str {
        if self.paused_ms.get().is_some() {
            lang.text("Resume", "Devam et")
        } else {
            lang.text("Start", "Başlat")
        }
    }

    unsafe fn refresh_language(&self, hwnd: HWND) {
        unsafe {
            let lang = self.language();
            let gear = if self.settings_open.get() {
                lang.text("Back to timer", "Sayaca dön")
            } else {
                lang.text("Settings", "Ayarlar")
            };
            for (id, label) in [
                (START, self.start_label(lang)),
                (PAUSE, lang.text("Pause", "Duraklat")),
                (STOP, lang.text("Stop", "Durdur")),
                (GEAR, gear),
                (MINIMIZE, lang.text("Minimize", "Simge durumuna küçült")),
                (CLOSE, lang.text("Close", "Kapat")),
                (SAVE, lang.text("Save settings", "Ayarları kaydet")),
                (
                    USE_CUSTOM,
                    lang.text("Use custom duration", "Özel süreyi seç"),
                ),
                (STEP, lang.text("Decrease hours", "Saati azalt")),
                (STEP + 1, lang.text("Increase hours", "Saati artır")),
                (STEP + 2, lang.text("Decrease minutes", "Dakikayı azalt")),
                (STEP + 3, lang.text("Increase minutes", "Dakikayı artır")),
            ] {
                Self::set_text(GetDlgItem(hwnd, id as i32), label);
            }
            for (button, theme) in self.theme_buttons.into_iter().zip(Theme::OPTIONS) {
                Self::set_text(button, theme.label(lang));
            }
            for (button, value) in self
                .preset_buttons
                .into_iter()
                .zip(self.settings.get().presets)
            {
                Self::set_text(button, &prefs::caption(value, lang));
            }
            for &(label, minute) in &self.units {
                Self::set_text(
                    label,
                    if minute {
                        lang.text("Minutes", "Dakika")
                    } else {
                        lang.text("Hours", "Saat")
                    },
                );
            }
            Self::set_text(self.status, self.current_status.get().label(lang));
            if self.deadline.get().is_some() {
                self.tray
                    .update(hwnd, self.seconds_shown.get(), self.settings.get().language);
            }
            RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
        }
    }

    unsafe fn refresh_theme(&self, hwnd: HWND) {
        unsafe {
            let theme = if self.settings_open.get() {
                self.draft_theme.get()
            } else {
                self.settings.get().theme
            };
            if self.dark.replace(theme.is_dark()) != self.dark.get() {
                RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
            }
        }
    }

    unsafe fn toggle_settings(&self, hwnd: HWND) {
        unsafe {
            let open = !self.settings_open.get();
            if open {
                let settings = self.settings.get();
                self.draft_theme.set(settings.theme);
                self.draft_language.set(settings.language);
                for (fields, duration) in self.preset_fields.into_iter().zip(settings.presets) {
                    Self::set_duration(fields, duration);
                }
                Self::set_text(self.settings_status, "");
            }
            self.display(hwnd, open);
        }
    }

    unsafe fn display(&self, hwnd: HWND, settings: bool) {
        unsafe {
            self.settings_open.set(settings);
            SetFocus(self.gear);
            let (hide, show) = if settings {
                (&self.home_controls, &self.settings_controls)
            } else {
                (&self.settings_controls, &self.home_controls)
            };
            for &control in hide {
                ShowWindow(control, SW_HIDE);
            }
            for &control in show {
                ShowWindow(control, SW_SHOWNA);
            }
            self.resize(hwnd, settings);
            self.refresh_theme(hwnd);
            self.refresh_language(hwnd);
        }
    }

    unsafe fn resize(&self, hwnd: HWND, settings: bool) {
        unsafe {
            let mut window = RECT::default();
            GetWindowRect(hwnd, &mut window);
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..zeroed()
            };
            let monitor_handle = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let height = self.px(if settings {
                SETTINGS_HEIGHT
            } else {
                HOME_HEIGHT
            });
            let mut y = window.top;
            if GetMonitorInfoW(monitor_handle, &mut monitor) != 0 {
                y = y
                    .min(monitor.rcWork.bottom - height)
                    .max(monitor.rcWork.top);
            }
            let width = self.px(WIDTH);
            if SetWindowPos(
                hwnd,
                null_mut(),
                window.left,
                y,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            ) != 0
            {
                round_window(hwnd, width, height, self.scale);
            }
        }
    }

    unsafe fn save(&self, hwnd: HWND, select_custom: bool) {
        unsafe {
            if !self.settings_open.get() || (select_custom && self.deadline.get().is_some()) {
                return;
            }
            let mut settings = self.settings.get();
            settings.theme = self.draft_theme.get();
            settings.language = self.draft_language.get();
            let lang = settings.language;
            for (position, (duration, fields)) in settings
                .presets
                .iter_mut()
                .zip(self.preset_fields)
                .enumerate()
            {
                let Some(value) = Self::read_duration(fields) else {
                    self.setting_error(
                        &format!(
                            "{} {}: {}",
                            lang.text("Preset", "Hazır süre"),
                            position + 1,
                            lang.text(
                                "enter 0–99 hours and 0–59 minutes. Minimum 1 minute.",
                                "saat 0–99, dakika 0–59. En az 1 dakika seç."
                            )
                        ),
                        fields,
                    );
                    return;
                };
                *duration = value;
            }
            let custom = if select_custom {
                let Some(value) = Self::read_duration(self.custom) else {
                    self.setting_error(
                        lang.text(
                            "Enter 0–99 hours and 0–59 minutes. Minimum 1 minute.",
                            "Saat 0–99, dakika 0–59. En az 1 dakika seç.",
                        ),
                        self.custom,
                    );
                    return;
                };
                Some(value)
            } else {
                None
            };
            if settings.save().is_err() {
                Self::set_text(
                    self.settings_status,
                    lang.text(
                        "Couldn’t save settings. Try again.",
                        "Ayarlar kaydedilemedi. Tekrar dene.",
                    ),
                );
                return;
            }
            self.settings.set(settings);
            if let Some(value) = custom {
                self.paused_ms.set(None);
                self.selected.set(None);
                self.selected_duration.set(value);
            } else if let Some(index) = self.selected.get() {
                self.selected_duration.set(settings.presets[index]);
            }
            if self.deadline.get().is_none() && self.paused_ms.get().is_none() {
                self.preview(hwnd);
            }
            self.sync_controls(hwnd);
            self.display(hwnd, false);
        }
    }

    unsafe fn setting_error(&self, text: &str, fields: Fields) {
        unsafe {
            Self::set_text(self.settings_status, text);
            let invalid_hours = Self::field_number(fields.hours).is_none_or(|number| number > 99);
            SetFocus(if invalid_hours {
                fields.hours
            } else {
                fields.minutes
            });
        }
    }

    unsafe fn show_time(&self, seconds: u64) {
        unsafe {
            Self::set_text(
                self.clock,
                &format!(
                    "{:02}:{:02}:{:02}",
                    seconds / 3600,
                    seconds / 60 % 60,
                    seconds % 60
                ),
            );
            self.seconds_shown.set(seconds);
        }
    }

    unsafe fn message(&self, hwnd: HWND, status: Status) {
        unsafe {
            self.current_status.set(status);
            Self::set_text(self.status, status.label(self.language()));
            if !self.settings_open.get() {
                InvalidateRect(hwnd, &self.rect(45, 80, 464, 109), 0);
            }
        }
    }

    unsafe fn sync_controls(&self, hwnd: HWND) {
        unsafe {
            let running = self.deadline.get().is_some();
            let focused = GetFocus();
            for control in self.preset_buttons.into_iter().chain(self.steps).chain([
                self.custom.hours,
                self.custom.minutes,
                self.start,
                self.use_custom,
            ]) {
                EnableWindow(control, i32::from(!running));
            }
            EnableWindow(self.pause_button, i32::from(running));
            EnableWindow(
                self.stop,
                i32::from(running || self.paused_ms.get().is_some()),
            );
            Self::set_text(self.start, self.start_label(self.language()));
            if !self.settings_open.get() && GetForegroundWindow() == hwnd {
                if running && focused == self.start {
                    SetFocus(self.pause_button);
                } else if !running && (focused == self.pause_button || focused == self.stop) {
                    SetFocus(self.start);
                }
            }
        }
    }

    unsafe fn start(&self, hwnd: HWND) {
        unsafe {
            if self.deadline.get().is_some() {
                return;
            }
            if SetTimer(hwnd, TIMER, 250, None) == 0 {
                self.message(hwnd, Status::TimerError);
                return;
            }
            if SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) == 0 {
                KillTimer(hwnd, TIMER);
                self.message(hwnd, Status::SleepError);
                return;
            }
            let milliseconds = if let Some(ms) = self.paused_ms.take() {
                ms
            } else {
                let seconds = prefs::seconds(self.selected_duration.get());
                self.total_seconds.set(seconds);
                seconds * 1000
            };
            let seconds = milliseconds.div_ceil(1000);
            self.deadline.set(Some(GetTickCount64() + milliseconds));
            self.tray.add(hwnd, seconds, self.settings.get().language);
            self.sync_controls(hwnd);
            self.show_time(seconds);
            self.message(hwnd, Status::Running);
        }
    }

    unsafe fn release_running(&self, hwnd: HWND, restore: bool) -> bool {
        unsafe {
            if SetThreadExecutionState(ES_CONTINUOUS) == 0 {
                self.message(hwnd, Status::ReleaseError);
                return false;
            }
            self.deadline.set(None);
            KillTimer(hwnd, TIMER);
            self.tray.remove(hwnd);
            if restore && IsWindowVisible(hwnd) == 0 {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            true
        }
    }

    unsafe fn pause(&self, hwnd: HWND) {
        unsafe {
            let Some(deadline) = self.deadline.get() else {
                return;
            };
            let remaining = deadline.saturating_sub(GetTickCount64());
            if remaining == 0 {
                self.finish(hwnd, true);
            } else if self.release_running(hwnd, true) {
                self.paused_ms.set(Some(remaining));
                self.sync_controls(hwnd);
                self.show_time(remaining.div_ceil(1000));
                self.message(hwnd, Status::Paused);
            }
        }
    }

    unsafe fn finish(&self, hwnd: HWND, finished: bool) {
        unsafe {
            let exit_after = finished && IsWindowVisible(hwnd) == 0;
            if self.deadline.get().is_some() {
                if !self.release_running(hwnd, !exit_after) {
                    return;
                }
            } else if self.paused_ms.get().is_none() {
                return;
            }
            if exit_after {
                DestroyWindow(hwnd);
                return;
            }
            self.paused_ms.set(None);
            self.sync_controls(hwnd);
            if finished {
                self.show_time(0);
                self.message(hwnd, Status::Finished);
            } else {
                self.preview(hwnd);
                self.message(hwnd, Status::Stopped);
            }
        }
    }

    unsafe fn tick(&self, hwnd: HWND) {
        unsafe {
            let Some(deadline) = self.deadline.get() else {
                return;
            };
            let remaining = deadline.saturating_sub(GetTickCount64()).div_ceil(1000);
            if remaining == 0 {
                self.finish(hwnd, true);
            } else if remaining != self.seconds_shown.get() {
                self.show_time(remaining);
                self.tray
                    .update(hwnd, remaining, self.settings.get().language);
                if !self.settings_open.get() {
                    InvalidateRect(hwnd, &self.rect(404, 83, 100, 100), 0);
                }
            }
        }
    }

    unsafe fn hide_or_minimize(&self, hwnd: HWND) {
        unsafe {
            ShowWindow(
                hwnd,
                if self.tray.registered() {
                    SW_HIDE
                } else {
                    SW_MINIMIZE
                },
            );
        }
    }

    unsafe fn open_window(&self, hwnd: HWND) {
        unsafe {
            ShowWindow(
                hwnd,
                if IsIconic(hwnd) != 0 {
                    SW_RESTORE
                } else {
                    SW_SHOW
                },
            );
            SetForegroundWindow(hwnd);
        }
    }

    unsafe fn close_window(&self, hwnd: HWND) {
        unsafe {
            if self.deadline.get().is_some() {
                self.hide_or_minimize(hwnd);
            } else {
                DestroyWindow(hwnd);
            }
        }
    }

    unsafe fn tray_event(&self, hwnd: HWND, wp: WPARAM, lp: LPARAM) {
        unsafe {
            if self.deadline.get().is_none() {
                return;
            }
            let action = self.tray.event(
                hwnd,
                wp,
                lp,
                self.seconds_shown.get(),
                self.settings.get().language,
            );
            match action {
                Some(tray::Action::Open) => self.open_window(hwnd),
                Some(tray::Action::Hide) => self.hide_or_minimize(hwnd),
                Some(tray::Action::Pause) => self.pause(hwnd),
                Some(tray::Action::Stop) => self.finish(hwnd, false),
                Some(tray::Action::Exit) => {
                    DestroyWindow(hwnd);
                }
                None => {}
            }
        }
    }
}

impl App {
    unsafe fn paint(&self, hwnd: HWND) {
        unsafe {
            let mut paint = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            let (colors, brushes) = self.palette();
            FillRect(dc, &paint.rcPaint, brushes.bg);
            if !self.icon.is_null() {
                DrawIconEx(
                    dc,
                    self.px(18),
                    self.px(8),
                    self.icon,
                    self.px(27),
                    self.px(27),
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
            }
            draw_text(
                dc,
                self.fonts.body,
                colors.text,
                self.rect(50, 0, 280, 44),
                TITLE,
                DT_LEFT,
            );
            fill(dc, &self.rect(0, 44, WIDTH, 1), colors.border);
            if self.settings_open.get() {
                self.paint_settings(dc, colors);
            } else {
                self.paint_home(dc, colors);
            }
            EndPaint(hwnd, &paint);
        }
    }

    unsafe fn paint_home(&self, dc: HDC, colors: &Palette) {
        unsafe {
            let lang = self.language();
            if let Some(graphics) = Canvas::new(dc) {
                graphics.round(self.rect(28, 59, 500, 154), self.px(20), PANEL);
                graphics.round(
                    self.rect(52, 92, 7, 7),
                    self.px(4),
                    if self.deadline.get().is_some() {
                        ON_PANEL_ACCENT
                    } else {
                        rgb(145, 159, 204)
                    },
                );
                let dial = self.rect(409, 88, 90, 90);
                graphics.arc(dial, rgb(72, 87, 133), self.px(5), 360.0);
                if self.deadline.get().is_some() || self.paused_ms.get().is_some() {
                    let fraction =
                        self.seconds_shown.get() as f32 / self.total_seconds.get() as f32;
                    graphics.arc(
                        dial,
                        if self.deadline.get().is_some() {
                            ON_PANEL_ACCENT
                        } else {
                            rgb(158, 148, 230)
                        },
                        self.px(5),
                        360.0 * fraction,
                    );
                }
                graphics.lines(
                    &[
                        self.point(454, 116),
                        self.point(454, 134),
                        self.point(465, 141),
                    ],
                    ON_PANEL,
                    self.px(2),
                );
            }
            for (x, unit) in [
                (52, lang.text("Hours", "Saat")),
                (119, lang.text("Minutes", "Dakika")),
                (186, lang.text("Seconds", "Saniye")),
            ] {
                draw_text(
                    dc,
                    self.fonts.body,
                    ON_PANEL,
                    self.rect(x, 171, 57, 21),
                    unit,
                    DT_CENTER,
                );
            }
            draw_text(
                dc,
                self.fonts.medium,
                colors.text,
                self.rect(28, 233, 500, 25),
                lang.text("Presets", "Hazır süreler"),
                DT_LEFT,
            );
            fill(dc, &self.rect(28, 385, 500, 1), colors.border);
        }
    }

    unsafe fn paint_settings(&self, dc: HDC, colors: &Palette) {
        unsafe {
            let lang = self.language();
            draw_text(
                dc,
                self.fonts.title,
                colors.text,
                self.rect(28, 58, 500, 38),
                lang.text("Settings", "Ayarlar"),
                DT_LEFT,
            );
            for (x, y, label) in [
                (28, 103, lang.text("Theme", "Tema")),
                (329, 103, lang.text("Language", "Dil")),
                (28, 197, lang.text("Presets", "Hazır süreler")),
                (28, 392, lang.text("Custom duration", "Özel süre")),
            ] {
                draw_text(
                    dc,
                    self.fonts.medium,
                    colors.text,
                    self.rect(x, y, 195, 25),
                    label,
                    DT_LEFT,
                );
            }
            if let Some(graphics) = Canvas::new(dc) {
                let focus = GetFocus();
                for (i, fields) in self.preset_fields.into_iter().enumerate() {
                    let x = 28 + (i % 3) as i32 * 170;
                    let y = 232 + (i / 3) as i32 * 73;
                    let active = focus == fields.hours || focus == fields.minutes;
                    self.field_card(&graphics, x, y, 160, 63, active, colors);
                    fill(dc, &self.rect(x + 76, y + 12, 1, 39), colors.border);
                }
                for (x, field) in [(28, self.custom.hours), (284, self.custom.minutes)] {
                    self.field_card(&graphics, x, 422, 244, 68, focus == field, colors);
                }
            }
            fill(dc, &self.rect(28, 532, 500, 1), colors.border);
        }
    }

    fn field_card(
        &self,
        graphics: &Canvas,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        active: bool,
        colors: &Palette,
    ) {
        graphics.round(
            self.rect(x, y, w, h),
            self.px(12),
            if active { colors.accent } else { colors.border },
        );
        let edge = if active { 2 } else { 1 };
        graphics.round(
            self.rect(x + edge, y + edge, w - 2 * edge, h - 2 * edge),
            self.px(11),
            colors.surface,
        );
    }

    unsafe fn draw_button(&self, item: &DRAWITEMSTRUCT) {
        unsafe {
            let (colors, _) = self.palette();
            let lang = self.language();
            let dc = item.hDC;
            let id = item.CtlID as usize;
            let r = item.rcItem;
            let focused = item.itemState & (ODS_FOCUS | ODS_NOFOCUSRECT) == ODS_FOCUS;
            let enabled = item.itemState & ODS_DISABLED == 0;
            let pressed = enabled && item.itemState & ODS_SELECTED != 0;
            let hover = enabled && GetWindowLongPtrW(item.hwndItem, GWLP_USERDATA) != 0;
            let preset = self
                .settings
                .get()
                .presets
                .get(id.wrapping_sub(PRESET))
                .copied();
            let theme = Theme::OPTIONS.get(id.wrapping_sub(THEME_CHOICE)).copied();
            let language = Language::OPTIONS
                .get(id.wrapping_sub(LANGUAGE_CHOICE))
                .copied();
            let step = (STEP..STEP + self.steps.len()).contains(&id);
            let chrome = (GEAR..=CLOSE).contains(&id);
            let selected = preset.is_some() && self.selected.get() == Some(id.wrapping_sub(PRESET))
                || theme.is_some_and(|value| value == self.draft_theme.get())
                || language.is_some_and(|value| value == self.draft_language.get());
            let primary = enabled && matches!(id, START | SAVE);
            let (background, border, foreground) = if chrome {
                let background = if hover || pressed {
                    if id == CLOSE {
                        colors.danger
                    } else {
                        colors.accent_bg
                    }
                } else {
                    colors.bg
                };
                let foreground = if id == CLOSE && (hover || pressed) && self.dark.get() {
                    colors.bg
                } else if id == CLOSE && (hover || pressed) {
                    WHITE
                } else {
                    colors.text
                };
                (background, background, foreground)
            } else if !enabled {
                (colors.subdued, colors.border, colors.disabled)
            } else if primary {
                let background = if hover || pressed {
                    colors.accent_hover
                } else {
                    colors.accent
                };
                (background, background, colors.on_accent)
            } else if selected || pressed {
                (colors.accent_bg, colors.accent, colors.accent)
            } else if hover || step {
                (
                    if hover {
                        colors.accent_bg
                    } else {
                        colors.subdued
                    },
                    colors.border,
                    if hover { colors.accent } else { colors.text },
                )
            } else {
                (colors.surface, colors.border, colors.text)
            };
            fill(dc, &r, if step { colors.surface } else { colors.bg });

            let cx = (r.left + r.right) / 2;
            let cy = (r.top + r.bottom) / 2;
            if let Some(graphics) = Canvas::new(dc) {
                let radius = self.px(if chrome || step { 8 } else { 11 });
                graphics.round(
                    r,
                    radius,
                    if focused && !primary {
                        colors.accent
                    } else {
                        border
                    },
                );
                let mut inside = r;
                let inset = self.px(if focused && !primary { 2 } else { 1 });
                InflateRect(&mut inside, -inset, -inset);
                graphics.round(inside, radius - inset, background);
                let center_point = |a, b| Point {
                    X: cx + self.px(a),
                    Y: cy + self.px(b),
                };
                if preset.is_some() || theme.is_some() || language.is_some() {
                    let x = r.right - self.px(if preset.is_some() { 23 } else { 14 });
                    let d = self.px(if preset.is_some() { 7 } else { 6 });
                    let mark = RECT {
                        left: x - d,
                        top: cy - d,
                        right: x + d,
                        bottom: cy + d,
                    };
                    graphics.round(
                        mark,
                        d,
                        if selected && enabled {
                            colors.accent
                        } else {
                            colors.border
                        },
                    );
                    if selected && enabled {
                        let points = [(-3, 0), (-1, 2), (3, -2)].map(|(a, b)| Point {
                            X: x + self.px(a),
                            Y: cy + self.px(b),
                        });
                        graphics.lines(&points, colors.on_accent, self.px(1));
                    } else {
                        let mut inner = mark;
                        InflateRect(&mut inner, -self.px(1), -self.px(1));
                        graphics.round(inner, self.px(6), background);
                    }
                } else if step {
                    graphics.lines(
                        &[center_point(-5, 0), center_point(5, 0)],
                        foreground,
                        self.px(2),
                    );
                    if !(id - STEP).is_multiple_of(2) {
                        graphics.lines(
                            &[center_point(0, -5), center_point(0, 5)],
                            foreground,
                            self.px(2),
                        );
                    }
                } else if chrome {
                    self.draw_chrome(&graphics, id, cx, cy, foreground);
                } else if matches!(id, START | PAUSE | STOP) {
                    let icon = |x, y| center_point(x - 36, y);
                    if id == START {
                        graphics.lines(
                            &[icon(0, -6), icon(0, 6), icon(9, 0), icon(0, -6)],
                            foreground,
                            self.px(2),
                        );
                    } else if id == PAUSE {
                        graphics.lines(&[icon(2, -5), icon(2, 5)], foreground, self.px(2));
                        graphics.lines(&[icon(8, -5), icon(8, 5)], foreground, self.px(2));
                    } else {
                        graphics.lines(
                            &[
                                icon(0, -5),
                                icon(9, -5),
                                icon(9, 5),
                                icon(0, 5),
                                icon(0, -5),
                            ],
                            foreground,
                            self.px(2),
                        );
                    }
                }
            }

            if let Some((hours, minutes)) = preset {
                let n = if hours == 0 { minutes } else { hours };
                let hour = if hours == 1 {
                    lang.text("hour", "saat")
                } else {
                    lang.text("hours", "saat")
                };
                let label = match (hours, minutes) {
                    (0, 1) => lang.text("minute", "dakika").to_owned(),
                    (0, _) => lang.text("minutes", "dakika").to_owned(),
                    (_, 0) => hour.to_owned(),
                    (h, m) if h >= 10 || lang == Language::English => {
                        format!("{hour} {m} {}", lang.text("min", "dk"))
                    }
                    (_, m) => format!("{hour} {m} dakika"),
                };
                let shift = if n < 10 { 33 } else { 46 };
                draw_text(
                    dc,
                    self.fonts.number,
                    foreground,
                    self.rect(13, 0, shift - 13, 46),
                    &n.to_string(),
                    DT_LEFT,
                );
                let caption_color = if enabled && !selected {
                    colors.muted
                } else {
                    foreground
                };
                draw_text(
                    dc,
                    self.fonts.body,
                    caption_color,
                    self.rect(shift, 1, 129 - shift, 46),
                    &label,
                    DT_LEFT,
                );
            } else if let Some(label) = theme
                .map(|theme| theme.label(lang))
                .or_else(|| language.map(Language::label))
            {
                draw_text(
                    dc,
                    self.fonts.body,
                    foreground,
                    self.rect(12, 0, 64, 42),
                    label,
                    DT_LEFT,
                );
            } else if !step && !chrome {
                let (text, shift) = match id {
                    START => (self.start_label(lang), self.px(9)),
                    PAUSE => (lang.text("Pause", "Duraklat"), self.px(9)),
                    STOP => (lang.text("Stop", "Durdur"), self.px(9)),
                    SAVE => (lang.text("Save settings", "Ayarları kaydet"), 0),
                    _ => (lang.text("Use custom duration", "Özel süreyi seç"), 0),
                };
                draw_text(
                    dc,
                    self.fonts.medium,
                    foreground,
                    RECT {
                        left: r.left + shift,
                        right: r.right + shift,
                        ..r
                    },
                    text,
                    DT_CENTER,
                );
            }
            if focused && primary {
                let mut rect = r;
                InflateRect(&mut rect, -self.px(6), -self.px(6));
                DrawFocusRect(dc, &rect);
            }
        }
    }

    fn draw_chrome(&self, graphics: &Canvas, id: usize, cx: i32, cy: i32, color: u32) {
        let p = |x, y| Point {
            X: cx + self.px(x),
            Y: cy + self.px(y),
        };
        let stroke = self.px(2);
        match id {
            CLOSE => {
                graphics.lines(&[p(-5, -5), p(5, 5)], color, stroke);
                graphics.lines(&[p(5, -5), p(-5, 5)], color, stroke);
            }
            MINIMIZE => graphics.lines(&[p(-6, 2), p(6, 2)], color, stroke),
            GEAR if self.settings_open.get() => {
                graphics.lines(&[p(5, 0), p(-6, 0), p(-1, -5)], color, stroke);
                graphics.lines(&[p(-6, 0), p(-1, 5)], color, stroke);
            }
            GEAR => {
                let gear: [Point; 33] = std::array::from_fn(|i| {
                    let angle = (i as f32) * std::f32::consts::TAU / 32.0;
                    let radius = self.px(if matches!(i % 4, 0 | 1) { 8 } else { 6 }) as f32;
                    Point {
                        X: cx + (angle.cos() * radius).round() as i32,
                        Y: cy + (angle.sin() * radius).round() as i32,
                    }
                });
                graphics.lines(&gear, color, self.px(1));
                let d = self.px(3);
                graphics.arc(
                    RECT {
                        left: cx - d,
                        top: cy - d,
                        right: cx + d,
                        bottom: cy + d,
                    },
                    color,
                    self.px(1),
                    360.0,
                );
            }
            _ => {}
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            for object in [
                self.dark_brushes.bg,
                self.dark_brushes.surface,
                self.light_brushes.bg,
                self.light_brushes.surface,
                self.panel,
                self.fonts.body,
                self.fonts.medium,
                self.fonts.title,
                self.fonts.clock,
                self.fonts.number,
                self.fonts.small,
            ] {
                DeleteObject(object);
            }
        }
    }
}

unsafe fn fill(dc: HDC, rect: &RECT, color: u32) {
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(dc, rect, brush);
        DeleteObject(brush);
    }
}

unsafe fn round_window(hwnd: HWND, width: i32, height: i32, dpi: i32) {
    unsafe {
        let diameter = 2 * scale_px(WINDOW_CORNER_RADIUS, dpi);
        let region = CreateRoundRectRgn(0, 0, width, height, diameter, diameter);
        if !region.is_null() && SetWindowRgn(hwnd, region, IsWindowVisible(hwnd)) == 0 {
            DeleteObject(region);
        }
    }
}

unsafe fn draw_text(dc: HDC, font: HFONT, color: u32, mut rect: RECT, text: &str, align: u32) {
    unsafe {
        let old_font = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color);
        let mut text = wide(text);
        DrawTextW(
            dc,
            text.as_mut_ptr(),
            -1,
            &mut rect,
            align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(dc, old_font);
    }
}

struct Canvas(*mut GpGraphics);

impl Canvas {
    fn new(dc: HDC) -> Option<Self> {
        unsafe {
            let mut graphics = null_mut();
            if GdipCreateFromHDC(dc, &mut graphics) != 0 {
                return None;
            }
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias8x8);
            Some(Self(graphics))
        }
    }

    fn round(&self, rect: RECT, radius: i32, color: u32) {
        unsafe {
            let mut path = null_mut();
            if GdipCreatePath(FillModeAlternate, &mut path) != 0 {
                return;
            }
            let d = 2 * radius;
            for (x, y, angle) in [
                (rect.left, rect.top, 180.0),
                (rect.right - d, rect.top, 270.0),
                (rect.right - d, rect.bottom - d, 0.0),
                (rect.left, rect.bottom - d, 90.0),
            ] {
                GdipAddPathArcI(path, x, y, d, d, angle, 90.0);
            }
            GdipClosePathFigure(path);
            let mut brush = null_mut();
            if GdipCreateSolidFill(argb(color), &mut brush) == 0 {
                GdipFillPath(self.0, brush.cast(), path);
                GdipDeleteBrush(brush.cast());
            }
            GdipDeletePath(path);
        }
    }

    fn with_pen(&self, color: u32, width: i32, draw: impl FnOnce(*mut GpPen)) {
        unsafe {
            let mut pen = null_mut();
            if GdipCreatePen1(argb(color), width as f32, UnitPixel, &mut pen) == 0 {
                GdipSetPenStartCap(pen, LineCapRound);
                GdipSetPenEndCap(pen, LineCapRound);
                draw(pen);
                GdipDeletePen(pen);
            }
        }
    }

    fn lines(&self, points: &[Point], color: u32, width: i32) {
        self.with_pen(color, width, |pen| unsafe {
            GdipDrawLinesI(self.0, pen, points.as_ptr(), points.len() as i32);
        });
    }

    fn arc(&self, rect: RECT, color: u32, width: i32, sweep: f32) {
        self.with_pen(color, width, |pen| unsafe {
            GdipDrawArcI(
                self.0,
                pen,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                -90.0,
                sweep,
            );
        });
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteGraphics(self.0);
        }
    }
}

fn argb(color: u32) -> u32 {
    0xff00_0000 | ((color & 255) << 16) | (color & 0xff00) | ((color >> 16) & 255)
}

unsafe extern "system" fn button_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEMOVE if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 0 => {
                let mut tracking = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tracking) != 0 {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 1);
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            WM_MOUSELEAVE | WM_ENABLE => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                InvalidateRect(hwnd, null(), 0);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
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
            WM_PAINT => app.paint(hwnd),
            WM_ERASEBKGND => return 1,
            WM_NCHITTEST => {
                let mut pt = POINT {
                    x: lp as i16 as i32,
                    y: (lp >> 16) as i16 as i32,
                };
                ScreenToClient(hwnd, &mut pt);
                if pt.y >= 0 && pt.y < app.px(44) && pt.x >= 0 && pt.x < app.px(420) {
                    return HTCAPTION as LRESULT;
                }
                return HTCLIENT as LRESULT;
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let child = lp as HWND;
                let dc = wp as HDC;
                let (colors, brushes) = app.palette();
                let (brush, bg, fg) = if child == app.clock {
                    (app.panel, PANEL, WHITE)
                } else if child == app.status {
                    (
                        app.panel,
                        PANEL,
                        if app.deadline.get().is_some() {
                            ON_PANEL_ACCENT
                        } else {
                            ON_PANEL
                        },
                    )
                } else if child == app.settings_status {
                    (brushes.bg, colors.bg, colors.danger)
                } else if child == app.custom.hours
                    || child == app.custom.minutes
                    || msg == WM_CTLCOLOREDIT
                {
                    let foreground = if child == app.custom.hours || child == app.custom.minutes {
                        if app.deadline.get().is_some() {
                            colors.disabled
                        } else {
                            colors.text
                        }
                    } else {
                        colors.text
                    };
                    (brushes.surface, colors.surface, foreground)
                } else if GetWindowLongPtrW(child, GWLP_USERDATA) == 1 {
                    (brushes.surface, colors.surface, colors.muted)
                } else {
                    (brushes.bg, colors.bg, colors.text)
                };
                SetTextColor(dc, fg);
                SetBkColor(dc, bg);
                return brush as LRESULT;
            }
            WM_DRAWITEM => {
                app.draw_button(&*(lp as *const DRAWITEMSTRUCT));
                return 1;
            }
            WM_COMMAND => {
                let id = wp & 0xffff;
                let event = (wp >> 16) as u32;
                if event == BN_CLICKED {
                    match id {
                        GEAR => app.toggle_settings(hwnd),
                        MINIMIZE => app.hide_or_minimize(hwnd),
                        CLOSE => app.close_window(hwnd),
                        START if !app.settings_open.get() => app.start(hwnd),
                        PAUSE if !app.settings_open.get() => app.pause(hwnd),
                        STOP if !app.settings_open.get() => app.finish(hwnd, false),
                        SAVE | USE_CUSTOM => app.save(hwnd, id == USE_CUSTOM),
                        _ if (PRESET..PRESET + app.preset_buttons.len()).contains(&id)
                            && !app.settings_open.get() =>
                        {
                            app.choose_preset(hwnd, id - PRESET)
                        }
                        _ if (STEP..STEP + app.steps.len()).contains(&id)
                            && app.settings_open.get() =>
                        {
                            app.adjust_custom(id - STEP)
                        }
                        _ if (THEME_CHOICE..THEME_CHOICE + app.theme_buttons.len())
                            .contains(&id)
                            && app.settings_open.get() =>
                        {
                            app.draft_theme.set(Theme::OPTIONS[id - THEME_CHOICE]);
                            app.refresh_theme(hwnd);
                            for button in app.theme_buttons {
                                InvalidateRect(button, null(), 0);
                            }
                        }
                        _ if (LANGUAGE_CHOICE..LANGUAGE_CHOICE + app.language_buttons.len())
                            .contains(&id)
                            && app.settings_open.get() =>
                        {
                            app.draft_language
                                .set(Language::OPTIONS[id - LANGUAGE_CHOICE]);
                            App::set_text(app.settings_status, "");
                            app.refresh_language(hwnd);
                        }
                        _ => {}
                    }
                } else if app.settings_open.get() {
                    match event {
                        EN_SETFOCUS | EN_KILLFOCUS => {
                            InvalidateRect(hwnd, &app.rect(28, 229, 500, 263), 0);
                        }
                        EN_CHANGE => App::set_text(app.settings_status, ""),
                        _ => {}
                    }
                }
            }
            WM_TIMER if wp == TIMER => app.tick(hwnd),
            WM_CLOSE => app.close_window(hwnd),
            tray::CALLBACK => app.tray_event(hwnd, wp, lp),
            _ if msg == app.tray.taskbar_created && app.deadline.get().is_some() => {
                app.tray
                    .add(hwnd, app.seconds_shown.get(), app.settings.get().language);
                if !app.tray.registered() && IsWindowVisible(hwnd) == 0 {
                    ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
                }
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_ACTIVATE => {
                app.refresh_theme(hwnd);
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_DESTROY => {
                app.tray.remove(hwnd);
                if app.deadline.get().is_some() {
                    KillTimer(hwnd, TIMER);
                    SetThreadExecutionState(ES_CONTINUOUS);
                }
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}

fn main() {
    unsafe {
        let mut token = 0;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..zeroed()
        };
        let result = if GdiplusStartup(&mut token, &input, null_mut()) == 0 {
            let result = run();
            GdiplusShutdown(token);
            result
        } else {
            Err(())
        };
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
        SetProcessDPIAware();
        let dc = GetDC(null_mut());
        let mut dpi = if dc.is_null() {
            96
        } else {
            GetDeviceCaps(dc, LOGPIXELSX as i32).max(96)
        };
        ReleaseDC(null_mut(), dc);
        let mut work_area = RECT::default();
        let has_work_area =
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work_area as *mut RECT).cast(), 0) != 0;
        if has_work_area {
            let available_width = work_area.right - work_area.left - 12;
            let available_height = work_area.bottom - work_area.top - 12;
            dpi = dpi
                .min(available_width * 96 / WIDTH)
                .min(available_height * 96 / SETTINGS_HEIGHT)
                .max(48);
        }

        let instance = GetModuleHandleW(null());
        let icon = LoadIconW(instance, 101 as PCWSTR);
        let class_name = w!("WakeTimerWindow");
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class_name,
            ..zeroed()
        };
        if RegisterClassW(&class) == 0 {
            return Err(());
        }

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let width = scale_px(WIDTH, dpi);
        let height = scale_px(HOME_HEIGHT, dpi);
        let (x, y) = if has_work_area {
            (
                work_area.left + (work_area.right - work_area.left - width) / 2,
                work_area.top + (work_area.bottom - work_area.top - height) / 2,
            )
        } else {
            (CW_USEDEFAULT, CW_USEDEFAULT)
        };
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class_name,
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

        let settings = Settings::load();
        let mut app = Box::new(App {
            scale: dpi,
            icon,
            fonts: Fonts {
                body: font(dpi, 14, FW_NORMAL, "Segoe UI"),
                medium: font(dpi, 17, FW_SEMIBOLD, "Segoe UI"),
                title: font(dpi, 27, FW_BOLD, "Segoe UI"),
                clock: font(dpi, 56, FW_NORMAL, "Bahnschrift"),
                number: font(dpi, 23, FW_SEMIBOLD, "Segoe UI"),
                small: font(dpi, 13, FW_NORMAL, "Segoe UI"),
            },
            dark_brushes: Brushes::new(&DARK),
            light_brushes: Brushes::new(&LIGHT),
            panel: CreateSolidBrush(PANEL),
            clock: null_mut(),
            status: null_mut(),
            settings_status: null_mut(),
            start: null_mut(),
            pause_button: null_mut(),
            stop: null_mut(),
            gear: null_mut(),
            use_custom: null_mut(),
            preset_buttons: [null_mut(); DEFAULT_PRESETS.len()],
            theme_buttons: [null_mut(); Theme::OPTIONS.len()],
            language_buttons: [null_mut(); Language::OPTIONS.len()],
            units: Vec::new(),
            preset_fields: [Fields::EMPTY; DEFAULT_PRESETS.len()],
            custom: Fields::EMPTY,
            steps: [null_mut(); 4],
            home_controls: Vec::new(),
            settings_controls: Vec::new(),
            settings: Cell::new(settings),
            settings_open: Cell::new(false),
            draft_theme: Cell::new(settings.theme),
            draft_language: Cell::new(settings.language),
            dark: Cell::new(settings.theme.is_dark()),
            deadline: Cell::new(None),
            paused_ms: Cell::new(None),
            current_status: Cell::new(Status::Ready),
            tray: tray::Tray::new(instance),
            total_seconds: Cell::new(0),
            selected: Cell::new(Some(0)),
            selected_duration: Cell::new(settings.presets[0]),
            seconds_shown: Cell::new(0),
        });
        app.build_controls(hwnd);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, &*app as *const App as isize);
        SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        );
        round_window(hwnd, width, height, dpi);
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetFocus(app.start);
        SendMessageW(
            hwnd,
            WM_CHANGEUISTATE,
            (UIS_SET | (UISF_HIDEFOCUS << 16)) as usize,
            0,
        );
        let mut msg = zeroed();
        loop {
            let result = GetMessageW(&mut msg, null_mut(), 0, 0);
            if result <= 0 {
                if result < 0 {
                    DestroyWindow(hwnd);
                }
                return if result < 0 { Err(()) } else { Ok(()) };
            }
            if msg.message == WM_KEYDOWN && msg.wParam == 0x1b && app.settings_open.get() {
                app.display(hwnd, false);
            } else if IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
