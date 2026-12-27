import { createContext, useContext, type ReactNode } from 'react';
import { WorkMark } from '../../insights/WorkSemantics';
import { useWorkSummaries } from '../../insights/useWorkSummaries';
import { WorkActions } from '../../insights/WorkActions';
import { workTitle } from './evidencePresent';
import type { WorkItem } from './evidenceTypes';

const CorpusContext = createContext<ReturnType<typeof useWorkSummaries> | null>(null);

type CorpusScopeProps = { domain: string | null; items: WorkItem[]; selected: string | null; children: ReactNode };

export function CorpusScope({ hasSessionCredentials, ...props }: CorpusScopeProps & { hasSessionCredentials: boolean }) {
  if (!hasSessionCredentials) return props.children;
  return <MemberCorpusScope {...props}/>;
}

function MemberCorpusScope({ domain, items, selected, children }: CorpusScopeProps) {
  const ids = items.filter(item => item.platform === 'xhs').map(item => item.ref);
  if (selected && !items.some(item => item.ref === selected)) ids.push(selected);
  const results = useWorkSummaries(domain, ids.map(key => ({ key, source_kind: 'corpus', subject_ref: key })), ['corpus-evidence']);
  return <CorpusContext.Provider value={results}>{children}</CorpusContext.Provider>;
}

export function CorpusMark({ item }: { item: WorkItem }) {
  const results = useContext(CorpusContext);
  return results && item.platform === 'xhs' ? <WorkMark summary={results.data?.get(item.ref)}/> : null;
}

export function ExternalResearch({ item, children }: { item: WorkItem; children: ReactNode }) {
  const results = useContext(CorpusContext);
  const summary = results?.data?.get(item.ref);
  return summary?.identity === 'own' || summary?.allowedUse === 'review_only' ? null : children;
}

export function CorpusDecision({ domain, item }: { domain: string; item: WorkItem }) {
  const results = useContext(CorpusContext);
  if (!results || item.platform !== 'xhs') return null;
  const summary = results.data?.get(item.ref);
  if (!summary || !results.member) return results.isError
    ? <button type="button" disabled={results.isFetching} onClick={() => void results.refetch()}>重试读取判定</button>
    : <WorkMark summary={summary}/>;
  return <details key={item.ref}>
    <summary><WorkMark summary={summary}/> · {summary.identity === 'own' ? '查看复盘' : '判定与取材'}</summary>
    <WorkActions member={results.member} summary={summary} domain={domain} title={workTitle(item)}/>
  </details>;
}
