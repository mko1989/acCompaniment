// Companion_soundboard/src/renderer/ui.js
// Manages core UI logic, initializes sub-modules, and handles interactions not covered by sub-modules.
// Adapted from Electron version to work in browser environment.

// Import UI sub-modules
import * as cueGrid from './ui/cueGrid.js';
import * as utils from './ui/utils.js';
import * as configSidebar from './ui/configSidebar.js';
import * as propertiesSidebar from './ui/propertiesSidebar.js';
import * as modals from './ui/modals.js';
import * as appConfigUI from './ui/appConfigUI.js';
import * as waveformControls from './ui/waveformControls.js';
import * as projects from './ui/projects.js';
// File drops and playback status updates live in ui/core/ (re-exported below)
import { initFileDrop, handleSingleFileDrop, handleMultipleFileDrop } from './ui/core/fileDrop.js';
import { initPlaybackStatus, handleCueStatusUpdate, updateCueButtonTimeDisplay } from './ui/core/playbackStatus.js';

// Module references that will be initialized
let cueStoreModule; // Renamed for clarity, will hold the passed cueStore module
let audioControllerModule; // Renamed for clarity
let websocketBindings; // Changed from electronAPIForPreload - WebSocket bindings instead of electronAPI
let actualWebSocketBindingsModule; // Changed from actualIpcBindingsModule - To store the actual WebSocket bindings module
let dragDropHandlerModule; // Renamed for clarity
let appConfigUIModuleInternal; // To hold the passed appConfigUI module
let modalsModule; // To be initialized
let waveformControlsModule;
let isUIModuleFullyInitialized = false; // NEW FLAG

// Core DOM Elements (not managed by sub-modules yet)
let appContainer;
let modeToggleBtn;
let stopAllButton;

// Core UI State
let currentMode = 'edit'; // 'edit' or 'show'
let shiftKeyPressed = false;

