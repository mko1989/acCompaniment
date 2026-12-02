// Companion_soundboard/src/renderer/renderer.js
// Main entry point for the browser-based renderer process.
// Initializes and coordinates other renderer modules.
// Adapted from Electron version to use WebSocket instead of IPC.

// Import modules (some may not be ported yet - will be added as we port them)
import * as audioController from './audio/audioController.js';
import * as cueStore from './cueStore.js';
import * as dragDropHandler from './dragDropHandler.js';
import * as ui from './ui.js';
import * as appConfigUI from './ui/appConfigUI.js';
import * as waveformControls from './ui/waveformControls.js';
import { showErrorBanner } from './ui/errorBanner.js';
// import * as sidebars from './ui/propertiesSidebar.js'; // TODO: Port this

// The server sends every cue's live state (and crossfade mode) the moment
// the WebSocket connects - well before initialization below finishes.
// audioController's state cache needs no initialization, so expose it now
// or those first messages are dropped (a page opened mid-show would show
// cued or paused cues as idle, and crossfade mode as off).
window.audioController = audioController.default;

// The WebSocket connection. It is replaced on every reconnect, so it is the
// one source of truth for "the current socket": other modules never keep a
// copy of it - they send and invoke through websocketBindings below (WO-076).
let websocket = null;
let hasConnectedBefore = false;

// Callback for cue list updates
let _cueListUpdatedCallback = null;
let cuesUpdatedListenerRegistered = false;
let queuedCuesUpdate = null;

// Function to initialize WebSocket connection
async function initWebSocket() {
    return new Promise((resolve, reject) => {
        try {
            const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
            const wsUrl = `${protocol}//${window.location.host}`;
            
            console.log('Renderer: Connecting to WebSocket server at:', wsUrl);
            websocket = new WebSocket(wsUrl);
            
            websocket.onopen = () => {
                console.log('Renderer: WebSocket connected successfully.');
                if (hasConnectedBefore) {
                    handleReconnected();
                }
                hasConnectedBefore = true;
                resolve(websocket);
            };
            
            websocket.onerror = (error) => {
                console.error('Renderer: WebSocket connection error:', error);
                reject(error);
            };
            
            websocket.onclose = () => {
                console.log('Renderer: WebSocket connection closed.');
                // Attempt to reconnect after 3 seconds
                setTimeout(() => {
                    console.log('Renderer: Attempting to reconnect WebSocket...');
                    initWebSocket().catch(err => {
                        console.error('Renderer: Failed to reconnect WebSocket:', err);
                    });
                }, 3000);
            };
            
            websocket.onmessage = (event) => {
                try {
                    const data = JSON.parse(event.data);
                    handleWebSocketMessage(data);
                } catch (error) {
                    console.error('Renderer: Error parsing WebSocket message:', error);
                }
            };
            
        } catch (error) {
            console.error('Renderer: Error creating WebSocket connection:', error);
            reject(error);
        }
    });
}

// After a reconnect the server sends its current state again, as it does to
// any new connection: the cue list, then a cue_status for each cue that is
// playing, paused or cued. Cues that stopped while the page was cut off get
// no message, so forget the playback state from before the drop (the cue
// list that follows redraws every button from it). Runs on 'open', which
// comes before any message on the new socket.
function handleReconnected() {
    console.log('Renderer: WebSocket reconnected - re-syncing playback state from the server.');
    audioController.default.clearServerPlaybackState();
}

