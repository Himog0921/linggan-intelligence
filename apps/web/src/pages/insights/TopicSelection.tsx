import { useContext, useId, useLayoutEffect, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { ActionButton } from '../../shared/ActionButton';
import { ActionFeedback } from '../../shared/ActionFeedback';
import { InlineNotice } from '../../shared/InlineNotice';
import { failure, status } from './api';
import { label } from './model';
import { EvidenceCard } from './TopicEvidence';
import {
  readSelection, requestSelectionResearch, saveSelection, type Selection, type SelectionFragment,
  type SelectionInput, type SelectionPlan,
} from './selectionsApi';
import { topicCanStart, type TopicDetail } from './topicsApi';
import type { Picked } from '../writing/api';
import { WritingEntryContext } from './writingEntryContext';
import { PickWritingSource, TakeWritingGroup, WritingNavigation } from './WritingEntry';
import s from './TopicBrowser.module.css';

const slots = {
  positioning: '定位', tension: '张力', approach: '切口', quote: '原话', scene: '场景', visual: '图',
  title: '标题', step: '正文步骤', constraint: '回答边界', alternative: '可替换项',
};
const planStates = { ready: '可用', partial: '部分可用', pending_verification: '待核对' };
const changeActions = { keep: '保留可用内容', adopt: '采纳当前版本', replace: '替换材料', request_research: '登记缺项' };
const slotName = (key: string) => label(slots, key, '材料');
type Props = {
  topic: TopicDetail; member: string; openSource: (profile: string) => void; onLost: (error: Error) => void;
};
type Draft = { version: number; plan: string | null; items: SelectionInput[] };

function toInput(plan: SelectionPlan, fragment: SelectionFragment): SelectionInput {
  return { plan_ref: plan.ref, revision_ref: plan.revision, fragment_key: fragment.key, slot_key: fragment.slot, note: null };
}

function sameFragment(a: SelectionInput, b: SelectionInput) {
  return a.plan_ref === b.plan_ref && a.revision_ref === b.revision_ref
    && a.fragment_key === b.fragment_key && a.slot_key === b.slot_key;
}

function describeItem(item: SelectionInput, data: Selection) {
  const plan = data.options.find(option => option.ref === item.plan_ref && option.revision === item.revision_ref);
  const fragment = plan?.fragments.find(entry => entry.key === item.fragment_key && entry.slot === item.slot_key);
  const pin = data.items.find(entry => sameFragment(entry, item));
  return {
    fragment, plan,
    title: fragment?.label ?? pin?.label ?? slotName(item.slot_key) ?? '讲法片段',
    text: fragment?.text ?? (pin?.state === 'available' ? pin.text : null),
    evidence: fragment?.evidence ?? (pin?.state === 'available' ? pin.evidence : []),
    available: !!fragment || pin?.state === 'available',
    historical: !fragment && pin?.state === 'available',
  };
}

export function TopicSelection(props: Props) {
  const [open, setOpen] = useState<boolean | null>(null);
  const angle = props.topic.angles.find(item => item.disposition !== 'hold');
  const id = useId();
  const archived = props.topic.status === 'archived';
  const startable = topicCanStart(props.topic);
  return <section className={s.panel} aria-labelledby={id + '-title'}>
    <header className={s.sectionHeading}>
      <h3 id={id + '-title'}>讲法与开案材料</h3>
      <ActionButton size="compact" variant={!open && startable ? 'ink' : 'outline'}
        aria-expanded={!!open} aria-controls={id} onClick={() => setOpen(value => !value)}>
        {open ? '收起个人组合' : startable ? '选讲法开写案' : archived ? '回看个人组合' : '打开个人组合'}
      </ActionButton>
    </header>
    {archived ? <p className={s.muted}>已归档的讲法和旧写案可回看。你仍可以自己起题。<WritingNavigation/></p> :
      !open && <p className={s.muted}>{startable ? '可用整套讲法，也可以只选几段。' :
        '现有讲法暂缓使用。可核对已有组合，或查看证据缺项。'}</p>}
    {!open && startable && angle && <p className={s.cut}>切口 · {angle.action || angle.editorialUse || angle.decision}</p>}
    <div id={id} hidden={!open}>
      {open !== null && <SelectionEditor {...props}/>}
    </div>
  </section>;
}

function SelectionEditor({ topic, member, openSource, onLost }: Props) {
  const client = useQueryClient();
  const writing = useContext(WritingEntryContext);
  const key = ['insights', 'selections', member, topic.domain, topic.ref] as const;
  const [draft, setDraft] = useState<Draft | null>(null);
  const [conflictVersion, setConflictVersion] = useState<number | null>(null);
  const [receipt, setReceipt] = useState<number | null>(null);
  const query = useQuery({
    queryKey: key, queryFn: ({ signal }) => readSelection(topic.ref, signal),
    networkMode: 'always', gcTime: 0, retry: false, refetchInterval: 60000,
  });
  const save = useMutation({
    mutationFn: (input: Draft) => saveSelection(topic.ref, input.version, input.items),
    networkMode: 'always',
    onSuccess: data => {
      client.setQueryData(key, data);
      setReceipt(data.version);
      setDraft(null);
      setConflictVersion(null);
    },
    onError: async (error, input) => {
      if (status(error) === 409) {
        setConflictVersion(input.version);
        await query.refetch();
      } else if ([401, 403, 404].some(code => status(error) === code)) {
        onLost(error);
        await query.refetch();
      }
    },
  });
  const { error } = query;
  const { refetch } = query;
  const previousRevision = useId();
  useLayoutEffect(() => {
    if (error && status(error) === 401) onLost(error);
  }, [error, onLost]);
  useLayoutEffect(() => { void refetch({ cancelRefetch: false }); }, [topic.revision, refetch]);

  if (query.isPending) return <p className={s.muted} role="status">正在读取个人组合…</p>;
  if (!query.isSuccess) return <InlineNotice action={<ActionButton size="compact" onClick={() => void query.refetch()}>
    重新读取个人组合
  </ActionButton>}>{failure(query.error)}</InlineNotice>;

  const data = query.data;
  const current = draft ?? { version: data.version, plan: data.items[0]?.plan_ref ?? null, items: data.items };
  const plan = data.options.find(option => option.ref === current.plan);
  const conflict = draft !== null && (draft.version !== data.version || conflictVersion !== null);
  const archived = topic.status === 'archived';
  const startable = topicCanStart(topic);
  const canSave = !archived && data.actions.includes('save');
  const canRegister = !archived && data.actions.includes('request_research');
  const sendable = current.items.every(item => describeItem(item, data).available ||
    data.items.some(saved => sameFragment(saved, item)));

  const parts = current.items.map(item => ({ item, ...describeItem(item, data) }));
  const included = parts.filter(part => part.available && !!part.text?.trim());
  const picked: Picked[] = included.map(({ item, title, evidence }) => ({
    source: { kind: 'selection_fragment', topic_ref: topic.ref, plan_ref: item.plan_ref, revision_ref: item.revision_ref,
      fragment_key: item.fragment_key, slot_key: item.slot_key },
    label: title, domain: topic.domain,
    expressionOnly: !evidence.some(entry => entry.role === 'support'),
  }));
  function update(value: Draft) {
    setReceipt(null);
    save.reset();
    setDraft(value);
  }
  function choosePlan(option: SelectionPlan) {
    // A comment can raise a different question from its source work. Keep the
    // work's structure available to add, without putting it in the new answer.
    const defaults = topic.leadSource === 'reader'
      ? option.fragments.filter(fragment => !(fragment.slot === 'step' && fragment.key.startsWith('asset:')))
      : option.fragments;
    const chosen = defaults.filter((fragment, index, all) => fragment.slot === 'step' ||
      all.findIndex(other => other.slot === fragment.slot) === index);
    update({ ...current, plan: option.ref, items: chosen.map(fragment => toInput(option, fragment)) });
  }
  function move(from: number, to: number) {
    const items = [...current.items];
    const value = items[from];
    if (!value) return;
    items.splice(from, 1);
    items.splice(to, 0, value);
    update({ ...current, items });
  }
  function takeSaved() {
    setConflictVersion(null);
    setDraft(null);
    save.reset();
  }

  return <div className={s.selection}>
    <p className={s.muted} id={previousRevision}>
      {data.version === 0 ? '尚未保存个人组合。' : <>已保存的个人版本 <span className={s.version}>{data.version}</span></>}
      {draft && ' · 这些改动尚未保存'}
    </p>
    {conflict && query.isFetching && <p role="status">正在读取已保存的版本，本地选择已保留。</p>}
    {conflict && !query.isFetching && <section className={s.conflict} aria-labelledby={previousRevision + '-conflict'}>
      <h4 id={previousRevision + '-conflict'}>个人组合版本冲突</h4>
      <p>{current.version !== data.version
        ? '另一端已保存新版本。请对照两端的选择，再决定保留哪一份。'
        : '可用材料已更新。请对照当前版本并核对本地选择。'}</p>
      <div className={s.compareGrid}>
        <CompareItems title="本地未保存" version={current.version} items={current.items} data={data}/>
        <CompareItems title="当前已保存" version={data.version} items={data.items} data={data}/>
      </div>
      <div className={s.toolbar}>
        <ActionButton disabled={query.isFetching || save.isPending} onClick={takeSaved}>采用当前已保存版本</ActionButton>
        <ActionButton disabled={query.isFetching || save.isPending} onClick={() => {
          setConflictVersion(null);
          update({ ...current, version: data.version });
        }}>保留本地选择继续编辑</ActionButton>
      </div>
    </section>}
    {data.options.length > 0 && <div className={s.planGrid} aria-label="可选讲法">
      {data.options.map(option => <article key={option.ref} className={s.plan} data-selected={current.plan === option.ref}>
        <span className={s.badge}>{archived ? '已归档讲法' : planStates[option.state]}</span>
        <h4>{option.angle}</h4>
        <span className={s.muted}>{[...new Set(option.fragments.map(fragment => slotName(fragment.slot)))].join(' · ')}</span>
        {!archived && <ActionButton size="compact" variant={current.plan === option.ref ? 'ink' : 'outline'}
          aria-pressed={current.plan === option.ref} aria-label={'选用讲法《' + option.angle + '》'}
          disabled={conflict || !canSave || !option.fragments.length || save.isPending}
          onClick={() => choosePlan(option)}>{current.plan === option.ref ? '重新选用这套讲法' : '选用这套讲法'}</ActionButton>}
      </article>)}
    </div>}
    {data.options.length === 0 && <p className={s.muted}>目前没有可选的写案讲法。你可以回查证据或查看缺项。</p>}
    {(current.items.length > 0 || plan) && <fieldset disabled={!archived && (!canSave || save.isPending || conflict)}
      className={s.editor}>
      <legend>我的组合</legend>
      {writing && writing.targetDomain === topic.domain && startable && <>
        <section className={s.openWriting} aria-label="开案材料">
          <p>已选 {parts.length} 项，可带入 {picked.length} 项。</p>
          <TakeWritingGroup items={picked} title={topic.decision.slice(0, 200)}
            unavailableLabels={parts.filter(part => !included.includes(part)).map(part => part.title)}/>
          {picked.length > 0 && <>
            <details className={s.subsection}>
              <summary>预览将带入的材料</summary>
              <ol>{included.map(part => <li key={part.item.revision_ref + part.item.fragment_key}>
                <strong>{part.title}{part.historical && ' · 已核对旧版本'}</strong><p>{part.text}</p>
              </li>)}</ol>
            </details>
          </>}
          {picked.length < parts.length && <p className={s.muted}>来源失效或内容待核的片段会留在个人组合中。</p>}
          {!!writing.error && <InlineNotice tone="error">{failure(writing.error)}</InlineNotice>}
        </section>
      </>}
      <ol className={s.selectionItems}>
        {current.items.map((item, index) => <SelectionLine key={JSON.stringify([item.plan_ref, item.revision_ref, item.slot_key, item.fragment_key])}
          topic={topic} editable={!archived} data={data} item={item} openSource={openSource} plan={plan} index={index} size={current.items.length}
          items={current.items} move={move} replace={value => update({
            ...current, items: current.items.map((existing, at) => at === index ? value : existing),
          })} remove={() => update({ ...current, items: current.items.filter((_, at) => at !== index) })}/>)}
      </ol>
      {plan && !archived && <AddMaterial plan={plan} items={current.items} choose={fragment =>
        update({ ...current, items: [...current.items, toInput(plan, fragment)] })}/>}
    </fieldset>}
    {draft && !sendable && <InlineNotice>本地新增的材料已变化，可替换或移除后保存。</InlineNotice>}
    {draft && <div className={s.toolbar}>
      <ActionButton type="button" variant="ink" busy={save.isPending} disabled={!canSave || conflict || !sendable}
        onClick={() => save.mutate(draft)}>保存个人组合</ActionButton>
      {!conflict && <ActionButton variant="quiet" disabled={save.isPending} onClick={takeSaved}>放弃本次改动</ActionButton>}
    </div>}
    {receipt !== null && <ActionFeedback state="applied">已保存个人组合，版本 {receipt}。</ActionFeedback>}
    {save.isError && !conflict && <ActionFeedback state={status(save.error) ? 'rejected' : 'unconfirmed'}>
      {failure(save.error)}
    </ActionFeedback>}
    {!!data.changes.length && <details className={s.subsection}>
      <summary>查看材料变化</summary>
      <ul className={s.stackList}>{data.changes.map(change => {
        const item = current.items.find(entry => entry.fragment_key === change.key && entry.slot_key === change.slot);
        const replacement = plan?.fragments.find(entry => entry.slot === change.slot && entry.text === change.after &&
          (entry.key === change.key || !current.items.some(selected => selected.fragment_key === entry.key)));
        const canAdopt = canSave && !save.isPending && !conflict && item && plan && replacement && change.actions.includes('adopt');
        return <li key={JSON.stringify([change.task, change.slot, change.key])}>
          <h4>{slotName(change.slot)}</h4>
          {change.before && <p><strong>原来</strong> · {change.before}</p>}
          {change.after && <p><strong>现在</strong> · {change.after}</p>}
          <p><strong>原因</strong> · {change.reason}</p>
          {change.kept && <p>这一处仍有可用依据。</p>}
          {change.gap && <p><strong>缺口</strong> · {change.gap}</p>}
          {!!change.actions.length && <p className={s.muted}>
            可选操作 · {change.actions.map(action => label(changeActions, action, '查看当前依据')).join('、')}
          </p>}
          {canAdopt && <ActionButton size="compact" onClick={() => update({
            ...current,
            items: current.items.map(entry => entry === item ? { ...toInput(plan, replacement), note: item.note } : entry),
          })}>采纳这一处当前版本</ActionButton>}
        </li>;
      })}</ul>
    </details>}
    {data.gaps.length > 0 && <ResearchGaps topic={topic.ref} data={data} disabled={!canRegister}
      openSource={openSource} onLost={onLost} reload={() => void query.refetch()}/>}
  </div>;
}

function CompareItems({ title, version, items, data }: {
  title: string; version: number; items: SelectionInput[]; data: Selection;
}) {
  return <section>
    <h5>{title} <small>版本 {version}</small></h5>
    {items.length === 0 ? <p className={s.muted}>没有选择。</p> : <ol className={s.compareList}>
      {items.map(item => {
        const value = describeItem(item, data);
        return <li key={JSON.stringify([item.plan_ref, item.revision_ref, item.slot_key, item.fragment_key])}>
          <strong>{slotName(item.slot_key)}</strong> · {value.text ?? '当前无法核对来源'}
          {item.note && <p className={s.muted}>批注 · {item.note}</p>}
        </li>;
      })}
    </ol>}
  </section>;
}

function SelectionLine({ topic, editable, item, index, size, plan, data, items, openSource, move, replace, remove }: {
  topic: TopicDetail; editable: boolean; item: SelectionInput; index: number; size: number; items: SelectionInput[];
  plan: SelectionPlan | undefined; data: Selection; openSource: (profile: string) => void;
  move: (from: number, to: number) => void; replace: (item: SelectionInput) => void; remove: () => void;
}) {
  const id = useId();
  const current = describeItem(item, data);
  const others = plan?.fragments.filter(fragment => fragment.slot === item.slot_key &&
    !items.some((entry, at) => at !== index && entry.fragment_key === fragment.key)) ?? [];
  const key = current.fragment ? item.fragment_key : '';
  return <li className={s.selectionLine}>
    <header className={s.sectionHeading}>
      <h4>{slotName(item.slot_key)}{current.title !== slotName(item.slot_key) && <> · {current.title}</>}</h4>
      {editable && <div className={s.orderActions} aria-label={slotName(item.slot_key) + '的排序'}>
        <ActionButton size="compact" variant="quiet" disabled={index === 0} onClick={() => move(index, index - 1)}>上移</ActionButton>
        <ActionButton size="compact" variant="quiet" disabled={index + 1 === size} onClick={() => move(index, index + 1)}>下移</ActionButton>
        <ActionButton size="compact" variant="quiet" onClick={remove}>移除</ActionButton>
      </div>}
    </header>
    {current.historical && <p className={s.muted}>已核对旧版本</p>}
    {current.available && current.text?.trim() && topicCanStart(topic) && <PickWritingSource item={{
      source: { kind: 'selection_fragment', topic_ref: topic.ref, plan_ref: item.plan_ref, revision_ref: item.revision_ref,
        fragment_key: item.fragment_key, slot_key: item.slot_key },
      label: current.title ?? '讲法片段', domain: topic.domain,
      expressionOnly: !current.evidence.some(evidence => evidence.role === 'support'),
      topicHints: [{ ref: topic.ref, decision: topic.decision }],
    }} label="加入待用" selectedLabel="已加入待用" referenceLabel="加入待用作参考"/>}
    {current.text?.trim() ? <p>{current.text}</p> : <p className={s.muted}>{current.available ? '内容待核，暂不能带入。' : '来源待核或已不可用，暂不能带入。'}</p>}
    {!!current.evidence.length && <details className={s.subsection}>
      <summary>回查这项材料</summary>
      <ul className={s.stackList}>{current.evidence.map(item => <li key={item.ref + item.role}>
        <EvidenceCard evidence={item} openSource={openSource}/>
      </li>)}</ul>
    </details>}
    {current.fragment?.crossWork.map((change, i) => <div key={i} className={s.crossWork}>
      <p><strong>跨篇改变</strong> · {change.changed}</p>
      {current.plan && change.retained.length > 0 && <p>撤去此篇仍保留 · {
        current.plan.fragments.filter(entry => change.retained.includes(entry.key)).map(entry => entry.label).join('、') || '对应可用材料'
      }</p>}
      {change.profile && <ActionButton size="compact" variant="quiet" onClick={() => openSource(change.profile!)}>
        回查跨篇来源
      </ActionButton>}
    </div>)}
    {editable ? <div className={s.editFields}>
      {plan && others.some(fragment => fragment.key !== key) && <div className={s.formField}>
        <label htmlFor={id + '-swap'}>替换{slotName(item.slot_key)}</label>
        <select id={id + '-swap'} value={key} onChange={event => {
          const value = others.find(fragment => fragment.key === event.target.value);
          if (value) replace({ ...toInput(plan, value), note: item.note });
        }}>
          {key === '' && <option value="" disabled>选择当前可用材料</option>}
          {others.map(fragment => <option value={fragment.key} key={fragment.key}>{fragment.label} · {fragment.text}</option>)}
        </select>
      </div>}
      <div className={s.formField}>
        <label htmlFor={id}>给{slotName(item.slot_key)}写批注</label>
        <input id={id} value={item.note ?? ''} maxLength={1000} onChange={event =>
          replace({ ...item, note: event.target.value || null })}/>
      </div>
    </div> : item.note && <p className={s.muted}>批注 · {item.note}</p>}
  </li>;
}

function AddMaterial({ plan, items, choose }: {
  plan: SelectionPlan; items: SelectionInput[]; choose: (fragment: SelectionFragment) => void;
}) {
  const id = useId();
  const options = plan.fragments.filter(fragment => !items.some(item => item.fragment_key === fragment.key));
  return options.length > 0 && <div className={s.formField}>
    <label htmlFor={id}>添加材料</label>
    <select id={id} value="" onChange={event => {
      const option = options.find(fragment => fragment.key === event.target.value);
      if (option) choose(option);
    }}>
      <option value="">选择要添加的材料</option>
      {options.map(fragment => <option key={fragment.key} value={fragment.key}>{fragment.key.startsWith('asset:') ? '原作参考 · ' : ''}{slotName(fragment.slot)} · {fragment.text}</option>)}
    </select>
  </div>;
}

function ResearchGaps({ topic, data, disabled, openSource, onLost, reload }: {
  topic: string; data: Selection; disabled: boolean; openSource: (profile: string) => void;
  onLost: (error: Error) => void; reload: () => void;
}) {
  const [receipts, setReceipts] = useState<Record<string, Awaited<ReturnType<typeof requestSelectionResearch>>>>({});
  const registration = useMutation({
    mutationFn: (gap: string) => requestSelectionResearch(topic, data.version, gap),
    networkMode: 'always',
    onSuccess: (result, gap) => setReceipts(old => ({ ...old, [gap]: result })),
    onError: error => {
      if (status(error) === 409) reload();
      if ([401, 403, 404].some(code => status(error) === code)) onLost(error);
    },
  });
  return <details className={s.subsection}>
    <summary>查看和登记材料缺项</summary>
    <p className={s.muted}>只有提交登记后才会记录这项研究意向。已登记缺项仍需补齐材料。</p>
    <ul className={s.stackList}>{data.gaps.map(gap => {
      const receipt = receipts[gap.key];
      return <li key={gap.key}>
        <h4>{gap.label}</h4>
        <div className={s.toolbar}>
          <ActionButton size="compact" busy={registration.isPending && registration.variables === gap.key}
            disabled={disabled || registration.isPending || !!receipt} onClick={() => registration.mutate(gap.key)}>登记缺项</ActionButton>
          {gap.profile && <ActionButton size="compact" variant="quiet" onClick={() => openSource(gap.profile!)}>
            查看待补材料的原作
          </ActionButton>}
        </div>
        {receipt && <ActionFeedback state={receipt.status === 'fulfilled' ? 'applied' : 'accepted'} requestRef={receipt.ref}>
          {receipt.status === 'fulfilled' ? '该缺项的研究登记已经履约。' : '已记录研究意向，等待材料补齐。'}
        </ActionFeedback>}
        {registration.isError && registration.variables === gap.key && <ActionFeedback
          state={status(registration.error) ? 'rejected' : 'unconfirmed'}>{failure(registration.error)}</ActionFeedback>}
      </li>;
    })}</ul>
  </details>;
}
