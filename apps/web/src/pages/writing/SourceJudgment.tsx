import { ActionButton } from '../../shared/ActionButton';
import { WorkBasis, WorkMark } from '../insights/WorkSemantics';
import { useWorkSummaries } from '../insights/useWorkSummaries';

export function SourceJudgment({ plan, domain, id, profile, evaluation }: {
  plan: string; domain: string; id: string; profile: string; evaluation: string;
}) {
  const query = useWorkSummaries(domain, [{ key: id, source_kind: 'plan_material', plan_ref: plan, subject_ref: id }]);
  if (query.isError) return <ActionButton size="compact" onClick={() => void query.refetch()}>重试读取作品判定</ActionButton>;
  if (query.isPending) return <p role="status">核对作品判定…</p>;
  const current = query.data?.get(id);
  if (!current || current.profile !== profile || current.myState?.pinnedEvaluation !== evaluation) return <p>当时版本不可用</p>;
  const same = current.evaluationRef === evaluation;
  const historical = same ? current : current.pinned;
  return <>
    {historical?.evaluationRef === evaluation && historical.profile === profile
      ? <details><summary>{same ? '当时与当前判定' : '当时的判断'} · <WorkMark summary={historical}/></summary>
        <WorkBasis summary={historical}/></details> : <p>当时版本不可用</p>}
    {!same && <details><summary>当前判定 · <WorkMark summary={current}/></summary><WorkBasis summary={current}/></details>}
  </>;
}
