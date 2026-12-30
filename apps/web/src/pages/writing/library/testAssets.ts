import { vi } from 'vitest';
import { changeWritingAssets, getWritingAssets, type Asset } from '../assetsApi';

// Simulate the authenticated backend. Each call returns the account snapshot
// that the real client consumes, including entries from previous sessions.
export function fakeAccount() {
  const store = new Map<string, Asset[]>();
  vi.mocked(getWritingAssets).mockImplementation(async domain => store.get(domain) ?? []);
  vi.mocked(changeWritingAssets).mockImplementation(async (domain, action, items) => {
    const current = store.get(domain) ?? [];
    const rest = current.filter(row => !items.some(item => item.kind === row.kind && item.key === row.key));
    const writes = items.filter((item): item is Asset => 'value' in item);
    const next = action === 'remove' ? rest : [...writes, ...rest];
    store.set(domain, next);
    return next;
  });
  return store;
}
