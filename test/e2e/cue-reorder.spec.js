/**
 * Reordering cues by dragging their buttons: in edit mode (or with Shift
 * held in show mode) a cue dragged onto another, or onto the grid's empty
 * space, moves there and the new order is saved once.
 */

const { test, expect } = require('./fixtures');
const { createTestCue, openApp, enterShowMode, cueButton } = require('./helpers');

async function createOrderCues(request) {
    const a = await createTestCue(request, { name: 'Order A' });
    const b = await createTestCue(request, { name: 'Order B' });
    const c = await createTestCue(request, { name: 'Order C' });
    return { a, b, c };
}

const gridNames = (page) => () => page.locator('.cue-button .cue-button-main-name').allTextContents();

async function serverNames(request) {
    const { cues } = await (await request.get('/api/cues')).json();
    return cues.map((cue) => cue.name);
}

/** Drags cue `from` onto the left edge of cue `onto`'s wrapper (= insert before it). */
async function dragOnto(page, from, onto) {
    const target = page.locator('.cue-wrapper', { has: cueButton(page, onto.id) });
    const box = await target.boundingBox();
    await cueButton(page, from.id).dragTo(target, { targetPosition: { x: 5, y: box.height / 2 } });
}

/** Renames a cue from outside the page and waits for the grid to redraw with it. */
async function renameAndWaitForRedraw(page, request, cue, name) {
    await request.put(`/api/cues/${cue.id}`, { data: { name } });
    await expect(cueButton(page, cue.id)).toContainText(name);
}

test('edit mode: dragging a cue onto another reorders them, and the order is saved', async ({ page, request }) => {
    const { a, c } = await createOrderCues(request);
    await openApp(page);
    const names = gridNames(page);
    await expect.poll(names).toEqual(['Order A', 'Order B', 'Order C']);

    await dragOnto(page, c, a);

    await expect.poll(names).toEqual(['Order C', 'Order A', 'Order B']);
    await expect.poll(() => serverNames(request)).toEqual(['Order C', 'Order A', 'Order B']);

    await page.reload();
    await expect.poll(names).toEqual(['Order C', 'Order A', 'Order B']);
});

test('dropping a cue on the grid\'s empty space saves the new order once, however often the grid has redrawn', async ({ page, request }) => {
    const { a, c } = await createOrderCues(request);
    const saves = [];
    page.on('websocket', (ws) => ws.on('framesent', ({ payload }) => {
        if (String(payload).includes('"save-reordered-cues"')) saves.push(payload);
    }));
    await openApp(page);
    for (const name of ['Order A 1', 'Order A 2', 'Order A']) {
        await renameAndWaitForRedraw(page, request, a, name);
    }
    const names = gridNames(page);
    await expect.poll(names).toEqual(['Order A', 'Order B', 'Order C']);

    // Empty space drops put the cue first (dragReorder.js).
    const grid = page.locator('#cueGridContainer');
    const box = await grid.boundingBox();
    await cueButton(page, c.id).dragTo(grid, { targetPosition: { x: box.width - 10, y: box.height - 10 } });

    await expect.poll(names).toEqual(['Order C', 'Order A', 'Order B']);
    await expect.poll(() => serverNames(request)).toEqual(['Order C', 'Order A', 'Order B']);
    await page.waitForTimeout(500); // any extra saves would be sent together with the first
    expect(saves).toHaveLength(1);
});

test('show mode: cue buttons can\'t be dragged; back in edit mode they can', async ({ page, request }) => {
    const { a, c } = await createOrderCues(request);
    await openApp(page);
    const button = cueButton(page, a.id);
    await expect(button).toHaveAttribute('draggable', 'true');

    await enterShowMode(page);
    await expect(button).toHaveAttribute('draggable', 'false');

    await page.locator('#modeToggleBtn').click();
    await expect(page.locator('#appContainer')).toHaveClass(/edit-mode/);
    await expect(button).toHaveAttribute('draggable', 'true');
    void c;
});

test('edit mode: cues can be dragged after a trip to show mode during which the grid redrew', async ({ page, request }) => {
    const { a, c } = await createOrderCues(request);
    await openApp(page);
    await enterShowMode(page);
    await renameAndWaitForRedraw(page, request, c, 'Order C!');
    await page.locator('#modeToggleBtn').click();
    await expect(page.locator('#appContainer')).toHaveClass(/edit-mode/);

    await dragOnto(page, c, a);

    const names = gridNames(page);
    await expect.poll(names).toEqual(['Order C!', 'Order A', 'Order B']);
    await expect.poll(() => serverNames(request)).toEqual(['Order C!', 'Order A', 'Order B']);
});

test('show mode: holding Shift lets cues be dragged to reorder them', async ({ page, request }) => {
    const { a, c } = await createOrderCues(request);
    await openApp(page);
    await enterShowMode(page);
    await renameAndWaitForRedraw(page, request, c, 'Order C!'); // redrawn in show mode

    await page.keyboard.down('Shift');
    await expect(page.locator('#appContainer')).toHaveClass(/edit-mode/);
    await dragOnto(page, c, a);
    await page.keyboard.up('Shift');

    const names = gridNames(page);
    await expect.poll(names).toEqual(['Order C!', 'Order A', 'Order B']);
    await expect.poll(() => serverNames(request)).toEqual(['Order C!', 'Order A', 'Order B']);
    await expect(page.locator('#appContainer')).toHaveClass(/show-mode/);
});
