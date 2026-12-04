import { useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Link } from 'react-router';
import { readCard, readEvidence, type Card, type AuthorMention, type EvidenceKind, type Voice } from './opportunityApi';
import { Metric, QualityFlags } from './presentation';
import { problemStatusLabel, readableError, supplyLabel } from './labels';
import styles from './Opportunity.module.css';

const triggerLabels: Record<string, string> = { manual: '手动', scheduled: '定时', incremental: '增量', unknown: '未知' };

function VoiceItem({ voice, domain, flags, showSource = false }: { voice: Voice; domain: string; flags: readonly string[]; showSource?: boolean }) {
  const comment = `/corpus/comments?${new URLSearchParams({ domain, view: 'comments', detail: 'comment', commentWorkRef: voice.commentRef.contentRef, commentExternalId: voice.commentRef.commentExternalId })}`;
  const protocol = voice.collectionProtocol;
  return <li className={styles.voice}>
    <blockquote>{voice.tombstone ? '来源已撤回：原文不再展示，保留引用记录' : voice.text ?? '原声不可用'}</blockquote>
    {!voice.tombstone ? <div className={styles.voiceMeta}>点赞 <Metric value={voice.likes} flags={flags} /> · <Link to={comment}>查看原声上下文</Link></div> : null}
    {showSource && !voice.tombstone ? <details className={styles.voiceMeta}><summary>采集来源</summary>
      {protocol ? <p>首次入档协议 {protocol.version} · {protocol.sortMode === 'platform_default' ? '平台默认排序' : '排序未确认'} · {protocol.singleRunLimit === undefined ? '单次上限未记录' : protocol.singleRunLimit === null ? '未设单次上限' : `单次上限 ${protocol.singleRunLimit} 条`} · {triggerLabels[protocol.triggerSource ?? 'unknown'] ?? '未知'}采集</p>
        : <p>首次入档记录未包含采集协议。</p>}
    </details> : null}
  </li>;
}

function AuthorLine({ author }: { author: AuthorMention }) {
  return <li className={styles.creator}>
    <strong>{author.name ?? '姓名未知'}</strong>
    <span className={styles.creatorCount}><Metric value={author.mentioners} flags={[]} /> 人提及 · <Metric value={author.works} flags={[]} /> 篇作品</span>
  </li>;
}

function useEvidence(card: Card, domain: string, refreshCard: () => void, onEvidenceFailure: () => void) {
  const queryClient = useQueryClient();
  const [kind, setKind] = useState<EvidenceKind | null>(null);
  const [cursors, setCursors] = useState<(string | null)[]>([null]);
  const cursor = cursors.at(-1) ?? null;
  const query = useQuery({ queryKey: ['opportunity', 'evidence', domain, card.problem.id, card.asOf, kind, cursor],
    queryFn: async ({ signal }) => {
      try { return await readEvidence(domain, card.problem.id, kind ?? 'comments', cursor, signal); }
      catch (error) { if (!signal.aborted) onEvidenceFailure(); throw error; }
    }, enabled: kind !== null,
    gcTime: 0, refetchOnWindowFocus: true });
  const changeKind = (next: EvidenceKind) => { setKind(next); setCursors([null]); };
  const restart = () => { if (cursor === null) void query.refetch(); else setCursors([null]); };
  const refreshMismatchedCard = () => {
    onEvidenceFailure();
    setKind(null); setCursors([null]);
    queryClient.removeQueries({ queryKey: ['opportunity', 'evidence', domain, card.problem.id] });
    refreshCard();
  };
  return { kind, cursors, setCursors, query, changeKind, restart, refreshMismatchedCard };
}

function EvidencePanel({ card, domain, evidence }: { card: Card; domain: string; evidence: ReturnType<typeof useEvidence> }) {
  const { kind, cursors, setCursors, query, changeKind, restart, refreshMismatchedCard } = evidence;
  return <section className={styles.section} aria-labelledby="evidence-title"><h2 id="evidence-title">判断与依据</h2>
    <p>供给尚未评估。可查看这张卡片关联的评论、作品和作者依据。</p>
    <div className={styles.evidenceTabs} role="group" aria-label="依据类型">{([['comments', '评论依据'], ['works', '作品依据'], ['creators', '作者依据']] as const).map(([value, label]) => <button type="button" key={value} aria-pressed={kind === value} disabled={value === 'creators' && !card.evidenceSummary} onClick={() => changeKind(value)}>{label}</button>)}</div>
    {kind === null ? <p className={styles.muted}>选择一种依据后读取。</p> : query.isPending || query.isFetching ? <p role="status">正在读取依据…</p> : query.isError ? <div role="alert"><p>{readableError(query.error)}</p><button type="button" onClick={restart}>从第一页重新读取</button></div> : query.data.cardAsOf !== card.asOf ? <div role="alert"><p>卡片已更新，请重新读取后查看依据。</p><button type="button" onClick={refreshMismatchedCard}>重新读取卡片</button></div> : <>
      <p className={styles.muted}>卡片计算于 {query.data.cardAsOf}（UTC）；依据读取于 {query.data.page.asOf}（UTC）。</p>
      {!query.data.items.length ? <p>当前没有可读取的{kind === 'comments' ? '评论' : kind === 'works' ? '作品' : '作者'}依据。</p> : <ul className={styles.evidenceList}>{query.data.items.map((item, index) => {
        if ('commentRef' in item) return <VoiceItem key={`${item.commentRef.contentRef}:${item.commentRef.commentExternalId}`} voice={item} domain={domain} flags={[]} showSource />;
        if ('creatorId' in item) return <AuthorLine key={item.creatorId} author={item} />;
        const href = `/corpus/evidence?${new URLSearchParams({ domain, work: item.workId })}`;
        return <li key={`${item.workId}:${index}`}><Link to={href}>查看关联作品</Link> <span className={styles.muted}>依据：评论提及；不代表已判断供给。</span></li>;
      })}</ul>}
      <div className={styles.pagination}><button type="button" disabled={cursors.length === 1} onClick={() => setCursors(old => old.slice(0, -1))}>上一页</button><button type="button" disabled={!query.data.page.hasMore} onClick={() => { const next = query.data.page.nextCursor; if (next) setCursors(old => [...old, next]); }}>下一页</button></div>
    </>}
  </section>;
}

