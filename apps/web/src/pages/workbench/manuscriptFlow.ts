import type { WorkDocument } from './workbenchModel';

/** A split keeps the editorial step and source restrictions on both halves. */
export function splitParagraph(draft: WorkDocument, id: string, start: number, end: number, newId: string): WorkDocument {
  const step = draft.paragraphSteps.find(row => row.paragraphId === id)?.step;
  return {
    ...draft,
    derivedSources: [...draft.derivedSources, ...draft.derivedSources
      .filter(source => source.target.kind === 'paragraph' && source.target.paragraphId === id)
      .map(source => ({ ...source, target: { kind: 'paragraph' as const, paragraphId: newId } }))],
    paragraphs: draft.paragraphs.flatMap(p => p.id === id
      ? [{ ...p, text: p.text.slice(0, start) }, { id: newId, text: p.text.slice(end) }] : [p]),
    paragraphSteps: step ? [...draft.paragraphSteps, { paragraphId: newId, step }] : draft.paragraphSteps,
  };
}

/** Native Backspace can only join free prose, never detach a source or a template step. */
export function canJoin(draft: WorkDocument, left: string, right: string) {
  const pair = (id: string) => id === left || id === right;
  return !draft.experienceGaps.some(pair) &&
    !draft.experienceSlots.some(slot => pair(slot.paragraphId)) &&
    !draft.derivedSources.some(source => source.target.kind === 'paragraph' && pair(source.target.paragraphId)) &&
    !draft.uses.some(use => use.target.kind === 'paragraph' && pair(use.target.paragraphId)) &&
    !draft.paragraphSteps.some(step => step.paragraphId === right);
}
