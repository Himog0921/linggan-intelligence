import { useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { ActionButton } from '../../shared/ActionButton';
import { ActionFeedback } from '../../shared/ActionFeedback';
import { InlineNotice } from '../../shared/InlineNotice';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { LoadingState } from '../../shared/LoadingState';
import { authorOrUnknown, humanMoment } from '../../shared/formatting';
import * as api from './api';
import { covers, diagnoses, events, external, hooks, label, pct, performance, quantity, states, reason } from './model';
import { Bookmark, Drawer, Frame, Judgment, Metrics, Moment, type OriginalTarget, type Save } from './Notes';
import { WorkBasis, WorkMark, WorkMetric } from './WorkSemantics';
import { ResearchSection } from './ResearchSection';
import { MaterialSection } from './Materials';
import { CurrentWriting, PickWork, WritingSelectionBar } from './WritingEntry';
import s from './Discovery.module.css';

type Images = { urls: string[]; current: number; select: (index: number) => void; title: string };

function imageName(images: Images) {
  return images.title + ' · 第 ' + (images.current + 1) + ' 张';
}

function moveWithArrow(event: KeyboardEvent, images: Images) {
  const offset = event.key === 'ArrowLeft' ? -1 : event.key === 'ArrowRight' ? 1 : 0;
  if (!offset || images.urls.length < 2) return;
  event.preventDefault();
  images.select(Math.min(images.urls.length - 1, Math.max(0, images.current + offset)));
}

function GalleryControls({ images, children }: { images: Images; children?: ReactNode }) {
  const { current, urls, select } = images;
  return <div className={s.pager}>
    {urls.length > 1 && <ActionButton size="compact" aria-label="上一张" disabled={current === 0} onClick={() => select(current - 1)}>
      <IntelligenceIcon name="prev" size={16}/>
    </ActionButton>}
    <div className={s.galleryTools}>
      {urls.length > 1 && <span aria-live="polite">{current + 1} / {urls.length}</span>}
      {children}
    </div>
    {urls.length > 1 && <ActionButton size="compact" aria-label="下一张" disabled={current === urls.length - 1} onClick={() => select(current + 1)}>
      <IntelligenceIcon name="next" size={16}/>
    </ActionButton>}
  </div>;
}

function Lightbox({ images, close }: { images: Images; close: () => void }) {
  const button = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => { button.current?.focus(); }, []);
  const url = images.urls[images.current];
  return <section className={s.lightbox} aria-label="放大的原图" onKeyDown={event => moveWithArrow(event, images)}>
    <header className={s.lightboxHead}>
      <strong>原图</strong>
      <button type="button" className={s.close} ref={button} onClick={close} aria-label="关闭大图">
        <IntelligenceIcon name="close" size={24}/>
      </button>
    </header>
    <Frame key={url} url={url ?? null} alt={imageName(images)} failure="原图暂不可用"/>
    {images.urls.length > 1 && <GalleryControls images={images}/>}
  </section>;
}

function Gallery({ images, zoom }: { images: Images; zoom: (opener: HTMLButtonElement) => void }) {
  const { urls, current, select } = images;
  const rail = useRef<HTMLDivElement>(null);
  const active = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    const list = rail.current;
    const thumb = active.current;
    if (!list || !thumb) return;
    function reveal(list: HTMLDivElement, thumb: HTMLButtonElement) {
      if (thumb.offsetLeft < list.scrollLeft || thumb.offsetLeft + thumb.offsetWidth > list.scrollLeft + list.clientWidth) {
        list.scrollLeft = thumb.offsetLeft - (list.clientWidth - thumb.offsetWidth) / 2;
      }
    }
    const revealCurrent = () => reveal(list, thumb);
    revealCurrent();
    window.addEventListener('resize', revealCurrent);
    return () => window.removeEventListener('resize', revealCurrent);
  }, [current]);
  const url = urls[current];
  if (!url) return null;
  return <section className={s.gallery} aria-label="原作图片" onKeyDown={event => moveWithArrow(event, images)}>
    <Frame key={url} url={url} alt={imageName(images)} failure="原图暂不可用"/>
    <GalleryControls images={images}>
      <ActionButton size="compact" variant="quiet" aria-label={imageName(images) + '，放大原图'}
        onClick={event => zoom(event.currentTarget)}>
        <IntelligenceIcon name="zoom-in" size={16}/>放大原图
      </ActionButton>
    </GalleryControls>
    {urls.length > 1 && <div className={s.thumbnails} ref={rail} role="group" aria-label="图片缩略图">
      {urls.map((src, index) => <button key={src} type="button" ref={index === current ? active : undefined}
        aria-label={'查看第 ' + (index + 1) + ' 张'} aria-pressed={index === current} onClick={() => select(index)}>
        <img src={src} alt="" loading="lazy" decoding="async"/>
      </button>)}
    </div>}
  </section>;
}

