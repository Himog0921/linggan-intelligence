import { useState } from 'react';
import { flushSync } from 'react-dom';
import { useQuery } from '@tanstack/react-query';
import { useNavigate } from 'react-router';
import { ActionButton } from '../../../shared/ActionButton';
import { InlineNotice } from '../../../shared/InlineNotice';
import { stepNames, type Step } from '../../workbench/workbenchModel';
import { listTemplates } from '../../workbench/assets/structuralTemplatesApi';
import { createPlan, getPlan, writingUrl } from '../api';
import { hasStatus, writingError } from '../presentation';
import { useWritingAssets } from '../useWritingAssets';
import { describe, type Guide } from './guides';
import css from './Methods.module.css';

const start: Guide = { name: '从场景到做法', steps: ['scene', 'reflection', 'action', 'ending'] };
const maxSteps = 64;
type Props = {
  memberRef: string; domain: string; role: string;
  onDirty?: (changed: boolean) => void; onPending?: (pending: boolean) => void;
  onApply?: (method: Guide) => void;
};

export function WritingMethods({ memberRef, domain, role, onDirty, onPending, onApply }: Props) {
  const navigate = useNavigate();
  const assets = useWritingAssets(memberRef, domain);
  const saved = assets.items.flatMap(asset => asset.kind === 'method' ? [asset.value] : []);
  const [creating, setCreating] = useState(false);
  const [steps, setSteps] = useState<Step[]>([]);
  const [name, setName] = useState('');
  const [chosen, setChosen] = useState<Guide>();
  const [title, setTitle] = useState('');
  const [request, setRequest] = useState<{ ref: string; created: boolean }>();
  const [opening, setOpening] = useState(false);
  const [error, setError] = useState('');
  const templates = useQuery({
    queryKey: ['creation-assets', 'templates', domain], queryFn: ({ signal }) => listTemplates(domain, signal),
    enabled: role === 'admin', retry: false, gcTime: 0,
  });
  const reviewed = role === 'admin' ? templates.data?.filter(t => t.status === 'ok' && t.sourceAvailable && t.steps.length) : undefined;
  const busy = opening || assets.busy;
  const composing = !!steps.length || !!name.trim();
  const duplicate = saved.some(item => item.name === name.trim());
  const canSave = !busy && !assets.isPending && !assets.error && !!steps.length && !!name.trim() && !duplicate;

  function change(next: Step[], value = name) {
    setError('');
    setName(value);
    setSteps(next);
    onDirty?.(!!(next.length || value.trim()));
  }

  async function save() {
    if (!canSave) return;
    onPending?.(true);
    setError('');
    try {
      const value = { name: name.trim(), steps };
      if (await assets.put({ kind: 'method', key: value.name, value })) change([], '');
      else setError('写法未保存，请保留当前编辑并重试。');
    } finally { onPending?.(false); }
  }

  async function remove(method: Guide) {
    if (!window.confirm('移除「' + method.name + '」？已经使用的写案会保留提示。')) return;
    onPending?.(true);
    setError('');
    try {
      if (!await assets.remove('method', method.name)) setError('未能移除这套写法，请重试。');
    } finally { onPending?.(false); }
  }

  function enter(ref: string) {
    // Clear the host's navigation blocker before leaving for the new plan.
    flushSync(() => { onDirty?.(false); onPending?.(false); });
    void navigate(writingUrl(domain, ref));
  }

  async function open() {
    if (!title.trim() || busy || !chosen) return;
    const ref = request?.ref ?? crypto.randomUUID();
    setOpening(true);
    setError('');
    onPending?.(true);
    try {
      if (!request?.created) {
        // Reuse the same plan ID if the server may have saved the first request.
        setRequest({ ref, created: false });
        try {
          await createPlan(domain, title.trim(), undefined, ref);
        } catch (cause) {
          if (!hasStatus(cause, 409)) {
            if ([400, 403, 422].some(status => hasStatus(cause, status))) setRequest(undefined);
            throw cause;
          }
          const existing = await getPlan(ref);
          if (existing.domain_ref !== domain) throw cause;
        }
        setRequest({ ref, created: true });
      }
      if (await assets.put({ kind: 'guide', key: ref, value: chosen })) enter(ref);
      else setError('写案已创建，写法提示未保存。可以重试，也可以先进入写案。');
    } catch (cause) {
      setError(writingError(cause));
    } finally {
      setOpening(false);
      onPending?.(false);
    }
  }

  function row(method: Guide, label: string, personal = false) {
    const disabled = busy || composing || !!chosen || (assets.isPending && !!onApply);
    return <div key={label + method.name} className={css.row}>
      <div><small>{label}</small><strong>{method.name}</strong><p>{describe(method)}</p></div>
      <ActionButton size="compact" variant="outline" disabled={disabled}
        onClick={() => { setError(''); if (onApply) onApply(method); else setChosen(method); }}>
        {onApply ? '用于本篇' : '以此开稿'}
      </ActionButton>
      {personal && !onApply && <ActionButton variant="quiet" size="compact" disabled={disabled || assets.error}
        onClick={() => void remove(method)}>移除</ActionButton>}
    </div>;
  }

  return <div className={css.root}>
    <div className={css.heading}>
      <p>写法只在标题下提示段落顺序，预览和交付会自动隐藏。</p>
      {!onApply && !chosen && <ActionButton variant="outline" size="compact" disabled={busy}
        aria-expanded={creating} onClick={() => setCreating(value => !value)}>
        {creating ? '收起编辑' : composing ? '继续编辑写法' : '新增写法'}
      </ActionButton>}
    </div>
    {assets.isPending && <p role="status">正在读取个人写法…</p>}
    {assets.error && <InlineNotice tone="error" action={<ActionButton size="compact" onClick={assets.retry}>重新读取</ActionButton>}>
      个人写法暂时无法读取。
    </InlineNotice>}
    {assets.importFailed && !assets.error && <InlineNotice tone="warning"
      action={<ActionButton size="compact" disabled={busy} onClick={assets.retry}>重试导入</ActionButton>}>
      部分旧资产未导入，原内容仍保留在本机。
    </InlineNotice>}
    {error && <InlineNotice tone="error">{error}</InlineNotice>}
    {chosen && <form className={css.form} onSubmit={event => { event.preventDefault(); void open(); }}>
      <strong>用「{chosen.name}」新建写案</strong>
      <input autoFocus aria-label="新写案标题" placeholder="写下选题或暂定标题" maxLength={200} value={title}
        disabled={busy || !!request} onChange={event => { setTitle(event.target.value); onDirty?.(!!event.target.value.trim()); }} />
      <ActionButton type="submit" busy={opening} disabled={!title.trim() || busy || assets.isPending}>
        {request?.created ? '重试保存提示' : request ? '重试开稿' : '开始写'}
      </ActionButton>
      {request?.created ? <ActionButton disabled={busy} variant="quiet" onClick={() => enter(request.ref)}>先进入写案</ActionButton> :
        <ActionButton disabled={busy} variant="quiet" onClick={() => {
          setChosen(undefined); setRequest(undefined); setTitle(''); setError(''); onDirty?.(false);
        }}>取消</ActionButton>}
    </form>}
    <div className={creating && !chosen ? css.split : undefined}>
      <div>
        {saved.map(item => row(item, '个人写法', true))}
        {row(start, '起步结构')}
        {reviewed?.map((t, i) => row({ name: t.labels?.name || '样板 ' + (i + 1), steps: t.steps }, '已核准 · ' + (i + 1)))}
        {role === 'admin' && templates.isError && <p>样板暂时无法读取，仍可使用起步结构。</p>}
      </div>
      {creating && !chosen && <form className={css.compose} onSubmit={e => { e.preventDefault(); void save(); }}>
        <strong>存一套自己的写法</strong>
        <input autoFocus aria-label="写法名称" placeholder="给这个顺序起个名字" disabled={busy} maxLength={40} value={name}
          onChange={e => change(steps, e.target.value)} />
        <div className={css.steps}>{(Object.keys(stepNames) as Step[]).map(step =>
          <ActionButton size="compact" variant="outline" key={step} disabled={busy || steps.length >= maxSteps}
            onClick={() => change([...steps, step])}>{stepNames[step]}</ActionButton>)}</div>
        <p aria-live="polite">{steps.length ? describe({ name, steps }) : '按写作顺序选择段落，可以重复。'}</p>
        {steps.length >= maxSteps && <p>每套写法最多 64 步。</p>}
        {duplicate && <p>已有同名写法，请换个名称。</p>}
        <div className={css.steps}>
          <ActionButton type="submit" disabled={!canSave}>保存写法</ActionButton>
          <ActionButton variant="quiet" disabled={busy || !steps.length} onClick={() => change(steps.slice(0, -1))}>撤回一步</ActionButton>
          {(name || !!steps.length) && <ActionButton variant="quiet" disabled={busy} onClick={() => change([], '')}>清空</ActionButton>}
        </div>
      </form>}
    </div>
  </div>;
}