// Corrected init signature to match renderer.js
async function init(rcvdCueStore, rcvdAudioController, rcvdWebSocketBindings, rcvdDragDropHandler, rcvdAppConfigUI, rcvdWaveformControls, rcvdActualWebSocketBindings) {
    console.log('UI Core: init function started.');
    console.log('UI Core: Received rcvdWebSocketBindings. Type:', typeof rcvdWebSocketBindings, 'Keys:', rcvdWebSocketBindings ? Object.keys(rcvdWebSocketBindings) : 'undefined');
    console.log('UI Core: Received rcvdActualWebSocketBindings. Type:', typeof rcvdActualWebSocketBindings, 'Keys:', rcvdActualWebSocketBindings ? Object.keys(rcvdActualWebSocketBindings) : 'undefined');

    // In browser environment, we don't need to wait for main process
    // WebSocket connection is already established in renderer.js
    console.log('UI Core: WebSocket bindings ready. Proceeding with UI initialization.');

    // Assign passed modules to scoped variables
    websocketBindings = rcvdWebSocketBindings; // Changed from electronAPIForPreload
    actualWebSocketBindingsModule = rcvdActualWebSocketBindings; // Changed from actualIpcBindingsModule
    cueStoreModule = rcvdCueStore;
    audioControllerModule = rcvdAudioController;
    dragDropHandlerModule = rcvdDragDropHandler; // Store if ui.js needs to interact with it later
    appConfigUIModuleInternal = rcvdAppConfigUI;
    waveformControlsModule = rcvdWaveformControls;

    let uiModules = {}; // Declare uiModules as an object

    // Populate uiModules for sub-module initialization. There is no
    // separate "sidebars" module here — configSidebar.js and
    // propertiesSidebar*.js cover everything the legacy sidebars.js did,
    // except per-cue OSC triggering (intentionally not carried forward).
    modalsModule = modals;
    initFileDrop(cueStoreModule, appConfigUIModuleInternal, modalsModule);
    initPlaybackStatus(cueStoreModule);
    uiModules.cueGrid = cueGrid;
    uiModules.configSidebar = configSidebar;
    uiModules.propertiesSidebar = propertiesSidebar;
    uiModules.waveformControls = waveformControlsModule;
    uiModules.appConfigUI = appConfigUIModuleInternal;

    // AppConfigUI is initialized in renderer.js before ui.init — only wire sidebar API here
    if (appConfigUIModuleInternal && typeof appConfigUIModuleInternal.setUiApi === 'function') {
        appConfigUIModuleInternal.setUiApi({
            toggleSidebar: (name, open) => {
                if (name === 'configSidebar') configSidebar.setConfigSidebarOpen(!!open);
            }
        });
    }

    // Pass the *assigned* cueStoreModule to utils
    utils.initUtils(cueStoreModule); 
    
    cacheCoreDOMElements();
    bindCoreEventListeners();

    const uiCoreInterface = {
        isEditMode,
        openPropertiesSidebar: propertiesSidebar.openPropertiesSidebar,
        getCurrentAppConfig: appConfigUIModuleInternal && typeof appConfigUIModuleInternal.getCurrentAppConfig === 'function' 
            ? appConfigUIModuleInternal.getCurrentAppConfig 
            : () => ({}), // Fallback to empty config
        openNewCueModal: modalsModule.openNewCueModal,
        showMultipleFilesDropModal: modalsModule.showMultipleFilesDropModal,
        highlightPlayingPlaylistItem: propertiesSidebar.highlightPlayingPlaylistItemInSidebar,
        toggleConfigSidebar: configSidebar.toggleConfigSidebar
    };

    // Pass the *assigned* modules to sub-module initializers
    cueGrid.initCueGrid(cueStoreModule, audioControllerModule, dragDropHandlerModule, uiCoreInterface);
    configSidebar.initConfigSidebar();
    projects.init();
    propertiesSidebar.initPropertiesSidebar(cueStoreModule, audioControllerModule, actualWebSocketBindingsModule, uiCoreInterface);
    modalsModule.initModals(cueStoreModule, actualWebSocketBindingsModule, uiCoreInterface, waveformControlsModule);
    
    // Initialize waveformControls if it has an init function
    if (waveformControlsModule && typeof waveformControlsModule.init === 'function') {
        waveformControlsModule.init({
            websocketBindings: actualWebSocketBindingsModule,
            onTrimChange: propertiesSidebar.handleCuePropertyChangeFromWaveform || null,
            cueStore: cueStoreModule
        });
    }
    
    // Make uiModules available globally for other modules to access
    window.uiModules = uiModules;
    
    // updateModeUI(); // Defer this call until after initial cues are loaded
    console.log('UI Core Module Initialized. Mode UI update deferred until cues loaded.');

    // Return the actual module references (or specific functions if preferred)
    const initializedModules = {
        cueGridModule: cueGrid,
        configSidebarModule: configSidebar,
        propertiesSidebarModule: propertiesSidebar,
        modalsModule: modalsModule
        // We can also expose specific functions directly here if that's cleaner for audioController
        // e.g., updateButtonPlayingState: cueGrid.updateButtonPlayingState,
        //       updateCueButtonTime: cueGrid.updateCueButtonTime,
        //       highlightPlayingPlaylistItem: sidebars.highlightPlayingPlaylistItem 
    };

    isUIModuleFullyInitialized = true; // SET FLAG HERE
    console.log('UI Core: isUIModuleFullyInitialized set to true.');
    return initializedModules;
}

let configToggleBtn;
let addFilesButton;
let fileInput;

function cacheCoreDOMElements() {
    appContainer = document.getElementById('appContainer');
    modeToggleBtn = document.getElementById('modeToggleBtn');
    stopAllButton = document.getElementById('stopAllButton');
    configToggleBtn = document.getElementById('configToggleBtn');
    addFilesButton = document.getElementById('addFilesButton');
    fileInput = document.getElementById('fileInput');

    // Modal element caching is now handled by modals.js module
    // App Config Sidebar element caching is now handled by appConfigUI.js module
}

