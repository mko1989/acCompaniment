/**
 * The main window's frame: layout, empty state, the top-bar buttons
 * (Stop All, XFADE, mode toggle), the Shift temporary-mode override, and
 * live sync between two open pages, and keeping in step with the server
 * when a request fails or the connection drops.
 */

const { test, expect } = require('./fixtures');
const {
    createTestCue, openApp, enterShowMode, cueButton, getCue, routeAppWebSocket,
} = require('./helpers');

test('shows an empty-state hint when there are no cues', async ({ page }) => {
    await openApp(page);
    await expect(page.locator('.empty-state-message')).toContainText('No cues yet');
    await expect(page.locator('.cue-button')).toHaveCount(0);
});

test('the empty-state hint goes away once a cue exists', async ({ page, request }) => {
    await openApp(page);
    await expect(page.locator('.empty-state-message')).toBeVisible();
    await createTestCue(request, { name: 'First Cue' });
    await expect(page.locator('.empty-state-message')).toHaveCount(0);
    await expect(page.locator('.cue-button')).toHaveCount(1);
});

test('mode toggle switches between edit and show mode, and swaps its icon', async ({ page }) => {
    await openApp(page);
    const app = page.locator('#appContainer');
    const icon = page.locator('#modeToggleIcon');
    await expect(app).toHaveClass(/edit-mode/);
    await expect(icon).toHaveAttribute('src', /show_light\.png/);

    await page.locator('#modeToggleBtn').click();
    await expect(app).toHaveClass(/show-mode/);
    await expect(app).not.toHaveClass(/edit-mode/);
    await expect(icon).toHaveAttribute('src', /edit\.png/);
    await expect(page.locator('#modeToggleBtn')).toHaveClass(/show-mode-active/);

    await page.locator('#modeToggleBtn').click();
    await expect(app).toHaveClass(/edit-mode/);
    await expect(icon).toHaveAttribute('src', /show_light\.png/);
});

test('holding Shift temporarily flips the mode, releasing it flips back', async ({ page }) => {
    await openApp(page);
    const app = page.locator('#appContainer');
    await page.keyboard.down('Shift');
    await expect(app).toHaveClass(/show-mode/);
    await page.keyboard.up('Shift');
    await expect(app).toHaveClass(/edit-mode/);

    await enterShowMode(page);
    await page.keyboard.down('Shift');
    await expect(app).toHaveClass(/edit-mode/);
    await page.keyboard.up('Shift');
    await expect(app).toHaveClass(/show-mode/);
});

test('Shift-click in show mode opens a cue\'s properties instead of playing it', async ({ page, request }) => {
    const cue = await createTestCue(request, { name: 'Shift Click Cue' });
    await openApp(page);
    await enterShowMode(page);
    await page.keyboard.down('Shift');
    await cueButton(page, cue.id).click();
    await page.keyboard.up('Shift');
    await expect(page.locator('#propertiesSidebar')).not.toHaveClass(/hidden/);
    expect((await getCue(request, cue.id)).status).not.toBe('playing');
});

test('the config sidebar opens and closes from its gear button', async ({ page }) => {
    await openApp(page);
    const sidebar = page.locator('#configSidebar');
    await expect(sidebar).toHaveClass(/collapsed/);
    await page.locator('#configToggleBtn').click();
    await expect(sidebar).toHaveClass(/expanded/);
    await expect(page.locator('#configSidebar h2')).toHaveText('App Configuration');
    await page.locator('#configToggleBtn').click();
    await expect(sidebar).toHaveClass(/collapsed/);
});

test('XFADE toggles crossfade mode on the server and lights up while on', async ({ page, request }) => {
    await openApp(page);
    const xfade = page.locator('#crossfadeToggleBtn');
    await expect(xfade).toHaveClass(/crossfade-disabled/);
    await expect(xfade).toHaveAttribute('aria-pressed', 'false');

    await xfade.click();
    await expect(xfade).toHaveClass(/crossfade-enabled/);
    await expect(xfade).toHaveAttribute('aria-pressed', 'true');
    await expect(xfade).toHaveAttribute('title', /is on/);
    expect((await (await request.get('/api/remote/crossfade')).json()).enabled).toBe(true);

    await xfade.click();
    await expect(xfade).toHaveClass(/crossfade-disabled/);
    expect((await (await request.get('/api/remote/crossfade')).json()).enabled).toBe(false);
});