// Handle incoming WebSocket messages
function handleWebSocketMessage(data) {
    console.log('Renderer: Received WebSocket message:', data.type);
    
    // Route messages to appropriate handlers
    switch (data.type) {
        case 'cues-updated':
        case 'cues-updated-from-main':
            // Handle cues update via registered callback
            const cues = data.payload?.cues || data.payload;
            if (typeof _cueListUpdatedCallback === 'function') {
                console.log(`Renderer: Invoking _cueListUpdatedCallback with ${cues ? cues.length : 'N/A'} cues.`);
                _cueListUpdatedCallback(cues);
            } else {
                console.warn('Renderer: cues-updated event received, but _cueListUpdatedCallback is not registered.');
                // Queue the update if callback not yet registered
                queuedCuesUpdate = cues;
            }
            break;
            
        case 'config-updated':
            // Handle config update
            const config = data.payload?.config || data.payload;
            if (window.ui && typeof window.ui.applyAppConfiguration === 'function') {
                window.ui.applyAppConfiguration(config);
            } else if (window.appConfigUI && typeof window.appConfigUI.populateConfigSidebar === 'function') {
                window.appConfigUI.populateConfigSidebar(config);
            }
            break;
            
        case 'workspace-updated':
            // The open project was renamed or switched (see
            // ui.handleWorkspaceUpdated: only a switch reloads everything).
            if (window.ui && typeof window.ui.handleWorkspaceUpdated === 'function') {
                window.ui.handleWorkspaceUpdated(data.payload?.workspace);
            }
            break;
            
        case 'playback-time-update':
            // Update the cached server playback state BEFORE triggering any
            // UI redraw - updateButtonPlayingState reads that cache via
            // audioController.getPlaybackTimes(), so updating it after the
            // redraw call means the redraw sees the stale (pre-update) state.
            if (data.payload?.cueId && window.audioController?.updateServerPlaybackState) {
                window.audioController.updateServerPlaybackState({
                    cueId: data.payload.cueId,
                    status: data.payload.status,
                    currentTimeSec: data.payload.currentTimeSec,
                    totalTimeSec: data.payload.totalDurationSec,
                    isFadingIn: data.payload.isFadingIn,
                    isFadingOut: data.payload.isFadingOut,
                    fadeTimeRemainingMs: data.payload.fadeTimeRemainingMs,
                    isDucked: data.payload.isDucked,
                    voiceCount: data.payload.voiceCount,
                    playlistIndex: data.payload.playlistIndex,
                    nextPlaylistIndex: data.payload.nextPlaylistIndex,
                });
            }
            if (data.payload && window.ui && typeof window.ui.updateCueButtonTimeDisplay === 'function') {
                window.ui.updateCueButtonTimeDisplay(data.payload);
            }
            break;

        case 'cue_status':
            // Same ordering requirement as playback-time-update above - the
            // cache must reflect this update before handleCueStatusUpdate
            // triggers a redraw, otherwise a stop/complete transition can
            // read the stale "still playing" cache and leave the button
            // stuck showing .playing indefinitely (no further broadcast
            // arrives for a cue once it's stopped, so the class never
            // corrects itself later).
            if (data.payload && window.audioController?.updateServerPlaybackState) {
                window.audioController.updateServerPlaybackState(data.payload);
            }
            if (data.payload && window.ui && typeof window.ui.handleCueStatusUpdate === 'function') {
                window.ui.handleCueStatusUpdate(data.payload);
            }
            break;

        case 'crossfade-mode-updated':
            window.audioController?.setCrossfadeModeFromServer?.(data.payload?.enabled);
            break;

        case 'audio-engine-error':
            // Native audio engine problem (e.g. output device disconnected
            // mid-show). Playback may have silently stopped producing
            // sound - surface it instead of leaving the operator guessing.
            showErrorBanner(`Audio engine error: ${data.payload?.message || 'Unknown audio engine error'}`);
            break;

        default:
            // Check if it's a response to an invoke call
            if (data.requestId && data.type && data.type.endsWith('_response')) {
                // This will be handled by the invoke promise handler
                return;
            }
            console.log('Renderer: Unhandled WebSocket message type:', data.type);
    }
}

