let value = 0;
function onEvent(e) {
    if (e.action === "add") value += e.settings.double ? 2 : 1;
    if (e.action === "reset") value = 0;
    return { label: String(value), title: "Счётчик" };
}