const conditions = {
  data_pending: '赞、藏或平台总评存在缺项，暂缓分档。',
  hook_induced: '平台总评、抽检数量和诱发特征占比均达到判定线。',
  viral_allround: '点赞达到全能线，且收藏或平台总评达到对应判定线。',
  high_discussion: '平台总评达到高评线。抽检只代表已采样本。',
  high_save_utility: '收藏达到基础线，且藏赞比或收藏总量达到判定线。',
  like_breakout: '点赞达到突围线，前序类别均未命中。',
  regular_sample: '三项指标已知，前序类别均未命中。',
};
const metricStates = {
  KNOWN: '已知', UNKNOWN: '未知', NOT_VISIBLE: '不可见', NOT_OBSERVED: '未观测', PARSE_FAILED: '解析失败',
};
const channels = { detail: '详情', discovery: '发现' };
function LegacyBasis({ note }: { note: api.Detail }) {
  const { sample, matched, ratio, plan } = note;
  const multiple = new Set(Object.values(note.metrics).map(m => m?.source).filter(Boolean)).size > 1;
  return <>
    <p>{label(conditions, note.tier, '判定依据待核')} 规则版本 {note.rule ?? '待核'}</p>
    <p>依次核对数据完整性、诱发特征、爆款全能、平台高评、高藏干货、点赞突围，均未命中则为普通样本。</p>
    <h3>采用的观测{multiple && ' · 多次观测'}</h3>
    <p>最新观测 <Moment at={note.latest}/> · 上次实质变化 <Moment at={note.changed}/></p>
    <p>首次看到 <Moment at={note.firstSeen}/>{note.firstQualified && <> · 首次达标 <Moment at={note.firstQualified}/></>}</p>
    {Object.entries(note.metrics).map(([name, metric]) => <div key={name} className={s.metricRow}>
      <strong>{name} {quantity(metric?.value, true)}</strong>
      {metric ? <span>{label(channels, metric.channel?.toLowerCase(), '通道待核')} · {label(metricStates, metric.state)}
        <br/>观测 <Moment at={metric.observed}/> · 记录 <Moment at={metric.created}/>
        {metric.source && <small>来源编号 {metric.source}</small>}</span> : <span>观测待补</span>}
    </div>)}
    <h3>评论抽检</h3>
    <p>平台总评 {quantity(note.comments, true)}。{sample === null ? '样本数待核。' : sample === '0' ? '尚无可抽检样本。'
      : <>已检查 {quantity(sample, true)} 条{matched !== null && <>，其中 {quantity(matched, true)} 条符合诱发特征</>}{ratio !== null && '（' + pct(ratio) + '）'}。</>}
      {label(hooks, note.hook, '检查状态待核')}。{note.sampledAt && <>截至 <Moment at={note.sampledAt}/></>}</p>
    <p>{note.excluded !== null && <>未计入样本 {quantity(note.excluded, true)} 条。</>}
      {note.authorKnown === false && '作者身份未确认，未按作者自评计入命中。'}</p>
    <p>补采进度 · {plan ? label(states, plan.status) : '计划待核'}
      {plan?.target && <>，本轮目标新增 {plan.target} 条</>}
      {plan?.collected && <>，新采到 {plan.collected} 条</>}
      {plan?.next && <>，下次尝试 <Moment at={plan.next}/></>}
      {plan?.stop && <small>停止原因 {reason(plan.stop)}</small>}</p>
    <h3>研究资格</h3>
    <p>单篇研究{eligibility(note.a)} · 评论清洗{eligibility(note.b)}。{note.automatic && '该主类满足单篇自动研究条件。'}
      {note.b === false && sample === '0' && '当前没有可用于清洗的评论样本。'}
      登记只记录意向，不改变主类。</p>
    <h3>可见领域</h3>
    {note.domains.map(d => <p key={d.ref}>{d.name}{d.tier && ' · ' + label(external, d.tier)}
      {d.role === 'reference' && ' · 仅供表达参考'}</p>)}
  </>;
}
function eligibility(value: boolean | null) {
  return value === null ? '待核' : value ? '可进入' : '未获准';
}

