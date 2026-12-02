// src/frontend/ui/core/fileDrop.js
// Files dropped (or picked with Add Files) onto the UI: into the open
// properties sidebar, or as new cues. Split out of ui.js, which re-exports
// these and passes the modules in with initFileDrop().

import * as propertiesSidebar from '../propertiesSidebar.js';

let cueStoreModule;
let appConfigUIModuleInternal;
let modalsModule;

function initFileDrop(rcvdCueStore, rcvdAppConfigUI, rcvdModals) {
    cueStoreModule = rcvdCueStore;
    appConfigUIModuleInternal = rcvdAppConfigUI;
    modalsModule = rcvdModals;
}

// Exposed for dragDropHandler to add files to a specific cue if properties sidebar is open
async function handleSingleFileDrop(file, dropTargetElement) {
    // In browser, file is a File object, not a filePath string
    const mainDropArea = document.getElementById('cueGridContainer'); // Main grid
    const propertiesSidebarDOM = document.getElementById('propertiesSidebar');
    const cueConfigModalDOM = document.getElementById('cueConfigModal');
    const multipleFilesDropModalDOM = document.getElementById('multipleFilesDropModal');

    // 1. Try to delegate to properties sidebar if it's the target
    if (propertiesSidebarDOM && !propertiesSidebarDOM.classList.contains('hidden') && propertiesSidebarDOM.contains(dropTargetElement)) {
        // In browser, we need to upload the file first, then set the path
        const formData = new FormData();
        formData.append('audioFile', file);

        const uploadResponse = await fetch('/api/audio/upload', {
            method: 'POST',
            body: formData
        });

        const uploadResult = await uploadResponse.json();

        if (uploadResult.success && await propertiesSidebar.setFilePathInProperties(uploadResult.audioFile)) {
            console.log("UI Core (SingleDrop): Handled by open Properties Sidebar.");
            return;
        }
    }

    // 2. If not properties sidebar, check for general drop area to create a new cue
    if (dropTargetElement === mainDropArea ||
        (document.body.contains(dropTargetElement) &&
         (!propertiesSidebarDOM || !propertiesSidebarDOM.contains(dropTargetElement)) &&
         (!cueConfigModalDOM || !cueConfigModalDOM.contains(dropTargetElement)) &&
         (!multipleFilesDropModalDOM || !multipleFilesDropModalDOM.contains(dropTargetElement)))) {
        console.log("UI Core (SingleDrop): Matched general drop area. Attempting to create cue...");
        try {
            const activeAppConfig = appConfigUIModuleInternal && typeof appConfigUIModuleInternal.getCurrentAppConfig === 'function'
                ? appConfigUIModuleInternal.getCurrentAppConfig()
                : {}; // Fallback to empty config
            if (!activeAppConfig) {
                console.error("UI Core (SingleDrop): App config not available!");
                alert('Error: App configuration is not loaded. Cannot create cue.');
                return;
            }
            console.log("UI Core (SingleDrop): App config loaded:", activeAppConfig);

            // In browser, we need to upload the file first, then create the cue
            const formData = new FormData();
            formData.append('audioFile', file);
            formData.append('name', file.name.replace(/\.[^/.]+$/, "")); // Remove extension

            const uploadResponse = await fetch('/api/audio/upload', {
                method: 'POST',
                body: formData
            });

            const uploadResult = await uploadResponse.json();

            if (!uploadResult.success) {
                throw new Error(uploadResult.error || 'Failed to upload audio file');
            }

            console.log("UI Core (SingleDrop): Audio file uploaded:", uploadResult.audioFile.id);

            const fileName = file.name;
            const cueName = fileName.split('.').slice(0, -1).join('.') || 'New Cue';
            const newCueData = {
                name: cueName,
                type: 'single_file',
                audioFileId: uploadResult.audioFile.id,
                relativePath: uploadResult.audioFile.relativePath,
                volume: activeAppConfig.defaultVolume || 1.0,
                fadeInTime: activeAppConfig.defaultFadeInTime || 0,
                fadeOutTime: activeAppConfig.defaultFadeOutTime || 0,
                loop: activeAppConfig.defaultLoopSingleCue || false,
                retriggerBehavior: activeAppConfig.defaultRetriggerBehavior || 'restart',
                shufflePlaylist: false,
                repeatOnePlaylistItem: false,
                trimStartTime: null,
                trimEndTime: null,
            };
            console.log("UI Core (SingleDrop): Prepared new cue data:", newCueData);

            if (!cueStoreModule) {
                console.error('UI Core (handleSingleFileDrop): cueStoreModule is not initialized!');
                alert('Error: Cue store not available. Cannot create cue.');
                return;
            }
            await cueStoreModule.addOrUpdateCue(newCueData);
            console.log("UI Core (SingleDrop): Successfully called cueStoreModule.addOrUpdateCue. Cue should be created/updated.");
        } catch (error) {
            console.error('UI Core (SingleDrop): Error creating cue from drop:', error);
            alert('Error creating cue from drop: ' + error.message);
        }
    } else {
        console.log("UI Core (SingleDrop): Drop target not general area or open properties sidebar. Ignored by this handler.", dropTargetElement);
    }
}

async function handleMultipleFileDrop(files, dropTargetElement) {
    const mainDropArea = document.getElementById('cueGridContainer');
    const propertiesSidebarDOM = document.getElementById('propertiesSidebar');
    const cueConfigModalDOM = document.getElementById('cueConfigModal');
    const multipleFilesDropModalDOM = document.getElementById('multipleFilesDropModal');

    // 1. Try to delegate to properties sidebar if it's the target
    if (propertiesSidebarDOM && !propertiesSidebarDOM.classList.contains('hidden') && propertiesSidebarDOM.contains(dropTargetElement)) {
        const handled = await propertiesSidebar.addFilesToStagedPlaylist(files);
        if (handled) {
            console.log("UI Core (MultiDrop): Files added to open playlist's staged items.");
            return;
        }
        console.log("UI Core (MultiDrop): Properties sidebar open but not on a playlist cue. Falling back to general drop handling.");
    }

    // 2. If not properties sidebar, check for general drop area to show modal
    if (dropTargetElement === mainDropArea ||
        (document.body.contains(dropTargetElement) &&
         (!propertiesSidebarDOM || !propertiesSidebarDOM.contains(dropTargetElement)) &&
         (!cueConfigModalDOM || !cueConfigModalDOM.contains(dropTargetElement)) &&
         (!multipleFilesDropModalDOM || !multipleFilesDropModalDOM.contains(dropTargetElement)))) {
        if (modalsModule && typeof modalsModule.showMultipleFilesDropModal === 'function') {
            modalsModule.showMultipleFilesDropModal(files); // Show modal for multiple files
            console.log("UI Core (MultiDrop): Showed multiple files modal for general drop.");
        } else {
            console.log("UI Core (MultiDrop): Multiple files dropped. Modal not available - using fallback.");
            // Fallback: create separate cues for each file
            const fileArray = Array.from(files);
            for (const file of fileArray) {
                await handleSingleFileDrop(file, dropTargetElement);
            }
        }
    } else {
         // If not a general area, and not properties sidebar, try assignFilesToRelevantTarget
         // This might be a drop on a cue button or the new cue modal itself.
         console.warn("UI Core (MultiDrop): Drop target not general area. No fallback implemented yet for this specific case.", dropTargetElement);
    }
}

export {
    initFileDrop,
    handleSingleFileDrop,
    handleMultipleFileDrop
};
