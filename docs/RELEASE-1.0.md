Layers 1.0 replaces the Windows 11 taskbar with a bar you can arrange on each display. Hover over an app for window previews, type `timer 10` in Start to set a countdown, or drag a screenshot straight into a chat.

[See Layers on Windows 11](https://github.com/Peperoni21/sloy#readme) · [User guide](https://github.com/Peperoni21/sloy/blob/main/docs/USER-GUIDE.md) · [Русский](https://github.com/Peperoni21/sloy/blob/main/docs/RELEASE-1.0.ru.md)

## Install on Windows 11 x64

1. Download **SLOY-1.0.0-Win11-x64.zip** under **Assets** and extract the entire archive.
2. Run `layers.exe` and follow the setup wizard. Keep `mods` beside the executable. DeepL, Yandex Music and web panels use Microsoft Edge WebView2 Runtime.
3. Open **Settings → Mods** to enable the packages you want.

To try Layers alongside the Windows taskbar and keep Windows shortcuts, run `.\layers.exe --try` in PowerShell. Use `.\layers.exe --restore` to bring back a hidden Windows taskbar.

## Included mods

- **DeepL** opens a translator on the bar. Review the helper permission, choose a language pair and press **Ctrl + Enter** to send the text to DeepL. The panel uses Russian labels.
- **Focus** (`Фокус`) starts a 25-minute session. Choose the shorter interval for a five-minute timer.
- **Yandex Music** opens from the star. Start My Wave and collapse the player to listen in the background.

To try **Window Tools**, copy `examples/mods/window-tools` into the directory shown under **Settings → Mods → Open folder**. Select **Refresh**, enable the mod and review its request to control windows. Confirm the target window's title before using a command.

[Build a mod with API 1](https://github.com/Peperoni21/sloy/blob/main/docs/MODS.en.md) · [Examples](https://github.com/Peperoni21/sloy/tree/main/examples/mods)

## Upgrading

Extract the new archive into a fresh folder. Check **Settings → Mods** and copy any missing custom packages from the previous installation into the folder shown by **Open folder**. Layers may ask you to approve permissions again when a package changes.