function bindCoreEventListeners() {
    if (modeToggleBtn) modeToggleBtn.addEventListener('click', toggleMode);
    if (configToggleBtn && configSidebar && typeof configSidebar.toggleConfigSidebar === 'function') {
        configToggleBtn.addEventListener('click', () => configSidebar.toggleConfigSidebar());
    }

    if (addFilesButton && fileInput) {
        addFilesButton.addEventListener('click', () => fileInput.click());
        fileInput.addEventListener('change', async () => {
            const files = fileInput.files;
            if (!files || files.length === 0) {
                return;
            }
            const dropTarget = document.getElementById('cueGridContainer')
                || document.getElementById('mainDropArea');
            try {
                if (files.length === 1) {
                    await handleSingleFileDrop(files[0], dropTarget);
                } else {
                    await handleMultipleFileDrop(files, dropTarget);
                }
            } catch (error) {
                console.error('UI Core: Error adding files via file picker:', error);
            } finally {
                fileInput.value = '';
            }
        });
    }

    // XFADE: crossfade mode lives on the server (so every open UI, the
    // remote page and Companion agree on it); the button just asks for a
    // change and repaints from the server's broadcast.
    const crossfadeToggleBtn = document.getElementById('crossfadeToggleBtn');
    const acForCrossfade = audioControllerModule?.default || audioControllerModule;
    if (crossfadeToggleBtn && acForCrossfade?.onCrossfadeModeChange) {
        acForCrossfade.onCrossfadeModeChange((enabled) => {
            crossfadeToggleBtn.classList.toggle('crossfade-enabled', enabled);
            crossfadeToggleBtn.classList.toggle('crossfade-disabled', !enabled);
            crossfadeToggleBtn.setAttribute('aria-pressed', String(enabled));
            crossfadeToggleBtn.title = enabled
                ? 'Crossfade mode is on - click to turn off'
                : 'Crossfade mode is off - click to turn on';
        });
        crossfadeToggleBtn.addEventListener('click', () => {
            acForCrossfade.setCrossfadeMode(!acForCrossfade.isCrossfadeEnabled());
        });
    }

    if (stopAllButton) {
        stopAllButton.addEventListener('click', () => {
            console.log('🛑 UI: Stop All button clicked!');
            // Access .default if audioControllerModule is the namespace import
            const ac = audioControllerModule && audioControllerModule.default ? audioControllerModule.default : audioControllerModule;
            console.log('🛑 UI: audioControllerModule available:', !!ac);
            console.log('🛑 UI: stopAll function available:', typeof ac?.stopAll);
            
            if (ac && typeof ac.stopAll === 'function') {
                const config = appConfigUIModuleInternal && typeof appConfigUIModuleInternal.getCurrentAppConfig === 'function'
                    ? appConfigUIModuleInternal.getCurrentAppConfig() 
                    : {}; // Fallback to empty config
                const behavior = config.defaultStopAllBehavior || 'stop';
                
                // Determine useFade based on behavior
                const useFadeForStopAll = behavior === 'fade_out_and_stop'; 
                
                console.log('🛑 UI: Calling stopAll with options:', { useFade: useFadeForStopAll });
                // Pass useFade directly in the options
                // Also, preserve exceptCueId if it were ever to be used, though not currently by this button.
                ac.stopAll({ useFade: useFadeForStopAll }); 
            } else {
                console.error('🛑 UI: audioController or stopAll function not available!');
            }
        });
    }

    window.addEventListener('keydown', (e) => {
        if (e.key === 'Shift') {
            shiftKeyPressed = true;
            updateModeUI();
        }
        // Esc is the panic key: same as clicking Stop All (so it follows the
        // configured Stop All behavior). It works wherever focus is - nothing
        // else in the UI uses Esc - but holding it down fires only once.
        if (e.key === 'Escape' && !e.repeat && stopAllButton) {
            e.preventDefault();
            stopAllButton.click();
        }
    });
    window.addEventListener('keyup', (e) => {
        if (e.key === 'Shift') {
            shiftKeyPressed = false;
            updateModeUI();
        }
    });

    // Modal event listeners are now handled by modals.js module
    // App Config event listeners are now handled by appConfigUI.js module
}

