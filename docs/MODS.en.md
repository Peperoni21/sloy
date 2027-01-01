# Build a Layers mod with API 1

[Русский справочник](MODS.md) · [Type definitions](smooth-mod.d.ts) · [Examples](../examples/mods)

Make a counter that sits next to your apps. Its button shows the current count. Click it to open a panel with controls to add or reset. Layers draws the panel and stores your preference for counting in steps of one or two.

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

### ZIP limits

Use a regular stored or Deflate ZIP with one folder named after the ID or flat files at the root. Both the compressed and expanded limits are 72 MiB, with up to 16 entries including directories. Include `mod.toml` (32 KiB), `main.js` (64 KiB), `index.html` for HTML only (512 KiB) and only the declared helper under `bin` (64 MiB). Optional LICENSE, LICENSE.txt, WebView2-LICENSE.txt and WebView2-NOTICE.txt files may each use up to 1 MiB. Links, encrypted or split archives and unrelated files are rejected.

## Create the package

In Layers, select **Settings → Mods → Open folder**. Create a folder called `hello` there. Save these two UTF-8 files inside it. The folder name must match the manifest ID.

**`hello/mod.toml`**

```toml
api = 1
id = "hello"
version = "1.0.0"
name = "Counter"
description = "Count clicks from the taskbar"
placement = "right"
panel = "native"
icon = "+"

[settings.double]
label = "Count by two"
default = false
```

**`hello/main.js`**

```js
let count = 0;

/** @type {SmoothOnEvent} */
function onEvent(e) {
    if (e.type === "button" && e.action === "add") {
        count += e.settings.double ? 2 : 1;
    }
    if (e.type === "button" && e.action === "reset") {
        count = 0;
    }
    return {
        label: String(count),
        title: "Count · " + count,
        body: e.settings.double ? "Step of two" : "Step of one",
        progress: Math.min(count / 10, 1),
        buttons: [{id: "add", label: "Add"}, {id: "reset", label: "Reset"}]
    };
}
```

## Check and run

In PowerShell, open the folder that contains `layers.exe`. Enter the path to the parent folder that contains `hello` when prompted.

```powershell
$mods = Read-Host "Path to the mods folder"
.\layers.exe --check-mods $mods | Out-Host
```

The check reads package files without executing the mod. In **Settings → Mods**, select **Refresh**, enable **Counter** and open its button. Try **Add**, then change **Count by two** and try it again. The counter resets when the mod restarts.

## Choose a panel

| Value | What to include | Example |
| --- | --- | --- |
| `native` | Return a title, body, progress and up to six buttons in `onEvent`. | [Focus](../mods/focus/main.js) |
| `html` | Add `index.html` for a local interface. | [Counter](../examples/mods/counter) |
| `web` | Set the HTTPS address in the manifest. | [Web example](../examples/mods/web-example) |
| `none` | Handle a `click` event for an action without a panel. | [API reference in Russian](MODS.md#события-и-ответы) |

Use `left` or `right` for a draggable button next to the apps. Use `pill` for the player, `home` for the Home panel or `both` for both locations.

Keep `onEvent` short. Request only the permissions your mod needs. For a separate helper process, declare the executable in `mod.toml` and put it in `bin`. Layers asks for permission before starting it. Use [DeepL](../mods/deepl) for a working example.

Share the package folder with its required files. Keep its ID stable across updates.
