// src/frontend/ui/cueGrid/dragReorder.js
// Reordering cues by dragging their buttons in edit mode (split out of
// renderCues in ../cueGrid.js). renderCues binds each new button's handlers
// in every mode (they check the mode themselves); the grid container's
// handlers are bound once, at init (WO-073); and updateCueDraggability makes
// the buttons draggable only in edit mode - it runs after every render and
// on every mode change, Shift included (WO-074).

import { cueStore, uiCore, cueGridContainer } from './context.js';

// Cue buttons can be dragged in edit mode (also while Shift flips show mode
// to edit) and not in show mode, where a press that moves a little must
// still be a click, not the start of a drag.
function updateCueDraggability() {
    if (!cueGridContainer || !uiCore) return;
    const enabled = uiCore.isEditMode();
    cueGridContainer.querySelectorAll('.cue-button').forEach((button) => {
        button.draggable = enabled;
        button.classList.toggle('draggable-cue', enabled);
    });
}

// Drag and drop for reordering (one cue's button and wrapper)
function bindCueReorderDrag(button, cue) {
    button.addEventListener('dragstart', (e) => {
        if (!uiCore.isEditMode()) {
            e.preventDefault();
            return;
        }
        e.dataTransfer.effectAllowed = 'move';
        e.dataTransfer.setData('text/plain', cue.id);
        const wrapper = button.closest('.cue-wrapper');
        if (wrapper) {
            wrapper.classList.add('dragging-cue');
        }
        button.classList.add('dragging');
        cueGridContainer.classList.add('drag-active');
    });

    button.addEventListener('dragend', (e) => {
        const wrapper = button.closest('.cue-wrapper');
        if (wrapper) {
            wrapper.classList.remove('dragging-cue');
        }
        button.classList.remove('dragging');
        cueGridContainer.classList.remove('drag-active');
        // Remove all drag indicators
        document.querySelectorAll('.drag-insert-before, .drag-insert-after').forEach(el => {
            el.classList.remove('drag-insert-before', 'drag-insert-after');
        });
    });

    // Handle dragover on the wrapper to show insertion point
    const wrapper = button.closest('.cue-wrapper');
    if (wrapper) {
        wrapper.addEventListener('dragover', (e) => {
            if (!uiCore.isEditMode()) return;
            e.preventDefault();
            e.dataTransfer.dropEffect = 'move';

            // Check if there's a cue being dragged (look for dragging-cue class)
            const draggedWrapper = document.querySelector('.cue-wrapper.dragging-cue');
            if (!draggedWrapper || draggedWrapper === wrapper) return;

            // Clear previous indicators
            document.querySelectorAll('.drag-insert-before, .drag-insert-after').forEach(el => {
                el.classList.remove('drag-insert-before', 'drag-insert-after');
            });

            // Determine if we should insert before or after this element
            // For horizontal grid layout, use x coordinate instead of y
            const rect = wrapper.getBoundingClientRect();
            const x = e.clientX;
            const midpoint = rect.left + rect.width / 2;

            if (x < midpoint) {
                // Insert before this element (to the left)
                wrapper.classList.add('drag-insert-before');
            } else {
                // Insert after this element (to the right)
                wrapper.classList.add('drag-insert-after');
            }
        });

        wrapper.addEventListener('dragleave', (e) => {
            // Only remove if we're actually leaving the wrapper (not just entering a child)
            const rect = wrapper.getBoundingClientRect();
            const x = e.clientX;
            const y = e.clientY;
            if (x < rect.left || x > rect.right || y < rect.top || y > rect.bottom) {
                wrapper.classList.remove('drag-insert-before', 'drag-insert-after');
            }
        });

        wrapper.addEventListener('drop', async (e) => {
            if (!uiCore.isEditMode()) return;
            // Files (and links) dropped here become new cues: leave
            // them to the global drop handler (dragDropHandler.js).
            if (isExternalDrag(e)) {
                wrapper.classList.remove('drag-insert-before', 'drag-insert-after');
                return;
            }
            e.preventDefault();
            e.stopPropagation();

            const draggedCueId = e.dataTransfer.getData('text/plain');
            const draggedButton = document.querySelector(`[data-cue-id="${draggedCueId}"]`);
            if (!draggedButton || draggedButton === button) {
                wrapper.classList.remove('drag-insert-before', 'drag-insert-after');
                return;
            }

            const draggedWrapper = draggedButton.closest('.cue-wrapper');
            if (!draggedWrapper || draggedWrapper === wrapper) {
                wrapper.classList.remove('drag-insert-before', 'drag-insert-after');
                return;
            }

            // Determine insertion position based on which class is active
            let insertBefore = false;
            if (wrapper.classList.contains('drag-insert-before')) {
                insertBefore = true;
            } else if (wrapper.classList.contains('drag-insert-after')) {
                insertBefore = false;
            } else {
                // Fallback: use midpoint with x coordinate for horizontal grid
                const rect = wrapper.getBoundingClientRect();
                const x = e.clientX;
                const midpoint = rect.left + rect.width / 2;
                insertBefore = x < midpoint;
            }

            // Remove dragged element from its current position first
            draggedWrapper.remove();

            // Insert at the correct position
            if (insertBefore) {
                cueGridContainer.insertBefore(draggedWrapper, wrapper);
            } else {
                // Insert after - need to get next sibling
                const nextSibling = wrapper.nextSibling;
                if (nextSibling) {
                    cueGridContainer.insertBefore(draggedWrapper, nextSibling);
                } else {
                    cueGridContainer.appendChild(draggedWrapper);
                }
            }

            // Clear visual indicators
            wrapper.classList.remove('drag-insert-before', 'drag-insert-after');

            // Get all cues in current DOM order and save
            const allCueWrappers = Array.from(cueGridContainer.querySelectorAll('.cue-wrapper'));
            const newOrder = allCueWrappers.map(w => {
                const btn = w.querySelector('.cue-button');
                return btn ? btn.dataset.cueId : null;
            }).filter(id => id !== null);

            // Reorder cues in cueStore
            if (cueStore && typeof cueStore.reorderCues === 'function') {
                await cueStore.reorderCues(newOrder);
            } else if (cueStore && typeof cueStore.saveReorderedCues === 'function') {
                // Fallback: manually reorder and save
                const allCues = cueStore.getAllCues();
                const reorderedCues = newOrder.map(cueId =>
                    allCues.find(c => c.id === cueId)
                ).filter(c => c !== undefined);

                await cueStore.saveReorderedCues(reorderedCues);
            }
        });
    }
}