// WebSocket-based IPC bindings (simplified version)
const websocketBindings = {
    // Returns whether the message went out.
    send: (channel, payload) => {
        if (websocket && websocket.readyState === WebSocket.OPEN) {
            websocket.send(JSON.stringify({
                type: channel,
                payload: payload
            }));
            return true;
        }
        console.warn(`Renderer: WebSocket not connected, cannot send message: ${channel}`);
        return false;
    },
    
    invoke: async (channel, ...args) => {
        return new Promise((resolve, reject) => {
            // The reply comes back on the socket the request went out on
            // (a reconnect meanwhile replaces `websocket`).
            const socket = websocket;
            if (!socket || socket.readyState !== WebSocket.OPEN) {
                reject(new Error('WebSocket not connected'));
                return;
            }
            
            const requestId = `req_${Date.now()}_${Math.random()}`;
            let timeoutId = null;
            const finish = () => {
                clearTimeout(timeoutId);
                socket.removeEventListener('message', responseHandler);
                socket.removeEventListener('close', closeHandler);
            };
            // No reply can come once that socket is gone - fail now rather
            // than at the timeout.
            const closeHandler = () => {
                finish();
                reject(new Error(`WebSocket closed before the reply to ${channel}`));
            };
            
            // Set up one-time listener for response
            const responseHandler = (event) => {
                try {
                    const data = JSON.parse(event.data);
                    // Handle both response format and direct response
                    if ((data.type === `${channel}_response` || data.type === `response_${channel}`) && data.requestId === requestId) {
                        finish();
                        if (data.error) {
                            reject(new Error(data.error));
                        } else {
                            // Return payload if available, otherwise return the whole data
                            resolve(data.payload !== undefined ? data.payload : data);
                        }
                    } else if (data.requestId === requestId) {
                        // Handle direct response with requestId match
                        finish();
                        if (data.error) {
                            reject(new Error(data.error));
                        } else {
                            resolve(data.payload !== undefined ? data.payload : data);
                        }
                    }
                } catch (error) {
                    finish();
                    reject(error);
                }
            };
            
            socket.addEventListener('message', responseHandler);
            socket.addEventListener('close', closeHandler);
            
            // Send request - handle single argument vs multiple arguments
            const payload = args.length === 1 ? args[0] : args;
            socket.send(JSON.stringify({
                type: channel,
                requestId: requestId,
                payload: payload
            }));
            
            // Timeout after 10 seconds
            timeoutId = setTimeout(() => {
                finish();
                reject(new Error(`Request timeout: ${channel}`));
            }, 10000);
        });
    },
    
    on: (channel, callback) => {
        // Store callback for later use
        if (!websocketBindings._listeners) {
            websocketBindings._listeners = {};
        }
        if (!websocketBindings._listeners[channel]) {
            websocketBindings._listeners[channel] = [];
        }
        websocketBindings._listeners[channel].push(callback);
    },
    
    // Register callback for cue list updates (similar to ipcRendererBindings)
    registerCueListUpdatedCallback: (callback) => {
        console.log('WebSocket Binding: registerCueListUpdatedCallback CALLED. Registering callback:', typeof callback === 'function' ? 'Function received' : 'NOT a function');
        if (typeof callback === 'function') {
            _cueListUpdatedCallback = callback; // Store the callback
            console.log('WebSocket Binding: _cueListUpdatedCallback has been SET.');
            
            // Set up the listener only if it hasn't been done already
            if (!cuesUpdatedListenerRegistered && websocket) {
                console.log(`WebSocket Binding: Setting up 'cues-updated' listener NOW.`);
                // The listener is already set up in handleWebSocketMessage, we just need to mark it as registered
                cuesUpdatedListenerRegistered = true;
                console.log('WebSocket Binding: cues-updated listener has been registered.');
            } else if (cuesUpdatedListenerRegistered) {
                console.log('WebSocket Binding: cues-updated listener was already registered.');
            } else {
                console.error('WebSocket Binding: Cannot register cues-updated listener - websocket not available.');
            }
            
            // Process any queued update immediately with the now registered callback
            if (queuedCuesUpdate) {
                console.log('WebSocket Binding: Found queued cues update. Processing it now with the new callback.');
                if (typeof _cueListUpdatedCallback === 'function') {
                    _cueListUpdatedCallback(queuedCuesUpdate);
                } else {
                    console.error('WebSocket Binding: Queued update exists, but _cueListUpdatedCallback is not callable even after assignment!');
                }
                queuedCuesUpdate = null; // Clear the queue
            }
        } else {
            console.error('WebSocket Binding: Attempted to register a non-function as cue list updated callback.');
        }
    }
};

