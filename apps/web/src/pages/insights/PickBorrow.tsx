import type { Slot } from '../writing/api';
import type { WorkSummary } from './api';
import { PickWritingSource } from './WritingEntry';
import { borrowPreview } from './model';

const suggestedSlots: Record<string, Slot> = {
  title: 'title', cover: 'visual', cover_title: 'visual', opening: 'opening',
  structure: 'body', construction: 'body', ending: 'ending',
};

export type BorrowPin = { revision: string; fragment: string; kind: string | null; slots?: readonly string[] };

const writingSlots: ReadonlySet<string> = new Set(['title', 'visual', 'opening', 'body', 'contrast', 'ending', 'reference']);
function preferredSlot(pin: BorrowPin): Slot | null {
  const slot = pin.slots?.find(candidate => writingSlots.has(candidate));
  if (slot) return slot as Slot;
  return pin.kind && Object.hasOwn(suggestedSlots, pin.kind) ? suggestedSlots[pin.kind] ?? null : null;
}

export function PickBorrow({ summary, title, domain, pin }: {
  summary?: WorkSummary | null; title: string; domain: string; pin?: BorrowPin;
}) {
  const choice = pin ?? borrowPreview(summary);
  if (!choice || !summary?.profile || !summary.evaluationRef || summary.identity !== 'external' ||
    (summary.allowedUse !== 'content' && summary.allowedUse !== 'expression_only')) return null;
  return <PickWritingSource item={{
    source: { kind: 'work', profile_ref: summary.profile, evaluation_ref: summary.evaluationRef },
    pin: { revision_ref: choice.revision, fragment_key: choice.fragment },
    label: title, domain, expressionOnly: summary.allowedUse === 'expression_only', slot: preferredSlot(choice),
  }} label="放入写案" selectedLabel="已加入待用" referenceLabel="只借表达"/>;
}
