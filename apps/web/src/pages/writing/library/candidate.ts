import type { Note } from '../../insights/api';
import { borrowPreview } from '../../insights/model';
import { supportsQuote, type ReaderMaterial } from '../../insights/materialsApi';
import type { Candidate } from '../RelatedMaterials';
import type { Material } from '../api';

export function fromQuote(item: ReaderMaterial, quote: ReaderMaterial['quotes'][number]): Candidate {
  const reference = item.counter || quote.citation?.role === 'counter';
  const matches = item.uses.filter(use => supportsQuote(use, quote.ref));
  const use = matches.find(value => value.editorialUse);
  const material: Material = {
    id: quote.ref,
    usage: reference ? 'reference_only' : 'candidate',
    source: { kind: 'reader_quote', material_ref: item.ref, revision_ref: item.revision, evidence_ref: quote.ref },
  };
  return {
    material,
    source: {
      material_id: quote.ref, state: 'available', profile_ref: item.profile, title: item.workTitle,
      text: quote.text, context: quote.context, expression_only: reference,
      editorial_use: use?.editorialUse,
      limits: use ? use.limits : matches.find(value => value.limits)?.limits,
    },
  };
}

export function fromWork(note: Note, domain: string): Candidate | null {
  const summary = note.workSummary;
  if (summary && summary.allowedUse !== 'content' && summary.allowedUse !== 'expression_only'
      && !(note.own && summary.allowedUse === 'review_only')) return null;
  const preview = borrowPreview(summary);
  const reference = note.own || note.domain !== domain || note.titleUse === 'expression_only' || summary?.allowedUse === 'expression_only';
  return {
    material: { id: note.ref, usage: reference ? 'reference_only' : 'candidate',
      source: { kind: 'work', profile_ref: note.ref, evaluation_ref: note.evaluation } },
    source: { material_id: note.ref, state: 'available', profile_ref: note.ref, title: note.title, text: null, context: null,
      editorial_use: preview?.shortAction, expression_only: reference },
    pin: preview ? { revision_ref: preview.revision, fragment_key: preview.fragment } : undefined,
  };
}
