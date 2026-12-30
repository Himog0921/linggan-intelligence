import type { Paragraph, Plan } from '../api';
import { angles, key, readLocal, type Edition } from './editions';

// Keep the same authored-text boundary as the official handoff.
export const printable = (plan: Plan) => plan.document.paragraphs.filter(p => !p.material_id);

export type Page = {
  title?: string;
  body?: string;
  origin?: { id: string; part: number };
};
export type Deck = { heading: string; subtitle: string; theme: number; tags: string; pages: Page[] };
export type Art = { title: string; body: string; theme: number; index: number; total: number };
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

export function artwork(plan: Plan, deck: Deck): (Art | null)[] {
  const paragraphs = new Map(printable(plan).map(row => [row.id, row]));
  const byParagraph = new Map<string, string[]>();
  const base = { theme: deck.theme, total: 1 + deck.pages.length };
  const pages = deck.pages.map(({ origin, title, body }, i) => {
    let text = '';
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

export function copyText(plan: Plan, tags: string) {
  const topics = tags.trim().split(/\s+/).filter(Boolean).map(word => word.startsWith('#') ? word : '#' + word).join(' ');
  return [plan.title, ...printable(plan).map(p => p.text), topics].filter(text => text.trim()).join('\n\n');
}

export function storeDeck(plan: Plan, deck: Deck) {
  try {
    localStorage.setItem(key(plan, 'graphics'), JSON.stringify(deck));
    return true;
  } catch { return false; }
}

export function prepareSplit(plan: Plan) {
  const previous = readDeck(plan);
  if (previous.pages.length) return { deck: previous, replacing: true, localFailed: false };
  const deck = { ...previous, pages: splitPages(printable(plan)) };
  return { deck, replacing: false, localFailed: !storeDeck(plan, deck) };
}
