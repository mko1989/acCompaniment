// Companion_soundboard/src/renderer/ui/appConfigUI.js
// Manages the App Configuration Sidebar UI, state, and interactions.
// Adapted from Electron version to work in browser environment.

// Split by topic into ui/appConfigUI/: dom.js (the sidebar's elements),
// state.js (the config cache), gather.js (reading the form), devices.js (the
// output device dropdowns) and remoteLinks.js (the HTTP remote links).
import {
    cacheDOMElements, saveAppConfigButton, closeConfigSidebarButton,
    configCuesFilePathInput, configAutoLoadLastWorkspaceCheckbox, configLastOpenedWorkspacePathDiv,
    configDefaultCueTypeSelect, configDefaultFadeInInput, configDefaultFadeOutInput,
    configDefaultLoopSingleCueCheckbox, configDefaultRetriggerBehaviorSelect,
    configDefaultStopAllBehaviorSelect, configDefaultStopAllFadeOutInput, configDefaultStopAllFadeOutGroup,
    configCrossfadeTimeInput, configDuckingFadeTimeInput,
    configAudioOutputDeviceSelect, configAudioOutputChannelCountSelect, configHttpRemotePortInput
} from './appConfigUI/dom.js';
import {
    currentAppConfig, savedUiConfig, websocketBindingsModule,
    setCurrentAppConfig, setSavedUiConfig, setWebsocketBindingsModule
} from './appConfigUI/state.js';
import { gatherConfigFromUI } from './appConfigUI/gather.js';
import {
    setupDeviceChangeListener, loadAudioOutputDevices,
    selectConfiguredDevice, updateOutputChannelCountOptions
} from './appConfigUI/devices.js';
import { loadHttpRemoteInfo } from './appConfigUI/remoteLinks.js';

// --- Debounce Utility ---
let debounceTimer;
function debounce(func, delay) {
    return function(...args) {
        clearTimeout(debounceTimer);
        debounceTimer = setTimeout(() => func.apply(this, args), delay);
    };
}
// --- End Debounce Utility ---

// --- App Configuration UI state ---
let isPopulatingSidebar = false;
let configUIInitialized = false;

async function init(websocketAPI) { // Changed parameter from electronAPI to websocketAPI
    if (configUIInitialized) {
        console.log('AppConfigUI: Already initialized, skipping duplicate init.');
        return currentAppConfig;
    }

    console.log('AppConfigUI: Initializing...');
    setWebsocketBindingsModule(websocketAPI); // Changed from ipcRendererBindingsModule
    cacheDOMElements();
    bindEventListeners();

    // Set up device change listener
    setupDeviceChangeListener();

    try {
        await forceLoadAndApplyAppConfiguration();
        configUIInitialized = true;
        console.log('AppConfigUI: Initial config loaded and populated after init. Returning config.');
        return currentAppConfig; // Return the loaded config
    } catch (error) {
        console.error('AppConfigUI: Error during initial config load in init:', error);
        configUIInitialized = true;
        return { ...currentAppConfig };
    }
}

// Mixer integration elements removed