document.addEventListener('DOMContentLoaded', async () => {
    console.log('Renderer process starting initialization...');

    try {
        // 1. Initialize WebSocket connection (replaces Electron API)
        console.log('Renderer: Initializing WebSocket connection...');
        await initWebSocket();
        console.log('Renderer: WebSocket connection initialized.');

        // 2. Initialize AppConfigUI (needs WebSocket)
        console.log('Renderer: Initializing AppConfigUI...');
        const initialAppConfig = await appConfigUI.init(websocketBindings);
        console.log('Renderer: AppConfigUI initialized. Received config:', initialAppConfig);

        // 3. Initialize Main UI module (which also initializes its sub-modules: cueGrid, sidebars, modals)
        console.log('Renderer: Initializing Main UI Module (ui.js)...');
        const uiHandles = await ui.init(
            cueStore,         // cueStore module (not yet fully initialized with UI refs, but object exists)
            audioController,  // audioController module (not yet fully initialized with UI refs, but object exists)
            websocketBindings, // WebSocket bindings instead of electronAPI
            dragDropHandler,  // Module object (init called later)
            appConfigUI,      // appConfigUI module (now ported)
            waveformControls, // waveformControls module (now ported)
            websocketBindings // Pass the actual WebSocket bindings (for uiCoreInterface)
        );
        console.log('Renderer: Main UI Module initialized. Received uiHandles:', uiHandles);

        // 4. Initialize CueStore (needs WebSocket and UI Handles for refreshes)
        console.log('Renderer: Initializing CueStore...');
        cueStore.init(websocketBindings, uiHandles); // Pass uiHandles
        console.log('Renderer: CueStore initialized.');

        // 5. Initialize AudioController (server-primary playback - see
        // src/frontend/audio/audioController.js for why this only needs
        // cueStore + the WebSocket bindings, not the UI modules). It gets the
        // bindings, not the socket: a reconnect replaces the socket (WO-076).
        console.log('Renderer: Initializing AudioController...');
        await audioController.default.init(cueStore, websocketBindings);
        console.log('Renderer: AudioController initialized.');

        // 6. WaveformControls is initialized in ui.js during ui.init()
        // It's already set up with WebSocket bindings and onTrimChange callback

        // 7. Expose modules to window for global access (if needed)
        // Modules are already accessible through their respective exports and references

        // 8. Initialize DragDropHandler (now with ui and cueStore fully initialized)
        console.log('Renderer: Initializing DragDropHandler...');
        dragDropHandler.init(
            ui, // ui module
            cueStore, 
            appConfigUI, // appConfigUI module (now ported)
            uiHandles.modalsModule // modalsModule from ui.init (now ported)
        );
        console.log('Renderer: DragDropHandler initialized.');

        // 9. Load initial data and render UI (triggers cueGrid.renderCues via ui.js)
        try {
            await ui.loadAndRenderCues(); 
            console.log('Renderer: Cues loaded and UI rendered after all initializations.');
        } catch (error) {
            console.error('Renderer: Error during final cue load and render:', error);
            const body = document.querySelector('body');
            if (body) {
                body.innerHTML = '<div style="color: red; padding: 20px;"><h1>Error initializing application</h1><p>Could not load cue data. Please check console for details and try restarting.</p></div>';
            }
        }

        console.log('Renderer: All core modules initialized successfully.');

        window.ui = ui;
        window.audioController = audioController.default;
        console.log('Renderer: UI module exposed to window.ui');

    } catch (error) {
        console.error('Renderer: Fatal error during initialization:', error);
        const body = document.querySelector('body');
        if (body) {
            body.innerHTML = '<div style="color: red; padding: 20px;"><h1>Error initializing application</h1><p>Failed to initialize. Please check console for details and try restarting.</p></div>';
        }
    }
});

// Other modules talk to the server through the bindings only - never through
// a socket they keep (a reconnect replaces it; WO-076).
export { websocketBindings };

