var started = null, elapsed = 0, split = 0, lap = 0, duration = 0;
function two(n) { return n < 10 ? "0" + n : String(n); }
function clock(ms) {
    var seconds = Math.floor(ms / 1000), h = Math.floor(seconds / 3600);
    return (h ? h + ":" : "") + two(Math.floor(seconds / 60) % 60) + ":" + two(seconds % 60);
}
function onEvent(e) {
    var words = e.language === "ru" ? ["Секундомер","Старт","Пауза","Продолжить","Круг","Сброс"] :
        e.language === "pl" ? ["Stoper","Start","Pauza","Wznów","Okrążenie","Wyzeruj"] :
        ["Stopwatch","Start","Pause","Resume","Lap","Reset"];
    if (e.type === "tick" && started === null) return;
    var now = Date.now(), time = elapsed + (started === null ? 0 : Math.max(0, now - started));
    if (e.type === "button") {
        if (e.action === "toggle") {
            if (started === null) started = now;
            else { elapsed = time; started = null; }
        } else if (e.action === "lap" && started !== null) {
            duration = time - split;
            split = time;
            lap++;
        } else if (e.action === "reset" && started === null) {
            time = elapsed = split = lap = duration = 0;
        }
    }
    var running = started !== null;
    var buttons = [{id:"toggle", label:words[running ? 2 : elapsed ? 3 : 1]}];
    buttons.push(running ? {id:"lap",label:words[4]} : {id:"reset",label:words[5]});
    return {label:clock(time),title:words[0] + " · " + clock(time),
        body:lap ? words[4] + " " + lap + " · " + clock(duration) : "",buttons:buttons};
}
