# WakeTimer

WakeTimer is a lightweight Windows app that keeps your PC awake for a selected duration. Choose a preset or enter a custom time. You can control the timer from the app or its system tray menu. WakeTimer supports English and Turkish.

<p align="center">
  <img src="docs/media/waketimer.jpg" alt="WakeTimer on Windows with a 15-minute preset selected and timer controls visible" width="556">
</p>

## Download

Get the latest Windows x64 build from [GitHub Releases](https://github.com/KeremV1/WakeTimer/releases/latest).

- `WakeTimer-Setup.msi` installs WakeTimer for the current user and adds a Start menu shortcut.
- `WakeTimer.exe` runs without installation.

The current Windows downloads are unsigned.

## Build from source

Use Rust with the `x86_64-pc-windows-msvc` toolchain, Visual Studio Build Tools with C++ support, and a Windows SDK. Run these commands from the repository root in a Visual Studio Developer PowerShell:

```powershell
cargo test --locked
New-Item -ItemType Directory -Path target -Force | Out-Null
$resource = Join-Path (Get-Location) 'target\WakeTimer.res'
rc.exe /nologo /fo $resource WakeTimer.rc
cargo rustc --release --locked -- -C "link-arg=$resource"
.\build-installer.ps1 -Exe .\target\release\wake_timer.exe -Output .\target\WakeTimer-Setup.msi
```

The compiled executable is `target\release\wake_timer.exe`. The resource compilation embeds the app icon and version metadata used by the installer.
