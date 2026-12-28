<p align="center">
  <strong>English</strong> · <a href="docs/README.ru.md">Русский</a>
</p>

<p align="center">
  <img src="docs/images/layers-demo.gif" width="100%" alt="Layers 1.1 with Liquid Glass, the Appearance settings, mini player and Quick Settings.">
</p>

<p align="center">
  <a href="https://github.com/Peperoni21/sloy/releases/latest"><img src="docs/images/download-en.png" alt="Download for Windows 11 x64" height="46"></a>&nbsp;
  <a href="docs/USER-GUIDE.md"><img src="docs/images/guide-en.png" alt="User guide" height="46"></a>&nbsp;
  <a href="docs/MODS.en.md"><img src="docs/images/api-en.png" alt="Build a mod" height="46"></a>
</p>

# Layers 1.2

**Layers replaces the Windows 11 taskbar.** Hover over an app to see its windows, click the album cover to control playback, or drag a screenshot from the bar into a chat. Arrange the controls on each display and add your own with JavaScript mods.

[Quick start](#quick-start) · [Taskbar tour](#taskbar-tour) · [Mods](#mods) · [Build from source](#build-from-source) · [Release notes](docs/RELEASE-1.0.md)

## Quick start

1. Download the [Windows 11 x64 ZIP](https://github.com/Peperoni21/sloy/releases/latest) and extract the whole archive. Keep `mods` next to `layers.exe`.
2. Run `layers.exe` and follow the setup wizard. DeepL, Yandex Music and web panels use Microsoft Edge WebView2 Runtime.
3. Open **Settings → Overview** for common controls. In **Bar**, choose the screen edge in **Dimensions** and the active monitors in **Displays**. Drag the groups of controls into place. Under **Appearance**, pick a theme, material and accent colour.

> [!TIP]
> Want to try Layers alongside the Windows taskbar first? Open PowerShell in the extracted folder and run `.\layers.exe --try`. Windows keeps its shortcuts in this mode. To bring back a hidden Windows taskbar, run `.\layers.exe --restore`.

## Taskbar tour

| Try this | What you can do |
| --- | --- |
| Hover over an app · <kbd>Alt</kbd> + <kbd>Tab</kbd> | Preview open windows, drag one to another display or type to filter the switcher. |
| <kbd>Win</kbd> | Search for apps and files, do a calculation or type `timer 10` to start a ten-minute countdown. |
| Click the track title | Open Home for music, timers, your stash, notifications, to-dos and calendar. Click the cover for the mini player. |
| <kbd>Win</kbd> + <kbd>V</kbd> | Find copied text, colours, files and pictures. Pin an item or drag a fresh screenshot straight from the bar. |
| <kbd>Win</kbd> + <kbd>A</kbd> | Connect devices, adjust brightness and per-app volume, switch audio output or manage tray icons. |
| Click a widget | Check the forecast, CPU, memory, disks, network, screen time, GitHub activity or AI usage limits. |

![Layers on Windows 11 with the Appearance settings, mini player and Quick Settings open side by side](docs/images/layers-desktop.jpg)

[All shortcuts and settings →](docs/USER-GUIDE.md)

## Mods

Open **Settings → Mods** to enable the included packages, change their options and review permissions.

| Included | Try it |
| --- | --- |
| [**DeepL**](mods/deepl) | Open the translator from the bar and choose a language pair. Press <kbd>Ctrl</kbd> + <kbd>Enter</kbd> to send the text to DeepL, then copy the result. Review the helper permission on first use. |
| [**Focus**](mods/focus) | Start a 25-minute session or choose a five-minute interval. Drag the timer by its title to reposition it. |
| [**Yandex Music**](mods/yandex-music) | Click the star, start My Wave and collapse the player. Music continues in the background. |

<details>
<summary><strong>See the DeepL panel</strong></summary>

The example below uses sample text. The included mod has Russian controls. Choose **Перевести** to translate and **Копировать** to copy.

![An example translation from English to Russian in the DeepL mod](docs/images/deepl.png)

</details>

### Add a mod

Copy the entire [Window Tools](examples/mods/window-tools) folder into the directory shown under **Settings → Mods → Open folder**. Refresh the list, enable the mod and review its request to control windows. Check the target window's title before choosing a command.

### Build a mod

Start with `mod.toml` for placement and settings and `main.js` for events. Layers can draw native controls, host local HTML, open an HTTPS page or run an action on click. You can add a package without rebuilding the shell.

[Build a counter in two files](docs/MODS.en.md) · [HTML example](examples/mods/counter) · [Web example](examples/mods/web-example) · [API types](docs/smooth-mod.d.ts)

## Build from source

Use Windows 11 x64, Rust 1.90 or later, a Windows linker and resource compiler, PowerShell 7 and WebView2 Runtime. For a GNU build, place `WebView2Loader.dll` next to the executable.

```powershell
cargo test --locked --workspace
cargo build --locked --release --workspace
./packaging/Stage-Mods.ps1 -Profile release
./target/release/layers.exe --check-mods | Out-Host
```

The staged app is in `target/release`. To create a ZIP with the app, mods, documentation and sources, run `./packaging/Build-Mods.ps1 -Name Layers-Local`. The repository includes the DeepL helper. When building from `source.zip`, copy the matching helper from the Windows archive into `mods/deepl/bin`. For a fresh build, run `./tools/deepl/build.ps1 -Sdk <path to the WebView2 SDK>`.

---

Based on [Smooth](https://github.com/fursonek/smooth) · [GPL-3.0](LICENSE) · [Contributing](CONTRIBUTING.md) · [All releases](https://github.com/Peperoni21/sloy/releases)

The `motion`, `shapes` and `compose` libraries are available under MIT or Apache 2.0.
