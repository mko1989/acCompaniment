// src/frontend/ui/appConfigUI/gather.js
// Reads the App Configuration sidebar's fields into a config object.

import {
    configCuesFilePathInput, configAutoLoadLastWorkspaceCheckbox, configDefaultCueTypeSelect,
    configDefaultFadeInInput, configDefaultFadeOutInput, configDefaultLoopSingleCueCheckbox,
    configDefaultRetriggerBehaviorSelect, configDefaultStopAllBehaviorSelect,
    configDefaultStopAllFadeOutInput, configCrossfadeTimeInput, configDuckingFadeTimeInput,
    configHttpRemotePortInput, configAudioOutputDeviceSelect, configAudioOutputChannelCountSelect
} from './dom.js';
import { currentAppConfig } from './state.js';

// Reads a number input; an empty or non-numeric field keeps the current
// value instead of saving NaN.
function numberFrom(input, fallback) {
    if (!input) return fallback;
    const n = parseInt(input.value, 10);
    return Number.isFinite(n) ? n : fallback;
}

function gatherConfigFromUI() {
    const config = {
        cuesFilePath: configCuesFilePathInput ? configCuesFilePathInput.value : '',
        autoLoadLastWorkspace: configAutoLoadLastWorkspaceCheckbox ? configAutoLoadLastWorkspaceCheckbox.checked : true,
        lastOpenedWorkspacePath: currentAppConfig.lastOpenedWorkspacePath || '', // Preserve this from loaded config, not UI
        recentWorkspaces: currentAppConfig.recentWorkspaces || [], // Preserve this from loaded config

        defaultCueType: configDefaultCueTypeSelect ? configDefaultCueTypeSelect.value : 'single_file',
        defaultFadeInTime: numberFrom(configDefaultFadeInInput, currentAppConfig.defaultFadeInTime ?? 0),
        defaultFadeOutTime: numberFrom(configDefaultFadeOutInput, currentAppConfig.defaultFadeOutTime ?? 0),
        defaultLoopSingleCue: configDefaultLoopSingleCueCheckbox ? configDefaultLoopSingleCueCheckbox.checked : false,
        defaultRetriggerBehavior: configDefaultRetriggerBehaviorSelect ? configDefaultRetriggerBehaviorSelect.value : 'restart',
        defaultStopAllBehavior: configDefaultStopAllBehaviorSelect ? configDefaultStopAllBehaviorSelect.value : 'stop',
        defaultStopAllFadeOutTime: numberFrom(configDefaultStopAllFadeOutInput, currentAppConfig.defaultStopAllFadeOutTime ?? 1500),
        crossfadeTime: numberFrom(configCrossfadeTimeInput, currentAppConfig.crossfadeTime ?? 2000),
        duckingFadeTime: numberFrom(configDuckingFadeTimeInput, currentAppConfig.duckingFadeTime ?? 1000),

        // Generic OSC removed from saved config

        httpRemotePort: numberFrom(configHttpRemotePortInput, currentAppConfig.httpRemotePort ?? 3333),

        audioOutputDeviceId: configAudioOutputDeviceSelect ? configAudioOutputDeviceSelect.value : 'default',
        audioOutputChannelCount: configAudioOutputChannelCountSelect
            ? parseInt(configAudioOutputChannelCountSelect.value, 10) || 2
            : (currentAppConfig.audioOutputChannelCount || 2),

        // theme setting is not directly edited here, but preserved if it exists
        theme: currentAppConfig.theme || 'system',
    };

    console.log('AppConfigUI (gatherConfigFromUI): Gathered config:', JSON.parse(JSON.stringify(config)));
    return config;
}

export { gatherConfigFromUI };
