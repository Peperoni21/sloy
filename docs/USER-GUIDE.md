# Layers 1.7.0 for Windows 11

[English README](../README.md) · [Русский README](README.ru.md)

![Layers appearance settings, player, quick controls and taskbar](images/layers-desktop.jpg)

Layers is a native Windows 11 shell based on [Smooth](https://github.com/fursonek/smooth). It can replace the taskbar, Start, Alt+Tab and Quick Settings. This build includes [Liquid Glass](LIQUID-GLASS.md), [Spotify via Spotifast](#spotify-in-the-music-pill), a [Yandex Music](../YANDEX-MUSIC.md) player, and a [DeepL translator](../mods/deepl) using Microsoft Edge WebView2.

> Download the [Windows 11 x64 release](https://github.com/liqbyte/Layers/releases/latest) and extract the entire archive. Run `layers.exe --try` to keep the Windows taskbar and shortcuts active while you explore Layers.

## Sound and devices in 1.6

1. Open **Settings → Start and search → Quick search from the keyboard**. Choose **Alt+Space** or **Ctrl+Shift+Space**. The first takes over the window menu shortcut. If registration fails, check **Active shortcut**, choose another combination or press **Retry**. Turn the switch off to release the keys. New profiles start with it off. Start also has a search button.
2. Type `>players` or use **Choose player** in Today or the mini player. Select a row to keep controlling that Windows session across track changes. **Next player** cycles through sessions. **Automatic · Windows choice** follows Windows again. Closing the session or restarting Layers restores Automatic. Apps without Windows media controls may be absent or reject a command. The volume slider can cover an entire app. Choosing a session leaves your Yandex Music or Spotify mod unchanged.
3. Type `>microphone` or open **Win+A → Sound → Communications microphone**. Press **Mute microphone** or **Unmute microphone** to change the default communications input. Wait for confirmation. Apps using other inputs can still pick up sound. The privacy indicator reports access independently. The new tile is last under **More** on a fresh profile. Upgrades keep it hidden on each display. Use **Quick settings → Quick actions** to show or move it.
4. Type `>charge` or click the battery summary in **Win+A**. Connected devices show a percentage when Windows provides one. Under **Today → Notifications**, turn **Low Bluetooth battery** on or off and choose 10, 20 or 30%. Alerts start off with 20% selected. The first reading sets a baseline. A drop to or below the threshold can alert once. A rise to five points above it arms the next alert. Drivers that omit events may only refresh when you open Quick settings or Bluetooth, reconnect or resume.

The search commands open panels. Use a separate press to change a setting. `>sound` still opens Windows sound settings.

## Search, Start folders and file dragging

- Try `ыеуфь` for Steam, `@project` for windows, `>sound` for commands and `timer 15` for a 15-minute timer. Esc clears the query, then closes the panel.
- Hold one pinned app over another until the outline appears, release, type a folder name and press Enter. Drop more apps onto the folder. Use right-click or Shift+F10 and **Ungroup** to restore the individual tiles.
- Under **Settings → Bar → Behaviour**, enable **Show windows when dragging files**. Hold a file over an app icon, then over a preview if needed. Release on the document itself. Esc cancels the gesture. Disable the option to restore the previous drop behaviour.

## Find a setting

Open **Settings → Overview** to see current values and jump to bar size, appearance, quick settings, displays, startup or shortcuts. Press **Ctrl + F** to search across sections. Each result shows its location. Press **Enter** to open the first match.

**Overview → Run setup** starts the seven-step wizard. Choose your language, practice the controls, test the rendering mode, pick a theme, preview bar sizes, select a player and set Windows integration. In the practice desktop, hold down the mouse wheel and drag Focus. Click the speaker for Quick settings, right-click it for the mixer and click the clock for Today. Selecting a hint demonstrates the action. Turn off startup sounds on the first page to silence the practice cues. The Windows key and Alt+Tab have separate switches. Fresh profiles start quietly with the disk, memory, CPU and AI indicators hidden. Enable those under **Bar → Capsules**. Upgrading preserves existing choices.

## Move music away from the bar

Select a display in **Settings → Bar → Capsules → Pill position**. **Top centre** reserves space below a top bar. With **Floating**, drag a free part of the pill with the middle mouse button. Release to save or press Esc to cancel. Right-click a separate pill to reset its position or return it to the bar. Its place in the row is remembered.

Choose **Always**, **On events** or **At the edge**. With the last option, pause at the centre of the top edge for a quarter of a second. The pill stays while you use it. Volume feedback temporarily takes priority over a timer. An open player stays open.

## Customize Win+A

In **Quick settings → Menu layout → Quick settings style**, choose **Classic**, **Compact view** or **Tiles**. Drag a vertical slider up to raise the value. Brightness requires support on this display. Battery levels come from connected Bluetooth devices that report them. Use **More** for extra actions and the pencil to edit the menu.

In **Quick settings → Quick actions**, turn on **Edit tiles** and drag an action in the preview. Esc cancels the drag. The up and down buttons also work with Tab and Enter. Tiles can span one or two of the four columns. The other views remember these widths. Add shortcuts to enabled mods under **Mod shortcuts**. Turning a mod off hides its shortcut until you turn it back on.

The first change on a display copies shared settings. **Use shared settings** removes that display's overrides for both the bar and Win+A. **Reset entire menu** also removes shortcuts for the selected layout. For the 1.2 layout, just select **In bar** and **Classic**. Both are the defaults when upgrading from 1.2.

## Try a style on all displays

Choose **Appearance → Style** and select **Original**, **Crystal**, **Frost** or **Focus**. The preview respects Windows transparency, motion preferences and the current resource mode. **Cancel**, Esc or closing settings discards the preview. **Apply** changes glass and motion parameters on all displays. **Show again** restores the previous style during this session until you edit those parameters manually. Your layout, font, theme, scale and resource mode stay as you set them. **Original** restores the standard 1.2 glass.

## Choose a resource mode

Use step 3 of setup or **Settings → Graphics and performance**. New profiles start in **Balanced**. An existing profile without a saved choice keeps **Quality**.

| Mode | Rendering | Bar counters | WebView2 preload |
|---|---|---|---|
| Quality | Selected material, full configured Liquid Glass rate | Every 2 s | After 120 ms |
| Balanced | Liquid Glass up to 120 Hz by default | Every 3 s | After 350 ms |
| Performance | Solid surface with depth, rim and animations | Every 5 s | On click |
| Super performance | Flat opaque surface without shadows, lenses or motion | Every 5 s | On click |

Lower display and manual rates still apply. The two lighter modes temporarily override your selected material. Changing back restores your optics. Windows transparency and reduced-motion preferences take priority. A mod must allow preloading. Opening a web panel on the first click may take longer. Detailed system widgets refresh once a second in every mode.

Setup automatically measures redraws for three seconds after a brief warm-up. It combines CPU thread count, physical memory, power status and the current mode’s sample to suggest a mode. The recommendation is optional. Select a card to apply and retest, or continue with the current setting.

For a detailed comparison in Settings, choose a mode, allow one second for it to settle and move the pointer across the bar for three seconds. Compare the same gesture with the same windows open. The cards show average GPU and CPU utilization, dedicated VRAM, private memory, content redraws per second and the 95th percentile of CPU time to prepare a redraw. Static content can read 0 FPS while Windows continues to composite the scene. The sample includes Layers, mod workers and their WebView2 processes. Missing GPU counters appear as a dash. If processes enter or leave during measurement, retry after they settle. Leaving the page clears the measurements.

## Spotify in the music pill

Choose **Spotify** on the Music page in setup or enable **Spotify · Spotifast** in **Settings → Mods**. Click the green icon in the pill to open the native [Spotifast](https://github.com/crmne/spotifast) client inside Layers. Closing the panel keeps the client running. Reopening it brings back the same window. Choosing Yandex Music or disabling the Spotify mod ends this client session. Turn off both built-in players to keep only Windows media controls.

1. Choose **Open Spotifast**. To obtain your Client ID, register an app in the [Spotify developer dashboard](https://developer.spotify.com/dashboard) with Web API enabled and the exact redirect URI `http://127.0.0.1:8989/login`. Registration and playback require Spotify Premium.
2. Paste the Client ID into Spotifast and approve access in your browser. You can reopen the panel from the pill after returning to Layers.
3. For local listening, choose playback on this computer in Spotifast’s device menu and complete its separate approval. See [Spotifast’s instructions](https://github.com/crmne/spotifast#start-listening).

## Customize the bar

Right-click a capsule and choose **Hide entire capsule**. Use **Show again** to undo this immediately, or **Settings → Bar → Capsules** to restore it later. The mod stays installed. Choose **Settings → Start and search → Start icon** to switch between Layers and Prism.

Drag Settings or a detachable widget with the middle mouse button. In Settings, the pin button keeps the window open in place. Press it again to return to the centre. Use **Ctrl+F** to search and **Esc** to return from a result to the query. Hold **Shift** when releasing to place it just above the desktop, behind regular windows. Right-click its header to switch between **Pin to desktop** and **Keep above windows**. This changes the layer for that widget only, until it closes. Short gaps between capsules keep a dimmer Liquid Glass highlight while letting clicks through.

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
- **Shared** applies to displays without custom settings. Choose **Display 2** to customize its bar, placement, islands, details and quick settings. The first edit copies the shared settings for this display. **Use shared settings** asks for confirmation before clearing the display's custom bar and quick settings. Pinned apps, tray pins and widget order stay shared.
- **Settings → Quick settings** lets you change the panel width from 368 to 560 logical pixels and hide individual connection tiles, sliders or background apps. Open **Quick actions** and use the arrows to reorder actions. The first four enabled actions appear immediately. Use the ellipsis for the rest. Right-click a control to remove it and choose **Show again** to undo the change. The pencil opens the editor for that display. Click an item in the preview to hide it.

- **Size and position → Icons only** keeps app icons and hides the background, Start, dividers, indicators, labels, previews and other widgets. Switch it off to restore your saved layout. For a transparent bar with widgets, switch off **Bar background** instead. Open panels keep their own background.
- **Capsules** lets you hide a group or choose its background. Drag a visible group on the bar to move it. Hiding a group preserves its position. You can hide a mod button here and keep the mod enabled.
- **Capsule controls** lets you choose individual parts of enabled groups. For example, keep the time and turn off the date, keyboard layout, weather and other status icons. Use **Settings → Today → Notifications** for codes, screenshots and notifications.

If you hide the entire bar, run `layers.exe` again while Layers is running to open Settings.

Hover over a player on the bar to play, pause or skip tracks from its window preview. Layers shows the controls the
player offers to Windows when it can match the app to a single media session. Turn off *Settings → Today → Contents → Music*
to hide these controls.

In **Settings → Bar → Capsule controls → Music in the pill**, choose the Yandex Music star or Spotify icon, cover, title and artist, and equalizer separately.
Turn off **Current track** to hide all three track details together. Click the cover to open the mini player, or click the
equalizer when the cover is hidden. Click the track title to open Today.
In *Settings → Appearance*, choose a theme, material and accent. Select *Side by side* to use the player and
Quick Settings while adjusting the glass. Select it again to hide both. This option appears when the display
has room for 1232 × 690 logical pixels at the current scale.

Choose **Liquid Glass** as the material. **Layers** is the default preset. **Smooth** adds a clear rim, a frosted centre and adjustable colour fringing.
For spring motion on Layers panels, select **Smooth** and **Springy**. Set **Stretch** to control the rebound. The presets and optical controls are also available through **Search settings**.

Under **Appearance → Glass**, try **rtx (Beta)** with Liquid Glass on a DXR 1.1 GPU. Press near the curved edge of a capsule to see the reflection follow the indentation. **Ultra glass** works independently. If hardware tracing is unavailable, Layers keeps the selected standard optics. You can turn tracing off to reduce GPU work.

Under **Appearance → Motion**, **Speed** adjusts the duration of panel, hover and selection changes. **Glass frame rate** controls how often the glass is drawn. Select **Calm** to remove the bounce or turn off **Interface animations** for immediate changes. Layers also honours the Windows animation setting.

**It answers to the touch.** Icons give way when pressed and hop when they open something, until its window is there. Buttons
light up from the point of the click, islands rise to meet the pointer. There is a calm style without the bounces, and
three speeds.

**The pill** in the middle shows what matters now: the music with a live sound wave, a running timer, the next event, a
notification, a volume change, a microphone or camera in use, a login code to copy. Click the clock or the greeting to open **Today**. The player, focus timer, calendar, tasks, notifications and stash can share this panel.

**Settings → Today → Contents → Open on tab** selects the first visible tab. The default is **To do**. Hiding the stash tab leaves clipboard history unchanged. Use the ellipsis to review how many items will be cleared. Clearing notifications also clears them in Windows.

Select **All events** to see a full day. A task with a recognised time shows a calendar hint before you submit it. Choose **Keep as task** to preserve the text in your to-do list.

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

Right-click the **speaker** on the bar for the volume mixer. Select headphones or speakers under **Play through**. The first slider adjusts the overall level. Each app has its own slider and a clickable icon to mute or unmute it.

Right-click the **network icon** for **Internet and Bluetooth**. Select a row to choose a network or paired device. The switch on its right turns the radio on or off. The buttons below open Windows settings for networking and Bluetooth. A left click on either status icon still opens Quick settings.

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

Start and search float in the centre. Turn on *Settings → Bar → Behaviour → Floating panels* to float quick settings, the music player and other panels without moving the bar icons.
If the bar is at the top, panels open below it. Turn the switch off to let the islands expand again.

Under *Settings → Bar → Displays*, choose the monitors that show the bar. With a bar on every screen, *Open apps* below it chooses
whether each shows all open apps or only those with a window on that screen.

To keep a notification-area icon on the bar, open quick settings and choose *Pin icons* beside *In the background*.
You can also use *Settings → Bar → Capsules → Tray icons*. Pinned icons appear together while their apps are running.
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

The first launch opens a setup wizard with a desktop preview, an optional player sign-in screen and Windows integration choices. Open **Settings → General → Startup and Windows → Setup wizard** to run it again. The same page has the sound switch.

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

Spotifast starts on demand and uses a separate portable folder named `Spotifast` inside the Layers profile. Yandex Music can load music.yandex.ru on hover and stores its WebView2 sign-in data in the YandexMusic profile folder. You can turn preloading off in **Settings → Mods**. Other online features use these services when configured.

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

## Mod Center in 1.7

Press **Alt+Space**, type `>mods windows`, then open **Window tools**. You can also use **Settings → Mods → Gallery**. Inspect the six-button preview, select **Install**, then **Enable**. Read the prompt and choose **Allow and enable**. Select an application, click the new capsule to the right of your apps, check the window title and choose **Left half**.

Layers ships with Focus, Yandex Music, Spotify via Spotifast and DeepL. The offline gallery offers Window tools, Stopwatch and Counter separately. The website example is for developers. The gallery needs no examples folder, account or network. A preview never runs the mod.

To share one mod, run this from a release folder with a fresh ZIP filename.

```powershell
Compress-Archive -LiteralPath ./examples/mods/window-tools -DestinationPath ./window-tools.zip
./layers.exe --check-mods ./examples/mods
```

Choose **Install from ZIP…** and review the files, version, destination and permissions. A matching SHA-256 helps compare content. It does not identify the author. A helper runs with your Windows account permissions. Use only a supplier you trust.

For an update, choose the new ZIP with the same ID, review changes and confirm. Open **Installed → Details → Return to version** to restore the previous files and compatible options. Both operations leave the mod disabled. **Disable** stops the mod and keeps its files and approval. **Revoke** also clears its approval. **Remove from installed** moves a verified package to **Recently removed** in the profile's ModLibrary. Restoring requires a fresh decision. **Delete backup** discards the verified snapshot. Browser profiles and sign-in data stay separate.

For manual development, use **Open folder**, copy a directory named after its ID, then select **Refresh list**. Manual copies, locally modified folders and the four bundled IDs are outside automatic replacement and removal.
