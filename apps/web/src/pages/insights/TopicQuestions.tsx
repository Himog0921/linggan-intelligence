import { useLayoutEffect, useState } from 'react';
import { useInfiniteQuery, useMutation, useQuery } from '@tanstack/react-query';
import { ActionButton } from '../../shared/ActionButton';
import { InlineNotice } from '../../shared/InlineNotice';
import { SelectField } from '../../shared/SelectField';
import { failure, status } from './api';
import { Moment } from './Notes';
import { changeQuestion, propose, readCoverage, type Change, type Coverage, type ObservationRole, type Ruling } from './questionsApi';
import { readTopic, readTopics, type TopicDetail } from './topicsApi';
import s from './TopicQuestions.module.css';

type Props = {
  member: string; topic: TopicDetail; openSource: (profile: string) => void; openTopic: (ref: string) => void;
  refresh: () => void; onLost: (error: Error) => void;
};
const fields = [
  ['question', '要验证什么', '观察时段会改变下一步取样吗？'],
  ['claim', '当前判断', '写明可被推翻的具体判断'],
  ['conditions', '适用条件', '谁在什么情境下做决定'],
  ['sample_range', '样本范围', '说明这批材料覆盖的人群与时段'],
  ['alternative', '竞争解释', '还有什么能解释同一现象'],
  ['discriminator', '区分信号', '哪条观察能区分两种解释'],
  ['next_check', '下次复核条件', '下一批出现什么证据时复看'],
] as const;
const labels = { support: '支持', counter: '反例', limit: '限制', context: '背景' };
const actions = { keep: '维持', amend: '修正', pending: '继续观察', withdraw: '撤回' };
const states = { proposed: '待裁定', confirmed: '已确认', withdrawn: '已撤回，展示原提议', needs_review: '原依据变化，展示原提议' };

export function TopicQuestions(props: Props) {
  const { topic, refresh, onLost } = props;
  const [active, setActive] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const supports = topic.evidence.filter(e => e.role === 'support' && e.quote && e.profile);
  const [anchor, setAnchor] = useState('');
  const selected = supports.find(e => e.ref === anchor) ?? supports[0];
  const mutation = useMutation({
    mutationFn: (body: Record<string, string>) => propose(topic.ref, body), retry: false,
    onSuccess: ref => { setActive(ref); setEditing(false); refresh(); },
    onError: onLost,
  });
  return <section className={s.review + ' ' + s.stack}>
    <div className={s.actions}>
      <h3>行业判断</h3>
      {selected && <ActionButton size="compact" aria-expanded={editing} disabled={mutation.isPending}
        onClick={() => setEditing(!editing)}>{editing ? '收起提议' : '提出判断'}</ActionButton>}
    </div>
    {!topic.questions.length && !active && <p className={s.note}>{selected
      ? '还没有判断。可以从一条依据出发，记录待验证的问题。'
      : '还没有可用于提出判断的支持原话。'}</p>}
    {editing && selected && <form className={s.stack} onSubmit={event => {
      event.preventDefault();
      const data = new FormData(event.currentTarget);
      const values = Object.fromEntries(fields.map(([key]) => [key, String(data.get(key)).trim()]));
      if (!mutation.isPending) mutation.mutate({ ...values, evidence_ref: selected.ref, revision: topic.revision });
    }}>
      <h4>起始依据</h4>
      {supports.length > 1 && <SelectField label="选择起始依据" value={selected.ref} onChange={setAnchor}
        options={supports.map((e, i) => ({ value: e.ref, label: (i + 1) + ' · ' + e.quote }))}/>}
      <blockquote>{selected.quote}</blockquote>
      <div className={s.fields}>{fields.map(([name, label, hint]) => <label key={name}>{label}
        <textarea rows={2} required name={name} maxLength={1000} placeholder={hint}/>
      </label>)}</div>
      <div className={s.actions}><ActionButton type="submit" variant="ink" busy={mutation.isPending}>提交提议</ActionButton>
        <span className={s.note}>提议由负责人裁定后生效。</span></div>
      {mutation.error && <InlineNotice>{failure(mutation.error)}</InlineNotice>}
    </form>}
    {topic.questions.map(q => <div key={q.ref} className={s.actions}>
      <ActionButton size="compact" aria-expanded={active === q.ref}
        onClick={() => setActive(active === q.ref ? null : q.ref)}>{active === q.ref ? '收起复核' : '查看复核'}</ActionButton>
      <strong>{q.question}</strong>
    </div>)}
    {active && <Review key={active} {...props} question={active}/>}
  </section>;
}

