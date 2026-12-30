import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useNavigate } from 'react-router';
import { ActionButton } from '../../../shared/ActionButton';
import { stepNames, type Step } from '../../workbench/workbenchModel';
import { listTemplates } from '../../workbench/assets/structuralTemplatesApi';
import { createPlan, writingUrl } from '../api';
import { writingError } from '../presentation';
import { describe, guideKey, guides, saveGuides, type Guide } from './guides';
import css from './Methods.module.css';

const start: Guide = { name: '从场景到做法', steps: ['scene','reflection','action','ending'] };
type Props = { memberRef: string; domain: string; role: string; onDirty?: (changed: boolean) => void; onApply?: (method: Guide) => void };

export function WritingMethods({ memberRef, domain, role, onDirty, onApply }: Props) {
  const navigate = useNavigate();
  const key = guideKey(memberRef, domain);
  const [saved, setSaved] = useState(() => guides(key));
  const [steps, setSteps] = useState<Step[]>([]);
  const [name,setName] = useState('');
  const [chosen,setChosen] = useState<Guide>();
  const [title,setTitle] = useState('');
  const [busy,setBusy] = useState(false);
  const [error,setError] = useState('');
  const templates = useQuery({
    queryKey: ['creation-assets','templates',domain], queryFn: ({signal}) => listTemplates(domain,signal),
    enabled: role === 'admin', retry: false, gcTime: 0,
  });
  const reviewed = role === 'admin' ? templates.data?.filter(t => t.status === 'ok' && t.sourceAvailable && t.steps.length) : undefined;
  function change(next: Step[], value = name) {
    setName(value);
    setSteps(next);
    onDirty?.(!!(next.length || value.trim()));
  }
  function persist(next: Guide[]) {
    if (!saveGuides(key,next)) { setError('无法保存到本机，请检查浏览器存储。'); return; }
    setSaved(next);
    setError('');
    change([], '');
  }
  async function open() {
    if (!title.trim() || busy || !chosen) return;
    setBusy(true);
    try {
      const created = await createPlan(domain,title.trim());
      saveGuides(guideKey(memberRef,domain,created.plan_ref),[chosen]);
      void navigate(writingUrl(domain,created.plan_ref));
    } catch (cause) { setError(writingError(cause)); setBusy(false); }
  }
  function row(method: Guide, label: string, personal = false) {
    return <div key={label + method.name} className={css.row}>
      <div><small>{label}</small><strong>{method.name}</strong><p>{describe(method)}</p></div>
      <ActionButton size="compact" variant="outline" disabled={busy || !!steps.length || !!name.trim()}
        onClick={() => onApply ? onApply(method) : setChosen(method)}>{onApply ? '用于本篇' : '以此开稿'}</ActionButton>
      {personal && !onApply && <ActionButton variant="quiet" size="compact" disabled={busy || !!steps.length || !!name.trim()}
        onClick={() => { if (window.confirm('移除「' + method.name + '」？已经使用的写案会保留提示。')) {
          if (chosen === method) setChosen(undefined);
          persist(saved.filter(item => item !== method));
        } }}>移除</ActionButton>}
    </div>;
  }
  return <div className={css.root}>
    <p>写法只在标题下提示段落顺序，预览和交付会自动隐藏。</p>
    {error && <p role="alert">{error}</p>}
    {chosen && <form className={css.form} onSubmit={event => { event.preventDefault(); void open(); }}>
      <strong>用「{chosen.name}」新建写案</strong>
      <input autoFocus aria-label="新写案标题" placeholder="写下选题或暂定标题" maxLength={200} value={title} onChange={e => setTitle(e.target.value)}/>
      <ActionButton type="submit" disabled={!title.trim() || busy}>开始写</ActionButton>
      <ActionButton type="button" disabled={busy} variant="quiet" onClick={() => setChosen(undefined)}>取消</ActionButton>
    </form>}
    <div className={onApply ? undefined : css.split}>
      <div>
        {saved.map(item => row(item,'本机写法',true))}
        {row(start,'起步结构')}
        {reviewed?.map((t,i) => row({name:t.labels?.name || '样板 ' + (i+1),steps:t.steps},'已核准 · ' + (i+1)))}
        {role === 'admin' && templates.isError && <p>样板暂时无法读取，可继续使用本机写法。</p>}
      </div>
      {!onApply && !chosen && <form className={css.compose} onSubmit={e => { e.preventDefault(); persist([{name:name.trim(),steps},...saved]); }}>
        <strong>存一套自己的写法</strong>
        <input aria-label="写法名称" placeholder="给这个顺序起个名字" maxLength={40} value={name} onChange={e => change(steps,e.target.value)} />
        <div className={css.steps}>{(Object.keys(stepNames) as Step[]).map(step =>
          <ActionButton type="button" size="compact" variant="outline" key={step} onClick={() => change([...steps,step])}>{stepNames[step]}</ActionButton>)}</div>
        <p aria-live="polite">{steps.length ? describe({name,steps}) : '按写作顺序选择段落，可以重复。'}</p>
        {name.trim() && saved.some(item => item.name === name.trim()) && <p>已有同名写法，请换个名称。</p>}
        <div className={css.steps}>
          <ActionButton type="submit" disabled={!steps.length || !name.trim() || saved.some(item => item.name === name.trim())}>保存到本机</ActionButton>
          <ActionButton type="button" variant="quiet" disabled={!steps.length} onClick={() => change(steps.slice(0,-1))}>撤回一步</ActionButton>
          {(name || !!steps.length) && <ActionButton type="button" variant="quiet" onClick={() => change([], '')}>清空</ActionButton>}
        </div>
      </form>}
    </div>
  </div>;
}
