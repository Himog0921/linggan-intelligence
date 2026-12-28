import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { ActionButton } from '../../../shared/ActionButton';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import { studyTime } from './format';
import { commentIdentity, type StudyNavigation } from './studyApi';
import { c } from './styles';
import { readAutomation, readAutomationSelection, why } from './understandingApi';

const submissionLabels = {
  pending: '等待提交',
  waiting_l1: '等待作品底稿',
  admission_blocked: '提交条件未满足',
  skipped: '已跳过',
  submitted: '已提交',
};

function submissionSummary(counts: Record<string, unknown>) {
  return Object.entries(submissionLabels).flatMap(([key, label]) => {
    const count = counts[key];
    return typeof count === 'number' && count > 0 ? [`${label} ${count} 条`] : [];
  }).join(' · ');
}
export function AutomationHistory({ domain, nav }: { domain: string; nav: StudyNavigation }) {
  const [before, setBefore] = useState<string | null>(null);
  const [opened, setOpened] = useState<string | null>(null);
  const history = useQuery({
    queryKey: ['comment-understanding', domain, 'automation', before],
    queryFn: ({ signal }) => readAutomation(domain, before, signal), retry: false, gcTime: 0,
  });
  if (history.isPending) return <p role="status">正在读取既往自动研究清单…</p>;
  if (history.isError) return <p role="status">既往自动研究清单读取失败。<ActionButton onClick={() => void history.refetch()}>重试读取清单</ActionButton></p>;
  const { selections, nextBefore } = history.data;
  if (!selections.length && !before) return null;
  return <section aria-label="既往自动研究清单">
    <h3>既往自动研究清单</h3>
    {selections.length ? <ul>{selections.map(item => {
      const submission = submissionSummary(item.submissionCounts);
      const reasons = [...new Set(item.submissionReasons.flatMap(value => value.split(',')).map(why))];
      return <li key={item.selectionRef}>
        <span>{studyTime(item.generatedAt)} · {item.targetCount} 条评论</span>
        {submission ? <span>{submission}</span> : null}
        {reasons.length ? <span>{reasons.join('、')}</span> : null}
        {item.batchRefs.map(batch => <button type="button" key={batch} className={c('text-action')} onClick={() => nav.records(batch)}>
          打开批次 {batch.slice(0, 8)}
        </button>)}
        {item.targetCount > 0 ? <ActionButton aria-expanded={opened === item.selectionRef} onClick={() => setOpened(opened === item.selectionRef ? null : item.selectionRef)}>
          {opened === item.selectionRef ? '收起清单' : '查看清单'}
        </ActionButton> : null}
        {opened === item.selectionRef ? <HistorySelection domain={domain} selection={item.selectionRef} nav={nav}/> : null}
      </li>;
    })}</ul> : <p>暂无更早的自动研究清单。</p>}
    {before || nextBefore ? <div className={c('records-detail-actions')}>
      {before ? <ActionButton className={c('small')} onClick={() => setBefore(null)}>最新清单</ActionButton> : null}
      {nextBefore ? <ActionButton className={c('small')} onClick={() => setBefore(nextBefore)}>更早清单</ActionButton> : null}
    </div> : null}
  </section>;
}

function HistorySelection({ domain, selection, nav }: { domain: string; selection: string; nav: StudyNavigation }) {
  const query = useQuery({
    queryKey: ['comment-understanding', domain, 'automation-selection', selection],
    queryFn: ({ signal }) => readAutomationSelection(domain, selection, signal), retry: false, gcTime: 0,
  });
  if (query.isPending) return <p role="status">正在读取清单…</p>;
  if (query.isError) return <p role="status">清单读取失败。<ActionButton onClick={() => void query.refetch()}>重试读取</ActionButton></p>;
  if (!query.data.length) return <p>清单内暂无可读取的评论。</p>;
  return <ul>{query.data.map(({ commentKey }) => <li key={commentIdentity(commentKey)}>
    <button type="button" className={c('text-action')} onClick={() => nav.comment(commentKey)}>
      查看评论 {commentKey.commentExternalId} <IntelligenceIcon name="forward" size={16}/>
    </button>
  </li>)}</ul>;
}
