import { useEffect, useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { ActionButton } from '../../../shared/ActionButton';
import { ApiError } from '../../../shared/api';
import { RequestIdentities } from '../../../shared/requestIdentity';
import { reason } from '../api';
import { OpsConfirmDialog, Status } from '../ui';
import { generate, getSnapshot, percent, submitRun, useLensStatus, type Drill, type Snapshot } from './api';
import { Coverage, Effects, Quality, Structure } from './LensSections';
import { PublicationList } from './LensDetails';
import { SpotList } from './SpotList';
import css from './Lens.module.css';

export function ContentLensPage({ domain, scopeLabel = domain === 'all' ? '全部业务' : '当前业务' }: { domain: string; scopeLabel?: string }) {
  const client = useQueryClient();
  const status = useLensStatus(true, true, domain);
  const active = status.data?.run?.inProgress;
  const snapshot = useQuery({queryKey:['ops','content-lens','snapshot',domain],retry:false,
    enabled:status.data?.enabled === true,
    queryFn:({signal}) => getSnapshot(domain,signal)});
  const latestSnapshotRef = status.data?.latestSnapshotRef;
  const lastStatus = useRef<{ domain: string; snapshotRef: string | null }>(null);
  useEffect(() => {
    if (latestSnapshotRef === undefined) return;
    const previous = lastStatus.current;
    lastStatus.current = { domain, snapshotRef: latestSnapshotRef };
    if (previous?.domain === domain && previous.snapshotRef !== latestSnapshotRef) {
      const queryKey = ['ops', 'content-lens', 'snapshot', domain];
      const cached = client.getQueryData<Snapshot | null>(queryKey)?.ref ?? null;
      if (cached !== latestSnapshotRef) {
        void client.cancelQueries({ queryKey, exact: true }).then(() => {
          if (lastStatus.current?.domain === domain && lastStatus.current.snapshotRef === latestSnapshotRef) {
            return client.invalidateQueries({ queryKey, exact: true });
          }
        });
      }
    }
  }, [client, domain, latestSnapshotRef]);
  const [ids] = useState(() => new RequestIdentities());
  const [confirm, setConfirm] = useState<'label' | 'snapshot' | null>(null);
  const [detail,setDetail] = useState<{ref:string; drill:Drill|'spot'; domain:string} | null>(null);
  const action = useMutation({
    mutationFn: async (name:'label'|'snapshot') => {
      if (name === 'snapshot') { await generate(domain); return '快照已生成'; }
      try {
        const ref = await submitRun(ids.keyFor('label','all'));
        ids.settle('label');
        return ref ? '标注任务已提交' : '当前没有待标标题';
      } catch (error) { if (error instanceof ApiError && error.answered) ids.settle('label'); throw error; }
    },
    onSuccess: async () => { await client.invalidateQueries({ queryKey:['ops','content-lens'] }); },
  });
  if (status.isError) return <Status error retry={() => void status.refetch()}>看板状态读取失败（{reason(status.error)}）。</Status>;
  if (!status.data) return <Status>正在读取看板状态…</Status>;
  if (!status.data.enabled) return <Status>内容回溯未启用。</Status>;
  const run = status.data.run;
  const phase = run?.audit ?? run?.primary;
  const current = snapshot.data;
  const open = (drill:Drill) => current && setDetail({domain,ref:current.ref,drill});
  return <div className={css.board}>
    <div className={css.top}><div className={css.controls}>
      <ActionButton disabled={active || action.isPending} onClick={() => setConfirm('label')}>标注所有业务的待标标题</ActionButton>
      <ActionButton variant="primary" disabled={active || action.isPending} onClick={() => setConfirm('snapshot')}>生成当前范围快照</ActionButton>
    </div></div>
    {confirm ? <OpsConfirmDialog title={confirm === 'label' ? '提交全业务标题标注？' : '生成当前范围快照？'}
      confirmLabel={confirm === 'label' ? '提交标注' : '生成快照'} onCancel={() => setConfirm(null)} onConfirm={() => {
        setConfirm(null);
        if (!active && !action.isPending) action.mutate(confirm);
      }}>
      {confirm === 'label'
        ? '范围是全部业务，确认后将为待标标题发起标注任务。提交后可在本页查看进度。'
        : `范围：${scopeLabel}。确认后会根据该范围已有的标注数据生成新的快照。`}
    </OpsConfirmDialog> : null}
    {action.isError && <p role="alert">操作未完成（{reason(action.error)}）。</p>}
    {action.isSuccess && <p role="status">{action.data}</p>}
    {active && run && phase ? <section className={css.section} aria-live="polite"><h2>{run.audit ? '独立复标进行中' : '标注进行中'}</h2>
      <progress aria-label="标注进度" max="1" value={run.progress} /> <strong>{percent(run.progress)}</strong>
      <p>已完成 {phase.succeeded} / {phase.total} 个分片</p></section> : null}
    {snapshot.isError && <Status error retry={() => void snapshot.refetch()}>快照读取失败（{reason(snapshot.error)}）。</Status>}
    {!active && snapshot.isPending && <Status>正在读取快照…</Status>}
    {snapshot.isSuccess && !current && !active && <Status>{run ? '当前范围暂无快照。完成标注与复标后可生成快照。' : '暂无标注数据。请先完成一次标题标注与复标，再生成快照。'}</Status>}
    {current ? <>
      <Quality snapshot={current} open={open} spot={() => setDetail({domain,ref:current.ref,drill:'spot'})}/>
      <Structure snapshot={current} open={open} /><Coverage snapshot={current} open={open} /><Effects snapshot={current} open={open} />
      <section className={css.section}><h2>假设与检验</h2><p>暂无已登记的假设。</p></section>
    </> : null}
    {detail?.domain === domain && (detail.drill === 'spot'
      ? <SpotList snapshotRef={detail.ref} domain={domain} ids={ids} close={() => setDetail(null)} />
      : <PublicationList snapshotRef={detail.ref} domain={domain} drill={detail.drill} close={() => setDetail(null)} />)}
  </div>;
}
