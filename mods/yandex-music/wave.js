// Sample only the animation's transparent canvas, never page text or the desktop.
// The WebGL drawing buffer may be cleared after presentation. Read it on the next
// animation frame and return that small palette on the next request from Smooth.
(() => {
    if (document.hidden || !['https://music.yandex.ru', 'https://music.yandex.com'].includes(location.origin)) return null;
    const source = document.querySelector('[class*="VibeWidgetAnimation"] canvas, [class*="vibeAnimation" i] canvas, [class*="WaveAnimation" i] canvas');
    if (!source || !source.width || !source.height) return null;
    if (source.checkVisibility && !source.checkVisibility({opacityProperty:true, visibilityProperty:true})) return null;
    const r = source.getBoundingClientRect();
    if (r.width < 100 || r.height < 100 || r.bottom < 0 || r.right < 0 || r.top > innerHeight || r.left > innerWidth) return null;

    const key = Symbol.for('smooth.wave.light');
    const sample = source[key] ??= { frame: [], pending: false };
    if (!sample.pending) {
        sample.pending = true;
        requestAnimationFrame(() => {
            try {
                if (document.hidden || !source.isConnected) return;
                if (!sample.tile) {
                    sample.tile = document.createElement('canvas');
                    sample.tile.width = 16;
                    sample.tile.height = 10;
                }
                const tile = sample.tile;
                const g = tile.getContext('2d');
                g.clearRect(0, 0, tile.width, tile.height);
                const sx = tile.width / innerWidth, sy = tile.height / innerHeight;
                g.drawImage(source, r.left * sx, r.top * sy, r.width * sx, r.height * sy);
                const rgba = g.getImageData(0, 0, tile.width, tile.height).data;
                if (rgba.some(v => v)) sample.frame = Array.from(rgba);
            } catch {
                sample.frame = null;
            } finally {
                sample.pending = false;
            }
        });
    }
    // Consume a sample only once. The first request on hover discards any
    // pixels left from before the player was parked.
    const frame = sample.frame;
    sample.frame = [];
    return frame;
})()
