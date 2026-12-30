import type { Detail } from '../../insights/api';
import type { LibraryItem } from './model';

export const workImages = (note: Detail) => [...new Set(note.images.length ? note.images : note.cover ? [note.cover] : [])];

// Whole lines already use integer positions. For works only, a pair is either
// a non-empty UTF-16 range in the version's readable lines or a photo index
// followed by zero. Re-read the original before resolving either kind.
export function workClip(note: Detail, lines: LibraryItem[], position: string): LibraryItem | undefined {
  const [start, end] = position.split('.').map(Number);
  if (start === undefined || end === undefined || !lines.length) return;
  const id = ['work', note.ref, note.evaluation, position].join(':');
  if (end === 0) {
    const url = workImages(note)[start];
    if (url) return { ...lines[0]!, id, label: '对标图片', text: lines[0]!.title + ' · 第 ' + (start + 1) + ' 张',
      images: [url], referenceOnly: true };
    return;
  }
  const all = lines.map(row => row.text).join('\n');
  if (start >= 0 && end > start && end <= all.length && all.slice(start, end).trim()) {
    return { ...lines[0]!, id, label: '对标摘录', text: all.slice(start, end) };
  }
}

export function resolveClips(note: Detail, lines: LibraryItem[], refs: string[]) {
  const prefix = 'work:' + note.ref + ':' + note.evaluation + ':';
  return refs.flatMap(ref => ref.startsWith(prefix) && ref.includes('.') ? workClip(note, lines, ref.slice(prefix.length)) ?? [] : []);
}

export function selectedClip(note: Detail, lines: LibraryItem[], article: HTMLElement) {
  const selection = window.getSelection();
  if (!selection?.rangeCount || selection.isCollapsed) return;
  const range = selection.getRangeAt(0);
  const nodes = [...article.querySelectorAll('[data-work-line]')];
  function offset(node: Node, position: number) {
    const index = nodes.findIndex(el => el.contains(node));
    if (index < 0) return;
    const before = document.createRange();
    before.selectNodeContents(nodes[index]!);
    before.setEnd(node, position);
    return lines.slice(0, index).reduce((n, line) => n + line.text.length + 1, 0) + before.toString().length;
  }
  const start = offset(range.startContainer, range.startOffset);
  const end = offset(range.endContainer, range.endOffset);
  if (start !== undefined && end !== undefined) return workClip(note, lines, start + '.' + end);
}
