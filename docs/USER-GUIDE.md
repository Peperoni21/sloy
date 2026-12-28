# Layers 1.2 for Windows 11

[English README](../README.md) · [Русский README](README.ru.md)

![Layers appearance settings, player, quick controls and taskbar](images/layers-desktop.jpg)

Layers is a native Windows 11 shell based on [Smooth](https://github.com/fursonek/smooth). It can replace the taskbar, Start, Alt+Tab and Quick Settings. This build includes [Liquid Glass](LIQUID-GLASS.md), a [Yandex Music](../YANDEX-MUSIC.md) player, and a [DeepL translator](../mods/deepl) using Microsoft Edge WebView2.

> Download the [Windows 11 x64 release](https://github.com/Peperoni21/sloy/releases/latest) and extract the entire archive. Run `layers.exe --try` to keep the Windows taskbar and shortcuts active while you explore Layers.

## Find a setting

Open **Settings → Overview** to see current values and jump to bar size, appearance, quick settings, displays, startup or shortcuts. Press **Ctrl + F** to search across sections. Each result shows its location. Press **Enter** to open the first match.

**Overview → Run setup** starts the five-step wizard. Choose a language and theme, preview a compact, standard or spacious bar for each display, optionally sign in to Yandex Music and choose Windows integration. The Windows key and Alt+Tab have separate switches. Fresh profiles start quietly with the disk, memory, CPU and AI indicators hidden. Enable those under **Bar → Islands**. Upgrading preserves existing choices.

## Start with a mod

Open **Settings → Mods** and enable **Фокус** (Focus). Click its timer on the bar to start a 25-minute session. The short interval switch changes it to five minutes.

Enable **DeepL** and review the permission to start its helper. The local panel sends text to DeepL when you choose **Translate**.

To try window controls, copy the [window-tools folder](../examples/mods/window-tools) from the examples into the directory shown by **Settings → Mods → Open folder**. Refresh the list, enable the package and review its request to control windows. Select an app, open the mod and check the title before choosing a command.

For a custom panel, start with the [local HTML counter](../examples/mods/counter) or [HTTPS example](../examples/mods/web-example). Start with the [API 1 tutorial](MODS.en.md) or read the [full reference in Russian](MODS.md). The [type definitions](smooth-mod.d.ts) describe the event and response formats.

## What it does

**The bar** has one island per thing: apps, date and weather, memory, processor, disks, network, AI plan limits, GitHub
activity, screen time, wallpaper. Drag islands and apps to reorder them. Icons grow under the pointer, windows show live
previews that can be dragged to where the window should go, a program that wants you turns amber. It appears on every
screen, at the bottom or at the top, with Start and the apps centred between the two edge groups. It can hide by itself, always or only
while a window reaches it: touch the edge of the screen and it comes out from under the pointer, spreading to both
sides.

**Settings → Bar** applies changes immediately.

- **Bar width** sets the span of the row from 50% to 100% of the available screen width. **App group width** changes button spacing from 80% to 160% of the standard spacing. The icons keep their size. Adjust **Bar height** from 34 to 60 logical pixels. Large icons raise the minimum to leave room for window indicators.
- **Shared** applies to displays without custom settings. Choose **Display 2** to customize its bar, placement, islands, details and quick settings. The first edit copies the shared settings for this display. **Use shared settings** clears the display's custom bar and quick settings. Pinned apps, tray pins and widget order stay shared.
- **Settings → Quick settings** lets you change the panel width from 368 to 560 logical pixels and hide individual connection tiles, sliders or background apps. Open **Quick actions** and use the arrows to reorder actions. The first four enabled actions appear immediately. Use the ellipsis for the rest. The pencil in the panel opens the editor for that display.

- **Dimensions → Icons only** keeps app icons and hides the background, Start, dividers, indicators, labels, previews and other widgets. Switch it off to restore your saved layout. For a transparent bar with widgets, switch off **Bar background** instead. Open panels keep their own background.
- **Islands** lets you hide a group or choose its background. Drag a visible group on the bar to move it. Hiding a group preserves its position. You can hide a mod button here and keep the mod enabled.
- **Details** lets you choose individual parts of enabled groups. For example, keep the time and turn off the date, keyboard layout, weather and other status icons. Use **Settings → Home panel → Notifications** for codes, screenshots and notifications.

If you hide the entire bar, run `layers.exe` again while Layers is running to open Settings.

Hover over a player on the bar to play, pause or skip tracks from its window preview. Layers shows the controls the
player offers to Windows when it can match the app to a single media session. Turn off *Settings → Home panel → Music*
to hide these controls.

In **Settings → Bar → Details → Music in the pill**, choose the Yandex Music star, cover, title and artist, and equalizer separately.
Turn off **Current track** to hide all three track details together. Click the cover to open the mini player, or click the
equalizer when the cover is hidden. Click the track title to open the home panel.
In *Settings → Appearance*, choose a theme, material and accent. Select *Side by side* to use the player and
Quick Settings while adjusting the glass. Select it again to hide both. This option appears when the display
has room for 1232 × 690 logical pixels at the current scale.

Choose **Liquid Glass** as the material. **Layers** is the default preset. **Smooth** adds a clear rim, a frosted centre and adjustable colour fringing.
For spring motion on Layers panels, select **Smooth** and **Springy**. Set **Stretch** to control the rebound. The presets and optical controls are also available through **Search settings**.

**It answers to the touch.** Icons give way when pressed and hop when they open something, until its window is there. Buttons
light up from the point of the click, islands rise to meet the pointer. There is a calm style without the bounces, and
three speeds.

**The pill** in the middle shows what matters now: the music with a live sound wave, a running timer, the next event, a
notification, a volume change, a microphone or camera in use, a login code to copy. Click it and it becomes the home panel:

- player with seeking, timer and focus mode;
- stash: the last things you copied, and files you dropped on the pill, ready to be dragged out again into any program;
- to-do list, notifications, calendar. “Dentist at 3 pm tomorrow” is enough to add an event.

Scroll over an app icon to adjust that app's volume. The mini player has a volume slider and mute button. It uses the current player's audio session when Windows provides one. Otherwise, it controls system volume.

Select the calendar's month and year to jump to a different month. Choose the date style under **Settings → General**.

**What you copied** opens with <kbd>Win</kbd>+<kbd>V</kbd>: texts, links, colours, files, and pictures you can actually see.
Type to search, arrows to choose, and <kbd>Enter</kbd> puts it right where you were typing. What you use often can be kept for good.

**A screenshot** flies into the pill and waits there for a few seconds. Drag it straight into a chat or a folder, or point at it for a
closer look and draw on it. If you do nothing, it goes away by itself, and is in the list if you need it later.

**Start and search** open with the Windows key: apps, Steam games, settings, files, sums, a few words with a meaning
of their own (`timer 10`, `yt lo-fi`, `gh rust`), and the web. A right click on an app pins it, runs it as administrator, shows where
its file is, or uninstalls it.

**Alt+Tab** shows live windows. Type to filter, press a number to jump, Delete to close.

To save the positions of visible windows, open **Settings → Controls → Workspaces**, name the layout and select **Save**.
Choose **Open** beside the layout or search for it in Start. Layers repositions open windows and launches apps for missing windows. If a display is disconnected, its windows move to an available display. Each workspace stores app IDs, monitor IDs and positions.

**AI plan limits** of all your accounts are one small mark on the bar, a ring for each that empties as the plan is used,
quiet until little is left. A click shows how much of every limit is left, when it starts over, and whether it will last at
this pace. The numbers come from what other programs keep on your computer: [T3 Code](https://github.com/pingdotgg/t3code)
(every account you use in it), Claude Code, Codex, or [any file or address of your own](#limits-from-anywhere).

**Agents.** If you let several of them work in T3 Code, the pill can tell you when one is done, has a question or needs your
permission, and a click opens that thread. Off until you switch it on under *Notifications*.

**Quick settings** hold Wi-Fi, Bluetooth, sound output, a volume for every app, brightness (external monitors too), power
mode, colour picker, night light, and the icons other programs keep in the notification area.

Open **Bluetooth** and select **Connect** next to a paired device. Layers checks the connection status every half second
while the list is open. Use **Devices** to open Windows Settings for pairing.

Colours follow the wallpaper. There is a dark and a light theme, English, Polish and Russian, keyboard control everywhere, names
and values for screen readers, and no movement when Windows is told to show no animations.

| Keys | |
|---|---|
| <kbd>Win</kbd> | Start and search |
| <kbd>Win</kbd>+<kbd>1</kbd>…<kbd>9</kbd> | that app on the bar; with <kbd>Shift</kbd> a new window |
| <kbd>Win</kbd>+<kbd>A</kbd> | quick settings |
| <kbd>Win</kbd>+<kbd>B</kbd> | focus the first notification-area icon in quick settings. Use the arrows to choose one and <kbd>Shift</kbd>+<kbd>F10</kbd> or the Menu key to open its menu |
| <kbd>Win</kbd>+<kbd>V</kbd> | what you copied; <kbd>Ctrl</kbd>+<kbd>Enter</kbd> copies it without pasting, <kbd>Ctrl</kbd>+<kbd>P</kbd> keeps it, <kbd>Ctrl</kbd>+<kbd>Tab</kbd> shows only pictures, texts or files |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> | windows |
| <kbd>Alt</kbd>+<kbd>1</kbd>…<kbd>9</kbd> | saved layouts once **Workspace shortcuts** is enabled |
| middle click on an app | new window by default. Turn on *Settings → Bar → Behaviour → Apps → Middle-click to close an app* to close all its windows instead |
| drag a window's preview | move the window there, also to another screen; <kbd>Esc</kbd> puts it back |
| right click | menu; <kbd>Shift</kbd>+right click on a notification-area icon to pin it, unpin it or end its program |

Each of these can be handed back to Windows in the settings.

Start and search float in the centre. Turn on *Settings → Bar → Behaviour → Floating panels* to float quick settings, Yandex Music and other panels without moving the bar icons.
If the bar is at the top, panels open below it. Turn the switch off to let the islands expand again.

Under *Settings → Bar → Displays*, choose the monitors that show the bar. With a bar on every screen, *Open apps* below it chooses
whether each shows all open apps or only those with a window on that screen.

To keep a notification-area icon on the bar, open quick settings and choose *Pin icons* beside *In the background*.
You can also use *Settings → Bar → Islands → Tray icons*. Pinned icons appear together while their apps are running.
Drag the group to move it. When space runs out, select the count to see the rest in quick settings.

## Restoring the Windows taskbar

- What the taskbar was like is written down **before** it is hidden.
- A second, tiny process waits for the first. When Layers quits, crashes or is killed, even together with its process tree, that one
  puts the taskbar back. After a crash it also starts Layers again, unless it had been running for less than a minute.
- No system file is touched, nothing is injected into other programs, no administrator rights are needed.
- If all else fails: `layers.exe --restore`.

## Getting it

Extract the full Layers package. Keep `mods` beside `layers.exe` and include `WebView2Loader.dll` for Windows GNU builds.

**Settings → Mods** lets you toggle a package, change its options, review permissions and load new packages. See the [API guide](MODS.en.md), [editor types](smooth-mod.d.ts), [examples](../examples/mods) and [agent instructions](../AGENTS.md). Pass the folder path to `layers.exe --check-mods <folder>` to validate its packages without running their code.

The first launch opens a setup wizard with a desktop preview, a Yandex Music sign-in screen and Windows integration choices. Open **Settings → General → Startup and Windows → Setup wizard** to run it again. The same page has the sound switch.

```
layers.exe              start Layers
layers.exe --try        keep the Windows taskbar and shortcuts active
layers.exe --setup      open the setup wizard
layers.exe --install    install Layers and add a shortcut
```

To build it yourself, get [Rust](https://rustup.rs) and the
Visual Studio C++ build tools. Run `cargo build --release --locked --workspace` followed by `./packaging/Stage-Mods.ps1` in PowerShell 7. The program and its mod packages will be in `target\release`.

`--quit` ends it, and `--uninstall` (or *Installed apps* in Windows) removes it. Settings, to-dos and the rest live in
`%LOCALAPPDATA%\Layers` on a fresh install. If that folder is missing, Layers reuses an existing profile in `%LOCALAPPDATA%\SLOY` or `%LOCALAPPDATA%\Smooth` to preserve settings and the Yandex Music session. `SLOY_HOME` selects a separate profile.

Needs Windows 11 on x64.

Under **Settings → About**, choose **Update now** to restart with the new version. **Install updates automatically** downloads the archive in the background and applies it on the next launch. Automatic installation is off by default. Layers updates the executable and bundled mods together.

## Privacy

Only approve a helper EXE if you trust its author. Approved helpers run with your Windows account permissions. Sites in third-party mods use separate WebView2 profiles. See [permissions](MODS.md) for what each mod can access.

The player can load music.yandex.ru on hover and stores its WebView2 sign-in data in the YandexMusic profile folder. You can turn preloading off in **Settings → Mods**. Other online features use these services when configured.

| | |
|---|---|
| Weather | what you type to find your town, then its coordinates, to [Open-Meteo](https://open-meteo.com) |
| GitHub activity | your public contributions page, once you enter a user name |
| Calendars | the `.ics` addresses you add |
| AI plan limits | the `https://` addresses you add, if any |

Login codes are found by looking at notifications on your computer, and stay there. The clipboard list, pictures included, is
a folder on your computer and nothing else. It can be switched off, and leaves out what password managers mark as private. AI plan limits come from files T3 Code and Codex keep on your computer and from the
status line of Claude Code, which you can connect in the settings; Layers never signs in anywhere for them. The pictures of
people in notifications come from the list of notifications Windows keeps.

## Limits from anywhere

*Settings → AI limits → Something else* takes the path of a JSON file or an `https://` address. Whatever can write this
can put a limit on the bar:

```json
{
  "name": "Budget",
  "windows": [{ "label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200 }]
}
```

`used` is a percentage unless there is an `of`. `resets_at` is a date or Unix seconds, `minutes` is how long the limit runs; both
may be left out. For several accounts, give a list of these, or `{"accounts": [...]}`. The file is read again every few minutes.

## Known limits

- Virtual desktops and Win+Tab stay with Windows.
- Night light and casting have no public interface, so those tiles open the page Windows has for them.
- While a program that runs as administrator is in front, Windows keeps its keys from normal programs, so the Windows key and
  Alt+Tab behave as usual there.
- Some parts have only been tested with made-up data, because the computer they were written on does not have the hardware:
  battery, laptop brightness, joining a Wi-Fi network.
- Not tried at all: touch screens, input method editors, games in exclusive full screen, ARM64.

## The code

| | |
|---|---|
| [`crates/motion`](../crates/motion) | springs that can be interrupted at any moment |
| [`crates/shapes`](../crates/shapes) | colours, palettes from a wallpaper, rectangles |
| [`crates/compose`](../crates/compose) | glass, shadows, text and springs on the Windows compositor |
| [`crates/core`](../crates/core) | everything decided without asking Windows; fully unit-tested |
| [`crates/platform`](../crates/platform) | windows, sound, media, notifications, network, taskbar |
| [`crates/shell`](../crates/shell) | the program |

[docs/DESIGN.md](DESIGN.md) explains how it works and why. [CONTRIBUTING.md](../CONTRIBUTING.md) says how to change it.
The original project film and banner were made with code. See [`film`](../film).

## Licence

The program is free software under the [GNU GPL, version 3](../LICENSE). `motion`, `shapes` and `compose` can be used in anything, under
MIT or Apache 2.0. Weather data by [Open-Meteo](https://open-meteo.com), CC BY 4.0.

Layers is an independent project, not affiliated with or endorsed by Microsoft. Windows is a trademark of Microsoft.
