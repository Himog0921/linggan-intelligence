import type { Detail } from '../../insights/api';
import type { LibraryItem } from './model';
import { workClip, workImages } from './workClips';

type Page = { name: string; photo?: string; parts: LibraryItem[] };

// Keep the same UTF-16 positions as the authorized revision. Reflow only
// chooses break points. Neither article text nor images are persisted here.
export function readingPages(note: Detail, lines: LibraryItem[], comments: LibraryItem[]): Page[] {
  const images = workImages(note);
  const pages: Page[] = images.map((photo, i) => ({ photo, name: images.length > 1 ? '原图 ' + (i + 1) : '原封面', parts: [] }));
  if (images.length > 1) return pages;
  const title = lines[0]?.label === '对标标题' ? lines[0] : undefined;
  const body = lines.slice(title ? 1 : 0).map(line => line.text).join('\n').split('#')[0]!.trimEnd();
  if (body.trim().length >= 58) {
    const base = title ? title.text.length + 1 : 0;
    let start = 0;
    function append(end: number) {
      const row = workClip(note, lines, (base + start) + '.' + (base + end));
      if (row) pages.push({name:'正文重排', parts:[row]});
      start = end;
    }
    for (const part of body.matchAll(/[^。？！\n]{1,83}[。？！\n]?/gu)) {
      if (part.index! + part[0].length - start > 124) append(part.index!);
    }
    append(body.length);
  }
  if (comments.length) pages.push({name:'评论摘选', parts:comments.slice(0,3)});
  return pages;
}

export function readingLines(note: Detail, lines: LibraryItem[], immersive: boolean) {
  let offset = 0;
  return lines.flatMap(row => {
    const start = offset;
    offset += row.text.length + 1;
    if (row.label === '对标标题') return [{row,start}];
    const breaks = immersive ? /(?<=[。！？])\s+/gu : /(?<=[。！？…])\s*/gu;
    const parts = row.text.split(breaks);
    if (parts.length === 1) return [{row,start}];
    let index = 0;
    return parts.filter(Boolean).flatMap(text => {
      const pos = row.text.indexOf(text,index);
      index = pos + text.length;
      const item = workClip(note,lines,(start + pos) + '.' + (start + index));
      return item ? [{row:item, start:start+pos}] : [];
    });
  });
}
