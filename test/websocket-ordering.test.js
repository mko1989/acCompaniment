/**
 * The order of WebSocket messages: one connection's messages are handled in
 * the order they were sent (WO-063), and a client that connects while the
 * cues are changing starts from its initial state and never has it
 * overwritten by an older one (WO-064).
 *
 * Both are races, so each test makes the race as likely as it can: a burst of
 * hundreds of messages, sent without waiting, that all want the core lock at
 * once. Before the fixes they failed on every run on the development Mac.
 */

const { test } = require('node:test');
const assert = require('node:assert/strict');

const { useServer, waitForMessage, waitForReceived, wsInvoke, wsSend } = require('./helpers/harness');
const { api, sleep } = require('./helpers/api');

const server = useServer();
const t = api(server);

/** `seq-0042` -> 42; the names the bursts below give a cue. */
const seqOf = (name) => (typeof name === 'string' && name.startsWith('seq-') ? Number(name.slice(4)) : null);
const seqName = (i) => `seq-${String(i).padStart(4, '0')}`;

/** Counts the replies of one type on a socket. */
function countReplies(ws, type) {
    const counter = { n: 0 };
    ws.on('message', (data) => {
        try {
            if (JSON.parse(data.toString()).type === type) counter.n++;
        } catch {
            // not JSON
        }
    });
    return counter;
}

/**
 * The cue name a client believes in after each message it received, in order:
 * from the initial/broadcast `cues-updated` lists and the `cue_update` broadcasts.
 */
function namesSeen(received, cueId) {
    const seen = [];
    for (const m of received) {
        if (m.type === 'cues-updated') {
            const cue = (m.payload?.cues || []).find((c) => c.id === cueId);
            if (cue) seen.push(cue.name);
        } else if (m.type === 'cue_update' && m.payload?.cueId === cueId && m.payload.updates?.name !== undefined) {
            seen.push(m.payload.updates.name);
        }
    }
    return seen;
}

function assertNeverGoesBack(seqs, who) {
    for (let i = 1; i < seqs.length; i++) {
        assert.ok(
            seqs[i] >= seqs[i - 1],
            `${who}: the cue went back from ${seqName(seqs[i - 1])} to ${seqName(seqs[i])} (message ${i} of ${seqs.length})`
        );
    }
}

test('a burst of update_cue from one client is applied in the order it was sent', async () => {
    const cueId = await t.createCue();
    const ws = await t.ws();
    const replies = countReplies(ws, 'cue_updated');
    const N = 300;
    for (let i = 0; i < N; i++) {
        wsSend(ws, 'update_cue', { cueId, updates: { name: seqName(i) } });
    }
    await t.waitFor(async () => replies.n === N, 30000);

    // The last one sent is the one that sticks.
    assert.equal((await t.getCue(cueId)).name, seqName(N - 1));
    // And the sender saw every change in the order it made them.
    const seqs = namesSeen(ws.received, cueId).map(seqOf).filter((s) => s !== null);
    assertNeverGoesBack(seqs, 'sender');
    ws.close();
});

test('an invoke sent after an event sees that event\'s effect', async () => {
    const cueId = await t.createCue();
    const ws = await t.ws();
    const out = [];
    for (let i = 0; i < 50; i++) {
        wsSend(ws, 'update_cue', { cueId, updates: { name: seqName(i) } });
        out.push(wsInvoke(ws, 'get-cues', undefined, 30000).then((r) => ({ i, r })));
    }
    for (const { i, r } of await Promise.all(out)) {
        const cue = r.payload.find((c) => c.id === cueId);
        assert.equal(cue.name, seqName(i), `get-cues sent after update ${i} read ${cue.name}`);
    }
    ws.close();
});

test('a client connecting during a burst of changes gets its initial state first, and never an older one after it', async () => {
    const cueId = await t.createCue();
    const sender = await t.ws();
    const replies = countReplies(sender, 'cue_updated');
    // Changes keep coming for about a second (a batch every few ms) while
    // clients connect one after another, so each connects mid-burst.
    const N = 1500;
    const BATCH = 15;
    const joining = [];
    for (let i = 0; i < N; i += BATCH) {
        for (let j = i; j < Math.min(i + BATCH, N); j++) {
            wsSend(sender, 'update_cue', { cueId, updates: { name: seqName(j) } });
        }
        if ((i / BATCH) % 4 === 0) joining.push(t.ws());
        await sleep(5);
    }
    const clients = await Promise.all(joining);
    await t.waitFor(async () => replies.n === N, 30000);
    const last = seqName(N - 1);
    // Every client ends up on the last change, whether from its initial state or a broadcast.
    await Promise.all(clients.map((ws) => waitForReceived(
        ws,
        (m) => namesSeen([m], cueId).includes(last),
        30000
    )));

    clients.forEach((ws, k) => {
        const first = ws.received[0];
        assert.equal(first?.type, 'cues-updated', `client ${k}: the first message was ${first?.type}, not the initial cue list`);
        const seqs = namesSeen(ws.received, cueId).map(seqOf).map((s) => (s === null ? -1 : s));
        assertNeverGoesBack(seqs, `client ${k}`);
        ws.close();
    });
    sender.close();
});

test('a client that connects after the changes starts from the latest state', async () => {
    const cueId = await t.createCue();
    const sender = await t.ws();
    const done = waitForMessage(sender, (m) => m.type === 'cue_updated', 5000);
    wsSend(sender, 'update_cue', { cueId, updates: { name: 'settled' } });
    await done;
    const ws = await t.ws();
    const initial = await waitForReceived(ws, (m) => m.type === 'cues-updated');
    assert.equal(initial.payload.cues.find((c) => c.id === cueId).name, 'settled');
    ws.close();
    sender.close();
});