function Review({ note }: { note: api.Detail }) {
  return <div className={s.review}>
    <h3>周会复盘</h3>
    {(note.workSummary?.evaluation?.diagnosis || note.diagnosis) &&
      <p>{label(diagnoses, note.workSummary?.evaluation?.diagnosis ?? note.diagnosis)}</p>}
    <dl>
      <dt>上次实质变化</dt><dd><Moment at={note.changed}/></dd>
      <dt>发布业务日</dt><dd>{note.publishedDay || '日期待核'}</dd>
      <dt>七日到期</dt><dd>{note.due || '日期待核'}</dd>
      <dt>阅读填报</dt><dd>{note.viewState === 'cleared' && '已清除 · '}{note.viewsAt ? humanMoment(note.viewsAt) : '时间待补'}</dd>
      <dt>点击填报</dt><dd>{note.ctrState === 'cleared' && '已清除 · '}{note.ctrState === 'legacy_percent' && '历史百分数 · '}{note.ctrState === 'PARSE_FAILED' && '记录异常 · '}{note.ctrAt ? humanMoment(note.ctrAt) : '时间待补'}</dd>
    </dl>
    {note.reasons.includes('read_pending') && <p>到期阅读待补</p>}
    {note.reasons.includes('ctr_pending') && <p>点击待补</p>}
    {note.reasons.includes('engagement_pending') && <p>阅读未达，互动待回采</p>}
    {note.actions.includes('publication') && note.publication?.startsWith('/ops/publications?') &&
      <a href={note.publication}>前往运营台账核对 <IntelligenceIcon name="external" size={16}/></a>}
  </div>;
}

