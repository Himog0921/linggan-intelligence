import type { WorkDocument } from '../workbenchModel';
import type { DraftLine } from './inspectDraft';

/** Only text visible in the current draft. Excludes notes, candidates and source materials. */
export function draftLines(draft: WorkDocument): DraftLine[] {
  const lines: DraftLine[] = [{ id: 'title', kind: 'title', text: draft.title }];
  const cover = draft.pages.find(page => page.kind === 'cover');
  if (cover) {
    lines.push({ id: 'cover-title', kind: 'cover', text: cover.title });
    const details = [cover.subtitle, ...cover.blocks.map(block => block.text)].join('\n');
    if (details.trim()) lines.push({ id: 'cover-details', kind: 'cover', text: details });
  }
  for (const paragraph of draft.paragraphs) {
    // Leave missing experiences blank to preserve their visible paragraph numbers.
    const text = draft.experienceGaps.includes(paragraph.id) ? '' : paragraph.text;
    lines.push({ id: 'body:' + paragraph.id, kind: 'body', text });
  }
  for (const page of draft.pages) {
    if (page.kind !== 'cover') {
      const text = [page.title, page.subtitle, ...page.blocks.map(block => block.text)].join('\n');
      lines.push({ id: 'page:' + page.id, kind: 'page', text });
    }
  }
  return lines;
}
