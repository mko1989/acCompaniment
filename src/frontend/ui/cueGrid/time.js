// src/frontend/ui/cueGrid/time.js
// The cue buttons' time readouts (current / total / remaining) and the fade
// countdown.

import { isInitialized, cueStore, audioController } from './context.js';

function updateCueButtonTime(cueId, elements = null, isFadingIn = false, isFadingOut = false, fadeTimeRemainingMs = 0) {
    if (!audioController || !cueStore) {
        console.warn(`updateCueButtonTime: audioController or cueStore not ready for cue ${cueId}`);
        return;
    }
    const cueFromStore = cueStore.getCueById(cueId);

    if (!cueFromStore) {
        return;
    }

    const button = document.getElementById(`cue-btn-${cueId}`);
    if (!button) {
        return;
    }

    let localElements = elements;
    if (!localElements) {
        localElements = {
            current: button.querySelector(`#cue-time-current-${cueId}`),
            total: button.querySelector(`#cue-time-total-${cueId}`),
            remaining: button.querySelector(`#cue-time-remaining-${cueId}`),
            separator: button.querySelector(`#cue-time-separator-${cueId}`)
        };
    }

    const playbackTimes = audioController.default.getPlaybackTimes(cueId);

    let displayCurrentTimeFormatted = "00:00";
    let displayCurrentTime = 0;
    let displayItemDuration = 0;
    let displayItemDurationFormatted = "00:00";
    let displayItemRemainingTime = 0;
    let displayItemRemainingTimeFormatted = "";

    if (playbackTimes) {
        displayCurrentTimeFormatted = playbackTimes.currentTimeFormatted || "00:00";
        displayCurrentTime = playbackTimes.currentTime || 0;
        displayItemDuration = playbackTimes.duration || 0;
        displayItemDurationFormatted = playbackTimes.durationFormatted || "00:00";

        if (typeof playbackTimes.remainingTime === 'number') {
            displayItemRemainingTime = playbackTimes.remainingTime;
            displayItemRemainingTimeFormatted = playbackTimes.remainingTimeFormatted || formatTimeMMSS(playbackTimes.remainingTime) || "";
        } else if (displayItemDuration > 0 && displayCurrentTime <= displayItemDuration) {
            displayItemRemainingTime = displayItemDuration - displayCurrentTime;
            displayItemRemainingTimeFormatted = formatTimeMMSS(displayItemRemainingTime);
        }

    } else {
        console.warn(`[CueGrid UpdateCueButtonTime] cueId: ${cueId}, getPlaybackTimes returned null. Using default display values.`);
    }

    _updateButtonTimeDisplay(button, localElements, displayCurrentTimeFormatted, displayCurrentTime, displayItemDuration, displayItemDurationFormatted, displayItemRemainingTime, displayItemRemainingTimeFormatted, isFadingIn, isFadingOut, fadeTimeRemainingMs);
}

// New function that uses time data directly from WebSocket instead of calling audioController.getPlaybackTimes()
function updateCueButtonTimeWithData(cueId, timeData, elements = null, isFadingIn = false, isFadingOut = false, fadeTimeRemainingMs = 0) {
    if (!cueStore) {
        console.warn(`updateCueButtonTimeWithData: cueStore not ready for cue ${cueId}`);
        return;
    }

    const cueFromStore = cueStore.getCueById(cueId);
    if (!cueFromStore) {
        return;
    }

    const button = document.getElementById(`cue-btn-${cueId}`);
    if (!button) {
        return;
    }

    let localElements = elements;
    if (!localElements) {
        localElements = {
            current: button.querySelector(`#cue-time-current-${cueId}`),
            total: button.querySelector(`#cue-time-total-${cueId}`),
            remaining: button.querySelector(`#cue-time-remaining-${cueId}`),
            separator: button.querySelector(`#cue-time-separator-${cueId}`)
        };
    }

    // Use the provided time data directly
    const displayCurrentTimeFormatted = timeData.currentTimeFormatted || "00:00";
    const displayCurrentTime = timeData.currentTime || 0;
    const displayItemDuration = timeData.duration || 0;
    const displayItemDurationFormatted = timeData.durationFormatted || "00:00";
    const displayItemRemainingTime = timeData.remainingTime || 0;
    const displayItemRemainingTimeFormatted = timeData.remainingTimeFormatted || "";

    _updateButtonTimeDisplay(button, localElements, displayCurrentTimeFormatted, displayCurrentTime, displayItemDuration, displayItemDurationFormatted, displayItemRemainingTime, displayItemRemainingTimeFormatted, isFadingIn, isFadingOut, fadeTimeRemainingMs);
}

