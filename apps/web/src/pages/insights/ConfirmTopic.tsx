import { useState } from 'react';
import { useInfiniteQuery, useMutation } from '@tanstack/react-query';
import { ActionButton } from '../../shared/ActionButton';
import { InlineNotice } from '../../shared/InlineNotice';
import { SelectField } from '../../shared/SelectField';
import { requestJson } from '../../shared/api';
import { decode } from '../../shared/decode';
import { failure, status } from './api';
import type { ReaderMaterial } from './materialsApi';
import { readTopics, reference } from './topicsApi';
import s from './TopicQuestions.module.css';

const fields = [
  ['reader', '具体读者', '谁需要作决定'],
  ['scene', '当时的情境', '在什么情境下遇到问题'],
  ['decision', '要做的决定', '读者下一步要决定什么'],
  ['answer_scope', '可回答范围', '这条原话能支撑到哪一步'],
  ['reason', '归题依据', '指出原话中的细节与判断边界'],
] as const;

export function ConfirmTopic({ item, unavailable }: { item: ReaderMaterial; unavailable: (error: Error) => void }) {
  const [ref, setRef] = useState('');
  const [reuse, setReuse] = useState(false);
  const [chosen, choose] = useState('');
  const existing = useInfiniteQuery({
    queryKey: ['insights', 'confirm-existing', item.domain, item.ref, item.revision],
    enabled: reuse, initialPageParam: null as string | null, gcTime: 0, retry: false,
    queryFn: ({ pageParam, signal }) => readTopics({ domain: item.domain }, false, pageParam, signal),
    getNextPageParam: page => page.next,
  });
  const items = existing.isSuccess ? existing.data.pages.flatMap(page => page.items) : [];
  const task = reuse ? items.find(t => t.ref === chosen) : undefined;
  const selected = item.quotes.find(q => q.ref === ref) ?? item.quotes[0];
  const mutation = useMutation({
    retry: false,
    mutationFn: async (body: Record<string, string>) => decode(
      await requestJson('/api/insights/materials/' + encodeURIComponent(item.ref) + '/topics', { method: 'POST', body }),
      row => reference(row, 'topic_ref'),
    ),
    onError: error => { if ([401, 403, 404, 409].some(code => status(error) === code)) unavailable(error); },
  });
  if (!selected) return null;
  return <details className={s.review}>
    <summary>从这条原话确认选题</summary>
    {mutation.data ? <p>已确认读者任务。
      <a href={'/insights/discovery?' + new URLSearchParams({ domain_ref: item.domain, topics: 'true', topic: mutation.data })}>
        打开选题核对依据</a></p> : <form className={s.stack} onSubmit={event => {
      event.preventDefault();
      const data = new FormData(event.currentTarget);
      const values = Object.fromEntries(fields.map(([key]) => [key, String(data.get(key)).trim()]));
      if (!mutation.isPending && (!reuse || task)) mutation.mutate({ ...values,
        ...(task && { reader: task.reader, scene: task.scene, decision: task.decision, answer_scope: task.scope }),
        revision_ref: item.revision, evidence_ref: selected.ref });
    }}>
      <p className={s.note}>负责人确认后，团队可以看到这个任务。符合相同归题条件的材料会汇入已有选题。</p>
      {item.quotes.length > 1 && <SelectField label="作为依据的原话" value={selected.ref} onChange={setRef}
        options={item.quotes.map((q, i) => ({ value: q.ref, label: (i + 1) + ' · ' + q.text }))}/>}
      <blockquote>{selected.text}</blockquote>
      <div className={s.actions}>
        <ActionButton size="compact" aria-pressed={!reuse} onClick={() => setReuse(false)}>新建任务</ActionButton>
        <ActionButton size="compact" aria-pressed={reuse} onClick={() => setReuse(true)}>归入已有选题</ActionButton>
      </div>
      {reuse && <>
        {existing.isPending && <p>正在核对已有任务…</p>}
        {existing.error && <InlineNotice>{failure(existing.error)}</InlineNotice>}
        {items.length > 0 && <SelectField label="选择已有任务" value={chosen} onChange={choose}
          options={[{ value: '', label: '选择已有任务' }, ...items.map(t => ({ value: t.ref, label: t.decision }))]}/>}
        {existing.hasNextPage && <ActionButton size="compact" busy={existing.isFetchingNextPage}
          onClick={() => void existing.fetchNextPage()}>继续查找选题</ActionButton>}
        {existing.isSuccess && !items.length && <p>没有可关联的选题，可以新建任务。</p>}
        {task && <dl className={s.fields}>
          <div><dt>具体读者</dt><dd>{task.reader}</dd></div><div><dt>当时的情境</dt><dd>{task.scene}</dd></div>
          <div><dt>要做的决定</dt><dd>{task.decision}</dd></div><div><dt>可回答范围</dt><dd>{task.scope}</dd></div>
        </dl>}
      </>}
      {fields.map(([name, label, hint]) => <label hidden={reuse && name !== 'reason'} key={name}>{label}
        <textarea rows={2} required disabled={reuse && name !== 'reason'} name={name} maxLength={500} placeholder={hint}/>
      </label>)}
      <div><ActionButton type="submit" variant="ink" disabled={reuse && !task} busy={mutation.isPending}>确认并归题</ActionButton></div>
      {mutation.error && <InlineNotice>{failure(mutation.error)}</InlineNotice>}
    </form>}
  </details>;
}
