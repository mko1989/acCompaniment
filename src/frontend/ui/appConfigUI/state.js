// src/frontend/ui/appConfigUI/state.js
// The App Configuration state shared by the appConfigUI modules. Exported as
// live bindings; assigned only through the setters below.

// --- App Configuration State (local cache) ---
export let currentAppConfig = {};
// What the sidebar showed after it was last populated or saved. A save sends
// only the fields that differ from it - the ones the user changed - so a
// value the form can't represent (a device that isn't connected, a channel
// count below the list's minimum) is never overwritten by an unrelated
// save (WO-001).
export let savedUiConfig = null;
export let websocketBindingsModule = null; // Changed from ipcRendererBindingsModule

export function setCurrentAppConfig(config) {
    currentAppConfig = config;
}

export function setSavedUiConfig(config) {
    savedUiConfig = config;
}

export function setWebsocketBindingsModule(bindings) {
    websocketBindingsModule = bindings;
}
