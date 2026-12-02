// src/frontend/ui/core/playbackStatus.js
// Playback status from the server (cue_status, playback-time-update) shown on
// the cue buttons and the properties sidebar's playlist. Split out of ui.js,
// which re-exports these and passes the cue store in with initPlaybackStatus().

import * as cueGrid from '../cueGrid.js';
import * as propertiesSidebar from '../propertiesSidebar.js';

let cueStoreModule;

function initPlaybackStatus(rcvdCueStore) {
    cueStoreModule = rcvdCueStore;
}

// Highlights the playing item in the properties sidebar's playlist (when
// that playlist is the one open), from the server's playlist position.
function syncPlaylistHighlight(cueId, status, playlistIndex) {
    const cue = cueStoreModule?.getCueById?.(cueId);
    if (!cue || cue.type !== 'playlist' || typeof propertiesSidebar.highlightPlayingPlaylistItemInSidebar !== 'function') {
        return;
    }
    const isActive = status === 'playing' || status === 'paused';
    const index = typeof playlistIndex === 'number' ? playlistIndex : cue.currentPlaylistIndex;
    const itemId = isActive ? (cue.playlistItems?.[index]?.id ?? null) : null;
    propertiesSidebar.highlightPlayingPlaylistItemInSidebar(cueId, itemId);
}

// Function called by WebSocket bindings when playback time updates are received from server
function handleCueStatusUpdate(payload) {
    if (!payload?.cueId || !cueGrid) {
        return;
    }

    const { cueId, status } = payload;
    const isPlaying = status === 'playing';
    const isPaused = status === 'paused';
    const isCued = status === 'cued_next' || status === 'cued';

    if (cueGrid.updateButtonPlayingState) {
        cueGrid.updateButtonPlayingState(cueId, isPlaying || isPaused, null, isCued, null);
    }
    syncPlaylistHighlight(cueId, status, payload.playlistIndex);
}

function updateCueButtonTimeDisplay(data) {
    if (!cueGrid || typeof cueGrid.updateCueButtonTime !== 'function') {
        // console.warn('[UI_CORE_DEBUG] cueGrid.updateCueButtonTime is not available.');
        return;
    }
    // console.log(`[UI_TIME_DEBUG] updateCueButtonTimeDisplay called for cueId: ${data.cueId}, currentTimeSec: ${data.currentTimeSec}, status: ${data.status}`);

    // Ensure data contains necessary fields. Defaulting fade states to false if not present.
    const cueId = data.cueId;
    const isFadingIn = data.isFadingIn || false;
    const isFadingOut = data.isFadingOut || false;
    const fadeTimeRemainingMs = data.fadeTimeRemainingMs || 0;

    if (cueId) {
        const timeData = {
            currentTimeFormatted: data.currentTimeFormatted || '00:00',
            currentTime: data.currentTimeSec || 0,
            duration: data.totalDurationSec || 0,
            durationFormatted: data.totalDurationFormatted || '00:00',
            remainingTime: data.remainingTimeSec || 0,
            remainingTimeFormatted: data.remainingTimeFormatted || '00:00'
        };
        cueGrid.updateCueButtonTimeWithData(cueId, timeData, null, isFadingIn, isFadingOut, fadeTimeRemainingMs);
        if (typeof cueGrid.updateCueButtonLevel === 'function') {
            cueGrid.updateCueButtonLevel(cueId, data.peakLevel || 0);
        }
        // Update playing state (playing/paused/cued classes) so buttons show visual feedback
        const status = data.status || 'stopped';
        const isPlaying = status === 'playing';
        const isPaused = status === 'paused';
        const isCued = status === 'cued_next' || status === 'cued';
        if (cueGrid.updateButtonPlayingState) {
            cueGrid.updateButtonPlayingState(cueId, isPlaying || isPaused, null, isCued, null);
        }
        if (typeof data.playlistIndex === 'number') {
            syncPlaylistHighlight(cueId, status, data.playlistIndex);
        }
    } else {
        // console.warn('[UI_CORE_DEBUG] updateCueButtonTimeDisplay: cueId missing in data', data);
    }
}

export {
    initPlaybackStatus,
    handleCueStatusUpdate,
    updateCueButtonTimeDisplay
};
