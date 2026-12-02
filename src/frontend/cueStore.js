// Companion_soundboard/src/renderer/cueStore.js
// Manages the client-side cache of cue data.
// Adapted from Electron version to use WebSocket instead of IPC.

let cues = [];
let websocketBindings; // Changed from ipcBindings - To interact with server via WebSocket
let sidebarsAPI; // To notify sidebars to refresh
let uiAPI; // To notify UI to refresh grid
let cueGridAPI; // Specifically for refreshing the cue grid

let isInitialized = false; // Flag to indicate if init has completed

// A failed or timed-out get-cues keeps the cues the store already has (the
// server's cue-list broadcast usually drew them first) and asks again,
// backing off; the next cue-list broadcast makes the retries moot (WO-060).
const LOAD_RETRY_DELAYS_MS = [1000, 2000, 4000, 8000, 16000];
let loadRetryTimer = null;
let loadRetryAttempt = 0;
let loadRetryGeneration = 0; // bumped on cancel: a retry already in flight is then ignored

function cancelLoadRetry() {
    clearTimeout(loadRetryTimer);
    loadRetryTimer = null;
    loadRetryAttempt = 0;
    loadRetryGeneration += 1;
}

function scheduleLoadRetry() {
    if (loadRetryAttempt >= LOAD_RETRY_DELAYS_MS.length) {
        console.error(`CueStore: Giving up loading cues from the server after ${loadRetryAttempt} retries; the next cue-list update from the server will fill the grid.`);
        loadRetryAttempt = 0;
        return;
    }
    const delay = LOAD_RETRY_DELAYS_MS[loadRetryAttempt];
    loadRetryAttempt += 1;
    console.warn(`CueStore: Retrying the cue load in ${delay} ms (retry ${loadRetryAttempt} of ${LOAD_RETRY_DELAYS_MS.length}).`);
    const generation = loadRetryGeneration;
    loadRetryTimer = setTimeout(async () => {
        loadRetryTimer = null;
        const stillWanted = () => generation === loadRetryGeneration;
        const loaded = await fetchCues(stillWanted);
        if (!stillWanted()) return;
        if (loaded) {
            loadRetryAttempt = 0;
            if (cueGridAPI && typeof cueGridAPI.renderCues === 'function') {
                cueGridAPI.renderCues();
            }
        } else {
            scheduleLoadRetry();
        }
    }, delay);
}

// Fields that change while a cue plays (or on every save) without anything
// in the properties form changing.
const RUNTIME_FIELDS = ['status', 'currentTime', 'totalTime', 'currentPlaylistIndex', 'updatedAt', 'filePath'];

function editableSnapshot(cue) {
    if (!cue) return null;
    const copy = { ...cue };
    RUNTIME_FIELDS.forEach((field) => delete copy[field]);
    return JSON.stringify(copy, Object.keys(copy).sort());
}

// The properties sidebar is re-populated from server data when the open
// cue's editable data really changed (e.g. edited from another page) - not
// on every cue-list broadcast (a playlist advancing, any other cue being
// edited), which used to reset the form and reload the waveform constantly,
// and not while the user is typing in it, which ate their keystrokes.
function shouldRefreshPropertiesFor(previousCue, nextCue) {
    const sidebar = document.getElementById('propertiesSidebar');
    const active = document.activeElement;
    if (sidebar && active && sidebar.contains(active) && ['INPUT', 'SELECT', 'TEXTAREA'].includes(active.tagName)) {
        return false;
    }
    return editableSnapshot(previousCue) !== editableSnapshot(nextCue);
}

