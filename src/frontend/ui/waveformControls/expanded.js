// src/frontend/ui/waveformControls/expanded.js
// The expanded waveform editor in the bottom panel, and its zoom.
// Mixed into the WaveformControls class (../waveformControls.js), so
// `this` is the WaveformControls instance.

import { attachZoom } from './zoom.js';

const expandedMethods = {
    expandWaveform() {
        console.log('WaveformControls: Expanding waveform');

        // Show bottom panel
        const bottomPanel = document.getElementById('bottomWaveformPanel');
        if (bottomPanel) {
            bottomPanel.classList.add('expanded');
            bottomPanel.style.display = 'block';
            console.log('WaveformControls: Bottom panel expanded');
        } else {
            console.error('WaveformControls: Bottom panel element not found');
        }

        // Initialize expanded waveform
        this.initializeExpandedWaveform();
    },

    collapseExpandedWaveform() {
        console.log('WaveformControls: Collapsing expanded waveform');

        // Destroy expanded waveform
        this._detachExpandedZoom?.();
        this._detachExpandedZoom = null;
        if (this.expandedWaveform) {
            this.expandedWaveform.destroy();
            this.expandedWaveform = null;
        }

        // Clear expanded waveform display
        const expandedDisplay = document.getElementById('expandedWaveformDisplay');
        if (expandedDisplay) {
            expandedDisplay.innerHTML = '';
        }

        // Hide bottom panel
        const bottomPanel = document.getElementById('bottomWaveformPanel');
        if (bottomPanel) {
            bottomPanel.classList.remove('expanded');
        }
    },

    initializeExpandedWaveform() {
        const expandedDisplay = document.getElementById('expandedWaveformDisplay');
        if (!expandedDisplay) return;

        // Clear existing expanded waveform
        this._detachExpandedZoom?.();
        this._detachExpandedZoom = null;
        if (this.expandedWaveform) {
            try {
                this.expandedWaveform.destroy();
            } catch (error) {
                console.warn('WaveformControls: Error destroying expanded waveform:', error);
            }
        }

        // Clear the display container
        expandedDisplay.innerHTML = '';

        // Create expanded waveform instance with regions (matching original app configuration)
        if (window.WaveSurfer) {
            try {
                // The expanded editor shares the sidebar waveform's player,
                // so both show one playhead: the keyboard shortcuts, play/
                // pause and clicks (which all drive this.waveform) used to
                // leave the expanded editor's cursor where it was.
                const sharedMedia = this.waveform ? this.waveform.getMediaElement() : undefined;
                this.expandedWaveform = WaveSurfer.create({
                    container: expandedDisplay,
                    media: sharedMedia,
                    waveColor: '#4F46E5',
                    progressColor: '#7C3AED',
                    cursorColor: '#EF4444',
                    barWidth: 2,
                    barRadius: 3,
                    responsive: true,
                    height: 300,
                    normalize: true,
                    backend: 'WebAudio',
                    mediaControls: false,
                    interact: true,
                    plugins: [
                        WaveSurfer.Regions.create()
                    ]
                });

                // Wheel zoom and double-click reset, for this waveform only.
                this._detachExpandedZoom = attachZoom(expandedDisplay, this.expandedWaveform);

                // Load audio for expanded waveform if we have a current cue
                if (this.currentCue) {
                    // Determine the correct audio file ID
                    let audioFileId = this.currentCue.audioFileId;
                    if (!audioFileId) {
                        audioFileId = this.currentCue.id;
                    }

                    const audioUrl = `/api/audio/serve/${audioFileId}`;
                    console.log(`Expanded waveform loading from URL: ${audioUrl}`);

                    if (sharedMedia) {
                        // Draw from the sidebar's decoded audio instead of
                        // fetching and decoding the file again. Passing the
                        // player's own src makes WaveSurfer leave it alone
                        // (a different src would reload it and reset playback).
                        const expanded = this.expandedWaveform;
                        const main = this.waveform;
                        const loadShared = () => {
                            if (this.expandedWaveform !== expanded) return; // closed meanwhile
                            const decoded = main.getDecodedData();
                            const channels = Array.from({ length: decoded.numberOfChannels }, (_, i) => decoded.getChannelData(i));
                            expanded.load(sharedMedia.currentSrc || sharedMedia.src, channels, decoded.duration);
                        };
                        if (main.getDecodedData()) loadShared();
                        else main.once('ready', loadShared);
                    } else {
                        this.expandedWaveform.load(audioUrl);
                    }

                    // Set up event listeners
                    this.expandedWaveform.on('ready', () => {
                        console.log('Expanded waveform ready');
                        this.loadExpandedTrimRegions();
                    });

                    // Handle loading errors
                    this.expandedWaveform.on('error', (error) => {
                        console.error('Expanded waveform loading error:', error);
                        expandedDisplay.innerHTML = '<div style="text-align: center; padding: 20px; color: #ff6b6b;">Error loading expanded waveform</div>';
                    });

                    // Click and region-click seeks move the shared player,
                    // so the sidebar waveform follows on its own.
                    this.expandedWaveform.on('click', (relativeX) => {
                        console.log('Expanded waveform clicked at relative position:', relativeX);
                        this.expandedWaveform.seekTo(relativeX);
                    });

                    this._bindRegionEvents(this.expandedWaveform, () => this.updateExpandedTrimTimes());
                } else {
                    console.warn('No current cue available for expanded waveform');
                    expandedDisplay.innerHTML = '<div style="text-align: center; padding: 20px; color: #888;">No cue selected</div>';
                }
            } catch (error) {
                console.error('WaveformControls: Error creating expanded waveform:', error);
                expandedDisplay.innerHTML = '<div style="text-align: center; padding: 20px; color: #ff6b6b;">Error creating expanded waveform</div>';
            }
        }
    },
};

export { expandedMethods };
