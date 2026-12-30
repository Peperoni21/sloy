# Layers без окон

Режим `--headless` рисует виртуальный рабочий стол в PNG. Он использует штатные панели, расчёт мест на панели задач, шрифты, Liquid Glass и пружины Layers. Время задаёт номер кадра, поэтому скорость экспорта не влияет на длину ролика.

Layers работает без окна, системных горячих клавиш, захвата экрана и доступа к рабочему профилю. Приложения и виджеты получают данные из сцены. Из EXE извлекаются только значки. Для модов доступны снимки панелей и данные интерфейса. Запуск программ, выполнение JS и помощников, управление устройствами и вход в аккаунты в этом режиме отключены.

## Первый ролик

В PowerShell из папки с `layers.exe` запустите пример. Если работаете с исходниками, выполните команду из корня репозитория и укажите `target\release\layers.exe`.

```powershell
$job = Start-Process .\layers.exe -ArgumentList '--headless examples\scene.json frames' -Wait -PassThru -NoNewWindow
$job.ExitCode
```

[Сцена](../examples/scene.json) создаёт 72 кадра при 30 кадрах в секунду. Курсор проходит по приложениям, открывает виджет «Фокус» и закрывает его. Результат лежит в `frames\frame-000000.png` … `frames\frame-000071.png`. Для следующего дубля задайте другой каталог. При совпадении имени файла экспорт останавливается с ошибкой.

Без аргументов `layers.exe --headless` пишет один кадр в `frames`. Для собственной сцены передайте путь к JSON и каталог кадров. Пути к изображениям и пакетам в JSON отсчитываются от папки сцены. Используйте UTF-8. В строках JSON пишите `/` или двойной обратный слеш.

Если установлен FFmpeg, соберите ролик из кадров примера. Для своей сцены укажите её частоту кадров.

```powershell
ffmpeg -framerate 30 -i 'frames/frame-%06d.png' -c:v libx264 -pix_fmt yuv420p -crf 16 -movflags +faststart take.mp4
```

Для монтажа с прозрачностью задайте `"transparent": true` и импортируйте последовательность PNG с альфа-каналом. Стекло продолжит преломлять выбранные обои. Для прозрачной подложки без преломления задайте `"bar": {"hidden_parts": ["background"]}`.

## Своя сцена

```json
{
  "width": 1080,
  "height": 1920,
  "fps": 60,
  "frames": 180,
  "wallpaper": "assets/sky.jpg",
  "general": {"language": "ru", "name": "Мира"},
  "look": {"theme": "dark", "glass": "liquid", "accent": "#99c9ff"},
  "bar": {"edge": "top", "magnify": true, "icon_size": 30},
  "order": ["mod:studio", "apps", "pill", "status"],
  "pill": "idle",
  "apps": [
    {"id": "editor", "name": "Монтаж", "icon": "assets/edit.png", "active": true,
     "windows": ["Проект"], "preview": "assets/project.png"},
    {"id": "files", "name": "Проводник", "exe": "C:/Windows/explorer.exe"}
  ],
  "widgets": [
    {"id": "studio", "name": "Студия", "placement": "left", "icon": "assets/studio.png",
     "view": {"label": "Экспорт", "title": "Сцена 1", "body": "Готово 70%", "progress": 0.7,
              "buttons": [{"id": "stop", "label": "Остановить"}]}}
  ],
  "pointer": [540, 300],
  "timeline": [
    {"at": 35, "pointer": [540, 30]},
    {"at": 65, "pointer": [70, 30], "panel": "widget-mod:studio"},
    {"at": 115, "panel": "bar"},
    {"at": 130, "pointer": [540, 30], "panel": "windows:editor"}
  ]
}
```

- `width` и `height` задают размер PNG в пикселях. По умолчанию 1920 × 1080. Максимум 8192 на сторону и 34 млн пикселей. `scale` от 0.5 до 4 меняет размер элементов. После учёта масштаба и `general.size` экран должен вмещать 640 × 360 единиц интерфейса.
- `fps` по умолчанию 60, диапазон 1–240. `frames` по умолчанию 1, диапазон 1–100000. `timeline` перечисляет изменения по возрастанию `at` от 1 до `frames - 1`. Каждый указанный параметр заменяет прежнее значение целиком. Например, для добавления приложения передайте новый массив `apps`. Размер PNG остаётся постоянным.
- `pointer` задаёт координаты курсора в пикселях от левого верхнего угла. Между заданными точками курсор движется по прямой. Значение `null` скрывает его. Наведение подсвечивает кнопки и увеличивает значки при включённом `bar.magnify`.
- `general`, `look` и `bar` принимают настройки Layers. Для вертикального ролика можно уменьшить `scale` или убрать часть островов. `bar.floating_panels` оставляет ряд на месте при открытии панели. `bar.icons_only` оставляет приложения. `look.animations` отключает плавное раскрытие при значении `false`.
- Пример компактной панели с широким меню — `"bar": {"span": 80, "app_width": 90, "height": 36, "quick": {"width": 500, "bluetooth": false, "order": ["picker", "focus"], "hidden": ["cast"]}}`. Порядок кнопок дополняется недостающими из списка `quiet`, `focus`, `snip`, `theme`, `picker`, `night`, `cast`, `access`. В `quick` также доступны флаги `network`, `brightness`, `volume` и `tray`.
- `wallpaper` задаёт фон, `cover` задаёт обложку в плеере. Без них используются встроенные изображения. `look.glass` принимает `liquid`, `live`, `wallpaper` или `solid`. Для `live` источником размытия служат обои сцены.
- Для варианта Smooth задайте `"look": {"glass": "liquid", "liquid_preset": "smooth"}`. Значения `blur`, `fringe` и `stretch` принимают числа от 0 до 2. За стандартный уровень принят 1.
- `clock` принимает время в формате `19:42`. Доступны `cpu` и `volume` от 0 до 1, `battery` от 0 до 100 и `temperature` в градусах Цельсия. `track` принимает `title`, `artist`, `position` и `duration` в секундах. Состояние капсулы задаёт `pill` со значением `music`, `idle`, `volume`, `timer`, `toast`, `code`, `next`, `agent` или `agents`.

