/**
 * After a restart the server reopens the project that was open - even one
 * that was only opened, not edited (it used to open whichever project file
 * was changed most recently) - and copes with project files it can't use.
 * Starts and stops its own servers.
 */

const { test, after } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const {
    spawnServer, getFreePort, waitForHealth, waitForExit,
} = require('./helpers/harness');

const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'accompaniment-restart-'));
after(() => fs.rmSync(dataDir, { recursive: true, force: true }));

async function withServer(fn, dir = dataDir) {
    const port = await getFreePort();
    const child = spawnServer({ PORT: String(port), HOST: '127.0.0.1', ACCOMPANIMENT_DATA_DIR: dir });
    const exited = waitForExit(child);
    const base = `http://127.0.0.1:${port}`;
    try {
        await waitForHealth(base, 15000);
        return await fn(base, child);
    } finally {
        child.kill('SIGTERM');
        const result = await Promise.race([exited, new Promise((r) => setTimeout(() => r('timeout'), 12000))]);
        if (result === 'timeout') {
            child.kill('SIGKILL');
            await exited;
        }
    }
}

const json = async (base, method, url, body) => (await fetch(`${base}${url}`, {
    method,
    headers: body ? { 'Content-Type': 'application/json' } : {},
    body: body ? JSON.stringify(body) : undefined,
})).json();

test('the project that was open is reopened after a restart', async () => {
    const ids = await withServer(async (base) => {
        const older = (await json(base, 'POST', '/api/projects', { name: 'Older Show' })).project;
        const newer = (await json(base, 'POST', '/api/projects', { name: 'Newer Show' })).project;
        await json(base, 'PUT', '/api/projects/current', { name: 'Newer Show (edited)' });
        // Open the older one without changing it: it is now the least
        // recently modified project, but the one that should come back.
        await json(base, 'POST', `/api/projects/${older.id}/open`);
        return { older: older.id, newer: newer.id };
    });

    const reopened = await withServer(async (base) => (await json(base, 'GET', '/api/projects/current')).project);
    assert.equal(reopened.id, ids.older);
    assert.equal(reopened.name, 'Older Show');
});

test('if the last opened project was deleted, the most recently changed one opens', async () => {
    const newest = await withServer(async (base) => {
        const doomed = (await json(base, 'POST', '/api/projects', { name: 'Doomed' })).project;
        const keeper = (await json(base, 'POST', '/api/projects', { name: 'Keeper' })).project;
        await json(base, 'POST', `/api/projects/${doomed.id}/open`);
        await json(base, 'POST', `/api/projects/${keeper.id}/open`);
        await json(base, 'PUT', '/api/projects/current', { name: 'Keeper (latest)' });
        await json(base, 'DELETE', `/api/projects/${doomed.id}`);
        // Last opened is Keeper anyway; point config at the deleted one.
        const configPath = path.join(dataDir, 'config', 'appConfig.json');
        const config = JSON.parse(fs.readFileSync(configPath, 'utf-8'));
        return { keeper: keeper.id, doomed: doomed.id, configPath, config };
    });
    fs.writeFileSync(newest.configPath, JSON.stringify({ ...newest.config, lastOpenedProjectId: newest.doomed }));

    const reopened = await withServer(async (base) => (await json(base, 'GET', '/api/projects/current')).project);
    assert.equal(reopened.id, newest.keeper);
});

// --- project files the server can't use ---------------------------------------

/** A fresh data directory with these project files (name -> content) and app config. */
function makeDataDir(projects, config) {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'accompaniment-restart-'));
    after(() => fs.rmSync(dir, { recursive: true, force: true }));
    const workspaces = path.join(dir, 'cues', 'workspaces');
    fs.mkdirSync(workspaces, { recursive: true });
    for (const [name, content] of Object.entries(projects)) {
        fs.writeFileSync(path.join(workspaces, name), typeof content === 'string' ? content : JSON.stringify(content, null, 2));
    }
    if (config) {
        fs.mkdirSync(path.join(dir, 'config'), { recursive: true });
        fs.writeFileSync(path.join(dir, 'config', 'appConfig.json'), JSON.stringify(config, null, 2));
    }
    return dir;
}

