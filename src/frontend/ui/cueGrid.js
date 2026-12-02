// Companion_soundboard/src/renderer/ui/cueGrid.js
// Manages the display and interaction with the cue grid.
// Adapted from Electron version to work in browser environment.

import { formatTime } from './utils.js';

// Split by topic into ui/cueGrid/: context.js (the module refs below),
// buttonState.js, time.js and dragReorder.js. This file builds the grid.
import {
    isInitialized, cueStore, audioController, dragDrop, uiCore, cueGridContainer,
    setModuleRefs, setInitialized, cacheDOMElements
} from './cueGrid/context.js';
import { updateButtonPlayingState, updateCueButtonLevel } from './cueGrid/buttonState.js';
import { updateCueButtonTime, updateCueButtonTimeWithData } from './cueGrid/time.js';
import { bindCueReorderDrag, bindContainerReorderDrag, updateCueDraggability } from './cueGrid/dragReorder.js';

// One badge per retrigger option in the properties sidebar (plus older
// spellings saved workspaces may contain).
const RETRIGGER_BADGE_INFO = {
    restart: { key: 'restart', glyph: '↻', label: 'Restart' },
    toggle_pause_play: { key: 'pause-resume', glyph: '⏯', label: 'Toggle Pause/Play' },
    pause_resume: { key: 'pause-resume', glyph: '⏯', label: 'Toggle Pause/Play' },
    stop: { key: 'stop', glyph: '■', label: 'Stop' },
    fade_out_and_stop: { key: 'fade-stop', glyph: '⤵', label: 'Fade Out and Stop' },
    do_nothing: { key: 'do-nothing', glyph: '–', label: 'Do Nothing' },
    play_new_instance: { key: 'new-instance', glyph: '+', label: 'Play New Instance' },
    replay_current_item: { key: 'replay', glyph: '⟲', label: 'Replay Current Item' },
    play_next_item: { key: 'next-item', glyph: '⏭', label: 'Play Next Item' },
};

function hasPlaylistNavigation(cue) {
    return cue.type === 'playlist' && cue.playlistItems && cue.playlistItems.length > 1;
}

function getRetriggerBadgeInfo(retriggerBehavior) {
    return RETRIGGER_BADGE_INFO[retriggerBehavior] || RETRIGGER_BADGE_INFO.restart;
}

function initCueGrid(cs, ac, dd, ui) {
    console.log('CueGrid: Initializing...');
    setModuleRefs(cs, ac, dd, ui);
    cacheDOMElements();
    bindEventListeners();
    bindContainerReorderDrag(); // once: the container outlives every render (WO-073)
    setInitialized(true); // Set initialization flag
    console.log('CueGrid: Initialized successfully.');
    // Do not call renderCues() here; let ui.loadAndRenderCues in renderer.js handle the first render.
}

// Track navigation button clicks to prevent rapid clicking
const navigationClickBlocked = new Set();

function bindEventListeners() {
    // Add global event listener for playlist navigation buttons
    if (cueGridContainer) {
        cueGridContainer.addEventListener('click', (event) => {
            if (event.target.classList.contains('playlist-nav-btn')) {
                event.stopPropagation(); // Prevent triggering the cue button click
                event.preventDefault(); // Prevent any default behavior
                
                const cueId = event.target.getAttribute('data-cue-id');
                const buttonType = event.target.classList.contains('playlist-prev-btn') ? 'prev' : 'next';
                const navigationKey = `${cueId}-${buttonType}`;
                
                // Block rapid clicking at the UI level
                if (navigationClickBlocked.has(navigationKey)) {
                    console.log(`🚫 CueGrid: Navigation click blocked for ${cueId} (${buttonType}) - too rapid`);
                    return;
                }
                
                // Block this navigation for 200ms at UI level
                navigationClickBlocked.add(navigationKey);
                console.log(`🔒 CueGrid: UI-level block added for ${navigationKey}`);
                setTimeout(() => {
                    navigationClickBlocked.delete(navigationKey);
                    console.log(`🔓 CueGrid: UI-level block removed for ${navigationKey}`);
                }, 200);
                
                if (event.target.classList.contains('playlist-prev-btn')) {
                    console.log(`CueGrid: Previous playlist item for cue ${cueId}`);
                    audioController.default.playlistNavigatePrevious(cueId);
                } else if (event.target.classList.contains('playlist-next-btn')) {
                    console.log(`CueGrid: Next playlist item for cue ${cueId}`);
                    audioController.default.playlistNavigateNext(cueId);
                }
            }
        });
    }
}

