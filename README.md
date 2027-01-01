<p align="center">
  <strong>English</strong> · <a href="docs/README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="https://github.com/liqbyte/Layers/releases/latest"><img src="docs/images/download-en.png" alt="Download for Windows 11 x64" height="46"></a>&nbsp;
  <a href="docs/USER-GUIDE.md"><img src="docs/images/guide-en.png" alt="User guide" height="46"></a>&nbsp;
  <a href="docs/MODS.en.md"><img src="docs/images/api-en.png" alt="Build a mod" height="46"></a>
</p>

# Layers 1.7.0

**Layers replaces the Windows 11 taskbar.** Hover over an app to see its windows, click the album cover to control playback, or drag a screenshot from the bar into a chat. Arrange the controls on each display and add your own with JavaScript mods.

[Quick start](#quick-start) · [All features](#all-features) · [Mods](#mods) · [Build from source](#build-from-source) · [Release notes](https://github.com/liqbyte/Layers/releases/latest)

## Quick start

1. Download the [Windows 11 x64 ZIP](https://github.com/liqbyte/Layers/releases/latest) and extract the whole archive. Keep `mods` next to `layers.exe`.
2. Run `layers.exe` and follow the setup wizard. Try dragging a widget with the middle button, test the rendering mode and choose Yandex Music, Spotify or Windows media controls. DeepL, Yandex Music and web panels use Microsoft Edge WebView2 Runtime.
3. Open **Settings → Overview** for common controls. In **Bar**, choose the screen edge in **Size and position** and the active monitors in **Displays**. Drag the groups of controls into place. Under **Appearance**, pick a theme, material and accent colour.

> [!TIP]
> Want to try Layers alongside the Windows taskbar first? Open PowerShell in the extracted folder and run `.\layers.exe --try`. Windows keeps its shortcuts in this mode. To bring back a hidden Windows taskbar, run `.\layers.exe --restore`.

**Upgrading from an earlier version?** Quit Layers, extract the new archive to a separate folder and run its `layers.exe`. Keep your existing profile. Older builds may miss this release after the repository rename.

## What's new in 1.7

Open **Settings → Mods → Gallery** to try three offline tools. Arrange the active window with Window tools, record laps with Stopwatch or tally items with Counter. Each card shows the panel and requested permissions before you install it.

![Layers 1.7 Mod Center with Window tools, Stopwatch and Counter](docs/images/1.7/gallery-en.png)

Reverse a panel mid-animation and it keeps its momentum. Buttons respond sooner, and the selection marker slides between tabs. Under **Appearance → Glass**, enable **rtx (Beta)** and press the edge of a capsule. The reflection follows the curve as the glass bends. This requires DXR 1.1. Other GPUs keep standard glass. Ultra glass works independently.

<a href="docs/images/1.7/quick-light-en.png"><img src="docs/images/1.7/quick-light-en.png" width="49%" alt="Light theme with the bar at the top"></a> <a href="docs/images/1.7/quick-dark-en.png"><img src="docs/images/1.7/quick-dark-en.png" width="49%" alt="Dark theme with the bar at the bottom"></a>

## Sound and devices

1. Open **Settings → Start and search → Quick search from the keyboard**. Choose **Alt+Space** or **Ctrl+Shift+Space**. The first takes over the window menu shortcut. If registration fails, check **Active shortcut**, choose another combination or press **Retry**. Turn the switch off to release the keys. New profiles start with it off. Start also has a search button.
2. Type `>players` or use **Choose player** in Today or the mini player. Select a row to keep controlling that Windows session across track changes. **Next player** cycles through sessions. **Automatic · Windows choice** follows Windows again. Closing the session or restarting Layers restores Automatic. Apps without Windows media controls may be absent or reject a command. The volume slider can cover an entire app. Choosing a session leaves your Yandex Music or Spotify mod unchanged.
3. Type `>microphone` or open **Win+A → Sound → Communications microphone**. Press **Mute microphone** or **Unmute microphone** to change the default communications input. Wait for confirmation. Apps using other inputs can still pick up sound. The privacy indicator reports access independently. The new tile is last under **More** on a fresh profile. Upgrades keep it hidden on each display. Use **Quick settings → Quick actions** to show or move it.
4. Type `>charge` or click the battery summary in **Win+A**. Connected devices show a percentage when Windows provides one. Under **Today → Notifications**, turn **Low Bluetooth battery** on or off and choose 10, 20 or 30%. Alerts start off with 20% selected. The first reading sets a baseline. A drop to or below the threshold can alert once. A rise to five points above it arms the next alert. Drivers that omit events may only refresh when you open Quick settings or Bluetooth, reconnect or resume.

The search commands open panels. Use a separate press to change a setting. `>sound` still opens Windows sound settings.

## Search, Start folders and file dragging

- Try `ыеуфь` for Steam, `@project` for windows, `>sound` for commands and `timer 15` for a 15-minute timer. Esc clears the query, then closes the panel.
- Hold one pinned app over another until the outline appears, release, type a folder name and press Enter. Drop more apps onto the folder. Use right-click or Shift+F10 and **Ungroup** to restore the individual tiles.
- Under **Settings → Bar → Behaviour**, enable **Show windows when dragging files**. Hold a file over an app icon, then over a preview if needed. Release on the document itself. Esc cancels the gesture. Disable the option to restore the previous drop behaviour.

## Arrange your desktop

Open **Settings → Bar → Capsules** to put the pill at the top or drag it with the middle mouse button. In **Quick settings → Menu layout**, choose how Win+A opens on this display. **Quick actions** lets you move actions in the preview and add mod shortcuts. Try four glass styles in **Appearance → Style**. Press Esc to discard a preview.

To restore the 1.2 layout, choose **In bar** and **Classic**. Select **Original → Apply** for the stock glass or **Show again** to undo the last applied style. Upgrading keeps your choices.

## All features

Select a screenshot to view it at full size. The examples use sample data.

### Apps and windows

<p align="center">
  <a href="docs/images/features/switcher.webp"><img src="docs/images/features/switcher.webp" width="100%" alt="Alt+Tab with three numbered window previews above the Layers taskbar"></a>
</p>

| Action | How it works |
| --- | --- |
| **Launch and search** | Press <kbd>Win</kbd> to find apps, Steam games, files or settings. Try `timer 10`, a calculation, `gh rust` or `yt lo-fi`. Right-click a result to pin it, open its folder or run it as administrator. |
| **Preview and move windows** | Hover over an icon for live previews. Drag a preview across displays, or press <kbd>Esc</kbd> to cancel. Scroll over the icon to change that app’s volume. |
| **Switch windows** | Press <kbd>Alt</kbd> + <kbd>Tab</kbd>, then type to filter. Press a number to jump to a window or <kbd>Delete</kbd> to close it. |
| **Restore a workspace** | Save a layout in **Settings → Controls → Workspaces**. Reopen it from Start to launch missing apps and put windows back in place. Optional shortcuts use <kbd>Alt</kbd> + <kbd>1</kbd> through <kbd>9</kbd>. |

<details>
<summary><strong>See Start, search, window previews and workspaces</strong></summary>

<p align="center">
  <a href="docs/images/features/start.webp"><img src="docs/images/features/start.webp" width="40%" alt="Pinned apps and recently opened files in Start"></a>
  <a href="docs/images/features/search.webp"><img src="docs/images/features/search.webp" width="58%" alt="Notepad search result with options to open, pin or run as administrator"></a>
</p>

<p align="center">
  <a href="docs/images/features/window-preview.webp"><img src="docs/images/features/window-preview.webp" width="59%" alt="A preview of Quick settings above its taskbar icon"></a>
  <a href="docs/images/features/settings-spaces.webp"><img src="docs/images/features/settings-spaces.webp" width="39%" alt="Saving a window layout and enabling workspace shortcuts"></a>
</p>

</details>

### Music, planning and clipboard

<table>
  <tr>
    <td width="44%" align="center" valign="middle"><a href="docs/images/features/home.webp"><img src="docs/images/features/home.webp" width="100%" alt="Today with music, focus presets, tasks and a calendar of upcoming events"></a></td>
    <td width="56%" align="center" valign="middle">
      <a href="docs/images/features/player.webp"><img src="docs/images/features/player.webp" width="100%" alt="Mini player with album art, playback controls and volume"></a><br>
      <a href="docs/images/features/clips-pictures.webp"><img src="docs/images/features/clips-pictures.webp" width="100%" alt="Clipboard history filtered to pictures and screenshots"></a>
    </td>
  </tr>
</table>

| Action | How it works |
| --- | --- |
| **Control playback** | Click the cover for the mini player. Change tracks, adjust volume or mute. Hover over a supported player for media controls. [Spotify or Yandex Music](#mods) can keep playing when you close its panel. |
| **Plan your day** | Click the clock or track title for **Today**. Combine your calendar, tasks, timers, notifications, stash and music. Pick a starting tab, subscribe to an ICS calendar or turn a timed task into an event. |
| **See what just happened** | The centre capsule shows a live equalizer, countdown, next event, volume changes, camera and microphone activity, notifications and one-click login codes. |
| **Reuse a clipping** | Press <kbd>Win</kbd> + <kbd>V</kbd> to search text, links, colours, files and pictures. Press <kbd>Enter</kbd> to paste, <kbd>Ctrl</kbd> + <kbd>P</kbd> to keep an item or <kbd>Ctrl</kbd> + <kbd>Tab</kbd> to filter by type. |
| **Share a screenshot** | Drag it from the bar into a chat or folder. Hover to preview and annotate it, or find it later in clipboard history. |

<details>
<summary><strong>See taskbar alerts, clipboard history and screenshot tools</strong></summary>

<p align="center">
  <a href="docs/images/features/pill-timer.webp"><img src="docs/images/features/pill-timer.webp" width="31%" alt="Focus countdown with a pause button"></a>
  <a href="docs/images/features/pill-next.webp"><img src="docs/images/features/pill-next.webp" width="34%" alt="Upcoming design review in the taskbar"></a>
  <a href="docs/images/features/pill-volume.webp"><img src="docs/images/features/pill-volume.webp" width="32%" alt="Volume indicator at 62 percent"></a>
</p>

<p align="center">
  <a href="docs/images/features/clips.webp"><img src="docs/images/features/clips.webp" width="51%" alt="Clipboard with pinned text and a selected link ready to paste"></a>
  <a href="docs/images/features/shot.webp"><img src="docs/images/features/shot.webp" width="47%" alt="Screenshot preview with controls for drawing, opening, pinning and deleting"></a>
</p>

</details>

### Quick settings and widgets

<p align="center">
  <a href="docs/images/features/quick.webp"><img src="docs/images/features/quick.webp" width="32%" alt="Quick settings with Wi-Fi, Bluetooth, brightness, volume and four actions"></a>
  <a href="docs/images/features/mixer.webp"><img src="docs/images/features/mixer.webp" width="32%" alt="Volume mixer with separate sliders for Explorer and Notepad"></a>
  <a href="docs/images/features/widget-ai.webp"><img src="docs/images/features/widget-ai.webp" width="33%" alt="Sample Claude and Codex session and weekly limits with reset times"></a>
</p>

| Action | How it works |
| --- | --- |
| **Connect devices** | Open <kbd>Win</kbd> + <kbd>A</kbd> or right-click the network icon. Choose a Wi-Fi network or reconnect paired Bluetooth devices. Right-click the speaker to choose an output and mix or mute apps individually. |
| **Edit Quick settings** | Adjust brightness, power mode and night light. Start a snip, pick a colour or toggle Do not disturb. Use the pencil to resize the panel and reorder actions. Right-click a control to hide it, then use **Show again** to bring it back. |
| **Manage the tray** | Press <kbd>Win</kbd> + <kbd>B</kbd> to focus a tray icon. Pin the ones you use, rearrange the group and open the overflow menu for the rest. |
| **Check your desktop** | Add weather, wallpaper, screen time, GitHub activity, CPU, memory, disk and network widgets. Middle-drag a detachable panel to keep it open. Hold <kbd>Shift</kbd> as you release to place it behind your apps. |
| **Track AI usage** | See usage and reset times for Codex, Claude Code, T3 Code or a [custom data source](docs/USER-GUIDE.md#limits-from-anywhere). Optional T3 Code notifications open the thread that needs your attention. |

<details>
<summary><strong>See the Quick settings editor, connections, tray and desktop widgets</strong></summary>

<p align="center">
  <a href="docs/images/features/settings-quickactions.webp"><img src="docs/images/features/settings-quickactions.webp" width="100%" alt="Quick actions editor with controls for each display and a live menu preview"></a>
</p>

<p align="center">
  <a href="docs/images/features/connections.webp"><img src="docs/images/features/connections.webp" width="42%" alt="Internet and Bluetooth controls"></a>
  <a href="docs/images/features/tray-pins.webp"><img src="docs/images/features/tray-pins.webp" width="56%" alt="Choosing which tray icons appear on the bar"></a>
</p>

<p align="center">
  <a href="docs/images/features/weather.webp"><img src="docs/images/features/weather.webp" width="19%" alt="Current weather and a five-day forecast for Kraków"></a>
  <a href="docs/images/features/widget-cpu.webp"><img src="docs/images/features/widget-cpu.webp" width="19%" alt="Processor load and the apps using the most CPU"></a>
  <a href="docs/images/features/widget-github.webp"><img src="docs/images/features/widget-github.webp" width="32%" alt="GitHub contribution history with daily and weekly totals"></a>
  <a href="docs/images/features/widget-network.webp"><img src="docs/images/features/widget-network.webp" width="26%" alt="Network activity chart with download and upload speeds"></a>
</p>

</details>

### Appearance and performance

<p align="center">
  <a href="docs/images/features/desktop.webp"><img src="docs/images/features/desktop.webp" width="100%" alt="Liquid Glass appearance editor with the mini player and Quick settings side by side"></a>
</p>

- **Per-display layouts** — Adjust width, height, spacing, top or bottom placement, auto-hide, floating panels and which open apps appear on each screen. Drag capsules into position, hide individual controls or keep just the icons.
- **Liquid Glass** — Pick a light, dark or automatic theme. Tune tint, blur, refraction, colour fringing and spring motion. Choose the Layers or Prism Start icon and preview the player and Quick settings side by side.
- **Resource modes** — Switch between Quality, Balanced, Performance and Super performance. Compare CPU, GPU, memory and redraw timing in [Graphics and performance](docs/USER-GUIDE.md#choose-a-resource-mode).
- **Setup and accessibility** — Use English, Polish or Russian. Search settings with <kbd>Ctrl</kbd> + <kbd>F</kbd>, pin the window and choose which shortcuts Windows keeps. Layers supports keyboard navigation, screen readers and Windows reduced motion.
- **Updates and recovery** — Check for updates in **Settings → About** or enable automatic installation. Restore the Windows taskbar with `layers.exe --restore`.
- **Extensions and rendering** — Install [mods](#mods) or render a [virtual desktop](docs/HEADLESS.md) to PNG frames with `--headless`. The [sample scene](examples/scene.json) uses simulated apps and widgets.

<details>
<summary><strong>See bar sizing, performance modes, displays and Windows integration</strong></summary>

<p align="center">
  <a href="docs/images/features/settings-bar.webp"><img src="docs/images/features/settings-bar.webp" width="49%" alt="Bar position, width, height and icon size for each display"></a>
  <a href="docs/images/features/settings-resources.webp"><img src="docs/images/features/settings-resources.webp" width="49%" alt="Quality, Balanced, Performance and Super performance rendering modes"></a>
</p>

<p align="center">
  <a href="docs/images/features/settings-displays.webp"><img src="docs/images/features/settings-displays.webp" width="49%" alt="Selecting the displays that show Layers and filtering open apps by screen"></a>
  <a href="docs/images/features/welcome-windows.webp"><img src="docs/images/features/welcome-windows.webp" width="49%" alt="Setup options for the taskbar, Windows key, Alt+Tab and launch at startup"></a>
</p>

</details>

[Keyboard shortcuts](docs/USER-GUIDE.md#what-it-does) · [Privacy and local data](docs/USER-GUIDE.md#privacy) · [Known limits](docs/USER-GUIDE.md#known-limits)

## Mods

Open **Settings → Mods** to enable the included packages, change their options and review permissions.

| Included | Try it |
| --- | --- |
| [**DeepL**](mods/deepl) | Open the translator from the bar and choose a language pair. Press <kbd>Ctrl</kbd> + <kbd>Enter</kbd> to send the text to DeepL, then copy the result. Review the helper permission on first use. |
| [**Focus**](mods/focus) | Start a 25-minute session or choose a five-minute interval. Drag the timer by its title to reposition it. |
| [**Spotify · Spotifast**](https://github.com/crmne/spotifast) | Click the green icon to expand the native player inside Layers. [Setup](docs/USER-GUIDE.md#spotify-in-the-music-pill) requires a Spotify Client ID. Playback requires Premium. |
| [**Yandex Music**](mods/yandex-music) | Click the star, start My Wave and collapse the player. Music continues in the background. |

<details>
<summary><strong>See the DeepL panel</strong></summary>

The example below uses sample text. The included mod has Russian controls. Choose **Перевести** to translate and **Копировать** to copy.

![An example translation from English to Russian in the DeepL mod](docs/images/deepl.png)

</details>

### Mod Center in 1.7

Open search in Start or press **Alt+Space** if enabled. Type `>mods windows`, then open **Window tools**. You can also use **Settings → Mods → Gallery**. Inspect the six-button preview, select **Install**, then **Enable**. Read the prompt and choose **Allow and enable**. Select an application, click the new capsule to the right of your apps, check the window title and choose **Left half**.

Use **Install from ZIP…** for a local package. Updates keep one backup. See [installation, approval and recovery](docs/MODS.en.md#mod-center-in-17).

<a href="docs/images/1.7/windows-en.png"><img src="docs/images/1.7/windows-en.png" width="49%" alt="Preview of six window actions"></a> <a href="docs/images/1.7/grant-en.png"><img src="docs/images/1.7/grant-en.png" width="49%" alt="Permission prompt for Window tools"></a>

In **Installed**, compare versions before replacing a package. Layers keeps one backup of the mod and its settings. You can roll back an update or restore a removed package. Review permissions again when privileged code changes.

### Build a mod

Start with `mod.toml` for placement and settings and `main.js` for events. Layers can draw native controls, host local HTML, open an HTTPS page or run an action on click. You can add a package without rebuilding the shell.

[Build a counter in two files](docs/MODS.en.md) · [HTML example](examples/mods/counter) · [Web example](examples/mods/web-example) · [API types](docs/smooth-mod.d.ts)

<details>
<summary>Earlier demo of core interactions in Layers 1.2</summary>

<p align="center">
  <img src="docs/images/layers-demo.gif" width="100%" alt="Layers 1.2 on Windows 11. Control music, start a timer from search, change the volume, find clipboard items and check CPU, GitHub and network widgets.">
</p>

</details>

## Build from source

Use Windows 11 x64, Rust 1.90 or later, a Windows linker and resource compiler, PowerShell 7 and WebView2 Runtime. Install DXC from the Windows SDK to build the optional DXR shader. For a GNU build, place `WebView2Loader.dll` next to the executable.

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
