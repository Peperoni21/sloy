// Runs in the hidden translator page. Return only language metadata or translated text.
function translate(request) {
    const byId = id => document.querySelector('[data-testid="' + id + '"]');
    const field = side => byId('translator-' + side + '-input')?.querySelector('[role=textbox]');
    const button = side => byId('translator-' + side + '-lang-btn');
    const input = field('source');
    if (!document.body?.hasAttribute('data-hydrated') || !input || !button('target')) return null;
    if (request.op === 'translate' && request.source === request.target) {
        return {error: 'Выберите разные языки для перевода.'};
    }
    const reject = [...document.querySelectorAll('[role=dialog] button')].find(b => b.innerText.trim() === 'Reject');
    if (reject) {
        reject.click();
        return null;
    }

    // DeepL's source and target lists differ, e.g. en vs en-US and en-GB.
    const lists = window.sloyLanguages ??= {};
    const state = window.sloyRequest ??= {};
    if (state.id !== request.id) {
        window.sloyRequest = {id: request.id, readyAt: Date.now() + 700};
        return null;
    }
    if (Date.now() < state.readyAt) return null;
    const menu = document.querySelector('[role=listbox][data-testid^="translator-"]');
    for (const side of ['source', 'target']) {
        if (lists[side]) continue;
        if (!menu) {
            button(side).click();
            return null;
        }
        const items = [...menu.querySelectorAll('[role=option][data-testid^=translator-lang-option-]')];
        if (!items.length || !menu.dataset.testid.startsWith('translator-' + side + '-lang-list')) return null;
        lists[side] = items.map(b => [b.dataset.testid.slice('translator-lang-option-'.length), b.innerText.trim()]);
        button(side).click();
        return null;
    }
    if (menu && !state.selecting) {
        const side = menu.closest('[data-testid="translator-source-lang-list"]') ? 'source' : 'target';
        button(side).click();
        return null;
    }
    if (request.op === 'open') return {languages: lists};

    if (!state.cleared) {
        input.focus();
        document.execCommand('selectAll');
        document.execCommand('delete');
        state.cleared = true;
        return null;
    }
    if (!state.typed) {
        if (input.innerText.trim() || field('target')?.innerText.trim()) return null;
        for (const side of ['source', 'target']) {
            if (state[side]) continue;
            const code = request[side];
            const option = lists[side].find(([id]) => id.toLowerCase() === code);
            if (!option) return {error: 'Этот язык недоступен в DeepL.'};
            const selected = button(side).innerText.split('\n').pop().trim();
            if (selected === option[1]) {
                state[side] = true;
                continue;
            }
            if (!menu) {
                state.selecting = true;
                button(side).click();
                return null;
            }
            const item = byId('translator-lang-option-' + option[0]);
            if (item) {
                item.click();
                state.selecting = false;
                state.readyAt = Date.now() + 250;
            }
            return null;
        }
        input.focus();
        if (!document.execCommand('insertText', false, request.text)) return {error: 'DeepL не принял текст.'};
        state.typed = true;
        return null;
    }
    const output = field('target');
    if (!output || input.innerText.trim().replace(/\s+/g, ' ') !== request.text.trim().replace(/\s+/g, ' ')) return null;
    const paragraphs = [...output.children];
    const translated = (paragraphs.length && paragraphs.every(p => p.tagName === 'P')
        ? paragraphs.map(p => p.textContent ? p.innerText : '').join('\n') : output.innerText).trim();
    if (!translated) return null;
    if (translated !== state.last) {
        state.last = translated;
        state.changed = Date.now();
        return null;
    }
    if (Date.now() - state.changed < 650) return null;
    const detected = button('source').innerText.split('\n')[1]?.trim() || '';
    const source = lists.source.find(([, name]) => detected === name)?.[0];
    const target = lists.target.find(([id]) => id.toLowerCase() === request.target);
    if (button('target').innerText.split('\n').pop().trim() !== target[1]) {
        if (source === target[0].split('-')[0]) {
            return {error: 'Язык текста совпадает с языком перевода. Выберите другой язык.'};
        }
        return {error: 'DeepL изменил язык перевода. Выберите другой язык.'};
    }
    return {text: translated, source};
}