test('XFADE state is shared: another open page follows it, and a reload shows it', async ({ page, context, request }) => {
    await openApp(page);
    const other = await context.newPage();
    await openApp(other);

    await page.locator('#crossfadeToggleBtn').click();
    await expect(other.locator('#crossfadeToggleBtn')).toHaveClass(/crossfade-enabled/);

    await page.reload();
    await expect(page.locator('#crossfadeToggleBtn')).toHaveClass(/crossfade-enabled/);

    await request.post('/api/remote/crossfade', { data: { enabled: false } });
    await expect(page.locator('#crossfadeToggleBtn')).toHaveClass(/crossfade-disabled/);
    await expect(other.locator('#crossfadeToggleBtn')).toHaveClass(/crossfade-disabled/);
});

test('Stop All stops every playing cue', async ({ page, request }) => {
    const a = await createTestCue(request, { name: 'Stop All A', durationSec: 10 });
    const b = await createTestCue(request, { name: 'Stop All B', durationSec: 10 });
    await openApp(page);
    await enterShowMode(page);
    await cueButton(page, a.id).click();
    await cueButton(page, b.id).click();
    await expect(cueButton(page, a.id)).toHaveClass(/playing/);
    await expect(cueButton(page, b.id)).toHaveClass(/playing/);

    await page.locator('#stopAllButton').click();
    await expect(cueButton(page, a.id)).not.toHaveClass(/playing/);
    await expect(cueButton(page, b.id)).not.toHaveClass(/playing/);
    expect((await getCue(request, a.id)).status).toBe('stopped');
    expect((await getCue(request, b.id)).status).toBe('stopped');
});

test('Stop All works while a multiline audio error is displayed (WO-103)', async ({ page, request }) => {
    const cue = await createTestCue(request, { loop: true });
    const connections = await routeAppWebSocket(page);
    await openApp(page);
    await enterShowMode(page);
    await cueButton(page, cue.id).click();
    await expect(cueButton(page, cue.id)).toHaveClass(/playing/);

    // At desktop width this device diagnostic wraps across the toolbar's height.
    const message = 'Output device disconnected. ' + 'Unable to open the selected audio output. '.repeat(24);
    connections.at(-1).page.send(JSON.stringify({ type: 'audio-engine-error', payload: { message } }));
    const banner = page.getByRole('alert').filter({ hasText: 'Output device disconnected' });
    await expect(banner).toBeVisible();
    await page.locator('#stopAllButton').click({ timeout: 5000 });
    await expect(cueButton(page, cue.id)).not.toHaveClass(/playing/);
    expect((await getCue(request, cue.id)).status).toBe('stopped');
    await banner.getByTitle('Dismiss').click();
    await expect(banner).toHaveCount(0);
});

test('playback started on one page shows on another, live', async ({ page, context, request }) => {
    const cue = await createTestCue(request, { name: 'Two Pages Cue', durationSec: 10 });
    await openApp(page);
    const other = await context.newPage();
    await openApp(other);

    await enterShowMode(page);
    await cueButton(page, cue.id).click();
    await expect(cueButton(other, cue.id)).toHaveClass(/playing/);
    await page.locator('#stopAllButton').click();
    await expect(cueButton(other, cue.id)).not.toHaveClass(/playing/);
});

test('a page opened while a cue is playing shows it playing straight away', async ({ page, request }) => {
    const cue = await createTestCue(request, { name: 'Already Playing Cue', durationSec: 10 });
    await request.post(`/api/cues/${cue.id}/trigger`);
    await openApp(page);
    await expect(cueButton(page, cue.id)).toHaveClass(/playing/);
});

test('a cue edited from another page updates here, live', async ({ page, request }) => {
    const cue = await createTestCue(request, { name: 'Before Rename' });
    await openApp(page);
    await expect(cueButton(page, cue.id)).toContainText('Before Rename');
    await request.put(`/api/cues/${cue.id}`, { data: { name: 'After Rename' } });
    await expect(cueButton(page, cue.id)).toContainText('After Rename');
});

test('a cue deleted from elsewhere disappears here, live', async ({ page, request }) => {
    const cue = await createTestCue(request, { name: 'Soon Gone' });
    await openApp(page);
    await expect(cueButton(page, cue.id)).toBeVisible();
    await request.delete(`/api/cues/${cue.id}`);
    await expect(cueButton(page, cue.id)).toHaveCount(0);
});

