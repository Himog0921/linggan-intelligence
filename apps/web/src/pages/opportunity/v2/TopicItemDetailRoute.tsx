import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { ActionButton } from '../../../shared/ActionButton';
import { authorOrUnknown, formatCountBoundary, humanMoment } from '../../../shared/formatting';
import { opportunityV2ErrorMessage, readV2ErrorCode, readV2ItemDetail } from './api';
import { CorrectionLine, OpportunityBadge, PickActions, PickStatusBadge } from './OpportunityCards';
import { OpportunityCommands } from './OpportunityCommands';
import { useOpportunityCommands } from './commandContext';
import { HistoryPanel } from './OpportunityDetailHistory';
import { opportunityV2Link, opportunityWorkLink } from './routes';
import type { TopicItemDetail, TopicSourceKind } from './types';
import {
  formatClaimOwners,
  formatPercent,
  formatRatioPercent,
  metaBool,
  metaNumber,
  metaString,
  safeHttpUrl,
  sourceKindLabels,
  sourceKindShortLabels,
  sourceKindTones,
  whyBackfill,
} from './why';
import styles from './OpportunityV2Detail.module.css';

function OwnHitBody({ detail }: { detail: Record<string, unknown> }) {
  const views = metaNumber(detail, 'views');
  const ctr = metaNumber(detail, 'coverClickRate');
  const likes = metaNumber(detail, 'likes');
  const collects = metaNumber(detail, 'collects');
  const comments = metaNumber(detail, 'comments');
  const accountName = metaString(detail, 'accountName');
  const publishedAt = metaString(detail, 'publishedAt');
  const publicationUrl = metaString(detail, 'publicationUrl');
  const safePublicationUrl = safeHttpUrl(publicationUrl);
  const body = metaString(detail, 'body');
  const lens = typeof detail.lens === 'object' && detail.lens !== null ? (detail.lens as Record<string, unknown>) : null;
  const viewsBoundary = formatCountBoundary(views);
  const likesBoundary = formatCountBoundary(likes);
  const collectsBoundary = formatCountBoundary(collects);
  const commentsBoundary = formatCountBoundary(comments);

  return <div className={styles.mainCol}>
    <div className={styles.readouts} role="group" aria-label="我方爆款关键指标">
      <div className={styles.metricCell}><strong title={viewsBoundary.exact ?? undefined}>{viewsBoundary.display}</strong><span>浏览量</span></div>
      <div className={styles.metricCell}><strong>{formatPercent(ctr)}</strong><span>封面点击率</span></div>
      <div className={styles.metricCell}><strong title={likesBoundary.exact ?? undefined}>{likesBoundary.display}</strong><span>点赞</span></div>
      <div className={styles.metricCell}><strong title={collectsBoundary.exact ?? undefined}>{collectsBoundary.display}</strong><span>收藏</span></div>
      <div className={styles.metricCell}><strong title={commentsBoundary.exact ?? undefined}>{commentsBoundary.display}</strong><span>评论</span></div>
    </div>
    <section className={styles.panel}>
      <h2>来源档案</h2>
      <dl className={styles.reasons}>
        <div><dt>发布账号</dt><dd>{authorOrUnknown(accountName)}</dd></div>
        <div><dt>发布时间</dt><dd>{publishedAt ? <time dateTime={publishedAt}>{humanMoment(publishedAt)}</time> : <span>—</span>}</dd></div>
        {publicationUrl ? <div><dt>原帖链接</dt><dd>{safePublicationUrl ? <a href={safePublicationUrl} target="_blank" rel="noreferrer">{publicationUrl}</a> : <span>{publicationUrl}</span>}</dd></div> : null}
        {lens ? <div>
          <dt>内容结构标签</dt>
          <dd>{[metaString(lens, 'situation'), metaString(lens, 'moment'), metaString(lens, 'offer'), metaString(lens, 'audience')].filter(Boolean).join(' · ') || '—'}</dd>
        </div> : null}
      </dl>
      {body ? <div className={styles.sourceBody}><h3>正文内容</h3><p>{body}</p></div> : null}
    </section>
  </div>;
}

