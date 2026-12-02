// src/frontend/ui/waveformControls/display.js
// The sidebar waveform: loading and destroying it, its zoom and time
// readout, and showing/hiding it for a cue.
// Mixed into the WaveformControls class (../waveformControls.js), so
// `this` is the WaveformControls instance.

import { attachZoom } from './zoom.js';
import { formatWaveformTime } from './time.js';

const displayMethods = {
    loadWaveform(audioUrl) {
        const waveformDisplay = document.getElementById('waveformDisplay');
        if (!waveformDisplay) {
            console.error('WaveformControls: waveformDisplay element not found');
            return;
        }

        if (!window.WaveSurfer) {
            console.error('WaveformControls: WaveSurfer library not loaded');
            waveformDisplay.innerHTML = '<div style="text-align: center; padding: 20px; color: #888;">WaveSurfer library not loaded</div>';
            return;
        }

        // Always destroy existing waveform and create a new one (like the original app)
        this.destroyWaveform();

        // Clear the display container
        waveformDisplay.innerHTML = '';

        try {
            // Create waveform instance with regions plugin (matching original app configuration)
            this.waveform = WaveSurfer.create({
                container: waveformDisplay,
                waveColor: '#4F46E5',
                progressColor: '#7C3AED',
                cursorColor: '#EF4444',
                barWidth: 2,
                barRadius: 3,
                responsive: true,
                height: 128,
                normalize: true,
                backend: 'WebAudio',
                mediaControls: false,
                interact: true,
                plugins: [
                    WaveSurfer.Regions.create()
                ]
            });

            // Wheel zoom and double-click reset, for this waveform only
            // (destroyWaveform removed the previous one's listeners).
            this._detachZoom = attachZoom(waveformDisplay, this.waveform);

            // Load audio
            this.waveform.load(audioUrl);

            // Set up event listeners
            this.waveform.on('ready', () => {
                console.log('Waveform ready');
                this.updateTimeDisplay();
                this.loadTrimRegions();
            });

            this.waveform.on('audioprocess', () => {
                this.updateTimeDisplay();
            });

            // WaveSurfer v7 names: 'seek' no longer exists, so a click-seek
            // or Stop never updated the time readout.
            this.waveform.on('seeking', () => {
                this.updateTimeDisplay();
            });
            this.waveform.on('timeupdate', () => {
                this.updateTimeDisplay();
            });

            this.waveform.on('finish', () => {
                this.updatePlayPauseButton(false);
            });

            // Set up click to seek functionality
            this.waveform.on('click', (relativeX) => {
                console.log('Waveform clicked at relative position:', relativeX);
                this.waveform.seekTo(relativeX);
            });

            // Region events come from the Regions plugin in WaveSurfer v7,
            // not the WaveSurfer instance - listening on the instance meant
            // dragging a trim handle never saved.
            this._bindRegionEvents(this.waveform, () => this.updateTrimTimes());

            // Handle loading errors
            this.waveform.on('error', (error) => {
                console.error('Waveform loading error:', error);
                waveformDisplay.innerHTML = '<div style="text-align: center; padding: 20px; color: #ff6b6b;">Error loading waveform</div>';
            });

        } catch (error) {
            console.error('WaveformControls: Error creating waveform:', error);
            waveformDisplay.innerHTML = '<div style="text-align: center; padding: 20px; color: #ff6b6b;">Error creating waveform</div>';
        }
    },

    destroyWaveform() {
        this._detachZoom?.();
        this._detachZoom = null;
        this._detachExpandedZoom?.();
        this._detachExpandedZoom = null;

        if (this.waveform) {
            try {
                this.waveform.destroy();
            } catch (error) {
                console.warn('WaveformControls: Error destroying waveform:', error);
            }
            this.waveform = null;
        }

        if (this.expandedWaveform) {
            try {
                this.expandedWaveform.destroy();
            } catch (error) {
                console.warn('WaveformControls: Error destroying expanded waveform:', error);
            }
            this.expandedWaveform = null;
        }
    },

    updateTimeDisplay() {
        if (!this.waveform) return;

        const currentTime = this.waveform.getCurrentTime();
        const duration = this.waveform.getDuration();
        const remaining = duration - currentTime;

        // Update main waveform time display
        this.updateTimeElement('wfCurrentTime', currentTime);
        this.updateTimeElement('wfTotalDuration', duration);
        this.updateTimeElement('wfRemainingTime', remaining);

        // Update expanded waveform time display
        this.updateTimeElement('expandedWfCurrentTime', currentTime);
        this.updateTimeElement('expandedWfTotalDuration', duration);
        this.updateTimeElement('expandedWfRemainingTime', remaining);
    },

    updateTimeElement(elementId, time) {
        const element = document.getElementById(elementId);
        if (element) {
            element.textContent = formatWaveformTime(time);
        }
    },

    // Show waveform for a specific cue
    showWaveformForCue(cue) {
        if (!cue) {
            console.warn('WaveformControls: No cue provided');
            this.hideAndDestroyWaveform();
            return;
        }

        console.log('WaveformControls: Showing waveform for cue:', cue.name || 'Unknown', cue);

        // Store current cue
        this.currentCue = cue;
        this.trimStartTime = cue.trimStartTime || 0;
        this.trimEndTime = cue.trimEndTime || 0;

        // Determine the correct audio file ID
        let audioFileId = cue.audioFileId;

        // If no audioFileId, try to use the cue ID (for backward compatibility)
        if (!audioFileId) {
            audioFileId = cue.id;
            console.log(`WaveformControls: No audioFileId found, using cue ID: ${audioFileId}`);
        }

        // Create audio URL for the file
        const audioUrl = `/api/audio/serve/${audioFileId}`;

        console.log(`WaveformControls: Loading waveform from URL: ${audioUrl}`);

        // Load and display the waveform
        this.loadWaveform(audioUrl);
    },

    // Hide and destroy waveform
    hideAndDestroyWaveform() {
        console.log('WaveformControls: Hiding waveform');

        // Use the centralized destroy method
        this.destroyWaveform();

        // Clear current cue
        this.currentCue = null;
        this.trimStartTime = 0;
        this.trimEndTime = 0;

        // Clear the waveform display container
        const waveformDisplay = document.getElementById('waveformDisplay');
        if (waveformDisplay) {
            waveformDisplay.innerHTML = '<p>This is where waveform will show</p>';
        }

        // Clear expanded waveform display
        const expandedDisplay = document.getElementById('expandedWaveformDisplay');
        if (expandedDisplay) {
            expandedDisplay.innerHTML = '';
        }

        // Hide expanded waveform bottom panel if open
        const bottomPanel = document.getElementById('bottomWaveformPanel');
        if (bottomPanel) {
            bottomPanel.classList.remove('expanded');
        }
    },
};

export { displayMethods };