test('the cues appear even when the server is slow to list its audio devices', async ({ page, request }) => {
    const cue = await createTestCue(request, { name: 'Shows Early' });
    const devices = (await (await request.get('/api/audio/output-devices')).json()).devices;
    // CoreAudio can take many seconds to answer when a virtual device driver is slow;
    // hold the device list back for 6 s to stand in for that.
    await page.route('**/api/audio/output-devices', async (route) => {
        await new Promise((r) => setTimeout(r, 6000));
        await route.continue().catch(() => {});
    });
    const listArrives = page.waitForResponse('**/api/audio/output-devices', { timeout: 15000 });
    await page.goto('/');
    await expect(cueButton(page, cue.id)).toBeVisible({ timeout: 3000 }); // well before the list
    await listArrives;
    // ...and the dropdown fills in when it does: "System Default" plus each device
    await expect(page.locator('#configAudioOutputDevice option')).toHaveCount(1 + devices.length);
});

// --- The connection to the server: failed requests, reconnects ---------

/** Answers the page's `get-cues` requests with an error, as a failing server would. */
function failGetCues(shouldFail = () => true) {
    return (message, { page: ws }) => {
        const data = JSON.parse(message);
        if (data.type !== 'get-cues' || !shouldFail()) return true;
        ws.send(JSON.stringify({ type: 'get-cues_response', requestId: data.requestId, error: 'Simulated failure' }));
        return false;
    };
}

test('the cues stay on the grid when the start-up cue-list request fails', async ({ page, request }) => {
    const cue = await createTestCue(request, { name: 'Still Here' });
    await routeAppWebSocket(page, { fromPage: failGetCues() });
    await openApp(page); // returns once the start-up cue load has finished
    await expect(cueButton(page, cue.id)).toBeVisible();
    await expect(page.locator('.empty-state-message')).toHaveCount(0);
});

test('a failed start-up cue-list request is retried', async ({ page, request }) => {
    const cue = await createTestCue(request, { name: 'Arrives Late' });
    let failures = 0;
    await routeAppWebSocket(page, {
        // Only the first request fails, and the server's own cue-list
        // broadcast never arrives - so only a retry can fill the grid.
        fromPage: failGetCues(() => failures++ === 0),
        fromServer: (message) => !String(message).includes('"cues-updated"'),
    });
    await openApp(page);
    await expect(cueButton(page, cue.id)).toBeVisible();
    expect(failures).toBeGreaterThanOrEqual(2);
});

/** Counts the cue lists the server sends the page: one per (re)connection. */
async function routeCountingCueLists(page) {
    const counter = { cueLists: 0 };
    counter.connections = await routeAppWebSocket(page, {
        fromServer: (message) => {
            if (String(message).includes('"cues-updated"')) counter.cueLists++;
        },
    });
    return counter;
}

test('after the connection drops and comes back, clicking a cue plays it', async ({ page, request }) => {
    const cue = await createTestCue(request, { name: 'Reconnect Cue', durationSec: 10 });
    const counter = await routeCountingCueLists(page);
    await openApp(page);
    await enterShowMode(page);
    await expect.poll(() => counter.cueLists).toBe(1);

    await counter.connections[0].server.close(); // as a server restart would
    await expect.poll(() => counter.cueLists).toBe(2); // reconnected (after 3 s)

    await cueButton(page, cue.id).click();
    await expect.poll(async () => (await getCue(request, cue.id)).status).toBe('playing');
    await expect(cueButton(page, cue.id)).toHaveClass(/playing/);
    await page.locator('#stopAllButton').click();
    await expect.poll(async () => (await getCue(request, cue.id)).status).toBe('stopped');
});

test('after a reconnect, a cue that stopped while the page was cut off no longer shows as playing', async ({ page, request }) => {
    const cue = await createTestCue(request, { name: 'Stopped Meanwhile', durationSec: 30 });
    const counter = await routeCountingCueLists(page);
    await request.post(`/api/cues/${cue.id}/trigger`);
    await openApp(page);
    await expect(cueButton(page, cue.id)).toHaveClass(/playing/);

    await counter.connections[0].server.close();
    await request.post('/api/cues/stop-all', { data: { behavior: 'stop' } });
    await expect.poll(() => counter.cueLists).toBe(2);
    await expect(cueButton(page, cue.id)).not.toHaveClass(/playing/);
});