const project = (id, name, cues = []) => ({
    id, name, description: '', cues, layout: { gridColumns: 4, gridRows: 4, cuePositions: {} },
    createdAt: '2026-01-01T00:00:00.000Z', updatedAt: '2026-01-01T00:00:00.000Z',
});

/** Every file under `dir`, as paths relative to it. */
const filesUnder = (dir) => fs.readdirSync(dir, { recursive: true })
    .filter((f) => fs.statSync(path.join(dir, f)).isFile());

test('a project file that is not valid JSON is moved aside once, not copied on every listing', async () => {
    const garbage = '{ "id": "this is not json';
    const dir = makeDataDir({ 'broken.json': garbage });
    await withServer(async (base) => {
        for (let i = 0; i < 3; i++) {
            const list = await json(base, 'GET', '/api/workspaces');
            assert.equal(list.success, true);
            assert.ok(list.workspaces.length >= 1, 'a project to work in is still listed');
            await json(base, 'GET', '/api/projects');
            await new Promise((r) => setTimeout(r, 5));
        }
    }, dir);
    const workspaces = path.join(dir, 'cues', 'workspaces');
    const backups = path.join(dir, 'cues', 'backups');
    assert.ok(!fs.existsSync(path.join(workspaces, 'broken.json')), 'the corrupted file is no longer among the projects');
    const copies = filesUnder(backups).filter((f) => f.includes('broken.json'));
    assert.equal(copies.length, 1, `one copy of the corrupted file is kept, got ${JSON.stringify(copies)}`);
    assert.equal(fs.readFileSync(path.join(backups, copies[0]), 'utf-8'), garbage, 'the copy is the file as it was');
});

test('if the last opened project can\'t be loaded, start-up opens a new project and keeps edits', async () => {
    const brokenId = '0b0b0b0b-0b0b-4b0b-8b0b-0b0b0b0b0b0b';
    const brokenFile = `${brokenId}.json`;
    const broken = project(brokenId, 'Broken', [null]);
    const dir = makeDataDir({ [brokenFile]: broken }, { lastOpenedProjectId: brokenId });
    const brokenText = fs.readFileSync(path.join(dir, 'cues', 'workspaces', brokenFile), 'utf-8');

    const opened = await withServer(async (base, child) => {
        const current = await json(base, 'GET', '/api/projects/current');
        assert.equal(current.success, true, 'a project is open');
        assert.notEqual(current.project.id, brokenId);
        const cue = await json(base, 'POST', '/api/cues', { name: 'Kept after restart' });
        assert.equal(cue.success, true);
        assert.match(child.getOutput().stderr, new RegExp(brokenId), 'the failure is logged');
        return current.project.id;
    }, dir);

    await withServer(async (base) => {
        assert.equal((await json(base, 'GET', '/api/projects/current')).project.id, opened);
        const cues = (await json(base, 'GET', '/api/cues')).cues;
        assert.deepEqual(cues.map((c) => c.name), ['Kept after restart']);
    }, dir);
    assert.equal(fs.readFileSync(path.join(dir, 'cues', 'workspaces', brokenFile), 'utf-8'), brokenText, 'the broken project file is left as it was');
});

test('if the last opened project can\'t be loaded, start-up opens another existing project', async () => {
    const goodId = '1c1c1c1c-1c1c-4c1c-8c1c-1c1c1c1c1c1c';
    const dir = makeDataDir({
        'not-a-uuid.json': project('not-a-uuid', 'Bad Id'),
        [`${goodId}.json`]: project(goodId, 'Good', [{ id: 'c1', name: 'Good cue', type: 'single_file' }]),
    }, { lastOpenedProjectId: 'not-a-uuid' });
    await withServer(async (base) => {
        const current = await json(base, 'GET', '/api/projects/current');
        assert.equal(current.success, true, 'a project is open');
        assert.equal(current.project.id, goodId);
        assert.equal((await json(base, 'GET', '/api/projects')).projects.length, 2, 'no new project was needed');
    }, dir);
});
