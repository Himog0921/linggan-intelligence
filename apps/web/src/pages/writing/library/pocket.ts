import { useState } from 'react';
import { useWritingAssets } from '../useWritingAssets';
import type { LibraryItem } from './model';

export function usePocket(owner: string | undefined, domain: string) {
  const assets = useWritingAssets(owner, domain);
  const [failed, setFailed] = useState(false);
  const manual = assets.items.flatMap<LibraryItem>(item => item.kind === 'note' ? [{
    id: item.key, ...item.value, kind: 'personal', label: '手记', title: '我的手记', manual: true, saved: true,
  }] : []);
  // Extracts refer to an exact revision. Never upload external text as a note.
  const refs = assets.items.flatMap(item => item.kind === 'extract' ? [item.key] : []);
  const loading = !!owner && !!domain && assets.isPending;
  const disabled = !owner || !domain || loading || assets.error || assets.busy;

  async function change(write: () => Promise<boolean>) {
    if (disabled) return false;
    setFailed(false);
    const ok = await write();
    setFailed(!ok);
    return ok;
  }

  return {
    manual, refs, failed, disabled, loading, error: assets.error, retry: assets.retry,
    importFailed: assets.importFailed,
    async remember(text: string) {
      if (!text.trim()) return false;
      return change(() => assets.put({
        kind: 'note', key: 'note:' + crypto.randomUUID(),
        value: { text: text.trim(), date: new Date().toISOString() },
      }));
    },
    toggle(id: string) {
      return change(() => {
        if (id.startsWith('note:')) return assets.remove('note', id);
        if (refs.includes(id)) return assets.remove('extract', id);
        return assets.put({ kind: 'extract', key: id, value: {} });
      });
    },
  };
}
