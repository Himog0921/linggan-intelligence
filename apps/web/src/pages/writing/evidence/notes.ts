import type { Note } from './model';

export const noteKey = (owner: string, plan: string) => 'lgi.writing.evidence.v1:' + owner + ':' + plan;

export function readNotes(key: string) {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(key) ?? '[]');
    if (Array.isArray(value)) return value.filter((n): n is Note => n && Number.isInteger(n.no) &&
      (n.paragraphId === null || typeof n.paragraphId === 'string') && typeof n.sourceId === 'string');
  } catch {
    // Storage can be unavailable in a private window. Keep this session usable.
  }
  return [];
}
