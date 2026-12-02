# Legacy

Files from the Electron app that nothing in the Rust app or its build uses
any more, kept rather than deleted. The Electron app itself is on the
`electron` branch.

- `electron/entitlements.mac.plist` - macOS signing entitlements for the Electron build (was `build/`)
- `dev/test-connection.html` - a WebSocket test page (was `dev/`)
- `icons/icon.png`, `icons/icon_tray.png` - the old root icons; the app uses `assets/icons/`, the tray `rust/tray/icons/`
