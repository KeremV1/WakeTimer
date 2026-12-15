use crate::{
    canvas::{TrayVisual, create_tray_icon},
    prefs::{Language, WakeMode},
};
use std::{cell::Cell, mem::zeroed, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};
use windows_sys::core::w;

pub const CALLBACK: u32 = WM_APP + 5;
pub const ICON_ID: u32 = 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
const NIIF_INFO_FLAG: u32 = 0x0000_0001;
const NIIF_NOSOUND_FLAG: u32 = 0x0000_0010;

pub enum TrayEvent {
    ToggleFlyout(POINT),
    OpenMain,
}

pub struct Tray {
    pub taskbar_created: u32,
    icon_idle: Cell<HICON>,
    icon_running: Cell<HICON>,
    icon_paused: Cell<HICON>,
    current_visual: Cell<TrayVisual>,
    registered: Cell<bool>,
}

impl Tray {
    pub unsafe fn new() -> Self {
        unsafe {
            let tray = Self {
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
                icon_idle: Cell::new(null_mut()),
                icon_running: Cell::new(null_mut()),
                icon_paused: Cell::new(null_mut()),
                current_visual: Cell::new(TrayVisual::Idle),
                registered: Cell::new(false),
            };
            tray.rebuild_icons();
            tray
        }
    }

    pub unsafe fn rebuild_icons(&self) {
        unsafe {
            let size = GetSystemMetrics(SM_CXSMICON).max(16);
            for slot in [&self.icon_idle, &self.icon_running, &self.icon_paused] {
                let old = slot.replace(null_mut());
                if !old.is_null() {
                    DestroyIcon(old);
                }
            }
            self.icon_idle
                .set(create_tray_icon(size, TrayVisual::Idle));
            self.icon_running
                .set(create_tray_icon(size, TrayVisual::Running));
            self.icon_paused
                .set(create_tray_icon(size, TrayVisual::Paused));
        }
    }

    fn icon_for(&self, visual: TrayVisual) -> HICON {
        match visual {
            TrayVisual::Idle => self.icon_idle.get(),
            TrayVisual::Running => self.icon_running.get(),
            TrayVisual::Paused => self.icon_paused.get(),
        }
    }

    pub fn registered(&self) -> bool {
        self.registered.get()
    }

    pub unsafe fn ensure_added(
        &self,
        hwnd: HWND,
        visual: TrayVisual,
        seconds: u64,
        indefinite: bool,
        mode: WakeMode,
        lang: Language,
    ) {
        unsafe {
            if self.registered.get() {
                self.update(hwnd, visual, seconds, indefinite, mode, lang);
                return;
            }
            let mut data = Self::data(hwnd);
            data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
            data.uCallbackMessage = CALLBACK;
            data.hIcon = self.icon_for(visual);
            self.current_visual.set(visual);
            Self::write_tooltip(&mut data, visual, seconds, indefinite, mode, lang);
            if Shell_NotifyIconW(NIM_ADD, &data) != 0 {
                data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let ok = Shell_NotifyIconW(NIM_SETVERSION, &data) != 0;
                self.registered.set(ok);
                if !ok {
                    Shell_NotifyIconW(NIM_DELETE, &data);
                }
            } else {
                self.registered.set(false);
            }
        }
    }

    pub unsafe fn update(
        &self,
        hwnd: HWND,
        visual: TrayVisual,
        seconds: u64,
        indefinite: bool,
        mode: WakeMode,
        lang: Language,
    ) {
        unsafe {
            if !self.registered.get() {
                return;
            }
            let mut data = Self::data(hwnd);
            let mut flags = NIF_TIP | NIF_SHOWTIP;
            if self.current_visual.get() != visual {
                self.current_visual.set(visual);
                data.hIcon = self.icon_for(visual);
                flags |= NIF_ICON;
            }
            data.uFlags = flags;
            Self::write_tooltip(&mut data, visual, seconds, indefinite, mode, lang);
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    pub unsafe fn notify_finished(&self, hwnd: HWND, lang: Language, silent: bool) {
        unsafe {
            if !self.registered.get() {
                return;
            }
            let mut data = Self::data(hwnd);
            data.uFlags = NIF_INFO | NIF_SHOWTIP;
            data.dwInfoFlags = NIIF_INFO_FLAG | if silent { NIIF_NOSOUND_FLAG } else { 0 };
            let title = lang.text("WakeTimer · Time's up", "WakeTimer · Süre tamamlandı");
            let body = lang.text(
                "Keep-awake timer ended. Automatic sleep is allowed again.",
                "Uyanık tutma süresi doldu. Otomatik uyku tekrar serbest.",
            );
            for (dst, src) in data.szInfoTitle.iter_mut().take(63).zip(title.encode_utf16()) {
                *dst = src;
            }
            for (dst, src) in data.szInfo.iter_mut().take(255).zip(body.encode_utf16()) {
                *dst = src;
            }
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    pub unsafe fn remove(&self, hwnd: HWND) {
        unsafe {
            if self.registered.replace(false) {
                Shell_NotifyIconW(NIM_DELETE, &Self::data(hwnd));
            }
        }
    }

    pub unsafe fn handle_event(&self, coords: WPARAM, message: LPARAM) -> Option<TrayEvent> {
        unsafe {
            if (message as usize >> 16) & 0xffff != ICON_ID as usize {
                return None;
            }
            let msg = (message & 0xffff) as u32;
            let cursor_from_wparam = || {
                let mut pt = POINT {
                    x: coords as i16 as i32,
                    y: (coords >> 16) as i16 as i32,
                };
                if (pt.x == 0 && pt.y == 0) || (pt.x == -1 && pt.y == -1) {
                    GetCursorPos(&mut pt);
                }
                pt
            };
            match msg {
                WM_LBUTTONDBLCLK => Some(TrayEvent::OpenMain),
                NIN_SELECT | NIN_KEYSELECT | WM_CONTEXTMENU => {
                    Some(TrayEvent::ToggleFlyout(cursor_from_wparam()))
                }
                _ => None,
            }
        }
    }

    fn data(hwnd: HWND) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: ICON_ID,
            ..unsafe { zeroed() }
        }
    }

    fn write_tooltip(
        data: &mut NOTIFYICONDATAW,
        visual: TrayVisual,
        seconds: u64,
        indefinite: bool,
        mode: WakeMode,
        lang: Language,
    ) {
        let clock = format!(
            "{:02}:{:02}:{:02}",
            seconds / 3600,
            (seconds / 60) % 60,
            seconds % 60
        );
        let text = match visual {
            TrayVisual::Running if indefinite => format!(
                "WakeTimer · {} ({clock}) · {}",
                lang.text("Active ∞", "Süresiz Aktif"),
                mode.short_label(lang)
            ),
            TrayVisual::Running => format!(
                "WakeTimer · {} ({clock}) · {}",
                lang.text("Active", "Aktif"),
                mode.short_label(lang)
            ),
            TrayVisual::Paused => format!(
                "WakeTimer · {} ({clock})",
                lang.text("Paused", "Duraklatıldı")
            ),
            TrayVisual::Idle => format!(
                "WakeTimer · {}",
                lang.text("Ready", "Hazır")
            ),
        };
        data.szTip.fill(0);
        for (dst, src) in data.szTip.iter_mut().take(127).zip(text.encode_utf16()) {
            *dst = src;
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            for slot in [&self.icon_idle, &self.icon_running, &self.icon_paused] {
                let icon = slot.replace(null_mut());
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
            }
        }
    }
}
