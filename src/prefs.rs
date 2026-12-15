use std::{env, fs, io, path::PathBuf, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::ERROR_SUCCESS,
    Globalization::GetUserDefaultUILanguage,
    System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
        RegCloseKey, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
    },
};
use windows_sys::core::w;

/// Quick preset chips in minutes (`0` represents `∞ Indefinite`).
pub const PRESET_CHIPS: [u32; 5] = [15, 30, 60, 120, 0];
pub const MAX_MINUTES: u32 = 99 * 60 + 59;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Turkish,
    English,
}

impl Language {
    pub const OPTIONS: [Self; 2] = [Self::Turkish, Self::English];

    pub fn detect_system() -> Self {
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        if (lang_id & 0x3ff) == 0x1f {
            Self::Turkish
        } else {
            Self::English
        }
    }

    pub fn text(self, en: &'static str, tr: &'static str) -> &'static str {
        match self {
            Self::English => en,
            Self::Turkish => tr,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Turkish => "Türkçe",
            Self::English => "English",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Turkish => "tr",
            Self::English => "en",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Dark,
    Light,
    System,
}

impl Theme {
    pub const OPTIONS: [Self; 3] = [Self::Dark, Self::Light, Self::System];

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Dark => lang.text("Dark", "Koyu"),
            Self::Light => lang.text("Light", "Açık"),
            Self::System => lang.text("System", "Sistem"),
        }
    }

    pub fn is_dark(self) -> bool {
        match self {
            Self::Dark => true,
            Self::Light => false,
            Self::System => {
                let mut light = 0u32;
                let mut size = size_of::<u32>() as u32;
                let result = unsafe {
                    RegGetValueW(
                        HKEY_CURRENT_USER,
                        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                        w!("AppsUseLightTheme"),
                        RRF_RT_REG_DWORD,
                        null_mut(),
                        (&mut light as *mut u32).cast(),
                        &mut size,
                    )
                };
                result != 0 || light == 0
            }
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WakeMode {
    DisplayAndSystem,
    SystemOnly,
}

impl WakeMode {
    pub fn keep_display(self) -> bool {
        matches!(self, Self::DisplayAndSystem)
    }

    pub fn short_label(self, lang: Language) -> &'static str {
        match self {
            Self::DisplayAndSystem => lang.text("Display + system", "Ekran + sistem"),
            Self::SystemOnly => lang.text("Sleep block only", "Sadece uyku engeli"),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::DisplayAndSystem => "display",
            Self::SystemOnly => "system",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub theme: Theme,
    pub language: Language,
    pub mode: WakeMode,
    pub notify_on_finish: bool,
    pub sound_on_finish: bool,
    pub last_minutes: u32,
}

impl Settings {
    pub fn load() -> Self {
        let mut settings = Self {
            theme: Theme::System,
            language: Language::detect_system(),
            mode: WakeMode::DisplayAndSystem,
            notify_on_finish: true,
            sound_on_finish: true,
            last_minutes: 60,
        };
        let Some(path) = path() else {
            return settings;
        };
        let Ok(contents) = fs::read_to_string(path) else {
            return settings;
        };

        if contents.contains('=') {
            for line in contents.lines() {
                let Some((k, v)) = line.split_once('=') else {
                    continue;
                };
                match (k.trim(), v.trim()) {
                    ("theme", "dark") => settings.theme = Theme::Dark,
                    ("theme", "light") => settings.theme = Theme::Light,
                    ("theme", "system") => settings.theme = Theme::System,
                    ("lang", "tr") => settings.language = Language::Turkish,
                    ("lang", "en") => settings.language = Language::English,
                    ("mode", "system") => settings.mode = WakeMode::SystemOnly,
                    ("mode", "display") => settings.mode = WakeMode::DisplayAndSystem,
                    ("notify", v) => settings.notify_on_finish = v != "0" && v != "false",
                    ("sound", v) => settings.sound_on_finish = v != "0" && v != "false",
                    ("minutes", v) => {
                        if let Ok(m) = v.parse::<u32>() {
                            if m <= MAX_MINUTES {
                                settings.last_minutes = m;
                            }
                        }
                    }
                    _ => {}
                }
            }
        } else {
            // Legacy v1.3.1 settings.txt compatibility
            let mut lines = contents.lines();
            if let Some(theme) = lines.next() {
                settings.theme = match theme.trim() {
                    "light" => Theme::Light,
                    "system" => Theme::System,
                    _ => Theme::Dark,
                };
            }
            if let Some(lang) = lines.next() {
                settings.language = if lang.trim() == "tr" {
                    Language::Turkish
                } else {
                    Language::English
                };
            }
            if let Some(first_preset) = lines.next() {
                if let Some((h, m)) = first_preset.split_once(' ') {
                    if let (Ok(h), Ok(m)) = (h.parse::<u32>(), m.parse::<u32>()) {
                        let total = h.saturating_mul(60).saturating_add(m);
                        if (1..=MAX_MINUTES).contains(&total) {
                            settings.last_minutes = total;
                        }
                    }
                }
            }
        }
        settings
    }

    pub fn save(self) -> io::Result<()> {
        use std::fmt::Write;
        let path = path().ok_or_else(|| io::Error::other("LOCALAPPDATA is unavailable"))?;
        let directory = path
            .parent()
            .ok_or_else(|| io::Error::other("No settings directory"))?;
        fs::create_dir_all(directory)?;

        let mut contents = String::with_capacity(128);
        let _ = writeln!(contents, "theme={}", self.theme.key());
        let _ = writeln!(contents, "lang={}", self.language.key());
        let _ = writeln!(contents, "mode={}", self.mode.key());
        let _ = writeln!(contents, "notify={}", u8::from(self.notify_on_finish));
        let _ = writeln!(contents, "sound={}", u8::from(self.sound_on_finish));
        let _ = writeln!(contents, "minutes={}", self.last_minutes);

        let pending = directory.join(format!("settings-{}.tmp", std::process::id()));
        let result = fs::write(&pending, contents).and_then(|()| fs::rename(&pending, path));
        if result.is_err() {
            let _ = fs::remove_file(pending);
        }
        result
    }
}

pub fn chip_label(minutes: u32, lang: Language) -> String {
    match minutes {
        0 => lang.text("∞ No limit", "∞ Süresiz").to_owned(),
        m if m < 60 => format!("{m} {}", lang.text("m", "dk")),
        m if m % 60 == 0 => format!("{} {}", m / 60, lang.text("h", "sa")),
        m => format!(
            "{}{} {}{}",
            m / 60,
            lang.text("h", "s"),
            m % 60,
            lang.text("m", "d")
        ),
    }
}

const RUN_SUBKEY: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: *const u16 = w!("WakeTimer");

pub fn autostart_enabled() -> bool {
    let mut buf = [0u16; 320];
    let mut size = (buf.len() * size_of::<u16>()) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_SUBKEY,
            RUN_VALUE,
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    status == ERROR_SUCCESS && size > 2
}

pub fn set_autostart(enable: bool) -> bool {
    unsafe {
        let mut key: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_SET_VALUE, &mut key)
            != ERROR_SUCCESS
        {
            return false;
        }
        let ok = if enable {
            if let Ok(exe) = env::current_exe() {
                let cmd = format!("\"{}\"", exe.display());
                let wide: Vec<u16> = cmd.encode_utf16().chain([0]).collect();
                RegSetValueExW(
                    key,
                    RUN_VALUE,
                    0,
                    REG_SZ,
                    wide.as_ptr().cast(),
                    (wide.len() * size_of::<u16>()) as u32,
                ) == ERROR_SUCCESS
            } else {
                false
            }
        } else {
            let res = RegDeleteValueW(key, RUN_VALUE);
            res == ERROR_SUCCESS || !autostart_enabled()
        };
        RegCloseKey(key);
        ok && (enable == autostart_enabled())
    }
}

pub fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn path() -> Option<PathBuf> {
    let _ = null::<u8>();
    Some(
        PathBuf::from(env::var_os("LOCALAPPDATA")?)
            .join("WakeTimer")
            .join("settings.txt"),
    )
}
