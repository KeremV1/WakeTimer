use crate::prefs::Language;
use std::{cell::Cell, mem::zeroed, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};
use windows_sys::core::{PCWSTR, w};

pub const CALLBACK: u32 = WM_APP + 5;
pub const ICON_ID: u32 = 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
const LABEL: usize = 1;
const WINDOW: usize = 2;
const PAUSE: usize = 3;
const STOP: usize = 4;
const EXIT: usize = 5;

pub enum Action {
    Open,
    Hide,
    Pause,
    Stop,
    Exit,
}

pub struct Tray {
    pub taskbar_created: u32,
    icon: HICON,
    registered: Cell<bool>,
    menu: Cell<HMENU>,
}

impl Tray {
    pub unsafe fn new(instance: HINSTANCE) -> Self {
        unsafe {
            let icon = LoadImageW(
                instance,
                101 as PCWSTR,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_SHARED,
            );
            Self {
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
                icon,
                registered: Cell::new(false),
                menu: Cell::new(null_mut()),
            }
        }
    }

    pub fn registered(&self) -> bool {
        self.registered.get()
    }

    pub unsafe fn add(&self, hwnd: HWND, remaining: u64, lang: Language) {
        unsafe {
            let mut data = Self::data(hwnd);
            data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
            data.uCallbackMessage = CALLBACK;
            data.hIcon = self.icon;
            Self::tooltip(&mut data, remaining, lang);
            if Shell_NotifyIconW(NIM_ADD, &data) != 0 {
                data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let version_set = Shell_NotifyIconW(NIM_SETVERSION, &data) != 0;
                self.registered.set(version_set);
                if !version_set {
                    Shell_NotifyIconW(NIM_DELETE, &data);
                }
            } else {
                self.registered.set(false);
            }
        }
    }

    pub unsafe fn update(&self, hwnd: HWND, remaining: u64, lang: Language) {
        unsafe {
            if self.registered.get() {
                let mut data = Self::data(hwnd);
                data.uFlags = NIF_TIP | NIF_SHOWTIP;
                Self::tooltip(&mut data, remaining, lang);
                Shell_NotifyIconW(NIM_MODIFY, &data);
            }
            let menu = self.menu.get();
            if !menu.is_null() {
                let text = crate::wide(&Self::remaining(remaining, lang));
                ModifyMenuW(
                    menu,
                    LABEL as u32,
                    MF_BYCOMMAND | MF_STRING | MF_GRAYED,
                    LABEL,
                    text.as_ptr(),
                );
            }
        }
    }

    pub unsafe fn remove(&self, hwnd: HWND) {
        unsafe {
            if !self.menu.get().is_null() {
                EndMenu();
            }
            if self.registered.replace(false) {
                Shell_NotifyIconW(NIM_DELETE, &Self::data(hwnd));
            }
        }
    }

    pub unsafe fn event(
        &self,
        hwnd: HWND,
        coords: WPARAM,
        message: LPARAM,
        remaining: u64,
        lang: Language,
    ) -> Option<Action> {
        unsafe {
            if (message as usize >> 16) & 0xffff != ICON_ID as usize {
                return None;
            }
            match (message & 0xffff) as u32 {
                NIN_SELECT | NIN_KEYSELECT => Some(Action::Open),
                WM_CONTEXTMENU => {
                    let mut cursor = POINT {
                        x: coords as i16 as i32,
                        y: (coords >> 16) as i16 as i32,
                    };
                    if cursor.x == -1 && cursor.y == -1 {
                        GetCursorPos(&mut cursor);
                    }
                    self.popup(hwnd, cursor, remaining, lang)
                }
                _ => None,
            }
        }
    }

    unsafe fn popup(
        &self,
        hwnd: HWND,
        pos: POINT,
        remaining: u64,
        lang: Language,
    ) -> Option<Action> {
        unsafe {
            if !self.menu.get().is_null() {
                return None;
            }
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return None;
            }
            let visible = IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0;
            let window_label = if visible {
                lang.text("Hide window", "Pencereyi gizle")
            } else {
                lang.text("Open window", "Pencereyi aç")
            };
            let add = |flags, id, text: &str| {
                AppendMenuW(menu, flags | MF_STRING, id, crate::wide(text).as_ptr());
            };
            add(MF_GRAYED, LABEL, &Self::remaining(remaining, lang));
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            add(0, WINDOW, window_label);
            add(0, PAUSE, lang.text("Pause", "Duraklat"));
            add(0, STOP, lang.text("Stop", "Durdur"));
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            add(0, EXIT, lang.text("Exit", "Çıkış"));
            self.menu.set(menu);
            SetForegroundWindow(hwnd);
            let picked = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                pos.x,
                pos.y,
                0,
                hwnd,
                std::ptr::null(),
            ) as usize;
            self.menu.set(null_mut());
            DestroyMenu(menu);
            PostMessageW(hwnd, WM_NULL, 0, 0);
            match picked {
                WINDOW if visible => Some(Action::Hide),
                WINDOW => Some(Action::Open),
                PAUSE => Some(Action::Pause),
                STOP => Some(Action::Stop),
                EXIT => Some(Action::Exit),
                _ => {
                    if self.registered.get() {
                        Shell_NotifyIconW(NIM_SETFOCUS, &Self::data(hwnd));
                    }
                    None
                }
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

    fn tooltip(data: &mut NOTIFYICONDATAW, remaining: u64, lang: Language) {
        let text = format!("WakeTimer · {}", Self::remaining(remaining, lang));
        for (dst, src) in data.szTip.iter_mut().take(127).zip(text.encode_utf16()) {
            *dst = src;
        }
    }

    fn remaining(remaining: u64, lang: Language) -> String {
        format!(
            "{}  {:02}:{:02}:{:02}",
            lang.text("Time left", "Kalan süre"),
            remaining / 3600,
            remaining / 60 % 60,
            remaining % 60
        )
    }
}