function renderCues() {
    if (!isInitialized) {
        console.warn('renderCues (cueGrid.js) called before initCueGrid has completed. Aborting render.');
        return;
    }
    if (!cueGridContainer || !cueStore || !audioController || !uiCore) {
        console.warn("renderCues (cueGrid.js) called before essential modules are initialized.");
        return;
    }
    cueGridContainer.innerHTML = ''; 
    const cues = cueStore.getAllCues();

    // Check if there are no cues and show empty state message
    if (!cues || cues.length === 0) {
        const emptyStateMessage = document.createElement('div');
        emptyStateMessage.className = 'empty-state-message';
        emptyStateMessage.innerHTML = `
            <div class="empty-state-content">
                <h3>No cues yet</h3>
                <p>Drag and drop audio files here to create cues</p>
            </div>
        `;
        cueGridContainer.appendChild(emptyStateMessage);
        
        // Still initialize drag drop for the empty container
        if (dragDrop && typeof dragDrop.initializeCueButtonDragDrop === 'function') {
            dragDrop.initializeCueButtonDragDrop(cueGridContainer);
        }
        return;
    }

    cues.forEach(cue => {
        // Create a wrapper for the cue button and navigation controls
        const cueWrapper = document.createElement('div');
        cueWrapper.className = 'cue-wrapper';
        cueWrapper.style.position = 'relative';
        cueWrapper.style.display = 'inline-block';
        
        const button = document.createElement('div');
        button.className = 'cue-button';
        button.id = `cue-btn-${cue.id}`;
        button.dataset.cueId = cue.id;
        button.dataset.cueType = cue.type || 'single';

        const statusIndicator = document.createElement('div');
        statusIndicator.className = 'cue-status-indicator';
        statusIndicator.id = `cue-status-${cue.id}`;
        button.appendChild(statusIndicator);

        const retriggerBadge = document.createElement('div');
        retriggerBadge.className = 'cue-retrigger-badge';
        retriggerBadge.id = `cue-retrigger-badge-${cue.id}`;
        const retriggerInfo = getRetriggerBadgeInfo(cue.retriggerBehavior);
        retriggerBadge.textContent = retriggerInfo.glyph;
        retriggerBadge.title = retriggerInfo.label;
        retriggerBadge.classList.add(`cue-retrigger-badge-${retriggerInfo.key}`);
        button.appendChild(retriggerBadge);


        const nameContainer = document.createElement('div');
        nameContainer.className = 'cue-button-name-container';
        button.appendChild(nameContainer);

        // "DUCK" while a ducking trigger is lowering this cue, and "×N"
        // while N layered instances of it are playing.
        const duckBadge = document.createElement('div');
        duckBadge.className = 'cue-duck-badge';
        duckBadge.id = `cue-duck-badge-${cue.id}`;
        duckBadge.textContent = 'DUCK';
        duckBadge.title = 'Lowered by a ducking trigger';
        button.appendChild(duckBadge);

        const instanceBadge = document.createElement('div');
        instanceBadge.className = 'cue-instance-badge';
        instanceBadge.id = `cue-instance-badge-${cue.id}`;
        instanceBadge.title = 'Instances playing';
        button.appendChild(instanceBadge);

        const vuMeter = document.createElement('div');
        vuMeter.className = 'cue-vu-meter';
        vuMeter.id = `cue-vu-meter-${cue.id}`;
        const vuMeterFill = document.createElement('div');
        vuMeterFill.className = 'cue-vu-meter-fill';
        vuMeter.appendChild(vuMeterFill);
        button.appendChild(vuMeter);

        const timeContainer = document.createElement('div');
        timeContainer.className = 'cue-time-display-container';

        const timeCurrentElem = document.createElement('span');
        timeCurrentElem.className = 'cue-time-current';
        timeCurrentElem.id = `cue-time-current-${cue.id}`;

        const timeSeparator = document.createElement('span');
        timeSeparator.className = 'cue-time-separator';
        timeSeparator.id = `cue-time-separator-${cue.id}`;

        const timeTotalElem = document.createElement('span');
        timeTotalElem.className = 'cue-time-total';
        timeTotalElem.id = `cue-time-total-${cue.id}`;

        const timeRemainingElem = document.createElement('span');
        timeRemainingElem.className = 'cue-time-remaining';
        timeRemainingElem.id = `cue-time-remaining-${cue.id}`;

        // "↗ N ms" / "↘ N ms", shown just above the timers while the cue fades
        // in / out. Positioned out of the layout, so the name doesn't move (WO-057)
        const fadeCountdown = document.createElement('div');
        fadeCountdown.className = 'cue-fade-countdown';
        fadeCountdown.id = `cue-fade-countdown-${cue.id}`;
        timeContainer.appendChild(fadeCountdown);

        timeContainer.appendChild(timeCurrentElem);
        timeContainer.appendChild(timeSeparator);
        timeContainer.appendChild(timeTotalElem);
        timeContainer.appendChild(timeRemainingElem);
        button.appendChild(timeContainer);

        // Add the button to the wrapper first
        cueWrapper.appendChild(button);
        
        // Add playlist navigation controls OUTSIDE the button for playlist cues
        if (hasPlaylistNavigation(cue)) {
            const playlistNavContainer = document.createElement('div');
            playlistNavContainer.className = 'playlist-nav-container';
            
            const prevButton = document.createElement('button');
            prevButton.className = 'playlist-nav-btn playlist-prev-btn';
            prevButton.innerHTML = '◀';
            prevButton.title = 'Previous item';
            prevButton.setAttribute('data-cue-id', cue.id);
            
            const nextButton = document.createElement('button');
            nextButton.className = 'playlist-nav-btn playlist-next-btn';
            nextButton.innerHTML = '▶';
            nextButton.title = 'Next item';
            nextButton.setAttribute('data-cue-id', cue.id);
            
            playlistNavContainer.appendChild(prevButton);
            playlistNavContainer.appendChild(nextButton);
            
            // Add navigation controls to the wrapper, NOT the button
            cueWrapper.appendChild(playlistNavContainer);
        }
        
        // Append the wrapper to the DOM (contains both button and navigation)
        cueGridContainer.appendChild(cueWrapper);

        const elementsForTimeUpdate = {
            current: timeCurrentElem,
            separator: timeSeparator,
            total: timeTotalElem,
            remaining: timeRemainingElem
        };

        const isCurrentlyPlaying = audioController.default.isPlaying(cue.id);
        // Pass the created elements directly for initial setup
        updateButtonPlayingState(cue.id, isCurrentlyPlaying, null, false, elementsForTimeUpdate);

        button.addEventListener('click', (event) => handleCueButtonClick(event, cue));

        // Drag to reorder: the handlers check the mode themselves, so they
        // are bound in every mode; updateCueDraggability below (and on every
        // mode change) decides whether the button can be dragged (WO-074).
        bindCueReorderDrag(button, cue);
    });

    updateCueDraggability();

    if (dragDrop && typeof dragDrop.initializeCueButtonDragDrop === 'function') {
        dragDrop.initializeCueButtonDragDrop(cueGridContainer);
    }
}