function getCurrentAppMode() {
    // If shift is pressed, temporarily toggle the mode.
    // Otherwise, use the persistent currentMode.
    if (shiftKeyPressed) {
        return currentMode === 'edit' ? 'show' : 'edit';
    }
    return currentMode;
}

function toggleMode() {
    currentMode = (currentMode === 'edit') ? 'show' : 'edit';
    shiftKeyPressed = false; // Reset shift key on manual toggle
    updateModeUI();
}

function updateModeUI() {
    const effectiveMode = getCurrentAppMode();

    if (effectiveMode === 'show') {
        appContainer.classList.remove('edit-mode');
        appContainer.classList.add('show-mode');
        if (modeToggleBtn) {
            modeToggleBtn.classList.add('show-mode-active');
            modeToggleBtn.classList.remove('edit-mode-active');
            // Change the icon source instead of background image
            const modeToggleIcon = document.getElementById('modeToggleIcon');
            if (modeToggleIcon) {
                modeToggleIcon.src = '/assets/icons/edit.png'; // Changed from '../../assets/icons/edit.png'
            }
        }
    } else { // 'edit'
        appContainer.classList.remove('show-mode');
        appContainer.classList.add('edit-mode');
        if (modeToggleBtn) {
            modeToggleBtn.classList.remove('show-mode-active');
            modeToggleBtn.classList.add('edit-mode-active');
            // Change the icon source instead of background image
            const modeToggleIcon = document.getElementById('modeToggleIcon');
            if (modeToggleIcon) {
                modeToggleIcon.src = '/assets/icons/show_light.png'; // Changed from '../../assets/icons/show_light.png'
            }
        }
    }

    // Cues can be dragged to reorder only in edit mode (WO-074).
    cueGrid.updateCueDraggability();
    
    console.log(`UI Mode Updated: Effective mode is now ${effectiveMode}`);
}

async function loadAndRenderCues() {
    console.log('UI Core: Attempting to load cues...');
    if (!cueStoreModule) {
        console.error('UI Core (loadAndRenderCues): cueStoreModule is not initialized!');
        return;
    }
    await cueStoreModule.loadCuesFromServer();
    console.log('UI Core: Cues loaded.');
    
    if (cueStoreModule && typeof cueStoreModule.getAllCues === 'function') {
        const cuesForGrid = cueStoreModule.getAllCues();
        console.log('UI Core (loadAndRenderCues): Cues retrieved from cueStoreModule for logging:', cuesForGrid);
    } else {
        console.error('UI Core (loadAndRenderCues): cueStoreModule or cueStoreModule.getAllCues is not available for logging!');
    }

    updateModeUI(); // Ensure mode is set before rendering grid
    
    if (cueGrid && typeof cueGrid.renderCues === 'function') {
        console.log('UI Core: Calling cueGrid.renderCues() after loading cues and updating mode.');
        cueGrid.renderCues(); // Explicitly call renderCues here
    } else {
        console.error('UI Core (loadAndRenderCues): cueGrid.renderCues is not available!');
    }
}

function isEditMode() {
    return getCurrentAppMode() === 'edit';
}

// Function to apply a new app configuration received from the server
function applyAppConfiguration(newConfig) {
    if (appConfigUIModuleInternal && typeof appConfigUIModuleInternal.populateConfigSidebar === 'function') {
        console.log('UI Core: Applying new app configuration received from server by calling populateConfigSidebar:', newConfig);
        appConfigUIModuleInternal.populateConfigSidebar(newConfig);
        // After applying, other UI components might need to be notified or refresh if they depend on app config.
        // For example, sidebars.js (for cue properties) gets current config when opening, so that should be fine.
        // If any part of cueGrid depends directly on appConfig that is not passed through cue data, it might need a refresh call.
    } else {
        console.error('UI Core: appConfigUIModuleInternal.populateConfigSidebar is not available to apply new config.');
    }
}

