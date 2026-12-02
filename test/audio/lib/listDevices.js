// Prints the RtAudio device list as JSON. Run as its own process (see
// loopback.js) so discovery is synchronous and leaves no RtAudio object
// behind in the test process.
let RtAudio;
try {
    ({ RtAudio } = require('@hamitzor/rtaudio.js'));
} catch (error) {
    const install = process.platform === 'linux'
        ? 'Install libpulse-dev and cmake, then run npm ci --include=optional.'
        : 'Run npm ci --include=optional with the native build tools installed.';
    process.stdout.write(JSON.stringify({ error: `RtAudio recorder unavailable. ${install} (${error.message})` }));
    process.exit(0);
}

const rt = new RtAudio();
const devices = rt.getDevices().map((d) => ({
    id: d.id,
    name: d.name,
    inputChannels: d.inputChannels,
    outputChannels: d.outputChannels,
    sampleRates: d.sampleRates,
    preferredSampleRate: d.preferredSampleRate,
}));
process.stdout.write(JSON.stringify(devices));
process.exit(0);
