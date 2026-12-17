import { mount } from 'svelte';
import './app.css';
import App from './App.svelte';
import { keepControlsTabbable } from './lib/tabbable';

// End-to-end tests run in a plain browser, so route Tauri `invoke` calls to the
// dev-only HTTP bridge (src-tauri/examples/e2e_bridge.rs). Never set in builds.
const bridge = import.meta.env.VITE_E2E_BRIDGE as string | undefined;
if (bridge) {
  const { mockIPC } = await import('@tauri-apps/api/mocks');
  mockIPC(async (cmd, args) => {
    // Native file dialogs: tests set the path the "user" picks.
    if (cmd === 'plugin:dialog|open' || cmd === 'plugin:dialog|save') {
      return (window as unknown as { __E2E_DIALOG__?: string | null }).__E2E_DIALOG__ ?? null;
    }
    const res = await fetch(`${bridge}/invoke/${cmd}`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(args ?? {}),
    });
    const body: unknown = await res.json();
    if (!res.ok) throw body;
    return body;
  });
}

keepControlsTabbable();
const app = mount(App, { target: document.getElementById('app')! });

export default app;
