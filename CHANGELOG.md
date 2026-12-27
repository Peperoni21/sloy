# Changes

What is under a version here becomes the text of its release, and what the program shows before it updates. So it is written for
those who use Smooth: what they will notice, in plain words.

## 1.0.0

SLOY для Windows 11 позволяет собрать панель задач под свой рабочий день. Запустите таймер на 25 минут, переведите текст через DeepL и расположите два окна рядом. У каждого мода свои настройки в одном разделе.

### С чего начать

- **DeepL** переводит текст в отдельной панели. Включите мод и проверьте запрос на запуск помощника. Текст отправляется в DeepL по кнопке **Перевести**.
- **Фокус** уже в комплекте. Включите его в **Настройки → Моды**, нажмите на таймер и выберите **Старт**. Для короткой задачи переключите интервал на пять минут.
- **Яндекс Музыка** открывается по звезде. Включите «Мою волну» и сверните плеер. Воспроизведение продолжится в фоне.
- **Окна** лежит в примерах. В **Настройки → Моды** нажмите **Открыть папку**. Скопируйте туда `examples/mods/window-tools` целиком, нажмите **Обновить** и проверьте запрос на управление окнами. Откройте панель мода над нужным приложением и выберите одну из шести команд.

### Для авторов модов

Для первого мода достаточно `mod.toml` и `main.js`. API 1 поддерживает нативные кнопки, локальный HTML, внешние HTTPS-страницы и действия по нажатию. Для веб-панелей можно задать размер и включить загрузку при наведении.