function Reading({ note, focused, images, zoom }: {
  note: api.Detail; focused: boolean; images: Images; zoom: (opener: HTMLButtonElement) => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const basis = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    if (focused) basis.current?.focus();
  }, [focused]);
  const previous = note.previous;
  const body = note.body && Array.from(note.body);
  const current = note.own ? note.performance : note.tier;
  const tiers = note.own ? performance : external;
  return <>
    <header className={s.readingHead}>
      <h2>{note.title?.trim() || '标题待补'}</h2>
      <div className={s.byline}>
        {!note.own && <span className={s.author}>{authorOrUnknown(note.author)}</span>}
        {!note.domainName && <span>领域待核</span>}
        <span>发布 <Moment at={note.published || note.publishedDay}/></span>
        {!note.own && note.url?.startsWith('https://') &&
          <a href={note.url} target="_blank" rel="noreferrer">打开原始链接与讨论 <IntelligenceIcon name="external" size={16}/></a>}
      </div>
    </header>
    <div className={s.facts}>
      {note.workSummary
        ? <div className={s.metrics}>{(note.own ? ['views', 'ctr'] as const : ['likes', 'saves', 'comments'] as const)
          .map(metric => <WorkMetric key={metric} metric={metric} summary={note.workSummary} exact/>)}</div>
        : <Metrics note={note} exact/>}
      <div className={s.verdict}>
        {note.workSummary ? <>
          <WorkMark summary={note.workSummary}/>
          {note.own && <WorkMark summary={note.workSummary} dimension="cover"/>}
        </> : <Judgment note={note}/>}
        <span>{label(events, note.event)} <Moment at={note.eventTime}/></span>
      </div>
    </div>
    <Gallery images={images} zoom={zoom}/>
    {body ? <><p className={s.body}>{expanded || body.length <= 300 ? note.body : body.slice(0, 300).join('') + '…'}</p>
      {body.length > 300 && <ActionButton variant="quiet" aria-expanded={expanded}
        onClick={() => setExpanded(!expanded)}>{expanded ? '收起原文' : '展开原文'}</ActionButton>}</>
      : <p className={s.subtle}>暂无可读正文</p>}
    {previous && current && previous !== current &&
      <InlineNotice>判定已从“{label(tiers, previous)}”更新为“{label(tiers, current)}”。</InlineNotice>}
    {note.own && note.previousCover && note.coverTier && note.previousCover !== note.coverTier &&
      <InlineNotice>封面已从“{label(covers, note.previousCover)}”更新为“{label(covers, note.coverTier)}”。</InlineNotice>}
    <section className={s.explain} ref={basis} tabIndex={-1} aria-label="为什么入选">
      {(note.workSummary || !note.own) && <details open={focused || undefined}>
        <summary>为什么这样判</summary>
        {note.workSummary ? <WorkBasis summary={note.workSummary}/> : <LegacyBasis note={note}/>}
      </details>}
      {note.own && <Review note={note}/>}
    </section>
  </>;
}

