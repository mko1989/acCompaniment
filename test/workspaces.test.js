/**
 * Workspace management: listing, current-workspace tracking, creating a
 * new workspace, isolation of cues between workspaces, updating/saving/
 * deleting, and the read-only get-by-id / export-import round trip.
 */

const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');

const {
    uploadTestAudio, useServer, connectWs, waitForMessage,
} = require('./helpers/harness');

const server = useServer();

async function savedWorkspace(id) {
    return JSON.parse(await fs.readFile(path.join(server.tempDataDir(), 'cues', 'workspaces', `${id}.json`), 'utf8'));
}

let defaultWorkspaceId;
let secondWorkspaceId;
let cueInDefaultWorkspace;

test('lists workspaces and includes the auto-created default one', async () => {
    const res = await fetch(`${server.baseUrl()}/api/workspaces`);
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.success, true);
    assert.equal(body.workspaces.length, 1);
    assert.equal(body.workspaces[0].name, 'Default Workspace');
    defaultWorkspaceId = body.workspaces[0].id;
});

test('gets the current workspace', async () => {
    const res = await fetch(`${server.baseUrl()}/api/workspaces/current`);
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.workspace.id, defaultWorkspaceId);
});

test('creates a cue in the default workspace', async () => {
    const audioFile = await uploadTestAudio(server.baseUrl(), { name: 'WS Test Audio', filename: 'ws-test.wav' });
    const res = await fetch(`${server.baseUrl()}/api/cues`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
            name: 'Default Workspace Cue',
            type: 'single_file',
            audioFileId: audioFile.id,
            relativePath: audioFile.relativePath,
        }),
    });
    const body = await res.json();
    assert.equal(body.success, true);
    cueInDefaultWorkspace = body.cue.id;
});

test('creates and activates a second workspace', async () => {
    const res = await fetch(`${server.baseUrl()}/api/workspaces`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name: 'Second Workspace', description: 'Created by smoke tests' }),
    });
    assert.equal(res.status, 201);
    const body = await res.json();
    assert.equal(body.success, true);
    assert.equal(body.workspace.name, 'Second Workspace');
    secondWorkspaceId = body.workspace.id;
});

test('the second workspace is now current and has no cues', async () => {
    const currentRes = await fetch(`${server.baseUrl()}/api/workspaces/current`);
    const currentBody = await currentRes.json();
    assert.equal(currentBody.workspace.id, secondWorkspaceId);

    const cuesRes = await fetch(`${server.baseUrl()}/api/cues`);
    const cuesBody = await cuesRes.json();
    assert.deepEqual(cuesBody.cues, [], 'a freshly created workspace should start with no cues');
});

test('the default workspace still has its cue when read directly (read-only, does not switch)', async () => {
    const res = await fetch(`${server.baseUrl()}/api/workspaces/${defaultWorkspaceId}`);
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.success, true);
    assert.ok(
        body.workspace.cues.some((c) => c.id === cueInDefaultWorkspace),
        'reading the default workspace directly should still show its cue'
    );

    // and reading it must not have switched the active workspace
    const currentRes = await fetch(`${server.baseUrl()}/api/workspaces/current`);
    const currentBody = await currentRes.json();
    assert.equal(currentBody.workspace.id, secondWorkspaceId, 'GET /:id must not change which workspace is active');
});

test('switches back to the default workspace via load', async () => {
    const res = await fetch(`${server.baseUrl()}/api/workspaces/${defaultWorkspaceId}/load`, { method: 'POST' });
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.success, true);

    const cuesRes = await fetch(`${server.baseUrl()}/api/cues`);
    const cuesBody = await cuesRes.json();
    assert.ok(cuesBody.cues.some((c) => c.id === cueInDefaultWorkspace), 'cue should reappear after switching back');
});

test('renames a workspace via PUT without switching the active workspace', async () => {
    const res = await fetch(`${server.baseUrl()}/api/workspaces/${secondWorkspaceId}`, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name: 'Renamed Second Workspace' }),
    });
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.workspace.name, 'Renamed Second Workspace');

    const currentRes = await fetch(`${server.baseUrl()}/api/workspaces/current`);
    const currentBody = await currentRes.json();
    assert.equal(currentBody.workspace.id, defaultWorkspaceId, 'PUT /:id must not change the active workspace');
});

test('saves the current (default) workspace explicitly', async () => {
    const res = await fetch(`${server.baseUrl()}/api/workspaces/save`, { method: 'POST' });
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.success, true);
    assert.equal(body.workspace.id, defaultWorkspaceId);
});

test('deletes the (non-current) second workspace', async () => {
    const res = await fetch(`${server.baseUrl()}/api/workspaces/${secondWorkspaceId}`, { method: 'DELETE' });
    assert.equal(res.status, 200);

    const listRes = await fetch(`${server.baseUrl()}/api/workspaces`);
    const listBody = await listRes.json();
    assert.ok(!listBody.workspaces.some((w) => w.id === secondWorkspaceId), 'deleted workspace should no longer be listed');
});

test('404s for a well-formed but nonexistent workspace id', async () => {
    const res = await fetch(`${server.baseUrl()}/api/workspaces/00000000-0000-4000-8000-000000000000`);
    assert.equal(res.status, 404);
});

test('rejects a workspace id that is not a valid UUID', async () => {
    const res = await fetch(`${server.baseUrl()}/api/workspaces/not-a-uuid`);
    assert.equal(res.status, 400);
});