function handleCueButtonClick(event, cue) {
    if (!cue) {
        console.error(`UI: Cue not found.`);
        return;
    }
    if (!uiCore || !audioController) {
        console.error("cueGrid.handleCueButtonClick: uiCore or audioController not initialized.");
        return;
    }

    // If the effective mode (which considers the shift key via uiCore.isEditMode()) is 'edit',
    // then open properties. Otherwise, toggle the cue.
    if (uiCore.isEditMode()) { 
        console.log(`UI: Edit mode click on cue ${cue.id}. Opening properties.`);
        uiCore.openPropertiesSidebar(cue);
    } else { 
        const retriggerBehavior = cue.retriggerBehavior || (uiCore.getCurrentAppConfig ? uiCore.getCurrentAppConfig().defaultRetriggerBehavior : 'restart') || 'restart';
        console.log(`UI: Show mode action for cue ${cue.id}. Using retrigger behavior: ${retriggerBehavior}`);
        audioController.default.toggle(cue.id, false, retriggerBehavior);
    }
}

export {
    initCueGrid,
    renderCues,
    updateCueDraggability, // ui.updateModeUI: on every mode change, Shift included
    updateButtonPlayingState, // Keep this exported if audioController calls it directly
    // updateCueButtonTime is mostly internal to renderCues now, but export if needed elsewhere
    updateCueButtonTime,
    updateCueButtonTimeWithData, // New function for direct time data updates from WebSocket
    updateCueButtonLevel
};
