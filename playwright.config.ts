import { defineConfig } from '@playwright/test';

// End-to-end flows. The frontend runs in WebKit (the engine behind Tauri on
// macOS) and talks to the real Rust domain code through the dev-only bridge
// in src-tauri/examples/e2e_bridge.rs, against a fresh database per run.
export default defineConfig({
  testDir: 'e2e',
  workers: 1,
  timeout: 60_000,
  reporter: [['list']],
  use: {
    baseURL: 'http://localhost:1425',
    browserName: 'webkit',
    viewport: { width: 1440, height: 900 },
    trace: 'retain-on-failure',
  },
  webServer: [
    {
      command: 'cargo run --quiet --manifest-path src-tauri/Cargo.toml --example e2e_bridge',
      port: 1430,
      timeout: 300_000,
      reuseExistingServer: false,
    },
    {
      command: 'npx vite --port 1425 --strictPort',
      port: 1425,
      env: { VITE_E2E_BRIDGE: 'http://127.0.0.1:1430' },
      reuseExistingServer: false,
    },
  ],
});
