import { matches, type LibraryItem } from './model';

export function compactTitle(value: string) {
  const first = Array.from(value.trim().split(/\r?\n/u, 1)[0] || '');
  const line = first.slice(0, 28).join('');
  return first.length > 28 ? line + '…' : line;
}

const canonical = (text: string) => text.replace(/\s+/gu, '');

// Imported ledgers may repeat the full post in the title. Keep the body as
// the authoritative text and use the first line only as the source label.
export function publicationLines(title: string | null, body: string | null) {
  const raw = title?.trim() || '';
  const content = body?.trim() ? body : '';
  const same = canonical(raw) === canonical(content);
  const titleAsBody = !content && (raw.length > 64 || /[\r\n]/u.test(raw));
  const lines = (titleAsBody ? raw : content).split(/\r?\n/u);
  const heading = titleAsBody || same || !raw ? lines.find(line => line.trim()) : raw;
  const label = compactTitle(heading || '') || '未命名作品';
  const seen = new Set<string>();
  const parts = [same || titleAsBody ? '' : raw, ...lines].flatMap((line, index) => {
    const text = line.trim();
    if (!text) return [];
    const pieces = sentenceBlocks(text);
    return pieces.flatMap((piece, part) => {
      const key = canonical(piece);
      if (!key || seen.has(key)) return [];
      seen.add(key);
      // Do not silently retarget an existing saved whole-line pointer to
      // just its first sentence when a long line gets split.
      const position = pieces.length === 1 ? String(index) : index + '.' + part;
      return [{ position, text: piece, heading: index === 0 }];
    });
  });
  return { label, parts };
}

function sentenceBlocks(text: string) {
  if (text.length <= 140) return [text];
  const groups: string[] = [];
  let block = '';
  for (const sentence of text.match(/[^。！？!?；]+[。！？!?；]*[”」』]?|[。！？!?；]+/gu) ?? []) {
    if (block && block.length + sentence.length > 140) {
      groups.push(block);
      block = '';
    }
    block += sentence;
    while (block.length > 160) {
      const prefix = Array.from(block).slice(0, 140).join('');
      const boundary = Math.max(prefix.lastIndexOf('，'), prefix.lastIndexOf('、'), prefix.lastIndexOf(' '));
      const split = boundary >= 70 ? boundary + 1 : prefix.length;
      groups.push(block.slice(0, split));
      block = block.slice(split);
    }
  }
  if (block) groups.push(block);
  return groups;
}

// Matching an account or short title alone must not echo every passage in
// that work. Prefer actual textual hits, or one representative row per work.
export function searchItems(rows: LibraryItem[], query: string) {
  const results = rows.filter(item => matches(item, query));
  const words = query.toLowerCase().trim().split(/\s+/u);
  const source = (item: LibraryItem) => item.id.split(':')[1]!;
  const direct = (item: LibraryItem) => words.some(word => item.text.toLowerCase().includes(word));
  const represented = new Set(results.filter(item => item.historyKind === 'published' && direct(item)).map(source));
  return results.filter(item => {
    if (item.historyKind !== 'published' || direct(item)) return true;
    if (represented.has(source(item))) return false;
    represented.add(source(item));
    return true;
  });
}

export function previewText(value: string, search: string) {
  const text = value.trim().replace(/\n(?:[ \t]*\n)+/gu, '\n');
  if (text.length <= 86 && text.split('\n').length <= 3) return text;
  const lower = text.toLowerCase();
  const match = search.toLowerCase().trim().split(/\s+/u).find(word => word && lower.includes(word));
  const before = match ? Array.from(text.slice(0, lower.indexOf(match))).length : 0;
  const chars = Array.from(text);
  const start = Math.max(0, Math.min(before - 28, chars.length - 86));
  const excerpt = chars.slice(start, start + 86).join('').replace(/[\r\n]+/gu, ' ');
  return (start ? '…' : '') + excerpt + (start + 86 < chars.length ? '…' : '');
}
