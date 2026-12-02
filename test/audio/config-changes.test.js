/**
 * Loopback suite: changing the engine's audio settings (sample rate, buffer
 * size) from the app while it runs. Every change reopens the stream; what
 * was decoded or measured for the old stream must not leak into the new one.
 *
 * Changing the rate sets the loopback device's rate too, under the recorder
 * (opened at 48 kHz); each test puts the device back at 48 kHz before it
 * records anything.
 */

const assert = require('node:assert/strict');
const { loopbackSuite } = require('./lib/loopback');
const { DEFAULT_AMPLITUDE: A, slotFrequency } = require('./lib/signals');

const RATE = 48000;
const audio = loopbackSuite({ sampleRate: RATE });
const { test, near } = audio;

test('a cue decoded before a sample-rate change plays in tune after it (WO-061)', async (t) => {
    let cue;
    try {
        // Decoded (by toneCue's warm-up play) while the engine runs at 44.1 kHz...
        await audio.setConfig({ audioSampleRate: 44100 });
        cue = await audio.toneCue({ band: 0, durationSec: 2 });
    } finally {
        // ...and played at 48 kHz.
        await audio.setConfig({ audioSampleRate: RATE });
    }
    await audio.sleep(300); // the device settling at its old rate again
    const take = await audio.record(t, async (mark) => {
        mark('trigger');
        await audio.trigger(cue);
        await audio.waitForIdle(cue, 5000);
    });
    const start = take.a.onset(0, { after: take.at('trigger') });
    near(take.a.offset(0, { after: start + 0.2 }) - start, 2, 0.08, 'played length');
    near(take.a.frequencyAt(0, start + 1.15), slotFrequency(0, 11), 4, 'pitch');
    for (const slot of [4, 12, 18]) {
        assert.equal(take.a.slotAt(0, start + slot * 0.1 + 0.05), slot, `segment ${slot} on time`);
    }
    near(take.a.level(0, start + 0.3, start + 1.7), A, 0.01, 'level');
});

/** The buffer size the latest "cpal stream open" log line gives. */
function loggedBufferSize() {
    const { stdout, stderr } = audio.serverOutput();
    const lines = `${stdout}\n${stderr}`.split('\n').filter((l) => /cpal stream open/.test(l));
    const match = lines.at(-1)?.match(/buffer (\d+)/);
    return match ? Number(match[1]) : null;
}

test('the stream-open log gives the buffer size the stream opened with, not the one asked for (WO-065)', async () => {
    // No device runs a million-frame buffer: the size is clamped into the device's
    // range, or the stream falls back to the device's own size.
    const asked = 1 << 20;
    try {
        await audio.setConfig({ audioBufferSize: asked });
        const opened = loggedBufferSize();
        assert.ok(Number.isInteger(opened) && opened > 0, `a buffer size in the log (got ${opened})`);
        assert.notEqual(opened, asked, 'the log gives the size the stream opened with');
        assert.ok(opened <= 16384, `a size a device runs (got ${opened})`);
    } finally {
        await audio.setConfig({ audioBufferSize: 512 });
    }
    const back = loggedBufferSize();
    assert.ok(Number.isInteger(back) && back > 0, `a buffer size in the log after (got ${back})`);
});
