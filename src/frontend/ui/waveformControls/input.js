// src/frontend/ui/waveformControls/input.js
// Waveform editor input: the keyboard shortcuts, seeking, the control
// buttons and play/pause/stop.
// Mixed into the WaveformControls class (../waveformControls.js), so
// `this` is the WaveformControls instance.

const inputMethods = {
    setupKeyboardControls() {
        // Add keyboard controls for timeline movement
        document.addEventListener('keydown', (e) => {
            if (!this.waveform) return;

            // Only handle if we're focused on waveform or no specific element is focused
            const activeElement = document.activeElement;
            const isInputFocused = activeElement && (
                activeElement.tagName === 'INPUT' ||
                activeElement.tagName === 'TEXTAREA' ||
                activeElement.tagName === 'SELECT' ||
                activeElement.contentEditable === 'true'
            );

            if (isInputFocused) return;

            // Step sizes as the editor's hint bar lists them: arrows move
            // 1s, Shift+arrows 10ms, Ctrl/Cmd+arrows 100ms.
            const step = e.shiftKey ? 0.01 : (e.ctrlKey || e.metaKey) ? 0.1 : 1;
            switch (e.key) {
                case 'ArrowLeft':
                    e.preventDefault();
                    this.seekBackward(step);
                    break;
                case 'ArrowRight':
                    e.preventDefault();
                    this.seekForward(step);
                    break;
                case ' ':
                    e.preventDefault();
                    this.togglePlayPause();
                    break;
                case 'Home':
                    e.preventDefault();
                    this.seekToStart();
                    break;
                case 'End':
                    e.preventDefault();
                    this.seekToEnd();
                    break;
            }
        });
    },

    seekBackward(step = 1) {
        if (this.waveform) {
            try {
                const currentTime = this.waveform.getCurrentTime();
                const duration = this.waveform.getDuration();
                const newTime = Math.max(0, currentTime - step);
                this.waveform.seekTo(newTime / duration);
                console.log(`Seeked backward to ${newTime}s`);
            } catch (error) {
                console.warn('Error seeking backward:', error);
            }
        } else {
            console.warn('Cannot seek backward: waveform not initialized');
        }
    },

    seekForward(step = 1) {
        if (this.waveform) {
            try {
                const currentTime = this.waveform.getCurrentTime();
                const duration = this.waveform.getDuration();
                const newTime = Math.min(duration, currentTime + step);
                this.waveform.seekTo(newTime / duration);
                console.log(`Seeked forward to ${newTime}s`);
            } catch (error) {
                console.warn('Error seeking forward:', error);
            }
        } else {
            console.warn('Cannot seek forward: waveform not initialized');
        }
    },

    seekToStart() {
        if (this.waveform) {
            this.waveform.seekTo(0);
        }
    },

    seekToEnd() {
        if (this.waveform) {
            this.waveform.seekTo(1);
        }
    },

    setupEventListeners() {
        // Waveform control buttons
        const controls = [
            'wfSetStartBtn', 'wfSetEndBtn', 'wfClearTrimBtn',
            'wfPlayPauseBtn', 'wfStopBtn', 'expandWaveformBtn'
        ];

        controls.forEach(controlId => {
            const element = document.getElementById(controlId);
            if (element) {
                element.addEventListener('click', () => {
                    this.handleControlClick(controlId);
                });
            } else {
                console.warn(`WaveformControls: Control button not found: ${controlId}`);
            }
        });

        // Expanded waveform controls
        const expandedControls = [
            'expandedWfSetStartBtn', 'expandedWfSetEndBtn', 'expandedWfClearTrimBtn',
            'expandedWfPlayPauseBtn', 'expandedWfStopBtn'
        ];

        expandedControls.forEach(controlId => {
            const element = document.getElementById(controlId);
            if (element) {
                element.addEventListener('click', () => {
                    this.handleExpandedControlClick(controlId);
                });
            } else {
                console.warn(`WaveformControls: Expanded control button not found: ${controlId}`);
            }
        });

        // Add collapse button listener
        const collapseBtn = document.getElementById('collapseBottomPanelBtn');
        if (collapseBtn) {
            collapseBtn.addEventListener('click', () => {
                this.collapseExpandedWaveform();
            });
        } else {
            console.warn('WaveformControls: Collapse button not found');
        }
    },

    handleControlClick(controlId) {
        switch (controlId) {
            case 'wfSetStartBtn':
                this.setStartPoint();
                break;
            case 'wfSetEndBtn':
                this.setEndPoint();
                break;
            case 'wfClearTrimBtn':
                this.clearTrimPoints();
                break;
            case 'wfPlayPauseBtn':
                this.togglePlayPause();
                break;
            case 'wfStopBtn':
                this.stopPlayback();
                break;
            case 'expandWaveformBtn':
                this.expandWaveform();
                break;
        }
    },

    handleExpandedControlClick(controlId) {
        switch (controlId) {
            case 'expandedWfSetStartBtn':
                this.setStartPoint();
                break;
            case 'expandedWfSetEndBtn':
                this.setEndPoint();
                break;
            case 'expandedWfClearTrimBtn':
                this.clearTrimPoints();
                break;
            case 'expandedWfPlayPauseBtn':
                this.togglePlayPause();
                break;
            case 'expandedWfStopBtn':
                this.stopPlayback();
                break;
        }
    },

    togglePlayPause() {
        if (this.waveform) {
            if (this.waveform.isPlaying()) {
                this.waveform.pause();
                this.updatePlayPauseButton(false);
            } else {
                this.waveform.play();
                this.updatePlayPauseButton(true);
            }
        }
    },

    stopPlayback() {
        if (this.waveform) {
            this.waveform.stop();
            this.updatePlayPauseButton(false);
            this.updateTimeDisplay();
        }
    },

    updatePlayPauseButton(isPlaying) {
        const playPauseBtn = document.getElementById('wfPlayPauseBtn');
        const expandedPlayPauseBtn = document.getElementById('expandedWfPlayPauseBtn');

        const icon = isPlaying ? '/assets/icons/pause.png' : '/assets/icons/play.png';

        if (playPauseBtn) {
            playPauseBtn.querySelector('img').src = icon;
        }

        if (expandedPlayPauseBtn) {
            expandedPlayPauseBtn.querySelector('img').src = icon;
        }
    },
};

export { inputMethods };