function Review({ question, member, topic, openTopic, openSource, onLost, refresh }: Props & { question: string }) {
  const coverage = useQuery({
    queryKey: ['insights', 'review', member, topic.domain, question, topic.revision],
    queryFn: ({ signal }) => readCoverage(question, topic.domain, signal), retry: false, gcTime: 0,
  });
  const mutation = useMutation({
    mutationFn: ({ data, change }: { data: Coverage; change: Change }) => changeQuestion(data, change),
    retry: false,
    onSuccess: async () => { await coverage.refetch(); refresh(); },
    onError: error => { onLost(error); },
  });
  useLayoutEffect(() => { if (coverage.error) onLost(coverage.error); }, [coverage.error, onLost]);
  const data = coverage.data;
  if (coverage.error || status(mutation.error) === 403 || status(mutation.error) === 404) {
    return <InlineNotice>{failure(coverage.error ?? mutation.error)}</InlineNotice>;
  }
  if (!data || coverage.isFetching) return <p role="status">正在核对依据和裁定记录…</p>;
  const changed = status(mutation.error) === 409;
  const busy = mutation.isPending || changed;
  const send = (change: Change) => { if (!busy) mutation.mutate({ data, change }); };
  return <section className={s.stack + ' ' + s.panel} aria-label="经营复核">
    <p className={s.note}>{states[data.state]} · 起始样本截至 <Moment at={data.asOf}/></p>
    <h4>{data.claim}</h4>
    <dl className={s.fields}>
      <div><dt>适用条件</dt><dd>{data.conditions}</dd></div><div><dt>样本范围</dt><dd>{data.sample}</dd></div>
      <div><dt>竞争解释</dt><dd>{data.alternative}</dd></div><div><dt>区分信号</dt><dd>{data.discriminator}</dd></div>
    </dl>
    <p>下次复核 · {data.next}</p>
    <InlineNotice>{data.suggestion}</InlineNotice>
    {data.observations.map(o => <blockquote key={o.ref}><strong>{labels[o.role]} </strong>{o.quote}{' '}
      <ActionButton size="compact" variant="quiet" onClick={() => openSource(o.profile)}>回查原作</ActionButton>
    </blockquote>)}
    <Additional key={data.revision} data={data} member={member} topic={topic} send={send} busy={busy}/>
    <div className={s.actions}>涉及选题{data.topics.map(t => t.ref === topic.ref
      ? <span key={t.ref}>{t.decision}</span>
      : <ActionButton key={t.ref} size="compact" onClick={() => openTopic(t.ref)}>{t.decision}</ActionButton>)}</div>
    {data.history.length > 0 && <details><summary>裁定记录</summary>
      {[...data.history].reverse().map((h, i) => <div key={i}>
        <strong>{actions[h.action]} </strong><Moment at={h.at}/>
        {h.claim && <p>{h.claim}</p>}<p>{h.reason}</p>
      </div>)}
    </details>}
    {data.canDecide && <Decision key={data.revision} data={data} send={send} busy={busy}/>}
    {mutation.isSuccess && <p role="status">已记录，当前依据与判断已更新。</p>}
    {mutation.error && <InlineNotice action={changed && <ActionButton onClick={() => {
      mutation.reset(); void coverage.refetch();
    }}>核对新版</ActionButton>}>{failure(mutation.error)}</InlineNotice>}
  </section>;
}