function ExternalHitBody({ detail, domain, hideAdminLinks }: { detail: Record<string, unknown>; domain: string; hideAdminLinks: boolean }) {
  const likes = metaNumber(detail, 'likes');
  const comments = metaNumber(detail, 'comments');
  const collects = metaNumber(detail, 'collects');
  const ratio = metaNumber(detail, 'commentToLikeRatio');
  const creatorName = metaString(detail, 'creatorName');
  const publishedAt = metaString(detail, 'publishedAt');
  const body = metaString(detail, 'body');
  const workRef = metaString(detail, 'workRef');
  const hasUnderstanding = metaBool(detail, 'hasUnderstanding');
  const summary = metaString(detail, 'understandingSummary');
  const keyPoints = Array.isArray(detail.keyPoints)
    ? detail.keyPoints.filter((item): item is string => typeof item === 'string' && item.trim().length > 0)
    : [];

  const likesBoundary = formatCountBoundary(likes);
  const commentsBoundary = formatCountBoundary(comments);
  const collectsBoundary = formatCountBoundary(collects);

  return <div className={styles.mainCol}>
    <div className={styles.readouts} role="group" aria-label="外部爆款关键指标">
      <div className={styles.metricCell}><strong title={likesBoundary.exact ?? undefined}>{likesBoundary.display}</strong><span>点赞</span></div>
      <div className={styles.metricCell}><strong title={commentsBoundary.exact ?? undefined}>{commentsBoundary.display}</strong><span>评论</span></div>
      <div className={styles.metricCell}><strong title={collectsBoundary.exact ?? undefined}>{collectsBoundary.display}</strong><span>收藏</span></div>
      <div className={styles.metricCell}><strong>{formatRatioPercent(ratio)}</strong><span>评赞比</span></div>
    </div>
    <section className={styles.panel}>
      <h2>作品拆解与来源</h2>
      <dl className={styles.reasons}>
        <div><dt>原作者</dt><dd>{authorOrUnknown(creatorName)}</dd></div>
        <div><dt>发布时间</dt><dd>{publishedAt ? <time dateTime={publishedAt}>{humanMoment(publishedAt)}</time> : <span>—</span>}</dd></div>
        <div><dt>内容理解状态</dt><dd>{hasUnderstanding ? 'L1 内容理解已完成' : '尚未完成 L1 内容理解'}</dd></div>
        {summary ? <div><dt>核心摘要</dt><dd>{summary}</dd></div> : null}
        {workRef && !hideAdminLinks ? <div><dt>证据库档案</dt><dd><Link to={opportunityWorkLink(domain, workRef)}>前往证据库查看完整材料</Link></dd></div> : null}
      </dl>
      {keyPoints.length > 0 ? <div className={styles.sourceBody}>
        <h3>提炼要点</h3>
        <ul>{keyPoints.map((point, index) => <li key={index}>{point}</li>)}</ul>
      </div> : null}
      {body ? <div className={styles.sourceBody}><h3>原帖正文</h3><p>{body}</p></div> : null}
    </section>
  </div>;
}

function ManualSeedBody({ detail }: { detail: Record<string, unknown> }) {
  const angle = metaString(detail, 'angle');
  const referenceUrl = metaString(detail, 'referenceUrl');
  const safeReferenceUrl = safeHttpUrl(referenceUrl);
  const note = metaString(detail, 'note');
  const priorityWeek = metaString(detail, 'priorityWeek');
  const createdByName = metaString(detail, 'createdByName');
  const createdAt = metaString(detail, 'createdAt');

  return <div className={styles.mainCol}>
    <section className={styles.panel}>
      <h2>人工加塞详情</h2>
      <dl className={styles.reasons}>
        <div><dt>切入角度</dt><dd>{angle ?? '未填写'}</dd></div>
        <div><dt>优先排入周次</dt><dd>{priorityWeek ?? '待下轮自动排入'}</dd></div>
        <div><dt>创建人</dt><dd>{createdByName ?? '—'}</dd></div>
        <div><dt>创建时间</dt><dd>{createdAt ? <time dateTime={createdAt}>{humanMoment(createdAt)}</time> : <span>—</span>}</dd></div>
        {referenceUrl ? <div><dt>参考链接</dt><dd>{safeReferenceUrl ? <a href={safeReferenceUrl} target="_blank" rel="noreferrer">{referenceUrl}</a> : <span>{referenceUrl}</span>}</dd></div> : null}
        {note ? <div><dt>备注说明</dt><dd>{note}</dd></div> : null}
      </dl>
    </section>
  </div>;
}