test('export then import round-trips a workspace as a new one', async () => {
    const exportRes = await fetch(`${server.baseUrl()}/api/workspaces/${defaultWorkspaceId}/export`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ includeAudioFiles: false }),
    });
    const exportBody = await exportRes.json();
    assert.equal(exportBody.success, true);

    const importRes = await fetch(`${server.baseUrl()}/api/workspaces/import`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ importPath: exportBody.exportPath }),
    });
    assert.equal(importRes.status, 200);
    const importBody = await importRes.json();
    assert.equal(importBody.success, true);
    assert.ok(importBody.workspace.id, 'imported workspace should have an id');
    assert.ok(
        importBody.workspace.cues.some((c) => c.id === cueInDefaultWorkspace),
        'imported workspace should carry over the cue from the exported one'
    );
});

test('rejects importing from a path outside the data directory', async () => {
    const res = await fetch(`${server.baseUrl()}/api/workspaces/import`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ importPath: '/etc/passwd' }),
    });
    assert.equal(res.status, 400);
});

// --- PUT on the open project ----------------------------------------------------

const send = async (method, url, body) => (await fetch(`${server.baseUrl()}${url}`, {
    method,
    headers: body ? { 'Content-Type': 'application/json' } : {},
    body: body ? JSON.stringify(body) : undefined,
})).json();

test('PUT on the open project keeps a cue edit made just before it, and tells the clients', async () => {
    const current = (await send('GET', '/api/workspaces/current')).workspace;
    const cue = (await send('POST', '/api/cues', { name: 'Before the PUT' })).cue;
    await new Promise((r) => setTimeout(r, 700)); // let the debounced save write it
    const ws = await connectWs(server.baseUrl());
    try {
        const updated = waitForMessage(ws, (m) => m.type === 'workspace-updated' && m.payload.workspace.name === 'Renamed While Editing');
        updated.catch(() => {}); // awaited below, unless an assertion fails first
        // Straight after the edit: its debounced save hasn't run yet.
        assert.equal((await send('PUT', `/api/cues/${cue.id}`, { name: 'Edited just now' })).success, true);
        const put = await send('PUT', `/api/workspaces/${current.id}`, { name: 'Renamed While Editing' });
        assert.equal(put.success, true);
        assert.equal(put.workspace.cues.find((c) => c.id === cue.id)?.name, 'Edited just now');
        await updated;
    } finally {
        ws.close();
    }
    const cues = (await send('GET', '/api/cues')).cues;
    assert.equal(cues.find((c) => c.id === cue.id)?.name, 'Edited just now', 'the edit is still there');
    await new Promise((r) => setTimeout(r, 700));
    const onDisk = await savedWorkspace(current.id);
    assert.equal(onDisk.name, 'Renamed While Editing');
    assert.equal(onDisk.cues.find((c) => c.id === cue.id)?.name, 'Edited just now', 'and saved');
});

test('PUT with new cues on the open project sends them to the clients', async () => {
    const current = (await send('GET', '/api/workspaces/current')).workspace;
    const ws = await connectWs(server.baseUrl());
    try {
        const cuesUpdated = waitForMessage(ws, (m) => m.type === 'cues-updated'
            && m.payload.cues.length === 1 && m.payload.cues[0].name === 'Only cue left');
        cuesUpdated.catch(() => {}); // awaited below, unless an assertion fails first
        const put = await send('PUT', `/api/workspaces/${current.id}`, { cues: [{ id: 'only-cue', name: 'Only cue left' }] });
        assert.equal(put.success, true);
        await cuesUpdated;
    } finally {
        ws.close();
    }
    assert.deepEqual((await send('GET', '/api/cues')).cues.map((c) => c.name), ['Only cue left']);
});

test('deleting the open workspace is rejected and its cues stay saved (WO-098)', async () => {
    const { workspace } = await send('POST', '/api/workspaces', { name: 'Keep this project' });
    const { cue } = await send('POST', '/api/cues', { name: 'Keep this cue' });
    const response = await fetch(`${server.baseUrl()}/api/workspaces/${workspace.id}`, { method: 'DELETE' });
    assert.equal(response.status, 400);
    assert.match((await response.json()).error, /open project cannot be deleted/);
    assert.equal((await send('GET', '/api/workspaces/current')).workspace.id, workspace.id);
    await send('POST', '/api/workspaces', { name: 'Another project' });
    const reopened = await send('POST', `/api/workspaces/${workspace.id}/load`);
    assert.equal(reopened.workspace.cues[0].id, cue.id);
});

test('reading the open workspace by ID includes a pending edit (WO-100)', async () => {
    const { workspace } = await send('POST', '/api/workspaces', { name: 'Live workspace' });
    const { cue } = await send('POST', '/api/cues', { name: 'Pending edit' });
    const result = await send('GET', `/api/workspaces/${workspace.id}`);
    assert.deepEqual(result.workspace.cues.map((c) => c.id), [cue.id]);
});

test('saving explicitly consumes the pending save and keeps the supplied metadata (WO-100)', async () => {
    const { workspace } = await send('POST', '/api/workspaces', { name: 'Before save' });
    const { cue } = await send('POST', '/api/cues', { name: 'Pending save' });
    const metadata = { name: 'Saved show', description: 'Final mix' };
    const saved = await send('POST', '/api/workspaces/save', metadata);
    assert.equal(saved.workspace.cues[0].id, cue.id);
    assert.equal(saved.workspace.description, metadata.description);
    assert.equal(saved.workspace.name, metadata.name);
    await new Promise((resolve) => setTimeout(resolve, 700));
    const onDisk = await savedWorkspace(workspace.id);
    assert.deepEqual(onDisk, saved.workspace, 'no second write');
});