function bindEventListeners() {
    console.log('AppConfigUI (DEBUG): bindEventListeners CALLED.');
    if (saveAppConfigButton) saveAppConfigButton.addEventListener('click', handleSaveButtonClick);
    if (closeConfigSidebarButton) closeConfigSidebarButton.addEventListener('click', () => uiAPI.toggleSidebar('configSidebar', false));

    if (configCuesFilePathInput) configCuesFilePathInput.addEventListener('change', handleAppConfigChange);
    if (configAutoLoadLastWorkspaceCheckbox) configAutoLoadLastWorkspaceCheckbox.addEventListener('change', handleAppConfigChange);

    if (configDefaultCueTypeSelect) configDefaultCueTypeSelect.addEventListener('change', handleAppConfigChange);
    if (configDefaultFadeInInput) configDefaultFadeInInput.addEventListener('change', handleAppConfigChange);
    if (configDefaultFadeOutInput) {
        console.log('AppConfigUI (DEBUG): configDefaultFadeOutInput FOUND. Adding event listener.');
        configDefaultFadeOutInput.addEventListener('change', handleAppConfigChange);
    } else {
        console.error('AppConfigUI (DEBUG): configDefaultFadeOutInput NOT FOUND when trying to bind event listener!');
    }
    if (configDefaultLoopSingleCueCheckbox) configDefaultLoopSingleCueCheckbox.addEventListener('change', handleAppConfigChange);
    if (configDefaultRetriggerBehaviorSelect) configDefaultRetriggerBehaviorSelect.addEventListener('change', handleAppConfigChange);
    if (configDefaultStopAllBehaviorSelect) {
        configDefaultStopAllBehaviorSelect.value = currentAppConfig.defaultStopAllBehavior || 'stop';
        configDefaultStopAllBehaviorSelect.addEventListener('change', () => {
            handleStopAllBehaviorChange();
            handleAppConfigChange();
        });
    }
    if (configDefaultStopAllFadeOutInput) {
        configDefaultStopAllFadeOutInput.addEventListener('change', handleAppConfigChange);
    }
    // Crossfade time used to have no listener at all - edits were never saved.
    if (configCrossfadeTimeInput) configCrossfadeTimeInput.addEventListener('change', handleAppConfigChange);
    if (configDuckingFadeTimeInput) configDuckingFadeTimeInput.addEventListener('change', handleAppConfigChange);
    
    // Generic OSC UI removed

    if (configAudioOutputDeviceSelect) {
        configAudioOutputDeviceSelect.addEventListener('change', () => {
            updateOutputChannelCountOptions();
            handleAppConfigChange();
        });
    }
    if (configAudioOutputChannelCountSelect) {
        configAudioOutputChannelCountSelect.addEventListener('change', handleAppConfigChange);
    }
    
    // HTTP Remote Control (always available - only its port is a setting)
    if (configHttpRemotePortInput) configHttpRemotePortInput.addEventListener('change', handleAppConfigChange);
    if (configHttpRemotePortInput) configHttpRemotePortInput.addEventListener('blur', handleAppConfigChange);
    
    // Mixer event listeners removed

    console.log('AppConfigUI: Event listeners bound.');
}

function handleSaveButtonClick() {
    console.log('AppConfigUI: Save button clicked.');
    saveAppConfiguration();
}

const debouncedSaveAppConfiguration = debounce(saveAppConfiguration, 500);

// Not suppressed while the device list loads: that takes seconds at times,
// the form is usable meanwhile (WO-059), and filling the dropdowns in fires
// no change events - only the user's edits do, and they were lost (WO-079).
function handleAppConfigChange() {
    console.log('AppConfigUI (DEBUG): handleAppConfigChange CALLED.');
    if (isPopulatingSidebar) {
        console.log('AppConfigUI: App config field change suppressed during population.');
        return;
    }
    console.log('AppConfigUI: App config field changed, attempting to save (debounced).');
    debouncedSaveAppConfiguration();
}

function populateConfigSidebar(config) {
    isPopulatingSidebar = true;
    try {
        setCurrentAppConfig(config || {});
        console.log('AppConfigUI: Populating sidebar with config:', currentAppConfig);

        // General
        if (configCuesFilePathInput) configCuesFilePathInput.value = currentAppConfig.cuesFilePath || '';
        if (configAutoLoadLastWorkspaceCheckbox) configAutoLoadLastWorkspaceCheckbox.checked = currentAppConfig.autoLoadLastWorkspace === undefined ? true : currentAppConfig.autoLoadLastWorkspace;
        if (configLastOpenedWorkspacePathDiv) configLastOpenedWorkspacePathDiv.textContent = currentAppConfig.lastOpenedWorkspacePath || 'None';

        // Default Cue Settings
        if (configDefaultCueTypeSelect) configDefaultCueTypeSelect.value = currentAppConfig.defaultCueType || 'single_file';
        if (configDefaultFadeInInput) configDefaultFadeInInput.value = currentAppConfig.defaultFadeInTime !== undefined ? currentAppConfig.defaultFadeInTime : 0;
        if (configDefaultFadeOutInput) configDefaultFadeOutInput.value = currentAppConfig.defaultFadeOutTime !== undefined ? currentAppConfig.defaultFadeOutTime : 0;
        
        if (configDefaultLoopSingleCueCheckbox) configDefaultLoopSingleCueCheckbox.checked = currentAppConfig.defaultLoopSingleCue || false;
        if (configDefaultRetriggerBehaviorSelect) configDefaultRetriggerBehaviorSelect.value = currentAppConfig.defaultRetriggerBehavior || 'restart';
        if (configDefaultStopAllBehaviorSelect) configDefaultStopAllBehaviorSelect.value = currentAppConfig.defaultStopAllBehavior || 'stop';
        if (configDefaultStopAllFadeOutInput) configDefaultStopAllFadeOutInput.value = currentAppConfig.defaultStopAllFadeOutTime ?? 1500;
        if (configCrossfadeTimeInput) configCrossfadeTimeInput.value = currentAppConfig.crossfadeTime ?? 2000;
        if (configDuckingFadeTimeInput) configDuckingFadeTimeInput.value = currentAppConfig.duckingFadeTime ?? 1000;
        
        // OSC Settings not shown in UI
        
        // HTTP Remote Control Settings
        if (configHttpRemotePortInput) configHttpRemotePortInput.value = currentAppConfig.httpRemotePort || 3333;
        
        selectConfiguredDevice();
        updateOutputChannelCountOptions();
        if (configAudioOutputChannelCountSelect && currentAppConfig.audioOutputChannelCount) {
            configAudioOutputChannelCountSelect.value = String(currentAppConfig.audioOutputChannelCount);
        }

        // Mixer config population removed
        
        loadHttpRemoteInfo();
        handleStopAllBehaviorChange();
        setSavedUiConfig(gatherConfigFromUI());

        console.log('AppConfigUI: Sidebar populated (end of try block).');
    } finally {
        isPopulatingSidebar = false; 
    }
    console.log('AppConfigUI: DOM elements updated.');
}