## Капсула, меню и стекло в 1.3

Воспроизводимый кадр с тестовой медиасессией и плитками можно получить из такого файла.

```json
{
  "width": 1440, "height": 900, "scale": 1.25,
  "general": {"language": "ru", "resource_mode": "balanced"},
  "bar": {
    "edge": "bottom",
    "pill": {"placement": "top", "visibility": "always"},
    "quick": {"layout": "glass", "width": 424.0, "wide": ["theme"]}
  },
  "order": ["apps", "pill", "status"],
  "pill": "music", "panel": "quick", "appearance_preset": "crystal",
  "track": {"title": "Вечерний город", "artist": "Пример", "position": 32, "duration": 190}
}
```

- Внутри объекта `bar` поле `pill` отвечает за размещение. Варианты `placement` — `bar`, `top`, `floating`. Для плавающей позиции `x` и `y` задают доли свободного пути от 0 до 1. Варианты `visibility` — `always`, `events`, `edge`. Для статичного снимка используйте `always`.
- Верхнеуровневое `pill` задаёт событие. Явно переданный трек остаётся в меню под таймером, кодом, уведомлением и индикатором громкости. В `timeline` укажите кадр возврата к таймеру или музыке явно.
- Значения `bar.quick.layout` — `classic`, `compact`, `glass`. `wide` перечисляет двойные плитки. Чтобы увидеть дополнительные действия, задайте `panel` равным `quick-more`.
- `appearance_preset` принимает `original`, `crystal`, `frost` или `focus`. Он применяет те же поля поверх `look`, что и галерея настроек. Уберите его для ручного управления. Для раскладки 1.2 оставьте `bar` и `classic` или опустите оба новых поля.

## Приложения и виджеты

В `apps` у каждого приложения свой `id`. Поле `icon` принимает PNG или ICO, `exe` извлекает значок из программы. Если оба поля пропущены, Layers ищет значок по ID приложения Windows и при отсутствии рисует начальную букву. `pinned` по умолчанию включён. Для работающего приложения задайте список заголовков `windows`. Одно приложение можно выделить через `active`. Изображение `preview` используется в переключателе и в превью окон.

Для значков в трее добавьте `"tray": [{"name": "Облако", "icon": "assets/cloud.png"}]` и включите остров `tray`. Значение `"pinned": false` оставляет значок в быстрых настройках.

В `order` перечислите острова слева направо. `apps` разделяет группы. Доступны `status`, `pill`, `apps`, `memory`, `cpu`, `disk`, `network`, `ai`, `github`, `screen-time`, `wallpaper`, `tray` и `mod:ID`. При нехватке места Layers сокращает ряд по обычным правилам.

Для своего виджета задайте `id` из строчных латинских букв, цифр и дефисов, `name`, `icon` или короткий `glyph`. `placement` принимает `left`, `right`, `pill`, `home` или `both`. В `order` включаются только отдельные острова `left` и `right`. Для кнопок в капсуле выберите `pill` или `both`.

Можно использовать уже установленный пакет через `{"id":"focus","package":"../mods/focus","view":{"label":"12:40","progress":0.5}}`. ID совпадает с именем папки. Для HTML- и веб-панелей укажите `panel_image` с изображением содержимого. Нативный виджет принимает до шести кнопок в `view.buttons`.

## Панели

`panel` открывает одну панель. Значение `bar` закрывает её. Для прокрутки списка укажите `scroll` в единицах интерфейса.

- `home`, `player`, `notes`, `month`, `clips`, `start`, `search:текст`, `switcher`, `windows:ID`.
- `quick`, `quick-more`, `wifi`, `bluetooth`, `mixer`, `power`, `sound`, `tray`, `weather`.
- `widget-cpu`, `widget-memory`, `widget-network`, `widget-disk`, `widget-ai`, `widget-github`, `widget-screen-time`, `widget-wallpaper`, `widget-mod:ID`.
- `settings-look`, `settings-bar`, `settings-quick`, `settings-mods`, `settings-general`, `settings-resources`, `welcome`, `welcome-look`, `welcome-resources`. Вариант `desktop` открывает настройки оформления, плеер и быстрые настройки рядом на широком экране.

В `general.resource_mode` доступны `quality`, `balanced`, `performance` и `super-performance`. Последние два режима заменяют материал на непрозрачный и плоский соответственно. В `look.start_icon` выберите `layers` или `prism`. Для `--render bar` также доступен флаг `prism`. Статическая сцена показывает параметры. Замеры нагрузки, памяти, FPS и времени кадра выполняются в запущенной панели.

## Передача сцен без перезапуска

`layers.exe --headless - frames` читает из стандартного ввода по одной полной сцене JSON на строку. Относительные пути отсчитываются от текущей папки. После каждой сцены программа выводит общее число записанных кадров и ждёт следующую строку. Закройте входной поток для завершения.

```powershell
@(
  '{"panel":"bar","pill":"idle"}'
  '{"panel":"quick","volume":0.35}'
  '{"panel":"widget-cpu","cpu":0.7}'
) | Set-Content -Encoding utf8 scenes.jsonl
Start-Process .\layers.exe -ArgumentList '--headless - frames' -RedirectStandardInput scenes.jsonl -NoNewWindow -Wait
```
