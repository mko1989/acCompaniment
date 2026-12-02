/**
 * Waveform Controls Component for Browser Interface
 * 
 * Manages waveform display and editing controls.
 * Based on the original acCompaniment Electron version.
 */

// The class's methods are split by topic into ui/waveformControls/ (input.js,
// trim.js, expanded.js, display.js) and mixed into it below; this file keeps
// the constructor, the trim updates sent to the server and the module-level
// API. zoom.js (wheel zoom) and time.js (time formatting) are plain functions.
import { inputMethods } from './waveformControls/input.js';
import { trimMethods } from './waveformControls/trim.js';
import { expandedMethods } from './waveformControls/expanded.js';
import { displayMethods } from './waveformControls/display.js';
import { formatWaveformTime } from './waveformControls/time.js';

class WaveformControls {
    constructor(audioController) {
        this.audioController = audioController;
        this.websocketBindings = null; // Will be set from module-level websocketBindingsModule
        this.cueStore = null; // Optional: for optimistic local trim updates
        this.waveform = null;
        this.expandedWaveform = null;
        this.isInitialized = false;
        this.currentCue = null;
        this.trimStartTime = 0;
        this.trimEndTime = 0;
        // Functions that remove the current waveforms' wheel-zoom listeners (zoom.js).
        this._detachZoom = null;
        this._detachExpandedZoom = null;
        
        this.init();
    }
    
    init() {
        this.setupEventListeners();
        this.setupKeyboardControls();
        console.log('WaveformControls initialized');
    }
    
    updateTrimProperty(property, value) {
        const wsBindings = this.websocketBindings || websocketBindingsModule;
        const sendFn = (wsBindings && typeof wsBindings.send === 'function') ? wsBindings.send : null;
        const acSend = (this.audioController != null && typeof this.audioController.sendWebSocketMessage === 'function')
            ? this.audioController.sendWebSocketMessage.bind(this.audioController)
            : null;
        
        try {
            if (sendFn) {
                sendFn('update_cue', {
                    cueId: this.currentCue?.id,
                    updates: { [property]: value }
                });
            } else if (acSend) {
                acSend({
                    type: 'update_cue_property',
                    payload: { property, value }
                });
            } else {
                console.warn('WaveformControls: No WebSocket bindings available to send property update');
            }
        } catch (err) {
            console.error('WaveformControls: Error sending property update:', err);
        }
    }
    
    updateCueTrimTimes() {
        if (!this.currentCue) return;
        
        // Use websocketBindings if available, otherwise try audioController (with null-safe fallback)
        const wsBindings = this.websocketBindings || websocketBindingsModule;
        const sendFn = (wsBindings && typeof wsBindings.send === 'function') ? wsBindings.send : null;
        const acSend = (this.audioController != null && typeof this.audioController.sendWebSocketMessage === 'function')
            ? this.audioController.sendWebSocketMessage.bind(this.audioController)
            : null;
        
        try {
            if (sendFn) {
                sendFn('update_cue', {
                    cueId: this.currentCue.id,
                    updates: {
                        trimStartTime: this.trimStartTime,
                        trimEndTime: this.trimEndTime
                    }
                });
            } else if (acSend) {
                acSend({
                    type: 'update_cue',
                    payload: {
                        cueId: this.currentCue.id,
                        updates: {
                            trimStartTime: this.trimStartTime,
                            trimEndTime: this.trimEndTime
                        }
                    }
                });
            } else {
                console.warn('WaveformControls: No WebSocket bindings available to send trim time update');
            }
            // Optimistic local update so playback sees new trim immediately (no wait for server round-trip)
            if (this.cueStore && typeof this.cueStore.applyLocalCueUpdates === 'function') {
                const updates = { trimStartTime: this.trimStartTime };
                if (this.trimEndTime > 0) updates.trimEndTime = this.trimEndTime;
                this.cueStore.applyLocalCueUpdates(this.currentCue.id, updates);
            }
            // Notify sidebar with (trimStart, trimEnd) so it can update form state and save immediately.
            if (onTrimChangeCallback && typeof onTrimChangeCallback === 'function') {
                onTrimChangeCallback(this.trimStartTime, this.trimEndTime);
            }
        } catch (err) {
            console.error('WaveformControls: Error sending trim time update:', err);
        }
    }
}

Object.assign(WaveformControls.prototype, inputMethods, trimMethods, expandedMethods, displayMethods);

// Module-level instance for compatibility with modular initialization
let waveformControlsInstance = null;
let onTrimChangeCallback = null;
let websocketBindingsModule = null;

/**
 * Initialize waveform controls module (compatible with original modular structure)
 * @param {object} dependencies - Object containing websocketBindings and onTrimChange callback
 */
function init(dependencies) {
    console.log('WaveformControls: Initializing module...');
    console.log('WaveformControls: Dependencies received:', dependencies);
    
    websocketBindingsModule = dependencies.websocketBindings;
    onTrimChangeCallback = dependencies.onTrimChange;
    if (dependencies.cueStore) {
        if (waveformControlsInstance) waveformControlsInstance.cueStore = dependencies.cueStore;
    }
    
    // Create instance if it doesn't exist
    if (!waveformControlsInstance) {
        // Note: audioController is not available here, so we'll create a minimal instance
        // The instance will be properly initialized when needed
        waveformControlsInstance = new WaveformControls(null);
    }
    
    // Store websocketBindings and cueStore on the instance
    if (waveformControlsInstance) {
        if (websocketBindingsModule) waveformControlsInstance.websocketBindings = websocketBindingsModule;
        if (dependencies.cueStore) waveformControlsInstance.cueStore = dependencies.cueStore;
    }
    
    // Store the callback for trim changes
    if (typeof onTrimChangeCallback === 'function') {
        console.log('WaveformControls: onTrimChange callback registered');
    } else {
        console.warn('WaveformControls: onTrimChange callback not provided or not a function');
    }
    
    console.log('WaveformControls: Module initialized');
}

/**
 * Show waveform for a cue (module-level wrapper)
 * @param {object} cue - The cue object
 */
function showWaveformForCue(cue) {
    if (waveformControlsInstance) {
        // Ensure websocketBindings is set on the instance
        if (websocketBindingsModule && !waveformControlsInstance.websocketBindings) {
            waveformControlsInstance.websocketBindings = websocketBindingsModule;
        }
        waveformControlsInstance.showWaveformForCue(cue);
    } else {
        console.warn('WaveformControls: Instance not initialized, creating new instance');
        waveformControlsInstance = new WaveformControls(null);
        if (websocketBindingsModule) {
            waveformControlsInstance.websocketBindings = websocketBindingsModule;
        }
        waveformControlsInstance.showWaveformForCue(cue);
    }
}

/**
 * Hide and destroy waveform (module-level wrapper)
 */
function hideAndDestroyWaveform() {
    if (waveformControlsInstance) {
        waveformControlsInstance.hideAndDestroyWaveform();
    }
}

// Export both the class and module-level functions for compatibility
export {
    init,
    showWaveformForCue,
    hideAndDestroyWaveform,
    formatWaveformTime
};

// Also export as default for compatibility
export default {
    init,
    showWaveformForCue,
    hideAndDestroyWaveform,
    formatWaveformTime,
    // Also export the class for direct instantiation if needed
    WaveformControls
};