// This is the actual handler function
function _handleCuesUpdated(updatedCues) {
    if (Array.isArray(updatedCues)) {
        cancelLoadRetry(); // the server's full list, newer than any retry would get
    }
    const previousCues = new Map((cues || []).map((cue) => [cue.id, cue]));
    console.log('**************** CueStore (_handleCuesUpdated) ENTERED ****************');
    console.log('CueStore (_handleCuesUpdated): Received cues from server. Count:', updatedCues ? updatedCues.length : 'N/A');
    if (Array.isArray(updatedCues)) {
        // Deduplicate by id (keep first occurrence) to prevent duplicate cue buttons
        const seenIds = new Set();
        const deduped = updatedCues.filter(cue => {
            const id = cue && cue.id;
            if (!id || seenIds.has(id)) return false;
            seenIds.add(id);
            return true;
        });
        cues = deduped.map(cue => {
            // Log the cue as it comes from server before any potential re-mapping here
            console.log(`CueStore (_handleCuesUpdated MAP): Processing cue ID ${cue.id}. Server version:`, JSON.parse(JSON.stringify(cue)));
            const newMappedCue = {
                ...cue, // Spread the incoming cue first
                enableDucking: cue.enableDucking !== undefined ? cue.enableDucking : false,
                isDuckingTrigger: cue.isDuckingTrigger !== undefined ? cue.isDuckingTrigger : false,
                duckingLevel: cue.duckingLevel !== undefined ? cue.duckingLevel : 80,
            };
            // Ensure trim defaults are respected: start defaults to 0, end remains undefined if not set
            if (newMappedCue.trimStartTime === undefined || newMappedCue.trimStartTime === null) {
                newMappedCue.trimStartTime = 0;
            }
            if (newMappedCue.trimEndTime === 0) {
                // Interpret 0 end as unset; use undefined so UI shows "End" and playback calculates correctly
                delete newMappedCue.trimEndTime;
            }
            console.log(`CueStore (_handleCuesUpdated MAP): Mapped cue ID ${cue.id}. Renderer version:`, JSON.parse(JSON.stringify(newMappedCue)));
            return newMappedCue;
        });

        console.log('CueStore (_handleCuesUpdated): Internal cache updated & sanitized.');

        // Refresh properties sidebar if it's open for a playlist that might have changed
        // sidebarsAPI should be uiHandles.propertiesSidebarModule from init
        // CRITICAL: Skip refresh if update is from waveform trim to prevent infinite loops
        if (sidebarsAPI && typeof sidebarsAPI.getActivePropertiesCueId === 'function' && typeof sidebarsAPI.openPropertiesSidebar === 'function') {
            if (window._waveformTrimUpdateInProgress) {
                console.log('CueStore (_handleCuesUpdated): Skipping properties sidebar refresh - waveform trim update in progress');
            } else {
                const activeCueId = sidebarsAPI.getActivePropertiesCueId();
                if (activeCueId) {
                    const activeCue = cues.find(c => c.id === activeCueId);
                    if (activeCue && shouldRefreshPropertiesFor(previousCues.get(activeCueId), activeCue)) {
                        console.log(`CueStore (_handleCuesUpdated): Active cue ${activeCueId} found, re-opening/refreshing properties view.`);
                        // Re-open properties sidebar to refresh its content with potentially updated cue data
                        sidebarsAPI.openPropertiesSidebar(activeCue);
                    }
                }
            }
        }

        // Check if UI is fully initialized before refreshing the grid
        // uiAPI should be uiHandles.uiModule or similar from init, cueGridAPI for the grid specifically
        if (cueGridAPI && typeof cueGridAPI.renderCues === 'function') {
            console.log("CueStore (_handleCuesUpdated): Calling cueGridAPI.renderCues().");
            cueGridAPI.renderCues(); // Directly call renderCues on the cueGrid module
        } else {
            console.warn('CueStore (_handleCuesUpdated): cueGridAPI.renderCues is not a function.');
        }
    } else {
        console.error('CueStore (_handleCuesUpdated): Invalid data. Expected array.', updatedCues);
    }
}

// Call this function to initialize the module with dependencies
function init(websocketBindingsInstance, uiHandles) { // Changed from ipcRendererBindingsInstance
    websocketBindings = websocketBindingsInstance; // Changed from ipcBindings
    // Store specific UI module handles from uiHandles
    if (uiHandles) {
        sidebarsAPI = uiHandles.propertiesSidebarModule; // Assuming this is how propertiesSidebar API is passed
        cueGridAPI = uiHandles.cueGridModule;         // Assuming this is how cueGrid API is passed
        uiAPI = uiHandles.uiModule;                   // General UI module if needed for other things
        console.log('CueStore init: Received uiHandles. sidebarsAPI set:', !!sidebarsAPI, 'cueGridAPI set:', !!cueGridAPI);
    } else {
        console.warn('CueStore init: uiHandles not provided. UI refresh capabilities might be limited.');
    }

    // ---- START DEBUG LOG ----
    console.log('[CueStore Init Debug] typeof websocketBindings:', typeof websocketBindings);
    if (websocketBindings) {
        console.log('[CueStore Init Debug] websocketBindings object DIRECTLY (keys):', Object.keys(websocketBindings).join(', '));
        console.log('[CueStore Init Debug] typeof websocketBindings.registerCueListUpdatedCallback:', typeof websocketBindings.registerCueListUpdatedCallback);
    }
    // ---- END DEBUG LOG ----

    // Register the handler with websocketBindings
    if (websocketBindings && typeof websocketBindings.registerCueListUpdatedCallback === 'function') {
        websocketBindings.registerCueListUpdatedCallback(_handleCuesUpdated);
        console.log('CueStore: Successfully registered _handleCuesUpdated with websocketBindings.');
    } else {
        console.error('CueStore: Failed to register cue list updated callback. websocketBindings or registerCueListUpdatedCallback not available.');
    }
    isInitialized = true; // Set flag after init completes
}