// Drag and drop handlers on the container itself, for drops on its empty
// space (the cue goes first). The container outlives every render: bind
// these once, from initCueGrid - binding them per render made one drop save
// the order once per render so far (WO-073).
let containerReorderDragBound = false;

function bindContainerReorderDrag() {
    if (!cueGridContainer || containerReorderDragBound) return;
    containerReorderDragBound = true;
    cueGridContainer.addEventListener('dragover', (e) => {
        if (!uiCore.isEditMode()) return;

        // Only handle if dragging over empty space (not a cue wrapper)
        if (e.target === cueGridContainer || e.target.classList.contains('empty-state-message') || e.target.closest('.empty-state-message')) {
            e.preventDefault();
            e.dataTransfer.dropEffect = 'move';

            // Check if there's a cue being dragged
            const draggedWrapper = document.querySelector('.cue-wrapper.dragging-cue');
            if (!draggedWrapper) return;

            // Clear any existing indicators
            document.querySelectorAll('.drag-insert-before, .drag-insert-after').forEach(el => {
                el.classList.remove('drag-insert-before', 'drag-insert-after');
            });

            // Find the first cue wrapper to insert before
            const firstWrapper = cueGridContainer.querySelector('.cue-wrapper:not(.dragging-cue)');
            if (firstWrapper) {
                firstWrapper.classList.add('drag-insert-before');
            }
        }
    });

    cueGridContainer.addEventListener('drop', async (e) => {
        if (!uiCore.isEditMode()) return;
        if (isExternalDrag(e)) return; // see the wrapper's drop handler

        // Only handle if dropping on empty space
        if (e.target !== cueGridContainer && !e.target.classList.contains('empty-state-message')) {
            return; // Let the wrapper handle it
        }

        e.preventDefault();
        e.stopPropagation();

        const draggedCueId = e.dataTransfer.getData('text/plain');
        if (!draggedCueId) return;

        const draggedButton = document.querySelector(`[data-cue-id="${draggedCueId}"]`);
        if (!draggedButton) return;

        const draggedWrapper = draggedButton.closest('.cue-wrapper');
        if (!draggedWrapper) return;

        // Get the first wrapper to insert before
        const firstWrapper = cueGridContainer.querySelector('.cue-wrapper:not(.dragging-cue)');

        // Remove dragged element from current position
        draggedWrapper.remove();

        // Insert at the beginning
        if (firstWrapper) {
            cueGridContainer.insertBefore(draggedWrapper, firstWrapper);
        } else {
            cueGridContainer.appendChild(draggedWrapper);
        }

        // Clear visual indicators
        document.querySelectorAll('.drag-insert-before, .drag-insert-after').forEach(el => {
            el.classList.remove('drag-insert-before', 'drag-insert-after');
        });

        // Get all cues in current DOM order and save
        const allCueWrappers = Array.from(cueGridContainer.querySelectorAll('.cue-wrapper'));
        const newOrder = allCueWrappers.map(w => {
            const btn = w.querySelector('.cue-button');
            return btn ? btn.dataset.cueId : null;
        }).filter(id => id !== null);

        // Reorder cues in cueStore
        if (cueStore && typeof cueStore.reorderCues === 'function') {
            await cueStore.reorderCues(newOrder);
        } else if (cueStore && typeof cueStore.saveReorderedCues === 'function') {
            const allCues = cueStore.getAllCues();
            const reorderedCues = newOrder.map(cueId =>
                allCues.find(c => c.id === cueId)
            ).filter(c => c !== undefined);

            await cueStore.saveReorderedCues(reorderedCues);
        }
    });
}

// A drag from outside the grid - files - as opposed to a cue button being dragged to reorder it.
function isExternalDrag(event) {
    return Array.from(event.dataTransfer?.types || []).includes('Files')
        || !document.querySelector('.cue-wrapper.dragging-cue');
}

function getDragAfterElement(container, y) {
    const draggableElements = [...container.querySelectorAll('.cue-wrapper:not(.dragging)')];

    return draggableElements.reduce((closest, child) => {
        const box = child.getBoundingClientRect();
        const offset = y - box.top - box.height / 2;

        if (offset < 0 && offset > closest.offset) {
            return { offset: offset, element: child };
        } else {
            return closest;
        }
    }, { offset: Number.NEGATIVE_INFINITY }).element;
}

export {
    bindCueReorderDrag,
    bindContainerReorderDrag,
    updateCueDraggability,
    isExternalDrag,
    getDragAfterElement
};
