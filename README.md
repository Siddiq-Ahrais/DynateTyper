# DynateTyper v0.3.0

**Full Rust — Native Windows Keyboard & Mouse Automation**

DynateTyper records and replays keyboard sequences and repeats mouse clicks on a schedule.
It runs offline as a single Windows executable built with Rust, egui, and eframe.
No Node.js or WebView2 installation is required.

## First run

1. Open DynateTyper and pick the **Mouse** or **Keyboard** tab.
2. On **Keyboard**, click **Start Record**, type your keys in DynateTyper or any other app, then click **Stop Record**. On **Mouse**, choose the button, click type, and cursor position.
3. Set the interval and repeat mode. For a first test, use a 1,000 ms interval and **Repeat 3**.
4. Focus the intended window and press **F6** to start. Press **F6** again to stop.

Keyboard input goes to the focused window. A fixed-position mouse action moves the cursor to its saved point before clicking.

## Features

- **Key sequence recorder** captures up to 500 keys per route, including single modifiers (`Shift`, `Ctrl`, `Alt`, `Win`) and combinations such as `Ctrl+A`. Windows auto-repeat is ignored while a key is held. A live indicator shows the pressed key, the last recorded key, and the total count. **+ Esc** adds Escape to the route, even during recording. **Undo** and **Clear** edit the route while idle. Pressing `Esc` or clicking **Cancel** discards the recording and restores the previous route.
- **Route log** shows the route on one horizontally scrollable line. Fixed interval mode shows `A-A-B-B-D-D-C-C`. Recorded timing mode shows the real gaps in milliseconds, such as `A900-A1500-C`. Keys ending in a digit use brackets, such as `1(900)-2`.
- **Timing and key hold** are set per route. **Step delay** uses either a fixed interval between keys or the recorded timing. In recorded timing mode, the interval becomes the loop delay before the first key. **Key hold** uses either a fixed duration from 0 to 60,000 ms or the recorded physical hold time. Each loop replays the full route from the first key. Stopping during a hold releases every held key.
- **Reliable capture** listens through the global `WH_KEYBOARD_LL` hook and a window-message fallback. Duplicate events from both paths are merged. Recording continues when you switch to another window.
- **Mouse Auto Clicker** supports left, right, and middle buttons with single or double clicks. Use the current cursor position or a fixed point. Click **Pick** to open the Win32 position picker. The overlay shows the monitor and physical pixel coordinates, including negative coordinates on multi-monitor desktops. Left-click to select, or right-click or press `Esc` to cancel.
- **Interval and repeat** accept intervals from 10 ms up to 24 hours in hours, minutes, seconds, and milliseconds. Choose **Until stopped** or a fixed repeat count. **Settings** also offers an optional time limit. A double click counts as one execution.
- **Rebindable hotkey** starts and stops the active tab. The default is `F6`. Click the hotkey button beside **Start** and press a new key. `Esc`, `Fn`, and modifier keys cannot be used.
- **Profiles** are managed in **Settings**, where you can switch, create, and delete them.
- **System tray** keeps automation available in the background. Click **Tray** to hide the window. Click the tray icon to restore it or right-click for Show, Start or Stop, and Exit. Closing the window with **X** exits the application. Launching a second instance restores the existing window.
- **Local diagnostics** use daily rolling logs in `%LOCALAPPDATA%\dynatetyper\logs\`. Open them from **Settings** > **Security & Logs** > **Open Logs Folder**. Logs record only capture event counts, never key names. Startup cleanup retains at most three log files totaling up to 5 MB.

Windows User Interface Privilege Isolation (UIPI) can block input to elevated windows such as Task Manager. DynateTyper runs without administrator privileges by default.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `F6` (default) | Start or stop the active tab globally |
| `Esc` | Cancel key recording, hotkey rebinding, or the position picker |

The start and stop hotkey is reserved for global control and cannot be recorded in a route.

## Configuration and recovery

DynateTyper saves profiles in `%APPDATA%\dynatetyper\config.toml`. AES-256-GCM encryption is enabled by default. Windows Credential Manager stores the key. Keep access to the original Windows account when migrating encrypted files.

Saves replace the file atomically and retain the previous version as `config.toml.bak`. The first successful load of a v0.1.0 configuration automatically migrates it to schema v2 and preserves the original bytes in `config.toml.v1.bak`. Disabling encryption saves plaintext TOML and requests deletion of the key. Older encrypted backups may become unreadable.

If loading fails, **Safe Read-Only Mode** locks changes. Click **Retry** after restoring access. To start over, choose **Archive and Reset** and confirm. This archives the old file before creating a fresh profile. You can also close the application and leave the file untouched.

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
