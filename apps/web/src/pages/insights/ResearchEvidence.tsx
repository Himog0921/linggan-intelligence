import { useLayoutEffect, useRef } from 'react';
import { useQuery } from '@tanstack/react-query';
import { ActionButton } from '../../shared/ActionButton';
import { InlineNotice } from '../../shared/InlineNotice';
import { status } from './api';
import { Frame, Moment } from './Notes';
import { readResearchEvidence, researchImageUrl, type Evidence } from './researchApi';
import s from './Research.module.css';

const kinds = { title: '标题原文', body: '正文原文', comment: '评论原话', image: '来源原图', transcript: '视频转录原文' };
const roles = { support: '支持', limit: '限制', counter: '反方', context: '语境', expression: '表达参照' };
const relations = {
  root: '独立评论', direct: '已核对直接回复关系', thread_only: '同一讨论串，暂时无法确认回复对象',
  waiting: '上文待补，暂时无法确认回复对象', unknown: '暂时无法确认回复对象',
};

function EvidenceContents({ evidence, profile, openSource }: {
  evidence: Evidence; profile: string; openSource: (profile: string) => void;
}) {
  const { text, image, sourceProfile, context, transcript } = evidence;
  const imageLabel = image?.purpose === 'cover' ? '来源封面'
    : image?.position != null ? `来源原图第 ${image.position} 张` : '来源原图';
  return <>
    <h5>{kinds[evidence.kind]}</h5>
    {text && <blockquote className={s.quote}>
      {text.before}<mark>{text.quote}</mark>{text.after}
    </blockquote>}
    {transcript && <p className={s.secondary}>转录第 {transcript.blockPosition} 段
      {transcript.startMs !== null && transcript.endMs !== null &&
        <> · {transcript.startMs / 1000} 秒至 {transcript.endMs / 1000} 秒</>}</p>}
    {image && sourceProfile && <div className={s.image}>
      <Frame url={researchImageUrl(sourceProfile, image.ref)} alt={imageLabel}
        failure="来源原图暂不可用"/>
      <p className={s.secondary}>{imageLabel}</p>
    </div>}
    {evidence.kind === 'comment' && <p className={s.secondary}>{relations[context?.state ?? 'unknown']}
      {context?.speaker === 'different' && ' · 不同说话人'}
      {context?.speaker === 'same' && ' · 同一说话人'}
      {context?.event === 'distinct' && ' · 分属不同事件'}
      {context?.event === 'same' && ' · 同一事件'}</p>}
    <p className={s.secondary}>来源版本 <span className={s.version}>{evidence.sourceVersion}</span><br/>
      记录 <Moment at={evidence.observedAt}/>{evidence.occurredAt && <> · 发生 <Moment at={evidence.occurredAt}/></>}
    </p>
    {evidence.contribution.length > 0 && <><h5>这条证据的用途</h5>
      <ul className={s.list}>{evidence.contribution.map(item =>
        <li key={item.key + item.role}>{roles[item.role]} · {item.use}</li>)}</ul>
    </>}
    {sourceProfile && sourceProfile !== profile && <ActionButton size="compact" variant="quiet"
      onClick={() => openSource(sourceProfile)}>查看来源原作</ActionButton>}
  </>;
}

export function ResearchEvidence({ id, scope, profile, revision, evidence, close, unavailable, openSource }: {
  id: string; scope: readonly [string, string]; profile: string; revision: string; evidence: string; close: () => void;
  unavailable: (error: Error) => void; openSource: (profile: string) => void;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => { heading.current?.focus(); }, []);
  const query = useQuery({
    queryKey: ['insights', 'research-evidence', ...scope, profile, revision, evidence],
    queryFn: ({ signal }) => readResearchEvidence(profile, revision, evidence, signal),
    gcTime: 0, retry: false, networkMode: 'always', refetchOnWindowFocus: false, refetchOnReconnect: false,
  });
  const code = status(query.error);
  useLayoutEffect(() => {
    if (query.error && [401, 403, 404, 409].some(value => value === code)) unavailable(query.error);
  }, [query.error, code, unavailable]);

  return <section id={id} className={s.evidence} aria-labelledby={id + '-title'}>
    <div className={s.line}>
      <h5 id={id + '-title'} ref={heading} tabIndex={-1}>证据回查</h5>
      <ActionButton size="compact" variant="quiet" onClick={close}>收起证据</ActionButton>
    </div>
    {query.isPending && <p className={s.secondary} role="status">正在核对证据…</p>}
    {query.isError && code === 422 && <p role="status">无法核对这条证据，请刷新研究。</p>}
    {query.isError && ![401, 403, 404, 409, 422].some(value => value === code) &&
      <InlineNotice tone="warning" action={<ActionButton size="compact" onClick={() => void query.refetch()}>重试证据</ActionButton>}>
        暂时无法读取证据。
      </InlineNotice>}
    {query.isSuccess && <EvidenceContents evidence={query.data} profile={profile} openSource={openSource}/>}
  </section>;
}
