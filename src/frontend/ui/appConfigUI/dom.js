// src/frontend/ui/appConfigUI/dom.js
// The App Configuration sidebar's DOM elements, cached by cacheDOMElements()
// (called from init in ../appConfigUI.js). Exported as live bindings.

// --- App Configuration DOM Elements ---
export let configSidebar;
export let saveAppConfigButton;
export let closeConfigSidebarButton;

// General
export let configCuesFilePathInput;
export let configAutoLoadLastWorkspaceCheckbox;
export let configLastOpenedWorkspacePathDiv;

// Default Cue Settings
export let configDefaultCueTypeSelect;
export let configDefaultFadeInInput; // in seconds in UI, converted to ms for config
export let configDefaultFadeOutInput; // in seconds in UI, converted to ms for config
export let configDefaultLoopSingleCueCheckbox;
export let configDefaultRetriggerBehaviorSelect;
export let configDefaultStopAllBehaviorSelect;
export let configDefaultStopAllFadeOutInput;
export let configDefaultStopAllFadeOutGroup;
export let configCrossfadeTimeInput;
export let configDuckingFadeTimeInput;

// OSC Settings removed

// Audio Settings
export let configAudioOutputDeviceSelect;
export let configAudioOutputChannelCountSelect;

// UI Settings
// let configShowQuickControlsCheckbox; // REMOVED

// HTTP Remote Control Elements
export let configHttpRemotePortGroup;
export let configHttpRemotePortInput;
export let configHttpRemoteLinksGroup;
export let configHttpRemoteLinksDiv;

// Mixer Integration Elements
// Mixer Integration removed

export function cacheDOMElements() {
    configSidebar = document.getElementById('configSidebar');
    saveAppConfigButton = document.getElementById('saveAppConfigButton');
    closeConfigSidebarButton = document.getElementById('closeConfigSidebarButton');

    // General
    configCuesFilePathInput = document.getElementById('configCuesFilePath');
    configAutoLoadLastWorkspaceCheckbox = document.getElementById('configAutoLoadLastWorkspace');
    configLastOpenedWorkspacePathDiv = document.getElementById('configLastOpenedWorkspacePath');

    // Default Cue Settings
    configDefaultCueTypeSelect = document.getElementById('configDefaultCueType');
    configDefaultFadeInInput = document.getElementById('defaultFadeIn');
    configDefaultFadeOutInput = document.getElementById('defaultFadeOut');
    configDefaultLoopSingleCueCheckbox = document.getElementById('defaultLoop');
    configDefaultRetriggerBehaviorSelect = document.getElementById('retriggerBehavior');
    configDefaultStopAllBehaviorSelect = document.getElementById('defaultStopAllBehavior');
    configDefaultStopAllFadeOutInput = document.getElementById('defaultStopAllFadeOut');
    configDefaultStopAllFadeOutGroup = document.getElementById('defaultStopAllFadeOutGroup');
    configCrossfadeTimeInput = document.getElementById('crossfadeTime');
    configDuckingFadeTimeInput = document.getElementById('duckingFadeTime');

    // OSC UI removed

    // Audio Settings
    configAudioOutputDeviceSelect = document.getElementById('configAudioOutputDevice');
    configAudioOutputChannelCountSelect = document.getElementById('configAudioOutputChannelCount');

    // HTTP Remote Control Elements
    configHttpRemotePortGroup = document.getElementById('httpRemotePortGroup');
    configHttpRemotePortInput = document.getElementById('configHttpRemotePort');
    configHttpRemoteLinksGroup = document.getElementById('httpRemoteLinksGroup');
    configHttpRemoteLinksDiv = document.getElementById('httpRemoteLinksDiv');

    // Mixer Integration removed

    console.log('AppConfigUI: DOM elements cached.');
}
