import { open, save } from '@tauri-apps/plugin-dialog';
import { api } from './api';
import { toast } from './state.svelte';
import { errorMessage, type BundleScope } from './types';

// Native file and folder pickers. Each returns null when the user cancels.

export async function pickFile(name: string, extensions: string[]): Promise<string | null> {
  const picked = await open({ multiple: false, directory: false, filters: [{ name, extensions }] });
  return typeof picked === 'string' ? picked : null;
}

export async function pickFolder(): Promise<string | null> {
  const picked = await open({ multiple: false, directory: true });
  return typeof picked === 'string' ? picked : null;
}

export async function pickSaveFile(defaultPath: string, name: string, extensions: string[]): Promise<string | null> {
  return (await save({ defaultPath, filters: [{ name, extensions }] })) ?? null;
}

/** Safe file name part: letters, digits and hyphens. */
export function slug(s: string): string {
  return s.replace(/[^A-Za-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'export';
}

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 / 1024).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(1)} GB`;
}


/** Asks where to save, then writes a .cadenze bundle for a series or customer. */
export async function exportBundleTo(scope: BundleScope, suggestedName: string) {
  try {
    const path = await pickSaveFile(`${slug(suggestedName)}.cadenze`, 'Cadenze bundle', ['cadenze']);
    if (!path) return;
    const out = await api.exportBundle(scope, path);
    toast.success(`Exported ${out.rows} records and ${out.files} PDF${out.files === 1 ? '' : 's'} to ${out.path}`);
  } catch (e) {
    toast.error(errorMessage(e));
  }
}
