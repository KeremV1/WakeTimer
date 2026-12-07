use std::{env, fs, io, path::PathBuf};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::core::w;

pub type Duration = (u32, u32);
pub const DEFAULT_PRESETS: [Duration; 6] = [(1, 0), (1, 15), (1, 30), (2, 0), (2, 30), (3, 0)];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Turkish,
}

impl Language {
    pub const OPTIONS: [Self; 2] = [Self::English, Self::Turkish];

    pub fn text(self, en: &'static str, tr: &'static str) -> &'static str {
        match self {
            Self::English => en,
            Self::Turkish => tr,
        }
    }

    pub fn label(self) -> &'static str {
        self.text("English", "Türkçe")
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
                        std::ptr::null_mut(),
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

#[derive(Clone, Copy)]
pub struct Settings {
    pub theme: Theme,
    pub language: Language,
    pub presets: [Duration; DEFAULT_PRESETS.len()],
}

impl Settings {
    pub fn load() -> Self {
        let mut settings = Self {
            theme: Theme::Dark,
            language: Language::English,
            presets: DEFAULT_PRESETS,
        };
        let Some(path) = path() else {
            return settings;
        };
        let Ok(contents) = fs::read_to_string(path) else {
            return settings;
        };
        let mut lines = contents.lines();
        if let Some(theme) = lines.next() {
            settings.theme = match theme {
                "light" => Theme::Light,
                "system" => Theme::System,
                _ => Theme::Dark,
            };
        }
        if lines.next() == Some("tr") {
            settings.language = Language::Turkish;
        }
        for (duration, line) in settings.presets.iter_mut().zip(lines) {
            if let Some((h, m)) = line.split_once(' ') {
                if let (Ok(h), Ok(m)) = (h.parse(), m.parse()) {
                    if valid((h, m)) {
                        *duration = (h, m);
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
        let mut contents = String::from(self.theme.key());
        contents.push('\n');
        let _ = writeln!(contents, "{}", self.language.text("en", "tr"));
        for (hours, minutes) in self.presets {
            let _ = writeln!(contents, "{hours} {minutes}");
        }
        let pending = directory.join(format!("settings-{}.tmp", std::process::id()));
        let result = fs::write(&pending, contents).and_then(|()| fs::rename(&pending, path));
        if result.is_err() {
            let _ = fs::remove_file(pending);
        }
        result
    }
}

pub fn valid((hours, minutes): Duration) -> bool {
    hours <= 99 && minutes <= 59 && (hours > 0 || minutes > 0)
}

pub fn seconds((hours, minutes): Duration) -> u64 {
    u64::from(hours * 3600 + minutes * 60)
}

pub fn caption((hours, minutes): Duration, lang: Language) -> String {
    let hour = if hours == 1 {
        lang.text("hour", "saat")
    } else {
        lang.text("hours", "saat")
    };
    let minute = if minutes == 1 {
        lang.text("minute", "dakika")
    } else {
        lang.text("minutes", "dakika")
    };
    match (hours, minutes) {
        (0, m) => format!("{m} {minute}"),
        (h, 0) => format!("{h} {hour}"),
        (h, m) => format!("{h} {hour} {m} {minute}"),
    }
}

fn path() -> Option<PathBuf> {
    Some(
        PathBuf::from(env::var_os("LOCALAPPDATA")?)
            .join("WakeTimer")
            .join("settings.txt"),
    )
}