// Generic OSC handling removed

// Mixer handlers removed

function handleStopAllBehaviorChange() {
    const behavior = configDefaultStopAllBehaviorSelect ? configDefaultStopAllBehaviorSelect.value : 'stop';
    const showFadeOutTime = behavior === 'fade_out_and_stop';
    
    if (configDefaultStopAllFadeOutGroup) {
        configDefaultStopAllFadeOutGroup.style.display = showFadeOutTime ? 'block' : 'none';
    }
    
    console.log('AppConfigUI: Stop All behavior changed to:', behavior, 'Show fade out time:', showFadeOutTime);
}


let uiAPI = {}; 

function setUiApi(api) {
    uiAPI = api;
}
 

async function saveAppConfiguration() {
    console.log('AppConfigUI (DEBUG): saveAppConfiguration CALLED.');
    try {
        const gathered = gatherConfigFromUI();
        if (!gathered) {
            console.error('AppConfigUI: No config data gathered from UI. Aborting save.');
            return;
        }
        // Only what the user changed (see savedUiConfig).
        const configToSave = {};
        for (const [key, value] of Object.entries(gathered)) {
            if (!savedUiConfig || JSON.stringify(value) !== JSON.stringify(savedUiConfig[key])) {
                configToSave[key] = value;
            }
        }
        if (Object.keys(configToSave).length === 0) {
            console.log('AppConfigUI: Nothing changed - not saving.');
            return;
        }
        console.log('AppConfigUI (DEBUG): saving changed fields:', JSON.stringify(configToSave));

        console.log('AppConfigUI (DEBUG): Attempting to call websocketBindingsModule.invoke("save-app-config")...');
        const result = await websocketBindingsModule.invoke('save-app-config', configToSave);
        console.log('AppConfigUI (DEBUG): websocketBindingsModule.invoke("save-app-config") call completed, result:', result);

        if (result && result.success) {
            console.log('AppConfigUI: App configuration successfully saved via server.');
            setCurrentAppConfig({ ...currentAppConfig, ...configToSave });
            setSavedUiConfig(gathered);
        } else {
            console.error('AppConfigUI: Failed to save app configuration via server:', result ? result.error : 'Unknown error');
        }
    } catch (error) {
        console.error('AppConfigUI: Error during saveAppConfiguration:', error);
    }
}

async function forceLoadAndApplyAppConfiguration() {
    console.log('AppConfigUI: Forcing load and apply of app configuration...');
    if (!websocketBindingsModule) {
        console.error('AppConfigUI: websocketBindingsModule not available. Cannot force load config.');
        return Promise.reject('websocketBindingsModule not available');
    }
    try {
        const loadedConfig = await websocketBindingsModule.invoke('get-app-config');
        console.log('AppConfigUI: Successfully loaded config from server:', loadedConfig);
        populateConfigSidebar(loadedConfig);
        // Not awaited: the server's device list can be slow (CoreAudio), and the
        // cue grid mustn't wait for it. The dropdown fills in when it arrives;
        // loadAudioOutputDevices handles its own errors (WO-059).
        loadAudioOutputDevices();
        return loadedConfig; 
    } catch (error) {
        console.error('AppConfigUI: Error loading app configuration from server:', error);
        populateConfigSidebar({ ...currentAppConfig });
        loadAudioOutputDevices(); // not awaited (WO-059)
        return Promise.reject(error);
    }
}

function getCurrentAppConfig() {
    return { ...currentAppConfig };
}

export {
    init,
    populateConfigSidebar,
    saveAppConfiguration,
    forceLoadAndApplyAppConfiguration,
    getCurrentAppConfig,
    loadAudioOutputDevices,
    setUiApi
};
