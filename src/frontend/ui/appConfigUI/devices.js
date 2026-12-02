// src/frontend/ui/appConfigUI/devices.js
// The audio output device and channel count dropdowns, filled from the
// server's device list.

import { configAudioOutputDeviceSelect, configAudioOutputChannelCountSelect } from './dom.js';
import { currentAppConfig, savedUiConfig, setSavedUiConfig } from './state.js';
import { gatherConfigFromUI } from './gather.js';

export let serverOutputDevices = [];
export let devicesLoaded = false;

const DEVICE_FIELDS = ['audioOutputDeviceId', 'audioOutputChannelCount'];

// The device fields as the form shows them.
function shownDeviceFields() {
    const shown = gatherConfigFromUI();
    return Object.fromEntries(DEVICE_FIELDS.map((key) => [key, shown[key]]));
}

function deviceOption(value, label) {
    const option = document.createElement('option');
    option.value = value;
    option.textContent = label;
    return option;
}

// Function to set up device change listener
function setupDeviceChangeListener() {
    if (navigator.mediaDevices && navigator.mediaDevices.addEventListener) {
        navigator.mediaDevices.addEventListener('devicechange', () => {
            console.log('AppConfigUI: Audio devices changed, refreshing device list...');
            // Debounce the device list refresh to avoid excessive updates
            setTimeout(() => {
                loadAudioOutputDevices();
            }, 500);
        });
        console.log('AppConfigUI: Device change listener set up.');
    } else {
        console.warn('AppConfigUI: navigator.mediaDevices.addEventListener not available, device changes won\'t be detected.');
    }
}

// Fills the output device dropdown from the server's list (and the channel
// counts from the chosen device). The rest of the form is usable meanwhile:
// the list can take seconds to come (WO-059).
async function loadAudioOutputDevices() {
    if (!configAudioOutputDeviceSelect) {
        console.warn('AppConfigUI: configAudioOutputDeviceSelect element not found.');
        return;
    }

    // The dropdowns keep what they show until the new list is in. They used
    // to be emptied to "System Default" first, so a save of another setting
    // made meanwhile would have sent that as the device (WO-079).
    let devices;
    try {
        console.log('AppConfigUI: Loading server audio output devices...');
        const response = await fetch('/api/audio/output-devices');
        const data = await response.json();
        devices = data.success ? (data.devices || []) : [];
    } catch (error) {
        console.error('AppConfigUI: Error loading server audio output devices:', error);
        configAudioOutputDeviceSelect.replaceChildren(deviceOption('default', 'System Default (server unavailable)'));
        updateOutputChannelCountOptions();
        return;
    }

    // A device field the user has changed but that isn't saved yet (the save
    // waits half a second for more changes) keeps the user's choice.
    const before = shownDeviceFields();
    const unsaved = new Set(DEVICE_FIELDS.filter((key) => savedUiConfig && before[key] !== savedUiConfig[key]));

    serverOutputDevices = devices;
    devicesLoaded = true;
    configAudioOutputDeviceSelect.replaceChildren(
        deviceOption('default', 'System Default'),
        ...devices.map((device) => {
            // By name: the server resolves names, and they stay the same
            // across reboots and re-plugging, which device ids don't.
            const option = deviceOption(device.name, `${device.name} (${device.outputChannels} ch)`);
            option.dataset.outputChannels = String(device.outputChannels);
            if (device.isDefaultOutput) {
                option.dataset.defaultOutput = 'true';
            }
            return option;
        })
    );

    selectConfiguredDevice(unsaved.has('audioOutputDeviceId') ? before.audioOutputDeviceId : currentAppConfig?.audioOutputDeviceId);
    updateOutputChannelCountOptions();
    const channelCount = unsaved.has('audioOutputChannelCount') ? before.audioOutputChannelCount : currentAppConfig?.audioOutputChannelCount;
    if (configAudioOutputChannelCountSelect && channelCount) {
        configAudioOutputChannelCountSelect.value = String(channelCount);
    }

    // What the device fields show now is what is saved - except a field with
    // an unsaved change. Only the device fields: snapshotting the whole form
    // counted any other edit made just before the list came as saved, so it
    // never was (WO-079).
    const shown = shownDeviceFields();
    const snapshot = { ...(savedUiConfig ?? gatherConfigFromUI()) };
    for (const key of DEVICE_FIELDS) {
        if (!unsaved.has(key)) snapshot[key] = shown[key];
    }
    setSavedUiConfig(snapshot);
    console.log('AppConfigUI: Server audio devices loaded:', serverOutputDevices.length);
}

// Selects the configured output device (or `configured`) in the dropdown. It
// may be stored by name (current), by numeric id (older configs) or not be
// connected right now; whichever, the dropdown must show it - not silently
// show nothing and then save '' (the system default) along with the next
// unrelated change.
function selectConfiguredDevice(configured = currentAppConfig?.audioOutputDeviceId) {
    if (!configAudioOutputDeviceSelect) return;
    configAudioOutputDeviceSelect.querySelectorAll('option[data-configured-missing]').forEach((o) => o.remove());

    if (configured === undefined || configured === null || configured === '' || configured === 'default') {
        configAudioOutputDeviceSelect.value = 'default';
        return;
    }
    const value = String(configured);
    const device = serverOutputDevices.find((d) => d.name === value)
        || serverOutputDevices.find((d) => String(d.id) === value);
    if (device) {
        // An old id-style config shows as the device's name; it's only
        // rewritten if the user picks a device (savedUiConfig is taken from
        // what is shown).
        configAudioOutputDeviceSelect.value = device.name;
        return;
    }
    const option = document.createElement('option');
    option.value = value;
    option.textContent = devicesLoaded ? `${value} (not connected)` : value;
    option.dataset.configuredMissing = 'true';
    configAudioOutputDeviceSelect.appendChild(option);
    configAudioOutputDeviceSelect.value = value;
}

function getSelectedServerDevice() {
    if (!configAudioOutputDeviceSelect) {
        return null;
    }

    const selectedValue = configAudioOutputDeviceSelect.value;
    if (selectedValue === 'default') {
        return serverOutputDevices.find((device) => device.isDefaultOutput)
            || serverOutputDevices[0]
            || null;
    }

    return serverOutputDevices.find((device) => device.name === selectedValue)
        || serverOutputDevices.find((device) => String(device.id) === selectedValue)
        || null;
}

function updateOutputChannelCountOptions() {
    if (!configAudioOutputChannelCountSelect) {
        return;
    }

    const device = getSelectedServerDevice();
    const maxChannels = Math.max(2, device?.outputChannels || 2);
    const previous = Number(currentAppConfig?.audioOutputChannelCount)
        || Number(configAudioOutputChannelCountSelect.value)
        || 2;

    configAudioOutputChannelCountSelect.innerHTML = '';
    for (let count = 2; count <= maxChannels; count += 1) {
        const option = document.createElement('option');
        option.value = String(count);
        option.textContent = `${count} channels`;
        configAudioOutputChannelCountSelect.appendChild(option);
    }

    const clamped = Math.min(Math.max(previous, 2), maxChannels);
    configAudioOutputChannelCountSelect.value = String(clamped);
}

export {
    setupDeviceChangeListener,
    loadAudioOutputDevices,
    selectConfiguredDevice,
    updateOutputChannelCountOptions
};
