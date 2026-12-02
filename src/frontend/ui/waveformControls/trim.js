// src/frontend/ui/waveformControls/trim.js
// Trim points: setting and clearing them, drawing them as regions on both
// waveforms, and reading them back when a region is dragged.
// Mixed into the WaveformControls class (../waveformControls.js), so
// `this` is the WaveformControls instance.

const trimMethods = {
    setStartPoint() {
        if (this.waveform) {
            try {
                const currentTime = this.waveform.getCurrentTime();
                const duration = this.waveform.getDuration();

                if (duration > 0) {
                    console.log(`Set start point: ${currentTime}s`);

                    // Update trim start time
                    this.trimStartTime = currentTime;

                    // Ensure end time is after start time
                    if (this.trimEndTime <= this.trimStartTime) {
                        this.trimEndTime = duration;
                    }

                    // Update or create trim region
                    this.updateTrimRegion();

                    // Update cue property
                    this.updateCueTrimTimes();
                } else {
                    console.warn('Cannot set start point: waveform duration is 0');
                }
            } catch (error) {
                console.error('Error setting start point:', error);
            }
        } else {
            console.warn('Cannot set start point: waveform not initialized');
        }
    },

    setEndPoint() {
        if (this.waveform) {
            try {
                const currentTime = this.waveform.getCurrentTime();
                const duration = this.waveform.getDuration();

                if (duration > 0) {
                    console.log(`Set end point: ${currentTime}s`);

                    // Update trim end time
                    this.trimEndTime = currentTime;

                    // Ensure start time is before end time
                    if (this.trimStartTime >= this.trimEndTime) {
                        this.trimStartTime = 0;
                    }

                    // Update or create trim region
                    this.updateTrimRegion();

                    // Update cue property
                    this.updateCueTrimTimes();
                } else {
                    console.warn('Cannot set end point: waveform duration is 0');
                }
            } catch (error) {
                console.error('Error setting end point:', error);
            }
        } else {
            console.warn('Cannot set end point: waveform not initialized');
        }
    },

    // Draws the current trim points (this.trimStartTime / trimEndTime - the
    // editor's live values) on both the sidebar waveform and the expanded
    // one. Every change of trim points ends here, so the two always agree:
    // the expanded editor used to draw from the cue as it was when the
    // sidebar opened, so points set since then never showed there.
    updateTrimRegion() {
        this._drawTrimRegions(this.waveform);
        this._drawTrimRegions(this.expandedWaveform);
    },

    _drawTrimRegions(waveform) {
        if (!waveform) return;
        const duration = waveform.getDuration();
        if (!duration) return;
        const regionsPlugin = waveform.plugins[0];
        if (!regionsPlugin) return;

        this.clearAllRegions(regionsPlugin);

        // An end of 0 (or past the end) means "no end point".
        const start = Math.max(0, Math.min(this.trimStartTime || 0, duration));
        const end = this.trimEndTime > 0 ? Math.min(this.trimEndTime, duration) : duration;
        if (end <= start || (start <= 0 && end >= duration)) {
            return; // nothing trimmed
        }

        regionsPlugin.addRegion({
            id: 'trimRegion',
            start,
            end,
            color: 'rgba(0, 255, 0, 0.3)',
            drag: true,
            resize: true
        });
        if (start > 0.01) {
            regionsPlugin.addRegion({
                id: 'cutOverlay-before',
                start: 0,
                end: Math.max(0, start - 0.01),
                color: 'rgba(255, 0, 0, 0.4)',
                drag: false,
                resize: false
            });
        }
        if (end < duration - 0.01) {
            regionsPlugin.addRegion({
                id: 'cutOverlay-after',
                start: Math.min(duration, end + 0.01),
                end: duration,
                color: 'rgba(255, 0, 0, 0.4)',
                drag: false,
                resize: false
            });
        }
    },

    clearTrimPoints() {
        this.trimStartTime = 0;
        this.trimEndTime = 0;
        this.updateTrimRegion(); // clears both waveforms
        this.updateCueTrimTimes();
    },

    clearAllRegions(regionsPlugin) {
        if (!regionsPlugin) return;

        try {
            // Get all regions and remove them
            const regions = regionsPlugin.getRegions();
            if (Array.isArray(regions)) {
                const regionsCopy = [...regions];
                regionsCopy.forEach(region => {
                    if (region && typeof region.remove === 'function') {
                        try {
                            region.remove();
                        } catch (e) {
                            console.warn('WaveformControls: Error removing region:', e);
                        }
                    }
                });
            }

            // Force clear using clearRegions if available
            if (regionsPlugin.clearRegions && typeof regionsPlugin.clearRegions === 'function') {
                regionsPlugin.clearRegions();
            }
        } catch (error) {
            console.error('WaveformControls: Error clearing regions:', error);
        }
    },

    // Wires a waveform's Regions plugin: saving trim points when a region is
    // dragged, and seeking to where a region was clicked. A trim region
    // covers most of the waveform and swallows clicks, so without this,
    // clicking inside it (e.g. to pick an end point after setting the start)
    // left the playhead where it was.
    _bindRegionEvents(waveform, onRegionUpdated, onSeek = null) {
        const regionsPlugin = waveform?.plugins?.[0];
        if (!regionsPlugin || typeof regionsPlugin.on !== 'function') return;
        regionsPlugin.on('region-updated', () => onRegionUpdated());
        regionsPlugin.on('region-clicked', (region, event) => {
            if (event) event.stopPropagation();
            const wrapper = typeof waveform.getWrapper === 'function' ? waveform.getWrapper() : null;
            const rect = wrapper ? wrapper.getBoundingClientRect() : null;
            if (!event || !rect || rect.width <= 0) return;
            const relativeX = Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
            waveform.seekTo(relativeX);
            if (onSeek) onSeek(relativeX);
        });
    },

    loadExpandedTrimRegions() {
        this._drawTrimRegions(this.expandedWaveform);
    },

    updateExpandedTrimTimes() {
        if (!this.expandedWaveform) return;

        const regionsPlugin = this.expandedWaveform.plugins[0];
        if (!regionsPlugin) return;

        const regions = regionsPlugin.getRegions();
        const trimRegion = Array.isArray(regions) ?
            regions.find(r => r && r.id === 'trimRegion') :
            (regions ? regions['trimRegion'] : null);

        if (trimRegion) {
            this.trimStartTime = trimRegion.start;
            this.trimEndTime = trimRegion.end;

            // Update cue properties
            this.updateCueTrimTimes();

            // Sync back to main waveform
            this._drawTrimRegions(this.waveform);
        }
    },

    loadTrimRegions() {
        this._drawTrimRegions(this.waveform);
    },

    updateTrimTimes() {
        if (!this.waveform) return;

        const regionsPlugin = this.waveform.plugins[0];
        if (!regionsPlugin) return;

        const regions = regionsPlugin.getRegions();
        const trimRegion = Array.isArray(regions) ?
            regions.find(r => r && r.id === 'trimRegion') :
            (regions ? regions['trimRegion'] : null);

        if (trimRegion) {
            this.trimStartTime = trimRegion.start;
            this.trimEndTime = trimRegion.end;

            // Update cue properties
            this.updateCueTrimTimes();

            // Sync to the expanded waveform
            this._drawTrimRegions(this.expandedWaveform);
        }
    },
};

export { trimMethods };
