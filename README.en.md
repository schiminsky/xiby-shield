# Xiby Shield

[Português](README.md) · **English**

A personal dashboard for Windows, built with **Rust + Slint**. It brings together in one place what used to be spread across several programs running in the background:

- PC sensors;
- RGB lighting;
- Razer keyboard and mouse;
- Spotify;
- Steam library;
- WSL;
- file transfers to a Nintendo Switch over FTP;
- git status of your projects;
- sticky notes.

The core idea is to **use as little RAM as possible**. There's no embedded browser and no Electron: the UI is drawn in software (no GPU) and the app talks to the hardware directly. OpenRGB, Razer Synapse, Armoury Crate and the Spotify app are no longer needed.

> **About the project.** Xiby Shield is a personal project. It was born to make my PC faster: the heavy programs from big companies, which stayed open all the time just to adjust lights, the mouse or play music, were replaced by simple settings inside a single lightweight app. It was designed to stay open mainly on a **second monitor**, on a personal PC that is also used for work. That's why the board fills the whole screen, works well in full screen (`F11`) and shows everything at a glance.

![Overview](docs/prints/visao-geral.png)

*Screenshots show the Portuguese UI. The app can be switched to English in the settings, and it follows the Windows language by default.*

## Contents

- [Resource usage](#resource-usage)
- [Features](#features)
- [Detail windows](#detail-windows)
- [How it works](#how-it-works)
- [Build and install](#build-and-install)
- [Settings and files](#settings-and-files)
- [Shortcuts](#shortcuts)
- [Code structure](#code-structure)
- [Limitations](#limitations)
- [Hardware warning](#hardware-warning)
- [Contributing](#contributing)
- [License](#license)

## Resource usage

Measured with the window open and Spotify playing:

| | |
|---|---|
| Private memory (Task Manager) | ~21 MB |
| Working set | ~41–66 MB (grows with loaded covers and chart history) |
| CPU | ~0.9% of total |
| Executable | ~14 MB, single file |

## Features

### Fixed sidebar

The sidebar is a compact list, one row per item. Clicking a row opens its detail window. Drag the 6-dot handle to reorder; the order is saved.

| Item | Shows |
|---|---|
| **CPU** | Package temperature, power draw in W and usage |
| **GPU** | Core temperature, power draw in W and usage |
| **MEM** | RAM in use and a usage bar |
| **PERIPH.** | One dot per RGB device, in its current color |
| **RAM per app** | The apps using the most memory, in red when over the configured limit. Its height follows the number of items |
| **WSL** | RAM of the VM and an on/off toggle |
| **Switch** | sys-ftpd online/offline |

The gear at the top opens the settings:

- **components**: turn off what you don't use (for example, the Switch if you don't have one, or the GPU if you don't use NVIDIA). A disabled component disappears from the screen and, after restarting the app (there's a button for it), stops running in the background;
- language: Portuguese or English (defaults to the Windows language);
- audio output;
- Spotify account;
- your own Spotify Client ID (optional);
- idle time before shutting down WSL;
- start with Windows;
- full screen;
- reset layout;
- open the data folder.

### Board

The rest of the window is a grid where cards can be **moved and resized**. Fonts, spacing and components scale with the window size, so the layout looks the same on any monitor.

**Spotify**

- Full player with a large cover and a clickable progress bar.
- Shuffle, repeat and volume.
- Audio output button, which switches the Windows default output.
- A drawer with **Queue, Playlists, Albums and Search**, opened from the side tab.

**Games**

- Steam library with covers.
- One click launches the game.
- Steam can close itself when you exit the game.

**Projects · git**

- `git status` of each repository in the projects folder: branch and pending files.
- Left click opens the folder; right click opens the menu.

![Git menu](docs/prints/git.png)

**Sticky notes**

- A free board with notes you can drag, resize and stack.
- Formatting bar (right click): paper color, size, bold, italic, horizontal and vertical alignment, letter spacing, text color, duplicate and delete.

![Sticky note formatting](docs/prints/postits.png)

## Detail windows

They all open in the center, with the background dimmed, and close with the X, with Esc or by clicking outside. Charts show the **last 5 minutes**, with one reading every 2 s.

| CPU | GPU |
|---|---|
| ![CPU](docs/prints/cpu.png) | ![GPU](docs/prints/gpu.png) |
| Package, hottest core, usage, power, temperature and usage chart, temperature of each physical core | Core, usage, power, fan, VRAM, power limit and clocks |

| Memory | RAM per app |
|---|---|
| ![Memory](docs/prints/memoria.png) | ![RAM per app](docs/prints/ram-por-app.png) |
| In use, free, how much Xiby itself uses and who is using it | The top 8 apps by usage, each with its limit and a button to close the app |

| WSL | Switch |
|---|---|
| ![WSL](docs/prints/wsl.png) | ![Switch](docs/prints/switch.png) |
| RAM, CPU, shutdown countdown, processes running inside and free cache | Status, response time, file upload (`.nro` goes to `/switch/`) and transfer history |

**Peripherals**

The device list is on one side. On the other side are the settings for the selected device: effect, color, brightness, DPI, game mode and macros.

![Peripherals](docs/prints/perifericos.png)

## How it works

### UI

- **Slint 1.19** with the software renderer and the winit backend. The UI lives in `ui/painel.slint` and is compiled into the executable.
- Global scale: `Escala.k = clamp(min(width/1696, height/960), 0.7, 3)`. All spacing, size and font tokens (`Esp`, `Tam`, `Fonte`) are multiples of it.
- The board is a grid of cells, and `layout.json` stores each card in cells, not pixels.
- Charts are `Path`s generated from a 150-point buffer per series.
- Translations: the UI texts use Slint's `@tr()` with a `.po` file bundled into the executable (`lang/en`). Messages built in Rust use the `tx!` macro with both versions side by side.

### Sensors

| Data | Source |
|---|---|
| CPU temperature (package and per core) and RAPL power | **PawnIO** driver + signed `IntelMSR` module (embedded in the .exe). Reads MSRs `0x19C`, `0x1B1`, `0x1A2` and `0x611` |
| GPU: temperature, usage, VRAM, power, limit, clocks and fan | **NVML** from the NVIDIA driver |
| Memory and processes | `sysinfo` + Toolhelp32. WSL is measured by the working set of `vmmemWSL` |

### Lighting and peripherals, without OpenRGB or Synapse

| Device | Protocol |
|---|---|
| XPG memory | Motherboard SMBus through PawnIO + the `SmbusI801` module, ENE chip |
| Graphics card | I²C through **NvAPI**, ENE chip at `0x67` |
| Razer Cynosa V2 keyboard and DeathAdder Essential V2 mouse | Razer HID feature reports, the same protocol as openrazer: effects, DPI, polling rate and game mode |

Your choices are stored in `iluminacao.json` and reapplied when the app starts. Macros are global shortcuts handled by the app itself, because the Cynosa doesn't store macros.

### Embedded Spotify

- **librespot 0.8** registers a Spotify Connect device called *Xiby Shield* and plays audio inside the app. Requires Spotify Premium.
- Login is OAuth PKCE, with a local listener on `127.0.0.1:8898`.
- Audio goes through a custom *sink* that follows the Windows default output. Every second it checks the device and reopens it if the output changed.
- The output button switches the **Windows default output** through the `IPolicyConfig` interface (console, multimedia and communications).
- Playlists, tracks, saved albums and search use the client's internal APIs (rootlist, context-resolve and collection2). The Web API with librespot's shared client ID keeps hitting the rate limit.
- With **your own Client ID** configured (developer.spotify.com, Redirect URI `http://127.0.0.1:8898/login`), the queue, albums and search use the official Web API, with the internal APIs as a fallback.
- Drawer covers download on 4 threads and show up in batches. Playlists without their own picture use the mosaic Spotify generates.

### Steam and WSL

**Steam**

- The app reads the local libraries and manifests.
- Covers come from Steam's own cache.
- The running game is detected through `RunningAppID` in the registry.
- Steam starts with `-silent`, as a regular user (see below).

**WSL**

- Starts with `wsl -e true` and stops with `wsl --shutdown`.
- Shuts down on its own after X minutes without CPU usage.
- The processes inside are only listed while the detail window is open.

### Running as administrator without getting in the way

The app needs administrator rights because of PawnIO. Some things don't work well when launched by an elevated process, such as Steam and the Print Screen snipping tool. For those, `sem_admin.rs` creates scheduled tasks with `RunLevel Limited` and fires them with `schtasks /run`, so they open as the regular user.

Updating doesn't trigger UAC either. The app listens to the named events `Local\xiby-shield-sair` and `Local\xiby-shield-mostrar`. `atualizar.ps1`:

1. builds the new version;
2. asks the old version to quit;
3. restarts the app through the logon task.

## Build and install

### Download

Download the `.zip` from the [Releases](https://github.com/schiminsky/xiby-shield/releases/latest) page, extract it to a permanent folder and open `xiby-shield.exe`. The [PawnIO](https://pawnio.eu/) driver must be installed. To start with Windows, run `instalar-inicializacao.ps1` as administrator.

Each release is built by GitHub Actions from its tag (`.github/workflows/release.yml`), which first checks that the tag matches the version in `Cargo.toml`, runs the tests and checks `xiby-shield.exe --version`.

### Updates

*Settings → Updates* shows the installed version and checks the GitHub releases for a new one (a minute after opening and every 6 hours; it can be turned off). When there is one, a green dot shows on the gear. *Update* downloads the release `.exe` (at a limited speed), checks its size and the SHA-256 GitHub published, tests that the new version starts and only then replaces the file. If the new version exits with an error within its first minute, the previous one comes back by itself. Nothing is installed without that click.

### Build from source

Requirements:

- Windows 10 or 11
- Rust MSVC (the version is pinned in `rust-toolchain.toml`)
- [PawnIO](https://pawnio.eu/) driver installed
- NVIDIA GPU, for GPU data and its RGB

```powershell
.\compilar.ps1                   # release
.\compilar.ps1 -Rapido           # fast profile: no LTO, builds in seconds (target\fast)
.\compilar.ps1 -Debug
.\instalar-inicializacao.ps1     # scheduled task that opens Xiby at logon, already elevated
.\atualizar.ps1                  # builds and replaces the running version without UAC
```

A plain `cargo build --release` works too. Optionally, `compilar.ps1` can throttle `cargo` downloads: point the `XIBY_PROXY_LIMITE` environment variable to a Python HTTP proxy that takes `<port> <MB/s>` (and `XIBY_PYTHON` to `python.exe`, if it isn't on the PATH).

Tests: `cargo test -p xiby-nucleo` runs the logic tests on any system; `cargo test --workspace` runs all of them (from an administrator terminal, since the test `.exe` also asks for elevation). GitHub Actions (`.github/workflows/ci.yml`) runs both on every push and PR.

The executable asks for administrator rights when it opens. `xiby-shield.exe --version` prints the version. `xiby-shield.exe --diag` reads every sensor and device once and writes the result to `%APPDATA%\Xiby Shield\diag.txt`.

## Settings and files

Everything lives in `%APPDATA%\Xiby Shield\`:

| File | Contents |
|---|---|
| `config.json` | Created on first run. Enabled components, language, Switch IP and port, projects folder (default `%USERPROFILE%\source\repos`), name of each RGB device, RAM limits per app, WSL idle time and audio output filter (empty shows all) |
| `layout.json` | Position and size of the board cards |
| `lateral.json` | Sidebar order |
| `janela.json` | Full screen |
| `iluminacao.json`, `macros.json` | RGB and macros |
| `postits.json` | Notes, saved 1.5 s after you stop typing |
| `spotify.json` | Refresh token, volume and your own Client ID (optional) |
| `steam.json`, `envios.json` | Steam preferences and Switch transfer history |

## Shortcuts

| Shortcut | Action |
|---|---|
| `F11` | Full screen |
| `Esc` | Closes the open detail window |
| `Print Screen` | Opens the Windows snipping tool, even with the app focused |
| Right click on a note | Formatting bar |
| Right click on a project | Open with VS Code / open folder |

In macros, text is typed as is and commands go in braces:

- keys: `{enter}` `{tab}` `{esc}` `{apagar}` (backspace) `{del}` `{espaco}` (space) `{cima}` (up) `{baixo}` (down) `{esquerda}` (left) `{direita}` (right) `{home}` `{end}` `{f1}`…`{f12}`;
- combinations: `{ctrl+c}` `{ctrl+shift+esc}` `{win+d}` `{alt+tab}`;
- pauses: `{espera 300}` (in ms).

## Code structure

The code and its comments are in Portuguese.

```
crates/nucleo/      the logic without Windows or UI, with tests: config, board grid,
                    Pomodoro, colours and tags, versions and SHA-256 for the updater
src/
  main.rs           window, sensor loop, wiring between the UI and the modules
  pawnio.rs         PawnIO driver (CPU MSRs)
  smbus.rs, ene.rs  SMBus and the memory ENE chip
  gpu_rgb.rs        graphics card RGB through NvAPI
  razer.rs          Razer HID protocol
  rgb.rs            lighting devices and effects
  hardware.rs       NVML and sysinfo
  memoria.rs        processes, single instance, quit/show events
  spotify.rs        librespot, login, drawer, covers
  saida_som.rs      list and switch the Windows default output
  steam.rs          library, covers, launch and close
  wsl.rs            state, start/stop, processes
  switch.rs         Switch FTP
  git.rs            repository status
  notas.rs          sticky notes
  layout.rs         layout.json (the grid itself lives in the core crate)
  atualizacao.rs    download the release, check it and swap the .exe
  atalhos.rs        macros, Print Screen, game mode
  sem_admin.rs      scheduled tasks to run without elevation
  bandeja.rs        tray icon
  config.rs         config.json (the fields live in the core crate)
  idioma.rs         Portuguese/English for texts built in Rust
ui/painel.slint     the whole UI
lang/en/            English translation of the UI (.po, bundled into the .exe)
modulos/            signed PawnIO modules (embedded in the .exe)
recursos/           icons
docs/prints/        images for this README
```

## Limitations

- Windows only.
- The CPU sensor uses Intel MSRs. On AMD CPUs, CPU temperature and power don't show up.
- GPU data and graphics card RGB only with NVIDIA.
- RGB and peripheral settings are detected automatically, but only for these chips and models:
  - memory with an ENE (ASUS Aura) chip on the Intel SMBus;
  - ASUS graphics cards with an ENE chip on the NVIDIA I²C;
  - Razer Cynosa Chroma V2 keyboard and Razer DeathAdder Essential V2 mouse.

  Devices that aren't found simply don't show up. The displayed names can be changed in `nomes` in `config.json`.
- Spotify requires a Premium account.

## Hardware warning

Xiby Shield talks directly to the hardware: it reads CPU registers, writes to the motherboard SMBus (memory) and to the graphics card I²C, and sends HID commands to the keyboard and mouse. This is the same thing tools like OpenRGB and openrazer do, but in rare cases, commands sent to an unsupported device or one with different firmware can leave it behaving oddly until the next power cycle, or worse.

**Use at your own risk.** The software is provided "as is", without warranty of any kind (see the [license](LICENSE)). If you don't have the devices listed under [Limitations](#limitations), turn off **Peripherals and RGB** in the settings.

## Contributing

Commits, issues and pull requests are welcome! The project was born for my own PC, so a lot is still missing, for example:

- **AMD CPUs**: temperature and power (PawnIO already has AMD modules);
- **AMD and Intel GPUs**: temperature, usage and power, currently NVIDIA only;
- **other peripherals and RGB**: other Razer models, Logitech, Corsair, SteelSeries, memory and cards from other brands;
- translations to other languages (a `lang/<language>/LC_MESSAGES/xiby-shield.po` file) and UI improvements.

Every pull request is reviewed and, if it makes sense, merged. For new devices, it helps a lot to state the exact model and test on your own hardware, since I can't test devices I don't own.

## License

The code is under the [MIT](LICENSE) license. The licenses of third-party components (Slint, PawnIO modules, librespot and others) are in [LICENCAS.md](LICENCAS.md) (in Portuguese).

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev)
