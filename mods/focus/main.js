// Smooth API v1. The host calls onEvent for the lifetime of this instance.
let end = 0, left = 0;
function onEvent(e) {
    const now = Date.now(), duration = (e.settings.short ? 5 : 25) * 60000;
    if (end) left = Math.max(0, end - now);
    if (!left) end = 0;
    if (e.type === "start" || e.type === "settings" || e.action === "reset") {
        left = duration;
        end = 0;
    }
    if (e.action === "toggle") {
        if (!left) left = duration;
        end = end ? 0 : now + left;
    }
    const sec = Math.ceil(left / 1000);
    const clock = Math.floor(sec / 60) + ":" + ("0" + sec % 60).slice(-2);
    return {
        label: clock, title: left ? "Фокус  ·  " + clock : "Пора отдохнуть",
        body: end ? "Идёт отсчёт" : "Таймер остановлен",
        progress: 1 - left / duration,
        buttons: [{ id: "toggle", label: end ? "Пауза" : "Старт" }, { id: "reset", label: "Сброс" }]
    };
}
