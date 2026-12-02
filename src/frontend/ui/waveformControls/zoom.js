// src/frontend/ui/waveformControls/zoom.js
// Mouse-wheel zoom and double-click reset for a waveform (the sidebar one
// and the expanded editor both use it).

const MIN_ZOOM = 0;
const MAX_ZOOM = 1000;

function setZoom(waveform, level) {
    try {
        waveform.zoom(level);
        return true;
    } catch (error) {
        console.warn('WaveformControls: Error setting zoom:', error);
        return false;
    }
}

/**
 * Zooms `waveform` with the mouse wheel over `container` and resets it on a
 * double-click. The zoom level belongs to this waveform and starts at 0.
 *
 * Returns a function that removes the listeners again. Call it before
 * creating the next waveform in the same container: the containers stay in
 * the page while waveforms come and go, and listeners left behind used to
 * pile up - one more per cue opened, each zooming another step (WO-075).
 */
function attachZoom(container, waveform) {
    const controller = new AbortController();
    const { signal } = controller;
    let level = 0;

    container.addEventListener('wheel', (e) => {
        e.preventDefault();
        e.stopPropagation();
        const direction = e.deltaY < 0 ? 1 : -1; // 1 = zoom in, -1 = zoom out
        const step = level < 10 ? 1 : 5;
        level = Math.min(Math.max(level + step * direction, MIN_ZOOM), MAX_ZOOM);
        if (!setZoom(waveform, level)) level = 0;
    }, { signal, passive: false });

    container.addEventListener('dblclick', () => {
        level = 0;
        setZoom(waveform, 0);
    }, { signal });

    return () => controller.abort();
}

export { attachZoom };