function CardContent({ card, domain, home, refreshCard, onEvidenceFailure }: { card: Card; domain: string; home: string; refreshCard: () => void; onEvidenceFailure: () => void }) {
  const evidence = useEvidence(card, domain, refreshCard, onEvidenceFailure);
  const voicesVisible = evidence.kind === null || (!evidence.query.isPending && !evidence.query.isFetching && !evidence.query.isError && evidence.query.data?.cardAsOf === card.asOf);
  const summary = card.evidenceSummary;
  const statusFlags = card.flags.filter(flag => flag === 'stale_read_model');
  return <>
    <header className={styles.header}><div><Link to={home}>← 返回机会首页</Link><h1>{card.problem.statement}</h1><p>{summary ? problemStatusLabel(summary.problemStatus) : '证据待生成'} · 卡片计算于 {card.asOf}（UTC） · 分类版本 {card.versions.taxonomy} · 指标版本 {card.versions.metricDef}</p></div></header>
    {card.problem.redirectedFrom ? <p className={styles.notice}>原问题已合并，当前显示合并后的问题。</p> : null}
    <QualityFlags flags={statusFlags} />
    <dl className={styles.metrics}>
      <div><dt>累计提及人数</dt><dd><Metric value={card.demand.mentionersTotal} flags={statusFlags} /></dd></div>
      <div><dt>涉及作品</dt><dd><Metric value={summary?.works ?? null} flags={statusFlags} /></dd></div>
    </dl>
    <div className={styles.columns}>
      <section className={styles.column}><h2>需求</h2><p className={styles.muted}>{card.demand.importance.status === 'not_calibrated' ? '重要性未校准' : '重要性已校准'}</p>
        <h3>代表原声</h3>{!voicesVisible ? <p className={styles.muted}>正在核对来源，原声暂不展示。</p> : card.demand.sampleVoices.length ? <ul className={styles.evidenceList}>{card.demand.sampleVoices.map(voice => <VoiceItem key={`${voice.commentRef.contentRef}:${voice.commentRef.commentExternalId}`} voice={voice} domain={domain} flags={statusFlags} />)}</ul> : <p className={styles.muted}>当前没有可展示的代表原声。</p>}
        <h3>用户办法</h3>{card.demand.userMethods.status === 'unavailable' ? <p className={styles.muted}>暂不可用：目前无法证明办法与该问题的归属。</p> : <ul>{card.demand.userMethods.items.map(item => <li key={item.label}>{item.label} · 提及人数 <Metric value={item.mentioners} flags={statusFlags} /></li>)}</ul>}
      </section>
      <section className={styles.column}><h2>供给</h2><p className={styles.supply}>{supplyLabel(card.supply.state)}</p>{card.supply.state === 'not_evaluated' ? <p className={styles.muted}>尚未开展作品供给判断。</p> : <p className={styles.muted}>{card.supply.judgmentStatus === 'ai_suggested' ? 'AI 建议' : card.supply.judgmentStatus === 'verified' ? '已复核' : '判断状态未知'}</p>}</section>
      <section className={styles.column}><h2>有提及的作者</h2>
        {summary === null ? <p className={styles.muted}>作者依据待生成。</p> : summary.authors.length === 0 ? <p className={styles.muted}>现有证据暂无可归属的作者。</p>
          : <ul className={styles.creators}>{summary.authors.map(author => <AuthorLine key={author.creatorId} author={author} />)}</ul>}
      </section>
    </div>
    <EvidencePanel card={card} domain={domain} evidence={evidence} />
    <section className={styles.section}><h2>依据与局限</h2><p>累计人数按可识别的评论者去重。涉及作品来自符合资格的提及记录。评论只代表已观察到的留言。</p>{card.exclusions.length ? <details><summary>查看资格排除</summary><ul>{card.exclusions.map(item => <li key={item.reason}>{item.reason}：<Metric value={item.comments} flags={card.flags} /> 条评论</li>)}</ul></details> : null}</section>
  </>;
}

export function OpportunityDetail({ domain, problem, home }: { domain: string; problem: string; home: string }) {
  const [evidenceUnavailable, setEvidenceUnavailable] = useState(false);
  const query = useQuery({ queryKey: ['opportunity', 'card', domain, problem], queryFn: ({ signal }) => readCard(domain, problem, signal), gcTime: 0, refetchOnWindowFocus: true });
  const refreshCard = () => { void query.refetch().then(result => { if (result.isSuccess) setEvidenceUnavailable(false); }); };
  if (query.isPending || query.isFetching) return <p role="status">正在读取机会卡…</p>;
  if (query.isError) return <div role="alert"><p>{readableError(query.error)}</p><button type="button" onClick={refreshCard}>重试</button> <Link to={home}>返回机会首页</Link></div>;
  if (evidenceUnavailable) return <div role="alert"><p>依据未能确认，已隐藏原声。请重新读取卡片。</p><button type="button" onClick={refreshCard}>重新读取卡片</button> <Link to={home}>返回机会首页</Link></div>;
  return <CardContent card={query.data} domain={domain} home={home} refreshCard={refreshCard} onEvidenceFailure={() => setEvidenceUnavailable(true)} />;
}
