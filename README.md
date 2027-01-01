<p align="center">
  <a href="docs/README.ru.md"><strong>Русский</strong></a> ·
  <a href="#get-the-look">Get the look</a> ·
  <a href="#mods">Mods</a> ·
  <a href="docs/USER-GUIDE.md">Guide</a>
</p>

<p align="center">
  <a href="#get-the-look">
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/features/layers-still.webp">
      <source type="image/webp" srcset="docs/images/features/layers.webp">
      <img src=".github/layers.gif" width="100%" alt="Layers for Windows 11. Search for Spotify, switch to Yandex Music, change the glass bar’s colours and size, and add mods.">
    </picture>
  </a>
</p>

<p align="center">
  <strong>Layers replaces the Windows 11 taskbar.</strong><br>
  Keep music at the top, apps at the bottom and a different layout on each screen.
</p>

<p align="center">
  <a href="https://github.com/liqbyte/Layers/releases/download/1.7.0/Layers-1.7.0-Win11-x64.zip"><img src="docs/images/download-en.png" alt="Download Layers 1.7.0 for Windows 11 x64 (ZIP)" width="276"></a><br>
  <a href="https://github.com/liqbyte/Layers/releases/latest">Latest release</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#build-from-source">Build</a>
</p>

## Quick start

1. Download [Layers 1.7.0 for Windows 11 x64](https://github.com/liqbyte/Layers/releases/download/1.7.0/Layers-1.7.0-Win11-x64.zip) and **extract the entire ZIP**. Keep the `mods` folder next to `layers.exe`.
2. Run **`layers.exe`**. The setup wizard lets you choose a layout, a music player and which shortcuts Windows keeps. The interface is available in English, Polish and Russian.
3. Hover over an app to preview its windows. Scroll over the same icon to change just that app’s volume.

> [!TIP]
> Open PowerShell in the extracted folder to try Layers alongside the Windows taskbar.<br>
> `.\layers.exe --try` keeps the Windows taskbar and shortcuts active.<br>
> `.\layers.exe --restore` brings back a hidden Windows taskbar.

<details>
<summary>Upgrading, WebView2 and music accounts</summary>

- **Upgrading** — Quit Layers, extract the new ZIP to a fresh folder and run its `layers.exe`. Keep your profile. Older builds may miss the update after the repository rename.
- **Web panels** — Yandex Music, DeepL and web panels use Microsoft Edge WebView2 Runtime.
- **Music** — Choose Windows media controls to use an existing player. The built-in [Spotify client](docs/USER-GUIDE.md#spotify-in-the-music-pill) needs a Client ID and Premium for playback. You can sign in to [Yandex Music](YANDEX-MUSIC.md) from the music panel.

</details>

## Get the look

<p align="center">
  <a href="docs/images/features/ice-player.webp"><img src="docs/images/features/ice-player.webp" width="49%" alt="Light glass with the music player open below a top taskbar"></a>
  <a href="docs/images/features/ice-quick-en.webp"><img src="docs/images/features/ice-quick-en.webp" width="49%" alt="Dark glass with Quick settings open above a bottom taskbar"></a>
</p>

<p align="center">
  <a href="docs/images/features/ice-light.jpg">Light wallpaper</a> ·
  <a href="docs/images/features/ice-dark.jpg">Dark wallpaper</a> ·
  <a href="docs/images/features/ice-desktop-en.webp">See the settings</a>
</p>

To recreate the demo, open **Settings** and try these values. Press <kbd>Ctrl</kbd> + <kbd>F</kbd> to find any control.

| Where | What to set |
| --- | --- |
| **Appearance → Style** | Pick **Liquid Glass** and **Layers**. Set refraction to **96%**. Try **17%** glass tint for light mode or **51%** for dark mode. |
| **Appearance → Glass** | Turn on **Ultra glass**. Look at the bar where it crosses a bright line on the wallpaper to see the refraction. |
| **Bar → Size and position** | Set the bar to **54 px**, icons to **32 px** and app group width to **110%**. Turn on **Magnify icons**. |
| **Start and search → Start icon** | Choose **Prism** for the three glass layers. |

If the bar looks solid, select **Quality** or **Balanced** in [Graphics and performance](docs/USER-GUIDE.md#choose-a-resource-mode) and check Windows transparency effects. The optional **rtx (Beta)** reflections require DXR 1.1. You can use Ultra glass without them.

## All features

| Try this | What happens |
| --- | --- |
| **Find a window** | Press <kbd>Alt</kbd> + <kbd>Tab</kbd>, then type its name. Press a number to switch to a preview. |
| **Search from Start** | Try `@project` for open windows, `timer 15` for a countdown or `>players` to choose which music app to control. |
| **Move the player** | Under **Bar → Capsules**, set the pill to **Floating**. Drag it with the middle mouse button, then click the album cover for playback controls. |
| **Send a screenshot** | Drag it from the bar into a chat. Use <kbd>Win</kbd> + <kbd>V</kbd> to find it again in clipboard history. |
| **Save a desk layout** | Save a workspace in **Settings → Controls → Workspaces**. Reopen it from Start to put windows back on the right displays. |
| **Make a widget stay put** | Middle-drag a detachable panel. Hold <kbd>Shift</kbd> as you release it to keep it behind other windows. |

<details>
<summary><strong>Apps, Start folders and window previews</strong></summary>

![Layered window switcher with numbered previews](docs/images/features/switcher.webp)

<a href="docs/images/features/start.webp"><img src="docs/images/features/start.webp" width="40%" alt="Start with pinned apps"></a>
<a href="docs/images/features/search.webp"><img src="docs/images/features/search.webp" width="58%" alt="Search results and actions for Notepad"></a>

- Hold one pinned app over another until the outline appears. Release, name the folder and press Enter. Right-click it and choose **Ungroup** to undo.
- In **Bar → Behaviour**, enable **Show windows when dragging files**. Drag a file over an app, pause on a preview, then drop it into the document.
- To search without opening Start, enable **Alt+Space** or **Ctrl+Shift+Space** in **Start and search**. Quick search is off on new profiles.

[Window previews](docs/images/features/window-preview.webp) · [Workspaces](docs/images/features/settings-spaces.webp) · [More search commands](docs/USER-GUIDE.md#search-start-folders-and-file-dragging)

</details>

<details>
<summary><strong>Music, Today, clipboard and screenshots</strong></summary>

<a href="docs/images/features/home.webp"><img src="docs/images/features/home.webp" width="41%" alt="Today with music, tasks, timers and upcoming events"></a>
<a href="docs/images/features/clips-pictures.webp"><img src="docs/images/features/clips-pictures.webp" width="57%" alt="Clipboard history filtered to images"></a>

Click the clock for **Today**. See tasks, timers, notifications and events together, or subscribe to an ICS calendar. The centre capsule can show the [next event](docs/images/features/pill-next.webp), a [countdown](docs/images/features/pill-timer.webp), camera or microphone activity and one-click login codes.

In clipboard history, use **Ctrl+Tab** to filter by type, **Ctrl+P** to keep an item and **Enter** to paste. Hover over a screenshot to [annotate it](docs/images/features/shot.webp).

[Move the player](docs/USER-GUIDE.md#move-music-away-from-the-bar) · [Spotify setup](docs/USER-GUIDE.md#spotify-in-the-music-pill) · [Clipboard history](docs/images/features/clips.webp)

</details>

<details>
<summary><strong>Quick settings, devices and desktop widgets</strong></summary>

<a href="docs/images/features/quick.webp"><img src="docs/images/features/quick.webp" width="32%" alt="Custom Quick settings"></a>
<a href="docs/images/features/mixer.webp"><img src="docs/images/features/mixer.webp" width="32%" alt="Volume mixer with per-app controls"></a>
<a href="docs/images/features/widget-ai.webp"><img src="docs/images/features/widget-ai.webp" width="33%" alt="Sample session and weekly AI usage limits"></a>

- **Win+A** opens Wi-Fi, Bluetooth, sound and brightness. Use the pencil to resize the menu, reorder actions or add mod shortcuts. Right-click the speaker for the per-app mixer.
- Type `>microphone` or `>charge` in search to open controls for the communications microphone or see battery readings from supported devices. Confirm changes in the panel.
- **Win+B** focuses the system tray. Pin and rearrange icons, add [weather](docs/images/features/weather.webp), [GitHub activity](docs/images/features/widget-github.webp), CPU, memory, disk or network widgets, or track [AI usage](docs/USER-GUIDE.md#limits-from-anywhere).

[Edit Quick settings](docs/USER-GUIDE.md#customize-wina) · [Sound and devices](docs/USER-GUIDE.md#sound-and-devices-in-16) · [Tray icons](docs/images/features/tray-pins.webp)

</details>

<details>
<summary><strong>Displays, accessibility and performance</strong></summary>

<a href="docs/images/features/settings-bar.webp"><img src="docs/images/features/settings-bar.webp" width="49%" alt="Adjusting icon size and bar width"></a>
<a href="docs/images/features/settings-displays.webp"><img src="docs/images/features/settings-displays.webp" width="49%" alt="Choosing displays and filtering apps"></a>

Choose a top or bottom edge, auto-hide, spacing and visible controls for each display. Drag groups on the bar to rearrange them. Layers supports keyboard navigation, screen readers and Windows reduced motion.

[Compare rendering modes](docs/USER-GUIDE.md#choose-a-resource-mode) · [Bar settings](docs/USER-GUIDE.md#customize-the-bar) · [Render a virtual desktop](docs/HEADLESS.md)

</details>

<sub>The animation uses Layers panels with sample data and added lighting. The screenshots show the native interface.</sub>

## Mods

**Settings → Mods** includes [DeepL](mods/deepl), [Focus](mods/focus), [Spotify via Spotifast](docs/USER-GUIDE.md#spotify-in-the-music-pill) and [Yandex Music](mods/yandex-music). Open **Gallery** to preview **Window tools**, **Stopwatch** and **Counter** offline. Review permissions before enabling a package.

<details>
<summary>See the gallery and install a mod</summary>

![Mod Center with three offline tools](docs/images/1.7/gallery-en.png)

Try `>mods windows` in search. Open **Window tools**, preview its actions, select **Install** and then **Enable**. Read the [permission prompt](docs/images/1.7/grant-en.png). With permission granted, pick a window, open the new capsule and choose **Left half**.

Use **Install from ZIP…** for local packages. Under **Installed**, you can compare versions, roll back an update or restore a removed package. [Installation and recovery](docs/MODS.en.md#mod-center-in-17)

</details>

### Build a mod

Start with two files. `mod.toml` defines the button, placement and settings. `main.js` handles events. Layers can draw native controls, host local HTML, open a web panel or run an action on click.

[Build a counter](docs/MODS.en.md#create-the-package) · [HTML example](examples/mods/counter) · [Web example](examples/mods/web-example) · [API types](docs/smooth-mod.d.ts)

## Build from source

Use Windows 11 x64, Rust 1.90 or later, a Windows linker and resource compiler, PowerShell 7 and WebView2 Runtime. Install DXC from the Windows SDK for the optional DXR shader. GNU builds also need `WebView2Loader.dll` next to the executable.

```powershell
cargo test --locked --workspace
cargo build --locked --release --workspace
./packaging/Stage-Mods.ps1 -Profile release
./target/release/layers.exe --check-mods | Out-Host
```

The staged app is in `target/release`. Run `./packaging/Build-Mods.ps1 -Name Layers-Local` for a ZIP with mods, documentation and sources. When building from `source.zip`, copy the matching DeepL helper from the Windows archive into `mods/deepl/bin` or build it with `./tools/deepl/build.ps1 -Sdk <path to the WebView2 SDK>`.

---

[Shortcuts](docs/USER-GUIDE.md#what-it-does) · [Privacy](docs/USER-GUIDE.md#privacy) · [Known limits](docs/USER-GUIDE.md#known-limits) · [Contributing](CONTRIBUTING.md) · [All releases](https://github.com/liqbyte/Layers/releases)

Based on [Smooth](https://github.com/fursonek/smooth) · [GPL-3.0](LICENSE) · The `motion`, `shapes` and `compose` libraries are available under MIT or Apache 2.0.
