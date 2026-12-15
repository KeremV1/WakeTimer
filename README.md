# WakeTimer

WakeTimer is an ultra-lightweight native Windows utility (~332 KB single `.exe`, written in Rust with zero webview bloat) that keeps your PC and display awake for a set duration or indefinitely. Switch seamlessly between the compact Fluent window, a floating always-on-top Mini Pill, and a custom system tray flyout. Supports **English** and **Turkish**.

<p align="center">
  <img src="docs/media/waketimer.png" alt="WakeTimer 2.0 showing the compact Fluent main window, floating always-on-top Mini Pill, and custom system tray flyout" width="700">
</p>

<details>
<summary><strong>🇹🇷 Türkçe Açıklama</strong></summary>

<br>

**WakeTimer**, bilgisayarınızın ve ekranınızın seçtiğiniz süre boyunca (veya süresiz olarak) uykuya geçmesini ve kilitlenmesini engelleyen, Rust ve saf Win32/DWM ile yazılmış ultra hafif (~332 KB tek `.exe`) bir Windows sistem aracıdır.

- **İki Güç Modu:** **Ekran + Sistem Açık** (sunum, okuma, izleme ve çevrimiçi kalma için ekran kararmasını da engeller) veya **Sadece Uyku Engeli** (arka plan indirme/derleme işlemleri sırasında ekranın kapanmasına izin verir).
- **Üç Görünüm Modu:** Kompakt **Fluent Ana Pencere**, ekran köşesinde her zaman üstte yüzen sürüklenebilir **Mini Hap (Always-on-Top)** ve görev çubuğu üzerinde açılan **Özel Tepsi Flyout Kartı**.
- **Hızlı Süre Kontrolü:** `15 dk`, `30 dk`, `1 sa`, `2 sa`, `∞ Süresiz` çipleri, `−15 / +15` adımlayıcıları, tahmini bitiş saati gösterimi ve saat/halka üzerinde **fare tekerleği** ile hassas süre ayarı.
- **Yerel Deneyim:** Koyu / Açık / Sistem teması, otomatik Türkçe/İngilizce dil algılama, süre bitiminde isteğe bağlı tepsi bildirimi ve uyarı sesi, Windows açılışında otomatik başlatma seçeneği.

En güncel kurulumsuz `WakeTimer.exe` ve kullanıcı bazlı `WakeTimer-Setup.msi` dosyalarını [GitHub Releases](https://github.com/KeremV1/WakeTimer/releases/latest) sayfasından indirebilirsiniz.

</details>

## Features

- **Zero-bloat native architecture:** Built directly on Win32, DWM, and double-buffered vector GDI+ via `windows-sys`—instant startup, ~332 KB standalone binary, and negligible memory/CPU usage.
- **Two keep-awake power modes:**
  - **Display + System** (`ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED`) — blocks both system sleep and display turn-off / lock screen.
  - **Sleep Block Only** (`ES_SYSTEM_REQUIRED`) — keeps background downloads, renders, or builds running while letting the monitor sleep.
- **Three connected surfaces:**
  - **Fluent Compact Window:** Radial progress ring, live end-time estimate (`Awake until HH:MM`), quick preset chips (`15 m`, `30 m`, `1 h`, `2 h`, `∞ Endless`), and `−15 / +15` minute steppers that work even while the timer is running.
  - **Floating Mini Pill (Always-on-Top):** Press `M` or click the pill button in the titlebar to shrink WakeTimer into a draggable `248 × 46 px` per-pixel alpha desktop capsule (`00:45:00 · ☀ · +15m · ⏸ · ↗`).
  - **Custom System Tray Flyout:** Persistent status-colored vector tray icon with a single-click flyout card above the taskbar for quick `+15 min`, `+30 min`, `∞ Endless`, pause/resume, and mode switching.
- **Polished Windows integration:** Dark / Light / System themes, automatic English & Turkish UI detection, optional completion tray notification and chime, optional launch at Windows startup, Per-Monitor DPI v2 scaling, and single-instance activation.

## Download

Get the latest Windows x64 build from [GitHub Releases](https://github.com/KeremV1/WakeTimer/releases/latest):

- **`WakeTimer-Setup.msi`** — installs WakeTimer for the current user (no administrator prompt) and adds a Start menu shortcut.
- **`WakeTimer.exe`** — portable standalone executable; runs directly without installation.

> Note: The Windows binaries are currently unsigned.

## Controls & Shortcuts

| Action | Control |
| --- | --- |
| Start / Pause / Resume | `Space` or `Enter` |
| Adjust time by ±5 minutes | Scroll mouse wheel on timer / Mini Pill, or `↑` / `↓` / `+` / `-` |
| Adjust time by ±1 hour | Scroll mouse wheel directly over the **Hours** digits |
| Add +15 minutes quickly | Click the radial ring center or `+15` button |
| Switch to Floating Mini Pill | Click the capsule icon in the titlebar or press `M` |
| Return from Mini Pill | Click `↗` or double-click the Mini Pill |
| Open System Tray Flyout | Click or right-click the WakeTimer tray icon (double-click opens Main Window) |

## Build from source

Requires Rust with the `x86_64-pc-windows-msvc` toolchain, Visual Studio Build Tools with C++ support, and a Windows 10/11 SDK. `build.rs` automatically locates `rc.exe` and embeds the icon and version resources during `cargo build`.

Run from a Visual Studio Developer PowerShell (or standard PowerShell with MSVC tools):

```powershell
# Optional: regenerate WakeTimer.ico from the vector icon script
.\make-icon.ps1

# Test and build the optimized standalone executable
cargo test --locked
cargo build --release --locked

# Package the per-user MSI installer
.\build-installer.ps1 -Exe .\target\release\wake_timer.exe -Output .\target\WakeTimer-Setup.msi
```

The compiled executable is written to `target\release\wake_timer.exe`.
