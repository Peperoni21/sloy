# Значок «Призма»

Сгенерирован встроенным инструментом `image_gen` на прозрачном фоне. Исходный PNG встроен в EXE. В коде он находится в `crates/shell/res/start-prism.png`, в дистрибутиве в `docs/images/start-prism.png`. Windows Imaging Component уменьшает изображение до 128 пикселей при первом показе. Интерфейс хранит эту копию до завершения работы и освобождает её вместе с остальными изображениями.

Выбор доступен в **Настройки → Пуск и поиск → Значок «Пуска»**. Новый профиль открывается с «Призмой». Для существующего профиля без настройки остаётся Layers. В TOML поле `look.start_icon` принимает `"prism"` и `"layers"`.

При открытии меню кристалл приподнимается и поворачивается, из центра расходятся две четырёхлучевые искры. При закрытии движение можно сразу развернуть. Положение трёх слоёв рассчитывает Windows Composition. Нет циклической анимации, таймера или потока декодирования. Если анимация отключена, состояния переключаются сразу.

## Исходный запрос для генерации

> Generate a single original premium micro-icon named Prism for the Layers desktop Start button. One strong, clean silhouette, perfectly centered and nearly filling the square, transparent background. An original compact stack of exactly three floating rounded lozenge plates seen in axonometric view, like three stacked diamond-shaped rounded glass tiles. At icon scale the top face reads as a luminous cyan-to-ice-blue rounded diamond with a tiny bold single four-point white sparkle cut into its center. Middle plate saturated periwinkle blue, bottom plate vibrant violet-purple. Small crisp transparent gaps between their visible front chevron edges. Glossy beveled edge highlights around the thick plates, rich saturated blue core. Like a polished precision-cut crystal, very simplified. Optimized for legibility at 24x24 pixels on dark or light surfaces. No pedestal, no square app tile around it, no reflection on the ground, no halo, no particles, no drop shadow, no typography or text. Even small transparent margin on the four sides. Square.
