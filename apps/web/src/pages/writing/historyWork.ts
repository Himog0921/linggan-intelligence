import { accounts, readWork } from '../workbench/workbenchApi';
import { readDraft, readWorkspace, type Draft } from '../workbench/memberWorkbenchApi';
import { newDocument, type Revision, type WorkDocument } from '../workbench/workbenchModel';

export interface HistoryScope { workId: string; domain: string; role: string; memberRef: string }
export type HistoricalWork = {
  document: WorkDocument;
  revision?: Revision;
  revisionId: string;
  editable: boolean;
  own: boolean;
  restricted: boolean;
  reset: boolean;
  publications?: Draft['publications'];
};

export async function loadWork({workId, domain, role}: HistoryScope, signal: AbortSignal): Promise<HistoricalWork> {
  if (role === 'admin') {
    const work = await readWork(workId, signal);
    if (work.domainRef !== domain) throw new Error('稿件不属于当前领域。');
    const reset = !!work.experienceResetRequired;
    const restricted = reset || work.sourceStatuses.some(item => item.state === 'restricted') ||
      work.revision.document.excerpts.some(e => e.selectedText == null);
    return {revision:work.revision, document:work.revision.document, revisionId:work.revision.id, editable:!restricted, own:true, restricted, reset};
  }
  const work = await readDraft(workId, signal);
  if (work.domainRef !== domain) throw new Error('稿件不属于当前领域。');
  const own = work.ownership === 'mine';
  const restricted = work.sourceWithdrawn || work.restricted;
  return {document:{ ...newDocument(), ...work.document }, revisionId:work.revisionId,
    editable:own && work.editable && !restricted, own, restricted, reset:false, publications:work.publications};
}

export async function loadAccounts({domain, role}: HistoryScope, signal: AbortSignal) {
  return role === 'admin'
    ? (await accounts(domain, signal)).filter(a => a.platform === 'xhs').map(a=>({...a, canPublish:true}))
    : (await readWorkspace(domain, true, signal)).accounts;
}

// Free prose can span paragraphs. Source-backed paragraphs retain their own ID
// even when the user adds a line break inside them.
export function anchoredParagraphs(work: WorkDocument) {
  const ids = new Set(work.experienceGaps);
  for (const row of [...work.experienceSlots,...work.paragraphSteps]) ids.add(row.paragraphId);
  for (const {target} of [...work.derivedSources, ...work.uses]) if (target.kind === 'paragraph') ids.add(target.paragraphId);
  if (work.bridge?.afterParagraph) ids.add(work.bridge.afterParagraph);
  return ids;
}
