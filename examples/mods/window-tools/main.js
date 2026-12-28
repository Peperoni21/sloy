// Layers chooses the target and localizes the six command labels.
function onEvent(e) {
    if (e.type !== "start" && e.type !== "click" && e.type !== "window-result") return;
    const failed = e.type === "window-result" && !e.data.ok;
    const body = {
        ru: ["Выберите положение или размер окна.", "Откройте другое окно и вызовите панель снова."],
        en: ["Choose a position or size for the window.", "Select another window and reopen this panel."],
        pl: ["Wybierz położenie lub rozmiar okna.", "Wybierz inne okno i otwórz panel ponownie."]
    };
    return {
        title: { ru: "Окна", en: "Windows", pl: "Okna" }[e.language],
        body: body[e.language][failed ? 1 : 0],
        buttons: [
            { id: "left", window: "snap-left" },
            { id: "middle", window: "center" },
            { id: "right", window: "snap-right" },
            { id: "shrink", window: "minimize" },
            { id: "normal", window: "restore" },
            { id: "expand", window: "maximize" }
        ]
    };
}