function ItemDecisionAside({ data, domain }: { data: TopicItemDetail; domain: string }) {
  const notice = useOpportunityCommands()?.notice ?? null;
  const pick = data.pick;
  const backfill = pick ? whyBackfill(pick.why.backfill) : null;

  return <aside className={styles.decision} data-expanded="true" aria-label="选题决策">
    <section className={styles.decisionHead} aria-label="状态与操作">
      <p className={styles.row}>
        {pick ? <PickStatusBadge status={pick.status} /> : <OpportunityBadge tone="unknown">该周未入选</OpportunityBadge>}
        {pick?.backfill ? <OpportunityBadge tone="warning">递补</OpportunityBadge> : null}
        {pick?.fallbackFrom ? <OpportunityBadge tone="unknown">{`替补 ${sourceKindShortLabels[pick.fallbackFrom]} 缺口`}</OpportunityBadge> : null}
        {pick && formatClaimOwners(pick) ? <span>已领取 {formatClaimOwners(pick)}</span> : null}
      </p>
      {pick ? <CorrectionLine card={pick} className={styles.correction} /> : null}
      {pick?.actions.some(action => action !== 'undo') ? <PickActions card={pick} domain={domain} /> : null}
      {notice}
      {backfill ? <p className={styles.muted}>{backfill}</p> : null}
    </section>
    <div className={styles.decisionBody}>
      <section className={styles.decisionBlock}>
        <h2>历次入选记录</h2>
        <HistoryPanel history={data.history} />
      </section>
    </div>
  </aside>;
}

export function TopicItemDetailRoute({ domain, sourceKind, sourceRef, week, hideAdminLinks = false }: {
  domain: string;
  sourceKind: Exclude<TopicSourceKind, 'comment_problem'>;
  sourceRef: string;
  week: string;
  hideAdminLinks?: boolean;
}) {
  const query = useQuery({
    queryKey: ['opportunity', 'v2', 'item-detail', domain, sourceKind, sourceRef, week],
    queryFn: ({ signal }) => readV2ItemDetail(domain, sourceKind, sourceRef, week, signal),
    refetchOnWindowFocus: true,
    retry: false,
    gcTime: 0,
  });

  const data = query.data;
  const content = readV2ErrorCode(query.error) === 'problem_not_found'
    ? <p role="alert">这条选题的详情已不可查看，来源可能已撤回或失效。</p>
    : query.isError ? <div role="alert">
        <p>{opportunityV2ErrorMessage(query.error)}</p>
        <ActionButton onClick={() => void query.refetch()}>重试</ActionButton>
      </div>
    : data ? <>
        <header className={styles.head}>
          <h1>{data.title}</h1>
          <p className={styles.headMeta}>
            <OpportunityBadge tone={sourceKindTones[data.sourceKind]}>{sourceKindLabels[data.sourceKind]}</OpportunityBadge>
            <span>周次 {data.week}</span>
            <span>{data.data.asOf ? `数据截至 ${humanMoment(data.data.asOf)}` : '数据时间 —'}</span>
          </p>
        </header>
        <div className={styles.detail}>
          {data.sourceKind === 'own_hit' ? <OwnHitBody detail={data.detail} />
            : data.sourceKind === 'external_hit' ? <ExternalHitBody detail={data.detail} domain={domain} hideAdminLinks={hideAdminLinks} />
            : <ManualSeedBody detail={data.detail} />}
          <ItemDecisionAside data={data} domain={domain} />
        </div>
      </>
    : <p role="status">正在读取选题详情…</p>;

  return <section className={styles.page}>
    <Link className={styles.back} to={opportunityV2Link(domain, week)}>返回选题池首页</Link>
    {data ? <OpportunityCommands key={data.week} domain={domain} week={data.week} surface={data} readFailed={query.isError} hideAdminLinks={hideAdminLinks}>
      {content}
    </OpportunityCommands> : content}
  </section>;
}
