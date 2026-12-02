// Supervisor tests launch the server built by npm run build directly. Tauri's
// installer resources (including the bundled ffmpeg) aren't used by these tests.
const { spawnSync } = require('node:child_process');

const config = JSON.parse(process.env.TAURI_CONFIG || '{}');
config.bundle = { ...config.bundle, externalBin: [], resources: [] };
const result = spawnSync('cargo', ['test', '--release', '--manifest-path', 'rust/tray/Cargo.toml'], {
    stdio: 'inherit',
    env: { ...process.env, TAURI_CONFIG: JSON.stringify(config) },
});
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