// Helper function to update the button display (extracted from original updateCueButtonTime)
function _updateButtonTimeDisplay(button, localElements, displayCurrentTimeFormatted, displayCurrentTime, displayItemDuration, displayItemDurationFormatted, displayItemRemainingTime, displayItemRemainingTimeFormatted, isFadingIn, isFadingOut, fadeTimeRemainingMs) {

    if (localElements.current) localElements.current.textContent = displayCurrentTimeFormatted;
    if (localElements.separator) localElements.separator.textContent = (displayCurrentTime > 0 || displayItemDuration > 0) ? ' / ' : '';
    if (localElements.total) {
        localElements.total.textContent = displayItemDurationFormatted;
    }
    if (localElements.remaining) {
        const showRemaining = displayItemRemainingTime > 0 && displayCurrentTime < displayItemDuration;
        localElements.remaining.textContent = showRemaining ? `-${displayItemRemainingTimeFormatted}` : '';
        localElements.remaining.style.display = showRemaining ? 'inline' : 'none';
    }

    const isActuallyFading = (isFadingIn || isFadingOut) && fadeTimeRemainingMs > 0;

    // Clear previous fade-specific classes first
    button.classList.remove('fading', 'fading-in', 'fading-out');

    if (isActuallyFading) {
        button.classList.add('fading', isFadingOut ? 'fading-out' : 'fading-in');
    }
    _updateFadeCountdown(button, isActuallyFading ? fadeTimeRemainingMs : null, isFadingOut);
}

// The fade countdown: an arrow (↗ fading in, ↘ fading out) and the time left,
// plus the length of the background's fade animation (--cue-fade-ms). The time
// is always in milliseconds, centered like the timers. The number has fixed-width
// digits and keeps the width it started with, so the line doesn't shift as it
// goes from 1000 to 999 or 100 to 99 (WO-057).
function _updateFadeCountdown(button, fadeTimeRemainingMs, isFadingOut) {
    const elem = button.querySelector('.cue-fade-countdown');
    if (!elem) return;
    if (fadeTimeRemainingMs == null) {
        if (elem.firstChild) elem.replaceChildren();
        delete elem.dataset.digits;
        delete elem.dataset.direction;
        button.style.removeProperty('--cue-fade-ms');
        return;
    }
    const direction = isFadingOut ? 'out' : 'in';
    let number = elem.querySelector('.cue-fade-countdown-ms');
    if (!number || elem.dataset.direction !== direction) {
        number = document.createElement('span');
        number.className = 'cue-fade-countdown-ms';
        const arrow = document.createElement('span');
        arrow.className = 'cue-fade-countdown-arrow';
        arrow.textContent = isFadingOut ? '\u2198' : '\u2197';
        elem.replaceChildren(arrow, ' ', number, ' ms');
        elem.dataset.direction = direction;
        elem.title = isFadingOut ? 'Fading out' : 'Fading in';
        delete elem.dataset.digits;
        // The background animates gray <-> green over the time the fade has left (cue-grid.css)
        button.style.setProperty('--cue-fade-ms', `${Math.round(fadeTimeRemainingMs)}ms`);
    }
    const ms = String(Math.round(fadeTimeRemainingMs));
    const digits = Math.max(Number(elem.dataset.digits) || 0, ms.length);
    if (elem.dataset.digits !== String(digits)) {
        elem.dataset.digits = String(digits);
        number.style.minWidth = `${digits}ch`;
    }
    number.textContent = ms;
}

function formatTimeMMSS(timeInSeconds) {
    if (isNaN(timeInSeconds) || timeInSeconds < 0) {
        return "00:00";
    }
    const minutes = Math.floor(timeInSeconds / 60);
    const seconds = Math.floor(timeInSeconds % 60);
    return `${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`;
}

function updateAllCueButtonTimes() {
    if (!isInitialized || !cueStore || !audioController) {
        console.warn('updateAllCueButtonTimes: CueGrid not initialized or dependencies missing');
        return;
    }

    const cues = cueStore.getAllCues();
    if (!cues || cues.length === 0) {
        return;
    }

    cues.forEach(cue => {
        updateCueButtonTime(cue.id);
    });
}

export {
    updateCueButtonTime,
    updateCueButtonTimeWithData,
    updateAllCueButtonTimes
};