export function Original({ id, domain, evaluation, save, feedback, close, lost, sync, openSource, openTopics, restoreReadingAt, target }: {
  id: string; domain: string; evaluation?: string; save: Save; feedback?: ReactNode; close: () => void;
  lost: (error: Error) => void; sync: (note: api.Note) => void; openSource: (profile: string) => void;
  openTopics?: (profile: string, readingAt: number) => void; restoreReadingAt?: number; target?: OriginalTarget;
}) {
  const client = useQueryClient();
  const reading = useRef<HTMLDivElement>(null);
  const [imageIndex, setImageIndex] = useState(0);
  const [imageOpener, setImageOpener] = useState<HTMLButtonElement | null>(null);
  function closeImage() {
    if (!imageOpener) return false;
    setImageOpener(null);
    requestAnimationFrame(() => imageOpener.focus({ preventScroll: true }));
    return true;
  }
  const materialEscapeRef = useRef<(() => boolean) | null>(null);
  const evidenceEscapeRef = useRef<(() => boolean) | null>(null);
  const query = useQuery({
    queryKey: ['insights', 'detail', id, domain, evaluation],
    queryFn: async ({ signal }) => {
      try { return await api.detail(id, evaluation, signal, domain); }
      catch (error) { if (error instanceof Error && api.revoked(error)) lost(error); throw error; }
    },
    networkMode: 'always', gcTime: 0, refetchInterval: 60000, refetchOnWindowFocus: true,
  });
  const note = api.revoked(query.error) ? undefined : query.data;
  const urls = [...new Set(note?.images.length ? note.images : note?.cover ? [note.cover] : [])];
  const images = { urls, current: Math.min(imageIndex, Math.max(0, urls.length - 1)), select: setImageIndex,
    title: note?.title?.trim() || '作品图片' };
  const action = useMutation({
    mutationFn: api.research, networkMode: 'always',
    onSuccess: async (request, submitted) => {
      // The receipt is authoritative even if the follow-up detail read fails.
      const actions = submitted.actions.map(name => {
        if (name === 'request_research' || name === 'cancel_research') {
          return request ? 'cancel_research' : 'request_research';
        }
        return name;
      });
      sync({ ...submitted, request, actions });
      const [result] = await Promise.all([
        query.refetch(),
        client.invalidateQueries({ queryKey: ['insights', 'research-brief'],
          predicate: item => item.queryKey[4] === submitted.ref && item.queryKey[3] === domain }),
      ]);
      if (result.isSuccess && submitted.ref === result.data.ref) sync(result.data);
    },
    onError: error => { if (api.revoked(error)) lost(error); },
  });
  const canReadContent = note && (!note.workSummary || note.workSummary.allowedUse === 'content');
  const research = note && !note.own && canReadContent && note.actions.includes(note.request ? 'cancel_research' : 'request_research');
  const pick = note && !query.isError && note.workSummary?.allowedUse !== 'unavailable';
  const topics = note && canReadContent && !note.own && openTopics;
  const footer = (pick || topics) && note ? <footer className={s.inspectorFooter} aria-label="原作操作">
    <div className={s.inspectorActions}>
      {pick && <div><PickWork note={note}/></div>}
      {topics && <ActionButton size="compact" onClick={() => topics(note.ref, reading.current?.scrollTop ?? 0)}>
        查看相关选题 <IntelligenceIcon name="next" size={16}/>
      </ActionButton>}
    </div>
  </footer> : undefined;
  return <Drawer inspector={{ reading, footer }} restoreTop={note ? restoreReadingAt : undefined} title={note?.own ? '周会复盘' : '原作'} source={note?.domainName} close={close}
    overlay={note && imageOpener && urls.length ? <Lightbox images={images} close={closeImage}/> : undefined}
    onEscape={() => closeImage() || evidenceEscapeRef.current?.() || materialEscapeRef.current?.() || false} actions={note && <>
    <Bookmark note={note} save={save}/>
    {research && <ActionButton variant={note.request ? 'outline' : 'ink'} busy={action.isPending}
      disabled={query.isError || api.status(action.error) === 409} onClick={() => action.mutate(note)}>
      {note.request ? '撤回登记' : '登记研究'}
    </ActionButton>}
  </>}>
    {feedback}
    {action.isError && <div className={s.feedback}><ActionFeedback state={api.status(action.error) ? 'rejected' : 'unconfirmed'}
      action={<ActionButton busy={query.isFetching} onClick={async () => {
        const result = await query.refetch();
        if (result.isSuccess) { sync(result.data); action.reset(); }
      }}>刷新核对</ActionButton>}>
      {api.failure(action.error)}
    </ActionFeedback></div>}
    <LoadingState phase={query.isPending ? 'initial' : query.isError ? 'stale_error' : 'ready'}
      subject="原作" error={api.failure(query.error)} retainsOld={!!note}
      action={<ActionButton onClick={() => void query.refetch()}>重试</ActionButton>}>
      {note && <>
        <Reading note={note} focused={target?.section === 'basis'} images={images} zoom={setImageOpener}/>
        {note.workSummary?.allowedUse === 'expression_only' && <p className={s.subtle}>本作仅供表达参考，不能作为选题依据。</p>}
        {!note.own && <ResearchSection domain={domain} note={note} lost={lost} openSource={openSource}
          target={target?.section === 'borrow' ? target : undefined}
          recheckOriginal={async () => {
            const result = await query.refetch({ cancelRefetch: false });
            if (result.isSuccess) sync(result.data);
            return result;
          }} evidenceEscapeRef={evidenceEscapeRef}/>}
        {!note.own && canReadContent && <MaterialSection domain={note.domain} profile={note.ref} lost={lost} openSource={openSource}
          escapeRef={materialEscapeRef}/>}
        <CurrentWriting/>
        <WritingSelectionBar insideOriginal/>
        {action.isSuccess && action.data && note.request === action.data &&
          <ActionFeedback state="accepted">已登记研究</ActionFeedback>}
        {action.isSuccess && action.variables.request && !note.request &&
          <ActionFeedback state="applied">已撤回本人的研究登记</ActionFeedback>}
      </>}
    </LoadingState>
  </Drawer>;
}