// Loads the cue list; on failure keeps the cues already in the store and
// retries in the background (see scheduleLoadRetry). Returns whether this
// first attempt worked.
async function loadCuesFromServer() {
    if (!websocketBindings) {
        console.error('CueStore: WebSocket bindings not initialized. Cannot load cues.');
        return false;
    }
    cancelLoadRetry();
    const loaded = await fetchCues();
    if (!loaded) {
        scheduleLoadRetry();
    }
    return loaded;
}

// Asks the server for the cue list and stores it, unless `shouldApply()`
// says by then it is no longer wanted. Returns whether a list came back.
async function fetchCues(shouldApply = () => true) {
    try {
        console.log('CueStore: Requesting cues from server...');
        // Use WebSocket invoke instead of IPC invoke
        const loadedCues = await websocketBindings.invoke('get-cues');
        if (Array.isArray(loadedCues)) {
            if (!shouldApply()) return true;
            // Ensure all cues from server have default trigger structures
            cues = loadedCues.map(cue => ({
                ...cue,
            }));
            // Clean up any lingering properties that might have been missed or from very old files

            console.log('CueStore: Cues loaded from server and sanitized:', cues);
            return true;
        } else {
            console.error('CueStore: Received invalid cue data from server; keeping the cues already loaded:', loadedCues);
            return false;
        }
    } catch (error) {
        console.error('CueStore: Error loading cues from server; keeping the cues already loaded:', error);
        return false;
    }
}

// Note: saveCuesToServer function removed as it's obsolete.
// Individual changes go through addOrUpdateCue/deleteCue and full saves
// are handled by server workspace logic.

function getCueById(id) {
    return cues.find(cue => cue.id === id);
}

function getAllCues() {
    return [...cues]; // Return a copy to prevent direct modification
}

/**
 * Apply updates to a cue in the local store only (no server round-trip).
 * Use after sending update_cue (e.g. waveform trim) so playback sees new values immediately.
 */
function applyLocalCueUpdates(cueId, updates) {
    if (!cueId || !updates || typeof updates !== 'object') return;
    const index = cues.findIndex(c => c.id === cueId);
    if (index === -1) return;
    cues[index] = { ...cues[index], ...updates, updatedAt: new Date().toISOString() };
}

// Adds a new cue or updates an existing one by sending it to the server
async function addOrUpdateCue(cueData) {
    if (!websocketBindings || typeof websocketBindings.invoke !== 'function') {
        console.error('CueStore: WebSocket bindings or invoke function not initialized. Cannot save cue.');
        // Consider throwing an error or returning a promise that rejects
        return { success: false, error: 'WebSocket bindings not available for saving cue.', cue: null };
    }
    // Basic check for cueData validity, especially if it's a new cue (no ID yet)
    if (!cueData) {
        console.error('CueStore: No cue data provided for add/update.');
        return { success: false, error: 'No cue data provided.', cue: null };
    }
    
    // For new cues (no ID), ensure we have either a name, filePath, or valid playlistItems
    if (!cueData.id && !cueData.name && !cueData.filePath && (!cueData.playlistItems || cueData.playlistItems.length === 0)) {
        console.error('CueStore: Invalid or insufficient cue data for add/update.', cueData);
        return { success: false, error: 'Invalid or insufficient cue data provided.', cue: null };
    }

    // Sanitize cueData before sending to server
    const sanitizedCueData = {
        ...cueData,
    };

    console.log(`CueStore: Sending cue (ID: ${sanitizedCueData.id || 'new'}) to server for add/update.`);
    try {
        // The server will handle adding/updating, fetch durations, save, and then broadcast 'cues-updated'.
        // This store will then be updated by _handleCuesUpdated when that event is received.
        const result = await websocketBindings.invoke('add-or-update-cue', sanitizedCueData); 
        if (result && result.success) {
            console.log(`CueStore: Cue (ID: ${result.cue.id}) processed successfully by server.`);
            // No direct modification of 'cues' here. It will be updated via 'cues-updated' event.
        } else {
            console.error('CueStore: Server failed to add/update cue.', result ? result.error : 'Unknown error');
        }
        return result; // Return the result from server { success, cue, error }
    } catch (error) {
        console.error('CueStore: Error calling addOrUpdateCue WebSocket binding:', error);
        return { success: false, error: error.message || 'WebSocket call failed', cue: null };
    }
}

