import { rankEvidence } from '../evidence/model';
import type { Scores } from '../evidence/useVectorQuery';
import { sceneTerms, type LibraryItem } from './model';
import { sharedMotifs } from './motifs';
import type { Stage } from './rail';

export type Recall = { item: LibraryItem; reason: string };

// A dedicated search may show the whole collection. A passive reminder needs a reason.
export function recallMatches(items: LibraryItem[], query: string, manuscript: string, stage: Stage, scores?: Scores): Recall[] {
  if (!query.trim()) return [];
  const memories = items.filter(item => item.saved && !item.referenceOnly && item.text.trim() && !manuscript.includes(item.text));
  if (!memories.length) return [];
  const motifs = sharedMotifs(query);
  const terms = sceneTerms(query);
  return rankEvidence(memories,'积累',query,'',scores).flatMap(item => {
    const body = [item.text,item.context].join(' ');
    const term = terms.find(t=>body.includes(t)) ?? motifs.find(m=>m.test(body))?.exec(query)?.[0];
    const fit = item.context?.includes(stage) || (stage==='结尾' && item.label==='句式' && /[？?]/.test(item.text)) ||
      (stage==='标题' && item.label==='句式') || (stage==='正文' && item.label==='结构');
    const score = scores?.get(item.id);
    const reason = fit ? stage+'写法' : term || (score !== undefined && score >= .48 ? '语义相关' : '');
    return reason ? [{item,reason}] : [];
  });
}
