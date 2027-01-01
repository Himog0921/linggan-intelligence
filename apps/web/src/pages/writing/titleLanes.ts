import type { Scores } from './evidence/useVectorQuery';
import { rankTitles, type TitleNote, type titleContext } from './titleExamples';
import { rankStructures, structureTerms } from './titleStructures';

type Context = ReturnType<typeof titleContext>;
type Example = TitleNote & {
  lane:'topic'|'structure'|'adjacent';
  matchKind:'linked'|'specific'|'adjacent';
  reason?:string;
  pattern?:string;
  template?:string;
  hint?:string;
};

// The title endpoint supports 16 independent terms. Reserve the original
// subject lookups and use spare capacity for expressions in the same request.
export function titleLookup(context:Context) {
  return [...new Set([...context.searches,...structureTerms(context.query)])].slice(0,16);
}

const canonical = (text:string) => text.normalize('NFKC').toLowerCase().replace(/[^\p{L}\p{N}]/gu,'');
const expressionOnly = (note:TitleNote) =>
  note.titleUse === 'expression_only' || note.workSummary?.allowedUse === 'expression_only';

export function rankTitleLanes(notes:TitleNote[], related:Set<string>, context:Context, scores?:Scores):Example[] {
  if (!notes.length || !context.query.trim()) return [];
  const ranked = rankTitles(notes,related,context.words,scores,context.motifs,context.adjacent,notes.length);
  const topics = ranked.filter(n=>n.sameTopic && !expressionOnly(n));
  const used = new Set(topics.map(n=>canonical(n.title)));
  const structures = rankStructures(notes.filter(n=>!used.has(canonical(n.title))),context.query);
  const patterns = new Set<string>();
  const separate = structures.filter(n=>{
    const key = canonical(n.title);
    if (used.has(key) || patterns.has(n.pattern)) return false;
    used.add(key);
    patterns.add(n.pattern);
    return true;
  });

  // Keep the first four visible slots comparable. More connected works can
  // extend this to six, as in the existing studio. Never pad an empty group.
  const limit = Math.min(6,4 + topics.filter(n=>related.has(n.ref)).length);
  const topicSlots = Math.max(limit - Math.min(2,separate.length),2);
  const selected = topics.slice(0,topicSlots);
  const result:Example[] = selected.map(n=>({...n,lane:'topic'}));
  for (const n of separate.slice(0,limit-result.length)) {
    result.push({...n,lane:'structure',matchKind:'adjacent'});
  }
  if (scores && result.length < limit) {
    const similar = ranked.find(n=>!n.sameTopic && !expressionOnly(n) &&
      n.matchKind === 'adjacent' && (scores.get(n.ref) ?? 0) >= .66 &&
      !used.has(canonical(n.title)) && context.adjacent.action?.hint.test(n.title));
    if (similar) result.push({...similar,lane:'adjacent'});
  }
  return result;
}