async function deleteCue(id) {
    if (!websocketBindings || typeof websocketBindings.invoke !== 'function') { 
        console.error('CueStore: WebSocket bindings or invoke function not initialized. Cannot delete cue.');
        return { success: false, error: 'WebSocket bindings not available for deleting cue.' };
    }
    if (!id) {
        console.error('CueStore: Invalid cue ID for deletion.');
        return { success: false, error: 'Invalid cue ID for deletion.' };
    }

    console.log(`CueStore: Sending delete request for cue ID: ${id} to server.`);
    try {
        // Server handles deletion, saving, and broadcasting 'cues-updated'.
        const result = await websocketBindings.invoke('delete-cue', id);
        if (result && result.success) {
            console.log(`CueStore: Cue (ID: ${id}) delete request sent successfully to server.`);
            // No direct modification of 'cues' here. It will be updated via 'cues-updated' event.
        } else {
            console.error('CueStore: Server failed to delete cue.', result ? result.error : 'Unknown error');
        }
        return result; // Return { success, error }
    } catch (error) {
        console.error('CueStore: Error calling deleteCue WebSocket binding:', error);
        return { success: false, error: error.message || 'WebSocket call failed' };
    }
}

// New function to update the local cues cache from an authoritative server update
// RENAMED from setCuesFromMain
// THIS FUNCTION IS NOW EFFECTIVELY INLINED/HANDLED BY websocketBindings.onCueListUpdated above.
// We keep it separate for clarity if we want to call it from elsewhere, but it duplicates logic now.
// For now, let's assume the websocketBindings.onCueListUpdated is the primary handler.

function isCueStoreReady() {
    return isInitialized;
}

async function reorderCues(newOrder) {
    // newOrder is an array of cue IDs in the desired order
    if (!websocketBindings || typeof websocketBindings.invoke !== 'function') {
        console.error('CueStore: WebSocket bindings or invoke function not initialized. Cannot reorder cues.');
        return { success: false, error: 'WebSocket bindings not available for reordering cues.' };
    }
    
    const allCues = getAllCues();
    const reorderedCues = newOrder.map(cueId => 
        allCues.find(c => c.id === cueId)
    ).filter(c => c !== undefined);
    
    if (reorderedCues.length !== allCues.length) {
        console.warn('CueStore: Reordered cues count does not match total cues. Some cues may be missing.');
    }
    
    console.log(`CueStore: Reordering ${reorderedCues.length} cues to new order.`);
    try {
        const result = await websocketBindings.invoke('save-reordered-cues', reorderedCues);
        if (result && result.success) {
            console.log(`CueStore: Cues reordered successfully.`);
        } else {
            console.error('CueStore: Failed to reorder cues.', result ? result.error : 'Unknown error');
        }
        return result;
    } catch (error) {
        console.error('CueStore: Error calling saveReorderedCues WebSocket binding:', error);
        return { success: false, error: error.message || 'WebSocket call failed' };
    }
}

async function saveReorderedCues(reorderedCues) {
    // Alias for reorderCues that takes the array directly
    const newOrder = reorderedCues.map(c => c.id);
    return reorderCues(newOrder);
}

export { init, loadCuesFromServer, getCueById, getAllCues, addOrUpdateCue, deleteCue, isCueStoreReady, reorderCues, saveReorderedCues, applyLocalCueUpdates };

