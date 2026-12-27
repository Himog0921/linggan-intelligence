import { decode, list, obj, optNum, optObj, optStr, str, type Json } from '../../../shared/decode';
import type { StudyPage } from './studyApi';

export interface StudyWork {
  workRef: string; displayTitle: string | null; displayTitleSource: string | null; observationRole: string | null; eligibleCommentCount: number | null;
}
export interface WorkCatalog { items: StudyWork[]; totalWorkCount: number | null; page: StudyPage; indexCoverage: { indexedCount: number | null; pendingCount: number | null } | null }
export function parseWorkCatalog(row: Json): WorkCatalog {
  return decode(row, r => { const page = obj(r, 'page'), coverage = optObj(r, 'indexCoverage'); return { items: list(r, 'items', w => ({ workRef: str(w, 'workRef'), displayTitle: optStr(w, 'displayTitle'), displayTitleSource: optStr(w, 'displayTitleSource'), observationRole: optStr(w, 'observationRole'), eligibleCommentCount: optNum(w, 'eligibleCommentCount') })), totalWorkCount: optNum(r, 'totalWorkCount'), page: { nextCursor: optStr(page, 'nextCursor') }, indexCoverage: coverage ? { indexedCount: optNum(coverage, 'indexedCount'), pendingCount: optNum(coverage, 'pendingCount') } : null }; });
}
