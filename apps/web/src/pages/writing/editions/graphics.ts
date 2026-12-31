import type { Paragraph, Plan } from '../api';
import { angles, key, readLocal, type Edition } from './editions';

// Keep the same authored-text boundary as the official handoff.
export const printable = (plan: Plan) => plan.document.paragraphs.filter(p => !p.material_id);

export type Page = {
  title?: string;
  body?: string;
  origin?: { id: string; part: number };
  segments?: { id: string; line: number }[];
};
export type Deck = { heading: string; subtitle: string; theme: number; tags: string; pages: Page[] };
export type Art = { account?: string; title: string; body: string; theme: number; index: number; total: number };
export const empty: Deck = { heading: '', subtitle: '', theme: 0, tags: '', pages: [] };

export function readDeck(plan: Plan) {
  return readLocal(key(plan, 'graphics'), empty);
}

// Keep paragraph references rather than snapshots of restricted text.
function chunks(paragraph: Paragraph) {
  const characters = Array.from(new Intl.Segmenter('zh', { granularity: 'grapheme' }).segment(paragraph.text.trim()), x => x.segment);
  const result: string[] = [];
  for (let start = 0; start < characters.length; start += 90) result.push(characters.slice(start, start + 90).join(''));
  return result;
}

export function splitPages(paragraphs: Paragraph[]): Page[] {
  return paragraphs.flatMap(p => chunks(p).map((_, part) => ({ origin: { id: p.id, part } })));
}

export function initDeck(plan: Plan, kind: Edition['kind'], original: Plan) {
  if (kind === 'original') return;
  const deck = kind === 'copy' ? readDeck(original) : {
    ...empty, theme: angles[kind].theme,
    pages: kind === 'list' ? splitPages(plan.document.paragraphs.slice(1, 4)) : [],
  };
  localStorage.setItem(key(plan, 'graphics'), JSON.stringify(deck));
}

export function artwork(plan: Plan, deck: Deck, account?: string): (Art | null)[] {
  const paragraphs = new Map(printable(plan).map(row => [row.id, row]));
  const byParagraph = new Map<string, string[]>();
  const base = { account, theme: deck.theme, total: 1 + deck.pages.length };
  const pages = deck.pages.map(({ origin, segments, title, body }, i) => {
    let text = '';
    if (segments) {
      const parts = segments.map(({ id, line }) => paragraphs.get(id)?.text.split(/\n+/)[line]?.trim());
      if (!parts.length || parts.some(part => !part)) return null;
      text = parts.join('\n');
      const lead = text.split(/[。！？\n]/)[0]!.trim();
      const short = lead.length > 0 && lead.length <= 16;
      const rest = short && text.length > lead.length + 2 ? text.slice(lead.length + 1).replace(/^[。！？\s]+/, '').trim() : '';
      return { ...base, index: i + 1, title: title ?? (short ? lead : '观察 · ' + String(i + 1).padStart(2, '0')),
        body: body ?? (rest || text) };
    }
    if (origin) {
      const paragraph = paragraphs.get(origin.id);
      if (!paragraph) return null;
      if (!byParagraph.has(origin.id)) byParagraph.set(origin.id, chunks(paragraph));
      text = byParagraph.get(origin.id)![origin.part] ?? '';
      if (!text) return null;
    }
    const opening = text.match(/^(.{1,16}?[。！？\n])\s*(.+)$/su);
    return { ...base, index: i + 1, title: title ?? opening?.[1]?.trim() ?? '观察 · ' + String(i + 1).padStart(2, '0'),
      body: body ?? opening?.[2] ?? text };
  });
  return [{ ...base, index: 0, title: deck.heading.trim() || plan.title, body: deck.subtitle }, ...pages];
}

// A V13 cover starts empty until the operator types a headline or splits
// their draft. Older, already delivered records still need the title fallback.
export function studioArtwork(plan: Plan, deck: Deck, account?: string) {
  const pages = artwork(plan, deck, account);
  pages[0] = { ...pages[0]!, title:deck.heading.trim() };
  return pages;
}

export function topicsText(tags: string) {
  return [...new Set(tags.split(/[\s#，,]+/).filter(Boolean))].map(word => '#' + word).join(' ');
}

export function copyText(plan: Plan, tags: string) {
  const topics = topicsText(tags);
  return [plan.title, ...printable(plan).map(p => p.text), topics].filter(text => text.trim()).join('\n\n');
}

export function storeDeck(plan: Plan, deck: Deck) {
  try {
    localStorage.setItem(key(plan, 'graphics'), JSON.stringify(deck));
    return true;
  } catch { return false; }
}

export const count = (s: string) => Array.from(s.replace(/\s/g, '')).length;

// V13 groups authored lines by reading length. Keep every source id, so a
// removed or reclassified paragraph cannot remain visible in an old card.
export function splitDeck(plan: Plan, previous: Deck): Deck {
  const pages: Page[] = [];
  let length = 0;
  for (const paragraph of printable(plan)) {
    paragraph.text.split(/\n+/).forEach((text, line) => {
      const n = count(text);
      if (!n) return;
      if (!pages.length || length + n > 86) {
        pages.push({ segments: [] });
        length = 0;
      }
      pages.at(-1)!.segments!.push({ id: paragraph.id, line });
      length += n;
    });
  }
  const title = Array.from(plan.title.trim());
  if (title.length > 9) title.splice(Math.ceil(title.length / 2), 0, '\n');
  return { ...previous, heading: previous.heading.trim() || title.join(''), pages: pages.slice(0, 6) };
}

export function prepareSplit(plan: Plan) {
  const previous = readDeck(plan);
  if (previous.pages.length) return { deck: previous, replacing: true, localFailed: false };
  const deck = splitDeck(plan, previous);
  return { deck, replacing: false, localFailed: !storeDeck(plan, deck) };
}