type Editor = { data: Coverage; busy: boolean; send: (change: Change) => void };
function Decision({ data, busy, send }: Editor) {
  const [action, setAction] = useState<Ruling>('pending');
  const [claim, setClaim] = useState(data.claim);
  const [reason, setReason] = useState('');
  const canKeep = data.state === 'confirmed' || data.state === 'proposed';
  return <form className={s.stack} onSubmit={event => {
    event.preventDefault();
    send({ kind: 'decisions', action, reason: reason.trim(), ...(action === 'amend' && { claim: claim.trim() }) });
  }}>
    <h4>负责人裁定</h4>
    <div className={s.actions}>{(Object.keys(actions) as Ruling[]).filter(a => canKeep || a !== 'keep')
      .map(a => <ActionButton key={a} size="compact" variant={a === action ? 'ink' : 'outline'}
        aria-pressed={a === action} onClick={() => setAction(a)}>{actions[a]}</ActionButton>)}</div>
    {action === 'amend' && <label>修正后的判断<textarea required value={claim} maxLength={1000} onChange={e => setClaim(e.target.value)}/></label>}
    <label>裁定理由<textarea required value={reason} maxLength={1000} onChange={e => setReason(e.target.value)}/></label>
    <div><ActionButton variant="ink" type="submit" disabled={busy || !reason.trim() || (action === 'amend' && !claim.trim())}>
      确认{actions[action]}</ActionButton></div>
  </form>;
}

function Additional({ data, member, topic, busy, send }: Editor & { member: string; topic: TopicDetail }) {
  const [browse, setBrowse] = useState(false);
  const [other, setOther] = useState('');
  const [role, setRole] = useState<ObservationRole>('context');
  const scope = { domain: topic.domain };
  const list = useInfiniteQuery({
    queryKey: ['insights', 'related', member, topic.domain, data.ref], initialPageParam: null as string | null,
    queryFn: ({ signal, pageParam }) => readTopics(scope, false, pageParam, signal),
    enabled: browse, getNextPageParam: page => page.next, gcTime: 0, retry: false,
  });
  const source = useQuery({
    queryKey: ['insights', 'related-source', member, topic.domain, data.ref, other],
    queryFn: ({ signal }) => readTopic(other, topic.domain, signal, true),
    enabled: browse && !!other, retry: false, gcTime: 0,
  });
  const options = list.data?.pages.flatMap(page => page.items).filter(t => !data.topics.some(x => x.ref === t.ref)) ?? [];
  const extra = other && source.data && !source.error && !source.isFetching && !list.error ? source.data.evidence
    .filter(e => e.profile && e.quote && e.role !== 'expression' && !data.observations.some(o => o.ref === e.ref))
    .map(e => ({ ...e, topic: other })) : [];
  const choices = browse ? extra : data.candidates;
  return <div className={s.stack}>
    <div className={s.actions}>
      <h4>补充依据</h4>
      <ActionButton size="compact" aria-expanded={browse} onClick={() => setBrowse(!browse)}>
        {browse ? '看同题待核材料' : '从本领域其他选题找'}</ActionButton>
    </div>
    {browse && <div className={s.actions}>
      {list.error || source.error ? <InlineNotice>{failure(list.error ?? source.error)}</InlineNotice> : <>
        {list.isPending || source.isFetching ? <span>正在核对可用依据…</span> : options.length > 0
          ? <SelectField label="选择关联选题" value={other} onChange={setOther}
            options={[{ value: '', label: '选择关联选题' }, ...options.map(t => ({ value: t.ref, label: t.decision }))]}/>
          : <span>当前页没有其他选题。</span>}
        {list.hasNextPage && <ActionButton size="compact" busy={list.isFetchingNextPage}
          onClick={() => void list.fetchNextPage()}>再看一批</ActionButton>}
      </>}
    </div>}
    {choices.length > 0 ? <>
      <SelectField label="新增依据的用途" value={role} onChange={setRole}
        options={(Object.keys(labels) as ObservationRole[]).map(value => ({ value, label: labels[value] }))}/>
      {choices.map(e => <blockquote key={e.ref}>{e.quote}{' '}
        <ActionButton size="compact" disabled={busy || (role === 'support' && e.role !== 'support')}
          onClick={() => send({ kind: 'observations', topic_ref: e.topic, evidence_ref: e.ref, role })}>
          记为{labels[role]}</ActionButton>
      </blockquote>)}
    </> : (!browse || (other && !source.isFetching && !source.error)) && <p className={s.note}>暂无其他可核对的材料。</p>}
  </div>;
}
