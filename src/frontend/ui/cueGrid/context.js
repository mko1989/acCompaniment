// src/frontend/ui/cueGrid/context.js
// The cue grid's module refs and container, set by initCueGrid (../cueGrid.js)
// and read by the grid's other modules (ES live bindings: importers always see
// the current value).

export let isInitialized = false;
export let cueStore, audioController, dragDrop, uiCore; // Scoped module refs
export let cueButtonMap = {}; // To store references to cue button DOM elements
export let dragOverCueId = null;
export let cueGridContainer;

export function setModuleRefs(cs, ac, dd, ui) {
    cueStore = cs;
    audioController = ac;
    dragDrop = dd;
    uiCore = ui;
}

export function setInitialized(value) {
    isInitialized = value;
}

export function cacheDOMElements() {
    cueGridContainer = document.getElementById('cueGridContainer');
}
