import { useState, useSyncExternalStore } from 'react';
import type { LibraryItem } from './model';

type Entry = { id: string; text: string; date: string };
type Collection = { notes: Entry[]; refs: string[] };
const change = 'writing-collection-changed';
const keyOf = (member: string, domain: string) => 'writing-collection:v1:' + JSON.stringify([member, domain]);

function snapshot(key: string) {
  try { return localStorage.getItem(key); } catch { return null; }
}

function parse(raw: string | null): Collection {
  if (raw) {
    try {
      const data: Collection = JSON.parse(raw);
      if (data.notes.every(n => typeof n.id === 'string' && typeof n.text === 'string' && typeof n.date === 'string')
        && data.refs.every(id => typeof id === 'string')) return data;
    } catch { /* Ignore unreadable local data. */ }
  }
  return { notes: [], refs: [] };
}

function subscribe(refresh: () => void) {
  window.addEventListener('storage', refresh);
  window.addEventListener(change, refresh);
  return () => {
    window.removeEventListener('storage', refresh);
    window.removeEventListener(change, refresh);
  };
}

// Only notes authored by the member persist as text. All external extracts
// are versioned pointers which must resolve again under the current session.
function update(key: string, edit: (data: Collection) => void) {
  try {
    const data = parse(snapshot(key));
    edit(data);
    localStorage.setItem(key, JSON.stringify(data));
    window.dispatchEvent(new Event(change));
    return true;
  } catch { return false; }
}

export function addWritingNote(memberRef: string, domain: string, text: string) {
  if (!memberRef || !domain || !text.trim()) return false;
  return update(keyOf(memberRef, domain), data => {
    data.notes.unshift({ id: 'note:' + crypto.randomUUID(), text: text.trim(), date: new Date().toISOString() });
  });
}

export function usePocket(owner: string | undefined, domain: string) {
  const [guest] = useState(() => crypto.randomUUID());
  const member = owner || guest;
  const key = keyOf(member, domain);
  const [failed, setFailed] = useState(false);
  const raw = useSyncExternalStore(subscribe, () => snapshot(key));
  const { notes, refs } = parse(raw);
  const manual = notes.map<LibraryItem>(note => ({
    ...note, kind: 'personal', label: '手记', title: '我的手记', manual: true, saved: true,
  }));
  return {
    manual, refs, failed,
    remember(text: string) {
      const success = addWritingNote(member, domain, text);
      setFailed(!success);
      return success;
    },
    toggle(id: string) {
      setFailed(!update(key, data => {
        if (id.startsWith('note:')) data.notes = data.notes.filter(n => n.id !== id);
        else if (data.refs.includes(id)) data.refs = data.refs.filter(ref => ref !== id);
        else data.refs.unshift(id);
      }));
    },
  };
}
