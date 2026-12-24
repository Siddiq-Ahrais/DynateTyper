# DynateTyper v0.3.0

**Full Rust — Native Windows Keyboard & Mouse Automation**

DynateTyper repeats keyboard shortcuts and mouse clicks on independent schedules.
It runs offline as a single Windows executable built with Rust, egui, and eframe.
No Node.js or WebView2 installation is required.

## First run

1. Open DynateTyper and choose a profile. Use **+** to create one.
2. Choose **Keyboard** and click **Mulai Capture** to record a shortcut, or choose **Mouse** to configure a click.
3. Set the interval and limits. For a first test, use a 1,000 ms interval and set **Maks Eksekusi** to 3.
4. Add the action and focus the intended window. Press **F6** to start enabled actions and **F7** to stop them.

Keyboard input goes to the focused window. A fixed-position mouse action moves the cursor to its saved point before clicking.

## Features

- **Keyboard capture** records up to three modifiers and one regular key. Click modifiers on the interactive visual keyboard to toggle them. Use **Pilih Tombol Khusus (Esc)** to record Escape itself. DynateTyper warns about 20 common system shortcut conflicts.
- **Mouse Auto Clicker** supports left, right, and middle buttons with single or double clicks. Use the current cursor position or select **Titik Tetap** for a fixed point. Click **Ambil Posisi** to open the Win32 position picker. The overlay shows the monitor and physical pixel coordinates, including negative coordinates on multi-monitor desktops. Left-click to select or right-click to cancel.
- **Parallel runner** runs enabled actions concurrently at intervals of 10–10,000 ms. Set a duration of up to one hour, an execution count, or both. Zero means unlimited for that limit. The first limit reached stops the action. A double click counts as one execution. The runner requests a 1 ms Windows timer period and wakes waiting workers on stop. The automated stop test checks for under 100 ms with a 10-second interval.
- **Profiles** hold up to 20 actions each. Use the checkbox beside an action to enable or disable it without deleting it. Live status shows which actions have finished.
- **System tray** keeps automation available in the background. Click **Tray** to hide the window. Click the tray icon to restore it or right-click for Run, Stop, and Exit. Closing the window with **X** exits the application. Launching a second instance restores the existing window.
- **Local diagnostics** use daily rolling logs in `%LOCALAPPDATA%\dynatetyper\logs\`. Click **Buka Folder Log** to open the folder. Startup cleanup retains at most three log files totaling up to 5 MB.

Windows User Interface Privilege Isolation (UIPI) can block input to elevated windows such as Task Manager. DynateTyper runs without administrator privileges by default.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `F6` | Start all enabled actions in the active profile globally |
| `F7` | Stop all running actions globally |
| `Esc` | Cancel keyboard capture or the position picker |

F6 and F7 are reserved for global controls and cannot be recorded as actions.

## Configuration and recovery

DynateTyper saves profiles in `%APPDATA%\dynatetyper\config.toml`. AES-256-GCM encryption is enabled by default. Windows Credential Manager stores the key. Keep access to the original Windows account when migrating encrypted files.

Saves replace the file atomically and retain the previous version as `config.toml.bak`. The first successful load of a v0.1.0 configuration automatically migrates it to schema v2 and preserves the original bytes in `config.toml.v1.bak`. Disabling encryption saves plaintext TOML and requests deletion of the key. Older encrypted backups may become unreadable.

If loading fails, **Safe Read-Only Mode** locks changes. Retry with **Coba Baca Ulang Keychain** after restoring access. To start over, choose **Arsipkan Config Lama & Mulai Baru** and confirm. This archives the old file before creating a fresh profile. You can also close the application and leave the file untouched.

## Tech stack

| Component | Technology |
| --- | --- |
| Native desktop UI | Rust, `eframe`, `egui` |
| Input, global shortcuts, position picker, and tray | `enigo`, `windows-sys` |
| Configuration and key storage | `serde`, `toml`, `aes-gcm`, `keyring` |
| Local logs | `tracing`, `tracing-subscriber`, `tracing-appender` |

## Prerequisites

- Windows 10 version 1903 or later, or Windows 11, on x64.
- The MSVC build uses `VCRUNTIME140.dll`. If Windows reports that it is missing, install the Microsoft Visual C++ Redistributable for x64.
- For development, install stable Rust with the MSVC toolchain and Visual Studio Build Tools with Desktop development with C++ and the Windows SDK.
- For installer builds, install Inno Setup 6.3 or later.

## Getting started

Run these commands from the repository root in PowerShell.

```powershell
cargo test --workspace
cargo run -p dynatetyper
cargo build --release -p dynatetyper
```

The release executable is `target\release\dynatetyper.exe`. The Windows CI artifact includes the executable and its SHA-256 checksum. To check a downloaded copy, run `Get-FileHash .\dynatetyper.exe -Algorithm SHA256` and compare the hash with `dynatetyper.exe.sha256`.

After building the release binary, compile [packaging/dynatetyper.iss](packaging/dynatetyper.iss) in Inno Setup or run the following command with ISCC on your PATH.

```powershell
ISCC.exe packaging\dynatetyper.iss
```

The installer is written to `packaging\Output\DynateTyper-0.3.0-windows-x64-setup.exe`. It defaults to a per-user installation. Normal upgrades and uninstalls preserve the roaming configuration.

The [legacy/tauri branch](https://github.com/Siddiq-Ahrais/DynateTyper/tree/legacy/tauri) archives the Tauri v0.1.0 source.

## Project structure

```text
DynateTyper/
├── Cargo.toml                Cargo workspace and release profile
├── Cargo.lock                Locked dependencies
├── crates/
│   ├── dynatetyper-core/     Profiles, configuration, input, runner, and tests
│   └── dynatetyper-app/      Native UI, Windows integration, picker, and tray
├── assets/icons/             Application and installer icons
├── packaging/                Inno Setup script
└── .github/workflows/        Windows build and test workflow
```

---

##  License

MIT License

Copyright (c) 2026 Ahmad Raisul Siddiq

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
