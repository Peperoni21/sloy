// Layers API 1 accepts action names of up to 48 characters and a 1024-byte body.
var request = null;
var reply = "";
var polling = false;
var openings = 0;

function readPart(offset) {
    var end = Math.min(offset + 320, reply.length);
    if (end < reply.length && /[\uD800-\uDBFF]/.test(reply.charAt(end - 1))) end--;
    return { body: request.id + (end === reply.length ? ":last:" : ":data:") + end + ":" + reply.slice(offset, end) };
}

function onEvent(e) {
    // The local document may already be rendered while the pointer is over the capsule.
    // Start the remote page only when Layers actually opens the panel.
    if (e.type === "panel-open") {
        request = { op: "open", id: "load" + (++openings) };
        reply = "";
        polling = true;
        return { body: request.id + ":wait", helper: request };
    }
    if (e.type === "panel-close") {
        request = null;
        reply = "";
        polling = false;
        return { body: "", helper: { op: "close" } };
    }
    if (e.type === "tick" && polling) {
        return { helper: { op: "poll", id: request.id } };
    }
    if (e.type === "helper" && request && polling && e.data.id === request.id && !e.data.pending) {
        polling = false;
        reply = JSON.stringify(e.data.data);
        return readPart(0);
    }
    if (e.type !== "button") return;
    var parts = e.action.split("-");
    if (parts[0] === "open" || parts[0] === "begin") {
        reply = "";
        polling = parts[0] === "open";
        request = { id: parts[1], op: "open" };
        if (polling) return { body: request.id + ":wait", helper: request };
        request.op = "translate";
        var pair = parts.slice(3).join("-").split("--");
        request.source = pair[0];
        request.target = pair[1];
        request.text = "";
        request.size = Number(parts[2]);
        return { body: request.id + ":ack:0" };
    }
    if (!request) return;
    if (e.action === "cancel") {
        polling = false;
        request = null;
        reply = "";
        return { body: "", helper: { op: "close" } };
    }
    if (parts[0] === "read" && reply) return readPart(Number(parts[1]));
    if (/^p[a-z2-7]+$/.test(e.action) && request.op === "translate" && !polling && !reply) {
        request.text += e.action.slice(1);
        if (request.text.length < request.size) return { body: request.id + ":ack:" + request.text.length };
        if (request.text.length !== request.size) {
            reply = JSON.stringify({ error: "Ошибка передачи текста. Повторите перевод." });
            return readPart(0);
        }
        polling = true;
        return { body: request.id + ":wait", helper: request };
    }
}
