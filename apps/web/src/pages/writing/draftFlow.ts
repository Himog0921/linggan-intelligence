import { pickKey, type Paragraph, type Plan } from './api';
import type { LibraryItem } from './library/model';
import { readableParagraphs } from './presentation';

export type Cursor = { id: string; start: number; end: number; endId?: string; direction?: HTMLTextAreaElement['selectionDirection'] };

export function splitLines(paragraph: Paragraph, start: number, end: number, value: string) {
  // Paragraph spacing is rendered by the editor. A blank separator in pasted
  // text shouldn't become an extra numbered paragraph. Keep Enter intact.
  const lines = value.split(/\r?\n(?:[ \t\u3000]*\r?\n)*/u);
  const parts = lines.map((line, index) => ({ ...paragraph, id: index ? crypto.randomUUID() : paragraph.id,
    text: (index ? '' : paragraph.text.slice(0, start)) + line + (index === lines.length - 1 ? paragraph.text.slice(end) : '') }));
  const last = parts[parts.length - 1]!;
  return { parts, id: last.id, offset: last.text.length - paragraph.text.slice(end).length };
}

// A sourced extract owns its own paragraph. A handoff of self-authored text must
// preserve both sides of the cursor without carrying the quotation with them.
export function insertExtract(plan: Plan, cursor: Cursor | undefined, item: LibraryItem) {
  if (item.referenceOnly) return null;
  const doc = plan.document;
  const available = readableParagraphs(plan);
  const target = cursor && available.find(p => p.id === cursor.id);
  const start = target && cursor ? cursor.start : 0;
  const end = target && cursor ? cursor.end : 0;
  const index = target ? doc.paragraphs.indexOf(target) : doc.paragraphs.length;
  if (cursor?.endId && cursor.endId !== cursor.id) {
    const last = doc.paragraphs.findIndex(row => row.id === cursor.endId);
    if (!target || last <= index || doc.paragraphs.slice(index, last + 1).some(row => row.material_id)) return null;
    const paragraphs = doc.paragraphs.slice();
    const rest = paragraphs[last]!.text.slice(end);
    paragraphs.splice(index, last - index + 1, { ...target, text: target.text.slice(0, start) + rest });
    return insertExtract({ ...plan, document: { ...doc, paragraphs } }, {id:target.id,start,end:start},item);
  }
  const candidate = item.candidate;
  const original: Paragraph = target ?? { id: crypto.randomUUID(), text: '' };
  const paragraphs = [...doc.paragraphs];
  if (!candidate) {
    if (item.kind !== 'personal') return null;
    const { parts, id, offset } = splitLines(original, start, end, item.text);
    paragraphs.splice(index, target ? 1 : 0, ...parts);
    if (paragraphs.length > 256 || parts.some(p => p.text.length > 20000)) return null;
    return { plan: { ...plan, document: { ...doc, paragraphs } }, id, offset };
  }
  const { material, source, pin } = candidate;
  if (material.usage === 'reference_only' || !source || source.expression_only || source.state !== 'available') return null;
  const duplicate = doc.materials.find(m => pickKey(m.source, plan.expression_pins?.find(p => p.material_id === m.id), m.slot) ===
    pickKey(material.source, pin, material.slot));
  if (duplicate && !plan.sources.some(s => s.material_id === duplicate.id && s.state === 'available' && !s.expression_only)) return null;
  if (!duplicate && doc.materials.length >= 64) return null;
  const link = duplicate?.id ?? crypto.randomUUID();
  const quote = { id: crypto.randomUUID(), text: item.text, material_id: link };
  const before = original.text.slice(0, start);
  const after = original.text.slice(end);
  paragraphs.splice(index, target ? 1 : 0,
    ...(before ? [{ ...original, text: before }] : []), quote,
    ...(after ? [{ ...original, id: before ? crypto.randomUUID() : original.id, text: after }] : []));
  if (paragraphs.length > 256 || item.text.length > 20000) return null;
  const next: Plan = { ...plan, document: { ...doc, paragraphs,
    materials: duplicate ? doc.materials.map(m => m.id === link ? { ...m, usage: 'adopted' } : m)
      : [...doc.materials, { ...material, id: link, note: null, usage: 'adopted' }],
  }, sources: duplicate ? plan.sources : [...plan.sources, { ...source, material_id: link }],
    expression_pins: !duplicate && pin ? [...(plan.expression_pins ?? []), { ...pin, material_id: link }] : plan.expression_pins };
  return { plan: next, id: quote.id, offset: quote.text.length };
}

// The computed "font" shorthand can be empty with LIDS font variants.
// Both the drop caret and inline picker must use the same individual metrics.
export function mirrorType(style: CSSStyleDeclaration) {
  return { fontFamily: style.fontFamily, fontWeight: style.fontWeight, fontSize: style.fontSize,
    fontStyle: style.fontStyle, lineHeight: style.lineHeight, letterSpacing: style.letterSpacing,
    wordSpacing: style.wordSpacing, textIndent: style.textIndent, fontVariantNumeric: style.fontVariantNumeric };
}

// Textarea drop offsets are not exposed in a standard DragEvent. Use an identically
// wrapped text node only for hit testing, and let the browser resolve glyph widths.
export function dropOffset(field: HTMLTextAreaElement, x: number, y: number) {
  const doc = field.ownerDocument;
  const mirror = doc.createElement('div');
  const box = field.getBoundingClientRect();
  const style = getComputedStyle(field);
  Object.assign(mirror.style, { position: 'fixed', inset: 'auto', zIndex: '2147483647',
    left: box.left + 'px', top: box.top + 'px', width: box.width + 'px', height: box.height + 'px',
    boxSizing: 'border-box', ...mirrorType(style),
    padding: style.padding, whiteSpace: 'pre-wrap', overflowWrap: 'break-word', opacity: '0', overflow: 'hidden' });
  mirror.textContent = field.value;
  doc.body.append(mirror);
  mirror.scrollTop = field.scrollTop;
  const position = doc.caretPositionFromPoint?.(x, y);
  const range = position ? null : doc.caretRangeFromPoint?.(x, y);
  const offset = position && position.offsetNode === mirror.firstChild ? position.offset :
    range && range.startContainer === mirror.firstChild ? range.startOffset : field.selectionStart;
  mirror.remove();
  return offset;
}

export function tidyParagraphs(paragraphs: Paragraph[]) {
  return paragraphs.flatMap(p => {
    if (p.material_id || !p.text.trim()) return [p];
    const parts = p.text.trim().split(/\n+/).flatMap(s => {
      if (s.length <= 90) return [s];
      const lines: string[] = [];
      for (const sentence of s.match(/[^。！？]*[。！？]+|[^。！？]+$/gu) ?? [s]) {
        if (lines.length && lines.at(-1)!.length + sentence.length <= 72) lines[lines.length-1] += sentence;
        else lines.push(sentence);
      }
      return lines;
    });
    return parts.map((text, i) => i ? {id: crypto.randomUUID(), text} : {...p, text});
  });
}
