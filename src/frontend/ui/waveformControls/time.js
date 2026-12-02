// src/frontend/ui/waveformControls/time.js
// How the waveform editor writes times: its readouts, the trim point fields
// and the playlist item durations all use this one function.

/**
 * Formats seconds as m:ss.mmm (75.5 -> "1:15.500").
 *
 * Rounds to whole milliseconds first and splits that into minutes and
 * seconds: rounding only the seconds part turned 59.9996 s into "0:60.000"
 * instead of "1:00.000" (WO-078). A time that isn't a positive number (not
 * loaded yet, or a remaining time a hair below zero) reads "0:00.000".
 */
function formatWaveformTime(seconds) {
    const totalMs = Number.isFinite(seconds) && seconds > 0 ? Math.round(seconds * 1000) : 0;
    const minutes = Math.floor(totalMs / 60000);
    const wholeSeconds = Math.floor(totalMs / 1000) % 60;
    const ms = totalMs % 1000;
    return `${minutes}:${String(wholeSeconds).padStart(2, '0')}.${String(ms).padStart(3, '0')}`;
}

export { formatWaveformTime };
