import type { Scores } from '../evidence/useVectorQuery';
import { useLayoutEffect, useRef, useState } from 'react';
import { matchesPurpose, rankEvidence } from '../evidence/model';
import type { Material } from '../api';
import type { LibraryItem } from './model';

export type RailTab = 'feed' | 'reader' | 'held' | 'personal' | 'history' | 'search';
export const stages = ['标题', '开头', '正文', '结尾'] as const;
export type Stage = typeof stages[number];
// V13 reads the selection start, not merely the index of the active paragraph.
export function writingStage(text: string, offset: number, context: string): Stage {
  const before = text.slice(0,offset);
  if (!before.includes('\n') && before.length < 112) return '开头';
  if (before.trim().length >= 60 && !text.slice(offset).trim() &&
      /你家|你们|你会|评论|一起|最后|总之|欢迎|留言|聊聊|[？?]\s*$/.test(context)) return '结尾';
  return '正文';
}

export const lenses = ['随文', '依据', '亲历', '追问', '做法', '研究', '反例', '边界', '数字'] as const;
export type Lens = typeof lenses[number];
type Target = { text: string; profile?: string; stage: Stage };
export type RailContext = {
  contextStage?: Stage;
  contextText?: string;
  onCommand?: () => void;
  onResearch?: () => void;
  onMethods?: () => void;
  onCanvas?: () => void;
  onDropHeld?: (material: Material) => void;
  adopted?: ReadonlySet<string>;
};

export function useRail(initial: RailTab = 'reader') {
  const [tab, setTab] = useState<RailTab>(initial);
  const [lens, choose] = useState<Lens>('随文');
  const [stage, select] = useState<Stage | ''>('');
  const [lock, pin] = useState<Target>();
  const [omitted, omit] = useState<string[]>([]);
  const [recent, toggleRecent] = useState(false);
  const primaryRef = useRef<string | undefined>(undefined);
  const offset = useRef(0);
  function rememberOffset(scroll: number) { offset.current = scroll; }
  const [search, setSearch] = useState('');
  const [group, setGroup] = useState('全部');
  const [linked, showTopic] = useState(true);
  const [limit, setLimit] = useState(12);
  function skip(id: string) { omit(old => [...new Set([...old, id])]); }
  function reset() { setSearch(''); setGroup('全部'); setLimit(12); rememberOffset(0); }
  function navigate(next: RailTab) {
    setTab(next);
    reset();
  }
  function follow(item: LibraryItem, phase: Stage) {
    pin({ text: item.text, profile: item.reader?.profile, stage: phase });
    choose('随文');
    navigate('reader');
  }
  return { tab, primaryRef, navigate, lens, choose, stage, select, lock, pin, omitted, skip, follow, recent, toggleRecent, offset, rememberOffset,
    search, setSearch, group, setGroup, linked, showTopic, limit, setLimit, reset, restore: () => omit([]) };
}
export type Rail = ReturnType<typeof useRail>;

// The shortcut must follow the row actually shown, including filters and the current page.
export function usePrimarySuggestion({primaryRef}:Rail, item?: LibraryItem) {
  const id = item?.referenceOnly ? undefined : item?.id;
  useLayoutEffect(()=>{
    if (!id) return;
    primaryRef.current = id;
    return ()=>{primaryRef.current=undefined;};
  },[primaryRef,id]);
}

export function study(item: LibraryItem) {
  return [item.reader?.scene, item.reader?.statement].filter((s,i,a) => s && s !== item.text && a.indexOf(s) === i).join(' · ');
}
export function role(item: LibraryItem) {
  if (!item.reader) return item.label;
  for (const lens of ['追问','边界','反例','做法','现场'] as const) {
    if (matchesPurpose(item.text, lens)) return lens === '现场' ? '亲历' : lens;
  }
  return '原话';
}

export function rankComments(items: LibraryItem[], text: string, stage: Stage, lens: Lens, rail: Rail, direct: LibraryItem[], scores?: Scores) {
  const visible = items.filter(item => item.kind === 'reader' && !rail.omitted.includes(item.id)
    && (!rail.lock?.profile || item.reader?.profile !== rail.lock.profile)
    && (!rail.recent || (item.date && Date.parse(item.date) >= Date.now() - 30 * 86400000)));
  const rows = visible.filter(item => {
    switch (lens) {
      case '随文': return true;
      case '依据': return direct.includes(item);
      case '亲历': return matchesPurpose(item.text, '现场');
      case '研究': return !!study(item);
      default: return matchesPurpose(item.text, lens);
    }
  });
  const ranked = rankEvidence(rows, stage === '开头' ? '现场' : stage === '结尾' ? '追问' : stage === '正文' ? '下一段' : '相似', text, '', scores);
  const similar = rankEvidence(rows, '相似', text, '', scores);
  const chosen = rail.lock?.profile ? similar : [...ranked, ...similar, ...rows];
  return [...new Set(chosen)] as LibraryItem[];
}
