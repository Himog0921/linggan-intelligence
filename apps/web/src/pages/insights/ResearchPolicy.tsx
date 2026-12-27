import { useId, useLayoutEffect, useRef, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { ActionButton } from '../../shared/ActionButton';
import { ActionFeedback } from '../../shared/ActionFeedback';
import { InlineNotice } from '../../shared/InlineNotice';
import { humanMoment } from '../../shared/formatting';
import { SelectField } from '../../shared/SelectField';
import { failure, revoked, status } from './api';
import { quantity } from './model';
import {
  purposeOptions, putResearchPolicy, readResearchPolicy, type PolicyEdit, type ResearchPolicyData, type ResearchPurpose,
} from './researchPolicyApi';
import s from './ResearchPolicy.module.css';

const options = [{ value: '', label: '选择研究用途' }, ...purposeOptions] as const;
type Draft = { purpose: ResearchPurpose | ''; read: boolean | null; reason: string };
type Preview = { current: ResearchPolicyData; edit: PolicyEdit };
const purposeLabel = (value: ResearchPurpose | null) => purposeOptions.find(option => option.value === value)?.label ?? '尚未配置';
const readingLabel = (value: boolean | null) => value === null ? '尚未配置' : value ? '允许读取' : '关闭读取';

export function ResearchPolicy({ domain, lost }: { domain: string; lost: (error: Error) => void }) {
  const [open, setOpen] = useState(false);
  const id = useId();
  return <section className={s.panel} aria-labelledby={id + '-title'}>
    <div className={s.heading}>
      <h3 id={id + '-title'}>研究用途</h3>
      <ActionButton size="compact" aria-expanded={open} aria-controls={id} onClick={() => setOpen(value => !value)}>
        {open ? '收起研究用途' : '管理研究用途'}
      </ActionButton>
    </div>
    <div id={id} hidden={!open}>
      {open && <PolicySettings key={domain} domain={domain} lost={lost}/>}
    </div>
  </section>;
}

function PolicySettings({ domain, lost }: { domain: string; lost: (error: Error) => void }) {
  const client = useQueryClient();
  const key = ['insights', 'research-policy', domain] as const;
  const [draft, setDraft] = useState<Draft | null>(null);
  const [review, setReview] = useState<Preview | null>(null);
  const [receipt, setReceipt] = useState<ResearchPolicyData | null>(null);
  const confirmTitle = useRef<HTMLHeadingElement>(null);
  const id = useId();
  const query = useQuery({
    queryKey: key, retry: false, gcTime: 0, networkMode: 'always', refetchInterval: 60000,
    queryFn: ({ signal }) => readResearchPolicy(domain, signal),
  });
  useLayoutEffect(() => {
    if (query.error && revoked(query.error)) lost(query.error);
  }, [lost, query.error]);
  useLayoutEffect(() => { if (review) confirmTitle.current?.focus(); }, [review]);

  const save = useMutation({
    mutationFn: ({ current, edit }: Preview) => putResearchPolicy(current, edit),
    networkMode: 'always', retry: false,
    onSuccess: value => {
      setReceipt(value);
      setDraft(null);
      setReview(null);
      client.setQueryData(key, value);
      void client.invalidateQueries({ queryKey: ['insights'], predicate: entry => entry.queryKey[1] !== 'research-policy' });
    },
    onError: error => {
      if (revoked(error)) lost(error);
      setReview(null);
      if (status(error) === 409 || !status(error)) void query.refetch();
    },
  });

  if (query.isPending) return <p className={s.muted} role="status">正在读取领域研究用途…</p>;
  if (query.isError) return <InlineNotice action={<ActionButton size="compact" onClick={() => void query.refetch()}>重试</ActionButton>}>
    {failure(query.error)}
  </InlineNotice>;
  const current = query.data;

  function startEditing() {
    setReceipt(null);
    save.reset();
    setDraft({ purpose: current.purpose ?? '', read: current.read, reason: '' });
  }
  async function preview(draft: Draft) {
    if (!draft.purpose || draft.read === null || !draft.reason.trim() || query.isFetching) return;
    save.reset();
    const fresh = await query.refetch({ cancelRefetch: false });
    if (fresh.isSuccess && (draft.purpose !== fresh.data.purpose || draft.read !== fresh.data.read)) {
      setReview({ current: fresh.data, edit: { purpose: draft.purpose, read: draft.read, reason: draft.reason.trim() } });
    }
  }

  const unchanged = draft && draft.purpose === current.purpose && draft.read === current.read;
  return <div className={s.settings}>
    <dl className={s.policy}>
      <div><dt>当前版本</dt><dd>{current.revision === null ? '尚未配置' : current.revision}</dd></div>
      <div><dt>当前用途</dt><dd>{purposeLabel(current.purpose)}</dd></div>
      <div><dt>研究读取</dt><dd>{readingLabel(current.read)}</dd></div>
    </dl>
    {!review && <PolicyImpact data={current}/>}
    <DispatchApproval approval={current.approval}/>
    <p className={s.muted}>审批到期、被停止或绑定的研究策略失效后将停止派发。每次派发还须通过预算、模型与材料授权检查。</p>
    {receipt && <ActionFeedback state="applied">研究用途已更新至版本 {receipt.revision}。</ActionFeedback>}
    {save.isError && <ActionFeedback state={status(save.error) ? 'rejected' : 'unconfirmed'}>
      {status(save.error) === 409 ? '策略版本或影响范围已变化，请重新预览后确认。' : failure(save.error)}
    </ActionFeedback>}
    {!draft && <ActionButton size="compact" onClick={startEditing}>修改研究用途</ActionButton>}
    {draft && !review && <form className={s.form} onSubmit={event => {
      event.preventDefault();
      if (!unchanged) void preview(draft);
    }}>
      <label className={s.field}>新用途
        <SelectField label="新用途" options={options} value={draft.purpose}
          disabled={query.isFetching} onChange={purpose => setDraft({
            ...draft, purpose, read: purpose === 'disabled' ? false : draft.read,
          })}/>
      </label>
      <fieldset className={s.field} disabled={draft.purpose === 'disabled' || query.isFetching}>
        <legend>研究读取</legend>
        <label><input type="radio" name={id + '-read'} checked={draft.read === true}
          onChange={() => setDraft({ ...draft, read: true })}/>允许读取</label>
        <label><input type="radio" name={id + '-read'} checked={draft.read === false}
          onChange={() => setDraft({ ...draft, read: false })}/>关闭读取</label>
      </fieldset>
      {draft.purpose === 'disabled' && <p className={s.muted}>停用研究会关闭读取。</p>}
      <label className={s.field} htmlFor={id + '-reason'}>变更理由
        <textarea id={id + '-reason'} required maxLength={1000} rows={3} value={draft.reason} disabled={query.isFetching}
          onChange={event => setDraft({ ...draft, reason: event.target.value })}/>
      </label>
      {unchanged && <p className={s.muted}>所选用途与读取设置和当前版本相同。</p>}
      <div className={s.actions}>
        <ActionButton size="compact" type="submit" variant="ink" busy={query.isFetching}
          disabled={!!unchanged || !draft.purpose || draft.read === null || !draft.reason.trim()}>预览变更</ActionButton>
        <ActionButton size="compact" variant="quiet" disabled={query.isFetching} onClick={() => {
          setDraft(null); save.reset();
        }}>取消修改</ActionButton>
      </div>
    </form>}
    {review && <section className={s.confirm} aria-labelledby={id + '-confirm'}>
      <h4 ref={confirmTitle} tabIndex={-1} id={id + '-confirm'}>确认变更范围</h4>
      <dl className={s.policy}>
        <div><dt>用途</dt><dd>{purposeLabel(review.current.purpose)} → {purposeLabel(review.edit.purpose)}</dd></div>
        <div><dt>研究读取</dt><dd>{readingLabel(review.current.read)} → {readingLabel(review.edit.read)}</dd></div>
      </dl>
      <PolicyImpact data={review.current}/>
      {review.current.impact.enabledScope && <InlineNotice tone="warning">
        当前领域的增量范围绑定了原版本。保存新版本后，该范围将暂停。
      </InlineNotice>}
      {(review.current.approval?.state === 'active' || review.current.approval?.state === 'scheduled') && <InlineNotice tone="warning">
        保存新版本后，独立派发审批将失效。
      </InlineNotice>}
      <p><strong>变更理由</strong> · {review.edit.reason}</p>
      <div className={s.actions}>
        <ActionButton variant="ink" busy={save.isPending} onClick={() => save.mutate(review)}>确认更新研究用途</ActionButton>
        <ActionButton variant="quiet" disabled={save.isPending} onClick={() => setReview(null)}>返回修改</ActionButton>
      </div>
    </section>}
  </div>;
}

const approvalLabels = {
  scheduled: '审批未到生效时间', active: '审批有效', expired: '审批已到期',
  stopped: '审批已停止', invalidated: '审批已失效',
};

function DispatchApproval({ approval }: { approval: ResearchPolicyData['approval'] }) {
  return <dl className={s.policy} aria-label="持续派发审批">
    <div><dt>持续派发审批</dt><dd>{approval ? approvalLabels[approval.state] : '未登记审批'}</dd></div>
    {approval?.state === 'scheduled' && <div><dt>生效时间</dt>
      <dd><time dateTime={approval.startsAt}>{humanMoment(approval.startsAt)}</time></dd>
    </div>}
    {approval && <div><dt>审批截止</dt>
      <dd><time dateTime={approval.endsAt}>{humanMoment(approval.endsAt)}</time></dd>
    </div>}
    {approval?.stoppedAt && <div><dt>停止时间</dt>
      <dd><time dateTime={approval.stoppedAt}>{humanMoment(approval.stoppedAt)}</time></dd>
    </div>}
    {approval?.stopReason && <div><dt>停止理由</dt><dd>{approval.stopReason}</dd></div>}
  </dl>;
}

function PolicyImpact({ data }: { data: ResearchPolicyData }) {
  const impact = data.impact;
  return <dl className={s.policy} aria-label="研究用途影响范围">
    <div><dt>已登记外部可见作品</dt><dd>{quantity(impact.profiles, true)}</dd></div>
    <div><dt>任务对象</dt><dd>{quantity(impact.tasks, true)}</dd></div>
    <div><dt>材料对象</dt><dd>{quantity(impact.materials, true)}</dd></div>
    <div><dt>已启用的增量范围</dt><dd>{impact.enabledScope ? '有' : '无'}</dd></div>
  </dl>;
}
