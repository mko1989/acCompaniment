// src/frontend/ui/cueGrid/buttonState.js
// A cue button's state: playing / paused / cued classes, the name and playlist
// item lines, the status icon, badges and the VU meter.

import { cueStore, audioController } from './context.js';
import { updateCueButtonTime } from './time.js';

// Shows a playing track's name (and the "now/next" item names); names come
// from files, so they're text, not markup.
function escapeHtml(text) {
    return String(text ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}

// Thresholds for the VU meter fill color, on a 0-1 peak scale.
const VU_METER_AMBER_THRESHOLD = 0.7;
const VU_METER_RED_THRESHOLD = 0.9;

function updateCueButtonLevel(cueId, level) {
    const fillElem = document.querySelector(`#cue-vu-meter-${cueId} .cue-vu-meter-fill`);
    if (!fillElem) {
        return;
    }
    const clamped = Math.max(0, Math.min(1, Number(level) || 0));
    fillElem.style.width = `${(clamped * 100).toFixed(1)}%`;
    fillElem.classList.toggle('cue-vu-meter-fill-red', clamped >= VU_METER_RED_THRESHOLD);
    fillElem.classList.toggle('cue-vu-meter-fill-amber', clamped >= VU_METER_AMBER_THRESHOLD && clamped < VU_METER_RED_THRESHOLD);
}

function updateButtonPlayingState(cueId, isPlaying, statusTextArg = null, isCuedOverride = false, elements = null) {
    const button = document.getElementById(`cue-btn-${cueId}`);
    if (!button || !cueStore || !audioController) return;
    const cue = cueStore.getCueById(cueId);
    if (!cue) return;

    const statusIndicator = button.querySelector('.cue-status-indicator');
    const nameContainer = button.querySelector('.cue-button-name-container');
    let nameHTML = ''; // Start with empty and build up
    const mainCueNameSpan = `<span class="cue-button-main-name">${escapeHtml(cue.name || 'Cue')}</span>`;
    nameHTML += mainCueNameSpan;

    let statusIconSrc = '/assets/icons/stop.png'; // Changed from '../../assets/icons/stop.png'
    let statusIconAlt = 'Stopped';

    // Ensure a text indicator element exists or create it
    let cuedTextIndicator = button.querySelector('.cue-cued-text-indicator');
    if (!cuedTextIndicator) {
        cuedTextIndicator = document.createElement('div');
        cuedTextIndicator.className = 'cue-cued-text-indicator';
        button.insertBefore(cuedTextIndicator, button.firstChild); // Add to top-left
    }

    button.classList.remove('playing', 'paused', 'cued', 'ducked');
    statusIndicator.style.display = 'block'; // Default to visible
    cuedTextIndicator.style.display = 'none'; // Default to hidden

    // No live playback-time-update broadcasts arrive once a cue stops, so the
    // VU meter would otherwise stick at its last level - reset it here.
    if (!isPlaying) {
        updateCueButtonLevel(cueId, 0);
    }

    // Handle crossfade status text (if provided)
    // Only treat as crossfade text if it contains fade-related keywords
    const isCrossfadeText = statusTextArg && (statusTextArg.includes('Fade Out') || statusTextArg.includes('Fade In') || statusTextArg.includes('Crossfade'));

    if (isCrossfadeText) {
        console.log(`🎵 [CueGrid] Displaying crossfade text: "${statusTextArg}" for cue ${cueId}`);

        // Apply crossfade styling directly to the button
        button.classList.add('crossfade-active');

        // Change button background for crossfade with !important to override hover
        if (statusTextArg.includes('Fade Out')) {
            button.style.setProperty('background-color', 'rgba(255, 69, 0, 0.8)', 'important'); // Red-orange for fade out
            button.classList.add('crossfade-fade-out');
        } else if (statusTextArg.includes('Fade In')) {
            button.style.setProperty('background-color', 'rgba(255, 165, 0, 0.8)', 'important'); // Orange for fade in
            button.classList.add('crossfade-fade-in');
        }

        // Update the name container to show crossfade text prominently
        if (nameContainer) {
            const originalName = escapeHtml(cue.name || 'Cue');
            nameHTML = `<span class="cue-button-main-name">${originalName}</span><br><span class="crossfade-timer" style="font-size: 16px; font-weight: bold; color: white;">${statusTextArg}</span>`;
        }

        // Hide status indicator during crossfade to make timer more prominent
        statusIndicator.style.display = 'none';

        // Apply the updated HTML and continue normal processing for visual states
        if (nameContainer) nameContainer.innerHTML = nameHTML;

        // Set button to playing state during crossfade
        button.classList.add('playing');

        return; // Don't process normal state logic when showing crossfade
    } else {
        // Clear crossfade styling when no crossfade text
        button.classList.remove('crossfade-active', 'crossfade-fade-out', 'crossfade-fade-in');
        button.style.removeProperty('background-color'); // Reset to default
    }

    // Get comprehensive state from audioController
    const playbackState = audioController.default.getPlaybackTimes(cue.id);

    if (playbackState) {
        const actualIsPlaying = playbackState.isPlaying;
        const actualIsPaused = playbackState.isPaused;
        const actualIsFadingIn = playbackState.isFadingIn || false;
        const actualIsFadingOut = playbackState.isFadingOut || false;
        const fadeTimeRemainingMs = playbackState.fadeTimeRemainingMs != null ? playbackState.fadeTimeRemainingMs : 0;
        // isCued can be from playbackState.isCued (which includes isCuedNext) or the override
        const actualIsCued = isCuedOverride || playbackState.isCued;
        const currentItemName = playbackState.currentPlaylistItemName && escapeHtml(playbackState.currentPlaylistItemName);
        const nextItemName = playbackState.nextPlaylistItemName && escapeHtml(playbackState.nextPlaylistItemName);
        const showsItems = cue.type === 'playlist';

        let playlistInfoHTML = ''; // Initialize playlistInfoHTML here

        const isActive = actualIsPlaying || actualIsPaused;
        button.classList.toggle('ducked', Boolean(isActive && playbackState.isDucked));
        const instanceBadge = button.querySelector('.cue-instance-badge');
        if (instanceBadge) {
            const voices = isActive ? (playbackState.voiceCount || 1) : 0;
            instanceBadge.textContent = voices > 1 ? `×${voices}` : '';
            instanceBadge.classList.toggle('visible', voices > 1);
        }

        if (actualIsPlaying) {
            button.classList.add('playing');
            statusIconSrc = '/assets/icons/play.png'; // Changed from '../../assets/icons/play.png'
            statusIconAlt = 'Playing';
            if (nameContainer && showsItems) {
                if (currentItemName) {
                    playlistInfoHTML += `<span class="playlist-now-playing">(Now: ${currentItemName})</span>`;
                }
                if (nextItemName) {
                    if (playlistInfoHTML) playlistInfoHTML += '<br>';
                    playlistInfoHTML += `<span class="playlist-next-item-playing">(Next: ${nextItemName})</span>`;
                }
                if (playlistInfoHTML) nameHTML += `<br>${playlistInfoHTML}`;
            }
        } else if (actualIsCued && !actualIsPlaying) {
            // Prioritize cued state over paused state - this handles playlist items that have ended and are cued for next
            button.classList.add('cued');
            statusIconSrc = '/assets/icons/pause.png'; // Changed from '../../assets/icons/pause.png'
            statusIconAlt = 'Cued';
            if (nameContainer && cue.type === 'playlist') {
                if (nextItemName) {
                    playlistInfoHTML += `<span class="next-playlist-item">(Next: ${nextItemName})</span>`;
                } else if (currentItemName) {
                    playlistInfoHTML += `<span class="next-playlist-item">(Cued: ${currentItemName})</span>`;
                }
                if (playlistInfoHTML) nameHTML += `<br>${playlistInfoHTML}`;
            }
        } else if (actualIsPaused) {
            // Normal paused state (not cued)
            button.classList.add('paused');
            statusIconSrc = '/assets/icons/pause.png'; // Changed from '../../assets/icons/pause.png'
            statusIconAlt = 'Paused';
            if (nameContainer && showsItems) {
                if (currentItemName) {
                    playlistInfoHTML += `<span class="playlist-now-playing">(Paused: ${currentItemName})</span>`;
                }
                if (nextItemName) {
                    if (playlistInfoHTML) playlistInfoHTML += '<br>';
                    playlistInfoHTML += `<span class="playlist-next-item-playing">(Next: ${nextItemName})</span>`;
                }
                if (playlistInfoHTML) nameHTML += `<br>${playlistInfoHTML}`;
            }
        } else { // Stopped / Idle (and not specifically cued by logic above, e.g. single file cue just stopped)
            // For idle single file cues, playbackState might be null or have isPlaying/isPaused false.
            // If it's a playlist and truly idle (no specific next item from isCued logic),
            // playbackState.nextPlaylistItemName (first item) should be populated by audioController's fallback.
            if (nameContainer && cue.type === 'playlist' && nextItemName) {
                 playlistInfoHTML += `<span class="next-playlist-item">(Next: ${nextItemName})</span>`;
                 if (playlistInfoHTML) nameHTML += `<br>${playlistInfoHTML}`;
            }
        }
    } else {
        // Fallback if playbackState is null (should be rare with new audioController logic but handle defensively)
        console.warn(`[CueGrid updateButtonPlayingState for ${cue.id}] Playback state was null. Defaulting to stopped state.`);
         if (nameContainer && cue.type === 'playlist' && cue.playlistItems && cue.playlistItems.length > 0) {
            // Basic fallback for idle playlist if everything else failed
            const firstItemName = escapeHtml(cue.playlistItems[0]?.name || 'Item 1');
            playlistInfoHTML += `<span class="next-playlist-item">(Next: ${firstItemName})</span>`;
            if (playlistInfoHTML) nameHTML += `<br>${playlistInfoHTML}`;
        }
    }

    if (nameContainer) nameContainer.innerHTML = nameHTML;


    // Pass the elements and fade state through to updateCueButtonTime (fading color + "Fading: x.xs" countdown)
    const fadeMs = playbackState && (playbackState.fadeTimeRemainingMs != null) ? playbackState.fadeTimeRemainingMs : 0;
    const fadingIn = playbackState && playbackState.isFadingIn;
    const fadingOut = playbackState && playbackState.isFadingOut;
    updateCueButtonTime(cueId, elements, fadingIn, fadingOut, fadeMs);

    if (statusIndicator.style.display !== 'none') {
        statusIndicator.innerHTML = `<img src="${statusIconSrc}" alt="${statusIconAlt}" class="cue-status-icon">`;
    } else {
        statusIndicator.innerHTML = ''; // Clear if hidden to prevent old icon flash
    }


}

export {
    updateButtonPlayingState,
    updateCueButtonLevel
};