[Руководство по API 1](https://github.com/Peperoni21/sloy/blob/main/docs/MODS.md) · [Примеры](https://github.com/Peperoni21/sloy/tree/main/examples/mods)

### Установка и обновление

Скачайте архив **Win11-x64** в разделе **Assets** и распакуйте его целиком. Запустите `sloy.exe` и пройдите мастер настройки. Для DeepL, Яндекс Музыки и веб-панелей нужен Microsoft Edge WebView2 Runtime.

Для перехода с прежней версии скачайте полный архив и распакуйте его в новую папку. Проверьте список модов после обновления. Если какого-то пакета не хватает, скопируйте его из прежней установки в каталог, который открывается кнопкой **Открыть папку**. После изменения пакета SLOY может снова запросить разрешения.

Для знакомства запустите `.\sloy.exe --try` из PowerShell. Штатная панель задач и горячие клавиши Windows останутся активными. Команда `.\sloy.exe --restore` вернёт скрытую панель Windows.

## 0.5.6

- Your mods now live in your profile and stay available when you switch release folders.
- SLOY checks that the Windows taskbar is back when you exit and preserves its auto-hide preference.
- SLOY protects desktop icons from moving to another monitor when the work area changes.

## 0.5.5

- Mods can load on hover. Turn this off in Settings → Mods to wait for a click.
- Native mod panels support up to six buttons. The optional Window Tools example moves, resizes and minimizes the active window with your permission.
- HTML and web mods can choose a panel size that fits their contents and the available screen space.

## 0.5.4

- The setup wizard opens with an animated SLOY logo and a soft sound. Click the logo or press Enter to skip it.
- Choose whether Liquid Glass refracts your wallpaper or open windows, preview both modes and adjust refraction during setup.

## 0.5.3

- SLOY checks for new versions on GitHub. Open Settings → About to update now or enable automatic installation on the next launch.
- Updates include the bundled mods and preserve your own mods and profile.

## 0.5.2

- Bluetooth quick settings show live device status and let you disconnect individual devices while keeping them paired.

## 0.5.1

- Liquid Glass reconnects when Windows interrupts desktop capture. It uses wallpaper while waiting for a new frame.
- Changing the interface size keeps the same reserved space on each monitor and avoids rearranging Windows desktop icons.

## 0.5.0

### New

- Icons of programs in the background can be pinned to the bar. Choose "Pin icons" in quick settings, or go to Settings → Bar → Tray
  icons.
- With a bar on every screen, each can show only the apps that have a window there. It is "Open apps" under Settings → Bar.
- Panels can float beside the bar, so nothing on it moves when they open. Turn on "Floating panels" under Settings → Bar.
- The preview of a player has buttons for previous, pause and next, and they reach that player and no other.
- The volume of each app is one click away: the arrow next to the volume in quick settings.
- The size of the app icons on the bar can be chosen, from 16 to 32 pixels.
- A middle click can close an app instead of opening a new window. There is a switch for it under Settings → Bar.
- The disk island can show how busy the disk is instead of the free space.
- The accent can be the one of Windows. That also follows programs with moving wallpapers when they set it.
- The brightness of a screen that shows HDR can be changed.

### Better

- Search finds files on all disks when Windows is set to index them.
- New programs show up in Start within seconds, and uninstalled ones leave it.
- A click on a notification opens what it is about when the program says where that is.
- The bar steps aside for more games, not only those from Steam.
- Another tab or another page of the settings changes only what is new, and the rest no longer blinks. Changing a colour or a size no
  longer takes you back to the top of the page.
- Icons in the notification area are sharp.
- A picture of the wallpaper stands in for the glass on Windows 10, and the icons there are no longer empty boxes. Smooth is still made
  for Windows 11.

### Fixed

- SourceTree and other programs that show their progress on the taskbar no longer crash at their start.
- Menus of icons in the background stay open, and the bar no longer covers their last entries.
- Pinned profiles of Chrome and Brave have their own icon, open, and keep their windows to themselves.
- The bar comes back over maximized windows that draw their own title bar.
- Programs that dim the screen or draw on it no longer make the bar go away.
- Alt+Tab goes to the previous window even when the pointer lies over another one.
- Turning off the bar on other screens no longer crashes Smooth when the settings are open on one of them.
- A laptop beside a bigger screen has its brightness back, and a screen that cannot be dimmed no longer dims another one.
- Events made in other time zones show at the right time. Events on weekdays stay away from the weekend, and those that give their length
  have one.
- "timer 1.5h" runs for an hour and a half, not for fifteen hours.
- A screenshot flies into the pill once, not twice.
- The preview of a colour stays in sight while you pick it.

Most of this was made by people who joined in since the last version. Thank you @yanexx01, @W4L0KI, @marotherwise, @ardakrt, @till-tus,
@AetherLapse, @usopp-sama, @VitorAf0nso, @desmonub, @juminai, @MihCWats, @samu-el, @Kukzze, @yrCodem, @uqruu8, @arex6240,
@Jnyananjan, @dlndaii, @n3vzery, @electr0x0 and everyone who wrote down what went wrong!

## 0.4.2

### Liquid Glass test build

- Choose Liquid under Appearance to bend the wallpaper around the edges of the bar and panels. Adjust refraction independently of tint.
- The highlight follows the pointer unless motion is reduced.
- Refracting open windows is optional. It uses display capture and can hide Smooth from recordings. If capture fails, the wallpaper stays in use.
- Existing background choices are preserved.

## 0.4.1

### Fixed

- Maximized windows end where the bar begins. The space for the bar was not kept before, so it covered their edge.
- Pinned programs like Steam and Proton VPN have their icon back, and open with a click.
- Icons of programs in the background stay in the list. Some of them, Proton VPN for one, were gone after a moment.
- Windows of programs that run as administrator come back when you click them on the bar.
- Pins keep the order they have on the Windows taskbar, also when some of the programs are open already.
- Smooth no longer closes right after its start on some versions of Windows when there are a few notifications.
- The bar no longer waits for the Windows taskbar to answer. That could make it hang, most of all on older versions of Windows 11.
- Events that repeat every month show all their dates, and "the second Tuesday" or "the last working day" are understood.

### Better

- Win+B goes to the icons of programs in the background. The arrow keys move between them, and Shift+F10 or the menu key opens their
  menu.

Most of this comes from people who found the cause or sent the fix. Thank you @sakazux, @sh-ayu, @pyrosensei, @pabloescobar-reborn,
@sivasaiboggu and @MortezaFp!

## 0.4.0

### New

- Win+V opens what you copied: texts, links, colours, files, and pictures large enough to see. Type to search, and Enter puts it
  right where you were typing. What you need often can be kept for good.
- A screenshot flies into the pill and waits there for a few seconds. Drag it into a chat or a folder, or point at it for a closer
  look and draw on it. It goes away by itself and stays in the list. If you would rather not see it, there is a switch under
  *Settings → Notifications*.
- Everything in the list can be dragged out into any program.

### Better

- The bar no longer comes out over a game or a video in full screen when the pointer gets to the edge of the screen.

## 0.3.1

### Better

- A program started from Start, from search or from the bar has the keyboard at once. Before, you often had to click into it first,
  most of all with browsers.

## 0.3.0

### New

- The menu of an app in Start and in search opens the location of its file, and uninstalls it after a question. Apps from the Store
  also have a way to their settings there.
- The menu of an app on the bar opens the location of its file too.

### Better

- Menus over a panel are frosted, so that the text under them no longer shines through.

## 0.2.0

The first version to download, and the first that can replace itself with the next one.

### New

- Smooth looks for new versions. The pill says when there is one, a click shows what is new, and one more click brings it. If the
  new version does not start, the old one takes its place again.
- Windows can be moved by dragging their preview out of the bar, also to another screen.
- The agents of T3 Code can speak up in the pill when they need an answer. It is off until you switch it on under Notifications.
- Apps found by searching can be pinned to Start.

### Better

- Alt+Tab lays windows out wider than tall, so two or three of them are next to each other.
- A bar that hides comes back faster, and spreads out from where the pointer is.
- AI limits take less room: small rings on the bar, everything else after a click.
