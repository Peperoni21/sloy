<p align="center">
  <strong>English</strong> · <a href="docs/README.ru.md">Русский</a>
</p>

<p align="center">
  <img src="docs/images/layers-demo.gif" width="100%" alt="Layers 1.2 on Windows 11. Control music, start a timer from search, change the volume, find clipboard items and check CPU, GitHub and network widgets.">
</p>

<p align="center">
  <a href="https://github.com/liqbyte/Layers/releases/latest"><img src="docs/images/download-en.png" alt="Download for Windows 11 x64" height="46"></a>&nbsp;
  <a href="docs/USER-GUIDE.md"><img src="docs/images/guide-en.png" alt="User guide" height="46"></a>&nbsp;
  <a href="docs/MODS.en.md"><img src="docs/images/api-en.png" alt="Build a mod" height="46"></a>
</p>

# Layers 1.2

**Layers replaces the Windows 11 taskbar.** Hover over an app to see its windows, click the album cover to control playback, or drag a screenshot from the bar into a chat. Arrange the controls on each display and add your own with JavaScript mods.

[Quick start](#quick-start) · [All features](#all-features) · [Mods](#mods) · [Build from source](#build-from-source) · [Release notes](https://github.com/liqbyte/Layers/releases/latest)

**New in the Quick build** — Right-click a slider or action to hide it. Select the pencil to preview the layout for each display.

## Quick start

1. Download the [Windows 11 x64 ZIP](https://github.com/liqbyte/Layers/releases/latest) and extract the whole archive. Keep `mods` next to `layers.exe`.
2. Run `layers.exe` and follow the setup wizard. DeepL, Yandex Music and web panels use Microsoft Edge WebView2 Runtime.
3. Open **Settings → Overview** for common controls. In **Bar**, choose the screen edge in **Size and position** and the active monitors in **Displays**. Drag the groups of controls into place. Under **Appearance**, pick a theme, material and accent colour.

> [!TIP]
> Want to try Layers alongside the Windows taskbar first? Open PowerShell in the extracted folder and run `.\layers.exe --try`. Windows keeps its shortcuts in this mode. To bring back a hidden Windows taskbar, run `.\layers.exe --restore`.

## All features

### Apps and windows

| Action | How it works |
| --- | --- |
| **Launch and search** | Press <kbd>Win</kbd> to find apps, Steam games, files or settings. Try `timer 10`, a calculation, `gh rust` or `yt lo-fi`. Right-click a result to pin it, open its folder or run it as administrator. |
| **Preview and move windows** | Hover over an icon for live previews. Drag a preview across displays, or press <kbd>Esc</kbd> to cancel. Scroll over the icon to change that app’s volume. |
| **Switch windows** | Press <kbd>Alt</kbd> + <kbd>Tab</kbd>, then type to filter. Press a number to jump to a window or <kbd>Delete</kbd> to close it. |
| **Restore a workspace** | Save a layout in **Settings → Controls → Workspaces**. Reopen it from Start to launch missing apps and put windows back in place. Optional shortcuts use <kbd>Alt</kbd> + <kbd>1</kbd> through <kbd>9</kbd>. |

### Music, planning and clipboard

| Action | How it works |
| --- | --- |
| **Control playback** | Click the cover for the mini player. Change tracks, adjust volume or mute. Hover over a supported player for media controls. [Yandex Music](#mods) can keep playing when you close its panel. |
| **Plan your day** | Click the clock or track title for **Today**. Combine your calendar, tasks, timers, notifications, stash and music. Pick a starting tab, subscribe to an ICS calendar or turn a timed task into an event. |
| **See what just happened** | The centre capsule shows a live equalizer, countdown, next event, volume changes, camera and microphone activity, notifications and one-click login codes. |
| **Reuse a clipping** | Press <kbd>Win</kbd> + <kbd>V</kbd> to search text, links, colours, files and pictures. Press <kbd>Enter</kbd> to paste, <kbd>Ctrl</kbd> + <kbd>P</kbd> to keep an item or <kbd>Ctrl</kbd> + <kbd>Tab</kbd> to filter by type. |
| **Share a screenshot** | Drag it from the bar into a chat or folder. Hover to preview and annotate it, or find it later in clipboard history. |

### Quick settings and widgets

| Action | How it works |
| --- | --- |
| **Connect devices** | Open <kbd>Win</kbd> + <kbd>A</kbd> or right-click the network icon. Choose a Wi-Fi network or reconnect paired Bluetooth devices. Right-click the speaker to choose an output and mix or mute apps individually. |
| **Edit Quick settings** | Adjust brightness, power mode and night light. Start a snip, pick a colour or toggle Do not disturb. Use the pencil to resize the panel and reorder actions. Right-click a control to hide it, then use **Show again** to bring it back. |
| **Manage the tray** | Press <kbd>Win</kbd> + <kbd>B</kbd> to focus a tray icon. Pin the ones you use, rearrange the group and open the overflow menu for the rest. |
| **Check your desktop** | Add weather, wallpaper, screen time, GitHub activity, CPU, memory, disk and network widgets. Middle-drag a detachable panel to keep it open. Hold <kbd>Shift</kbd> as you release to place it behind your apps. |
| **Track AI usage** | See usage and reset times for Codex, Claude Code, T3 Code or a [custom data source](docs/USER-GUIDE.md#limits-from-anywhere). Optional T3 Code notifications open the thread that needs your attention. |

### Appearance and performance

![The Liquid Glass editor, mini player and Quick Settings side by side](docs/images/layers-desktop.jpg)

- **Per-display layouts** — Adjust width, height, spacing, top or bottom placement, auto-hide, floating panels and which open apps appear on each screen. Drag capsules into position, hide individual controls or keep just the icons.
- **Liquid Glass** — Pick a light, dark or automatic theme. Tune tint, blur, refraction, colour fringing and spring motion. Choose the Layers or Prism Start icon and preview the player and Quick settings side by side.
- **Resource modes** — Switch between Quality, Balanced, Performance and Super performance. Compare CPU, GPU, memory and redraw timing in [Graphics and performance](docs/USER-GUIDE.md#choose-a-resource-mode).
- **Setup and accessibility** — Use English, Polish or Russian. Search settings with <kbd>Ctrl</kbd> + <kbd>F</kbd>, pin the window and choose which shortcuts Windows keeps. Layers supports keyboard navigation, screen readers and Windows reduced motion.
- **Updates and recovery** — Check for updates in **Settings → About** or enable automatic installation. Restore the Windows taskbar with `layers.exe --restore`.
- **Extensions and rendering** — Install [mods](#mods) or render a [virtual desktop](docs/HEADLESS.md) to PNG frames with `--headless`. The [sample scene](examples/scene.json) uses simulated apps and widgets.

[Keyboard shortcuts](docs/USER-GUIDE.md#what-it-does) · [Privacy and local data](docs/USER-GUIDE.md#privacy) · [Known limits](docs/USER-GUIDE.md#known-limits)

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

Based on [Smooth](https://github.com/fursonek/smooth) · [GPL-3.0](LICENSE) · [Contributing](CONTRIBUTING.md) · [All releases](https://github.com/liqbyte/Layers/releases)

The `motion`, `shapes` and `compose` libraries are available under MIT or Apache 2.0.