// getCurrentAppConfig MOVED (accessed via appConfigUI.getCurrentAppConfig through uiCoreInterface)

// --- App Configuration Functions (MOVED to appConfigUI.js) ---
// App configuration functions are now handled by appConfigUI.js module

// --- Workspace Change Handling ---

// Every `workspace-updated` broadcast: a rename of the open project only
// updates its name; switching to another project reloads everything.
function handleWorkspaceUpdated(workspace) {
    if (projects.handleWorkspaceUpdated(workspace)) {
        handleWorkspaceChange();
    }
}

async function handleWorkspaceChange() {
    console.log('UI Core: Workspace did change. Reloading cues and app config.');
    
    // Comprehensive cleanup before changing workspace context to prevent memory leaks
    const ac = audioControllerModule && audioControllerModule.default ? audioControllerModule.default : audioControllerModule;
    if (ac && typeof ac.cleanupAllResources === 'function') {
        console.log('UI Core: Performing comprehensive cleanup before workspace change');
        ac.cleanupAllResources({ 
            source: 'workspace_change',
            forceUnload: true 
        });
    } else if (ac && typeof ac.stopAll === 'function') {
        // Fallback to stopAll if cleanupAllResources is not available
        console.log('UI Core: Performing fallback cleanup before workspace change');
        const currentEffectiveConfig = appConfigUIModuleInternal && typeof appConfigUIModuleInternal.getCurrentAppConfig === 'function'
            ? appConfigUIModuleInternal.getCurrentAppConfig() 
            : {};
        const behavior = currentEffectiveConfig.defaultStopAllBehavior || 'stop';
        const useFadeForStopAll = behavior === 'fade_out_and_stop';
        ac.stopAll({ 
            useFade: useFadeForStopAll,
            forceCleanup: true // Use force cleanup if available
        });
    }
    
    propertiesSidebar.hidePropertiesSidebar(); // Close properties sidebar as cue context is changing

    // Reload application configuration from the new workspace via appConfigUI module
    if (appConfigUIModuleInternal && typeof appConfigUIModuleInternal.forceLoadAndApplyAppConfiguration === 'function') {
        try {
            await appConfigUIModuleInternal.forceLoadAndApplyAppConfiguration();
        } catch (error) {
            console.error('UI Core: Failed to reload app config on workspace change:', error);
        }
    }

    // Reload and render cues for the new workspace
    await loadAndRenderCues();

    // No need to explicitly update audioController with appConfig here,
    // as loadAndApplyAppConfig in appConfigUI should handle notifying audioController.
    
    console.log('UI Core: Workspace change handling complete.');
}

// New function to specifically refresh the cue grid display
function refreshCueGrid() {
    if (cueGrid && typeof cueGrid.renderCues === 'function') {
        console.log('UI Core: Refreshing cue grid display.');
        cueGrid.renderCues();
    } else {
        console.warn('UI Core: cueGrid.renderCues is not available for refresh.');
    }
}



function isUIFullyInitialized() { // NEW GETTER
    return isUIModuleFullyInitialized;
}

export {
    init,
    loadAndRenderCues, // Called by renderer.js on init and workspace changes
    handleWorkspaceChange, // Called by WebSocket via renderer.js
    handleWorkspaceUpdated,

    // Core UI utility functions passed to sub-modules as part of uiCoreInterface
    isEditMode,
    // getCurrentAppConfig, // Removed, use uiCoreInterface.getCurrentAppConfig
    updateModeUI, // If called by renderer.js (e.g. after shift key for testing)

    // New global drop handlers (called by dragDropHandler.js)
    handleSingleFileDrop,
    handleMultipleFileDrop,
    refreshCueGrid, // Export the new function
    applyAppConfiguration, // Export the new function
    updateCueButtonTimeDisplay, // Export the new function
    handleCueStatusUpdate,
    getCurrentAppMode, // Export for other modules if they need to know mode without shift key override
    isUIFullyInitialized // EXPORT NEW GETTER
};

