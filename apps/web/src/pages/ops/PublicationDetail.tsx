import { PersonName } from "./PersonName";
import { useEffect, useState, type CSSProperties } from 'react';
import { createPortal } from 'react-dom';
import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { formatCountBoundary, humanMoment } from '../../shared/formatting';
import { readRevision } from '../workbench/workbenchApi';
import * as api from './api';
import * as f from './format';
import { repairLabel } from "./syncSelection";
import { c } from './styles';
import { CoverClickRate, Dialog, External, Status, Tag } from './ui';

export type PublicationCreationLink = {
  linkRef: string;
  workId: string;
  revisionId: string;
};

export type PublicationAuthorAction = {
  label: '补全账号主页' | '重试这条发布';
  run: () => void;
};

export function PublicationDetail({ review, datePending, detail, isAdmin, snapshotLinks, close, editData, correctLink, authorAction }: {
  review?: React.ReactNode;
  datePending?: boolean;
  detail: api.Publication;
  isAdmin: boolean;
  snapshotLinks?: PublicationCreationLink[];
  close: () => void;
  editData?: () => void;
  correctLink?: () => void;
  authorAction?: PublicationAuthorAction;
}) {
  const [previewOpen, setPreviewOpen] = useState(false);
  const [viewRevision, setViewRevision] = useState(false);
  const creation = detail.creation;
  const issue = repairLabel(detail.sync.issue);
  const differences = comparedFields(detail);
  const authorMismatch = detail.sync.state === 'author_mismatch';
  const unavailable = detail.sync.state === 'detail_page_unavailable';
  const missingAuthor = detail.sync.decisionCode === api.missingSyncAuthorCode;
  const expiredAuthorization = detail.sync.decisionCode === f.expiredSyncAuthorizationCode;
  const syncLabel = missingAuthor ? '缺少作者身份'
    : expiredAuthorization ? f.expiredSyncAuthorizationLabel : f.syncLabels[detail.sync.state];
  // The lens uses frozen membership and counts, while the ledger fields are read live.
  // Require the same immutable link, including when an unlink is followed by a re-link.
  const snapshotMatch = snapshotLinks === undefined || (creation && snapshotLinks.some(link =>
    link.linkRef === creation.linkRef && link.workId === creation.workId && link.revisionId === creation.revisionId));
  const canViewRevision = isAdmin && creation && snapshotMatch;
  const revisionLabel = creation?.registeredWithDraft ? '登记时稿件' : '关联时稿件';

  const needsAttention = !!issue || differences.length > 0 || authorMismatch || missingAuthor || expiredAuthorization || unavailable || conflictingFields(detail.fieldAdoption).length > 0;
  const syncDetails = (
    <details className={c('ops-detail-status')} open={needsAttention} data-attention={needsAttention}>
      <summary>登记与采集状态 {issue ? <Tag tone="warning">{issue}</Tag> : authorMismatch ? <Tag tone="danger">作者不匹配</Tag> : missingAuthor ? authorAction?.label === '重试这条发布' ? <Tag>主页已补，可重试</Tag> : <Tag tone="warning">缺少作者身份</Tag> : unavailable ? <Tag tone="warning">{syncLabel}</Tag> : <MediaTag media={detail.media} />}</summary>
      {issue ? <div className={c('ops-link-correction')}>
        <p>{detail.sync.issue === "ops_sync_duplicate_note"
          ? "该笔记已有更早的登记。请核对本条原笔记，重复记录不计入概览。"
          : detail.sync.issue === "ops_sync_execution_locator_unavailable"
            ? "请打开原笔记并复制带签名的完整分享链接。短链或仅有笔记编号的链接可以登记，暂时不能同步。"
            : "平台已拒绝旧地址。请打开原笔记，重新分享并复制完整链接。"}</p>
        {correctLink ? <ActionButton onClick={correctLink}>修改链接</ActionButton> : null}
      </div> : null}
      {authorMismatch && !issue ? <div className={c('ops-link-correction')}>
        <p>登记账号为「{detail.account?.name ?? '未知'}」。
          {detail.sync.observedAuthor ? `实际作者为「${detail.sync.observedAuthor}」。` : '采集核验发现笔记属于其他账号。'}
          请核对登记账号和发布链接，改正后重新同步。</p>
        {correctLink ? <ActionButton onClick={correctLink}>修改链接</ActionButton> : null}
      </div> : null}
      {missingAuthor && !issue ? <div className={c('ops-link-correction')}>
        <p>{authorAction?.label === '重试这条发布'
          ? '账号主页已补齐，可以重新提交这条发布。'
          : `请补全「${detail.account?.name ?? '登记账号'}」的${f.platformLabel[detail.platform]}主页，再同步这条发布。`}</p>
        {authorAction ? <ActionButton onClick={authorAction.run}>{authorAction.label}</ActionButton> : null}
      </div> : null}
      {expiredAuthorization && <p>{f.expiredSyncAuthorizationDetail}</p>}
      {detail.sync.submittedAt ? <p className={c('ops-note')}>
        最新同步 {syncLabel} · <time dateTime={detail.sync.submittedAt}>{humanMoment(detail.sync.submittedAt)}</time>
      </p> : null}
      {detail.sync.lastProjectedAt ? <p className={c('ops-note')}>
        上次成功回写 <time dateTime={detail.sync.lastProjectedAt}>{humanMoment(detail.sync.lastProjectedAt)}</time>
      </p> : null}
      <p className={c('ops-note')}>{detail.source === 'native' ? '运营台账登记' : '工作台历史迁入'} · {detail.sync.state === 'detail_page_unavailable'
        ? f.visibilityGuidance : detail.sync.state === 'material_projected' ? '本次笔记作者已核对' : '本次未核验发布状态'}</p>
      {detail.sync.publicationTimeText && <p className={c('ops-note')}>抖音页面显示的发布时间 · {detail.sync.publicationTimeText}（仅核对日期）</p>}
      {detail.cover.previous && <p className={c('ops-note')}>上次预览 · 当前图片来自上一次成功同步</p>}
      {differences.length > 0 && <div className={c('ops-field-comparison')}>
        <table aria-label="台账与平台差异">
          <thead><tr><th>待核对项</th><th>当前采用</th><th>平台观察</th></tr></thead>
          <tbody>{differences.map(row => <tr key={row.name}>
            <th scope="row">{row.name}</th><td>{row.current}</td><td>{row.observed}</td>
          </tr>)}</tbody>
        </table>
        <p className={c('ops-note')}>保留登记日期和手填值
          {detail.sync.platformObservedAt && <> · 采集于 {humanMoment(detail.sync.platformObservedAt)}</>}
        </p>
      </div>}
      {isAdmin ? <HistoricalOwnerTag publication={detail} /> : null}
      <p className={c('ops-note')}>{mediaLabels[detail.media.state]}{detail.media.observed ? `（已观察 ${detail.media.observed}，本地可用 ${detail.media.available}，失败 ${detail.media.failed}，当前不可用 ${detail.media.unavailable}）` : ''}</p>
      <FieldAdoptionNotice adoption={detail.fieldAdoption} hasTimeText={!!detail.sync.publicationTimeText} />
      {detail.duplicates.length ? <p className={c('ops-note')}>合并的重复登记日期：{detail.duplicates.map(row => row.businessDate).join('、')}</p> : null}
    </details>
  );

  return <>
    <Dialog label="发布记录详情" className="ops-publication-detail" outsideClose onClose={close}>
      <header className={c('ops-detail-head')}>
        <div className={c('ops-detail-identity')}>
          <h2>{viewRevision ? revisionLabel : detail.title || '无标题发布记录'}</h2>
          <div className={c('ops-detail-meta')}>
            {detail.businessDate && !datePending
              ? <time dateTime={detail.businessDate}>{detail.businessDate}</time> : <span>日期待核</span>}
            <span>{f.platformLabel[detail.platform]}</span>
            <span>{detail.account?.name || '账号未知'}</span>
            {detail.publisher ? <PersonName name={detail.publisher} memberRef={detail.publisherMemberRef} /> : null}
          </div>
          {canViewRevision ? <ActionButton className={c('ops-detail-revision')} variant="quiet" onClick={() => setViewRevision(!viewRevision)}>
            {viewRevision ? '返回发布记录详情' : `查看${revisionLabel}`}
          </ActionButton> : null}
        </div>
        <button type="button" className={c('ops-detail-close')} onClick={close} aria-label="关闭详情" title="关闭详情">
          <IntelligenceIcon name="close" size={20}/>
        </button>
      </header>
      <div className={c('ops-dialog-body')}>
        {viewRevision && canViewRevision ? <LinkedRevision workId={creation.workId} revisionId={creation.revisionId} /> : <>
          {snapshotLinks !== undefined ? <p className={c('ops-note')}>当前台账详情 · 看板指标取自快照</p> : null}
          {snapshotLinks !== undefined && !snapshotMatch ? <p className={c('ops-note')}>
            {snapshotLinks.length === 0 ? '此快照未记录稿件关联。' : '快照中的稿件关联在当前台账已不可用。'}
          </p> : null}
          <section aria-label="发布表现" className={c('ops-detail-performance')}>
            <dl className={c('ops-detail-facts')}>
              <div><dt>阅读量</dt><dd>{detail.views.state === 'value' ? f.count(detail.views.value).text : detail.views.state === 'pending' ? '待补' : '选填，未知'}</dd></div>
              <div><dt>封面点击率</dt><dd><CoverClickRate value={detail.coverClickRate} source={detail.coverClickRateSource} /></dd></div>
              <div><dt>点赞</dt><dd>{f.count(detail.likes).text}</dd></div>
              <div><dt>收藏</dt><dd>{f.count(detail.collects).text}</dd></div>
              <div><dt>评论</dt><dd>{f.count(detail.comments).text}</dd></div>
            </dl>
            {editData && <ActionButton size="compact" variant="ink" onClick={editData}>补填数据</ActionButton>}
          </section>
          {needsAttention && syncDetails}
          {review}
          <div className={c('ops-detail-content')} data-cover={detail.cover.available}>
            <section className={c('ops-detail-reading')}>
              <div className={c('ops-detail-reading-head')}>
                <h3>发布正文</h3>
                <External href={detail.url} title="原发布链接"><IntelligenceIcon name="external" size={16}/> 查看原发布链接</External>
              </div>
              <p className={c('ops-full-text', ...(detail.body ? [] : ['ops-note']))}>{detail.body ? publicationBody(detail.body, detail.platform) : '暂无正文'}</p>
              {snapshotLinks === undefined && creation ? <Link to={`/ops/creation?${new URLSearchParams({ domain: creation.domainRef, work: creation.workId, view: "body" })}`}>
                {isAdmin ? '打开当前稿件' : '查看关联稿件'}
              </Link> : null}
              {!detail.cover.available && <p className={c('ops-note')}>暂无可预览图片</p>}
            </section>
            {detail.cover.available && <figure className={c('ops-detail-preview')}>
              <PublicationPreview publication={detail} onOpen={() => setPreviewOpen(true)} />
              <figcaption>{previewLabel(detail)}</figcaption>
            </figure>}
          </div>
          {!needsAttention && syncDetails}
        </>}
      </div>
    </Dialog>
    {previewOpen ? <PublicationCover publication={detail} close={() => setPreviewOpen(false)} /> : null}
  </>;
}

function publicationBody(body: string, platform: api.Publication['platform']) {
  if (platform !== 'xhs') return body;
  return body.split(/(#[^#\r\n]+\[话题\]#)/g).map((part, index) =>
    index % 2 === 0 ? part : <span className={c('ops-detail-topic')} key={index}>{part.replace(/\[话题\]#$/, '')}</span>);
}

function LinkedRevision({ workId, revisionId }: { workId: string; revisionId: string }) {
  const revision = useQuery({
    queryKey: ['ops', 'publication-revision', workId, revisionId],
    queryFn: ({ signal }) => readRevision(workId, revisionId, signal),
    retry: false,
  });
  if (revision.isError) return <Status error retry={() => void revision.refetch()}>此稿件版本无法读取。</Status>;
  if (revision.isPending) return <Status>正在读取稿件版本…</Status>;
  const { number, savedAt, document } = revision.data;
  return <section>
    <h3>{document.title || '未填写稿件标题'}</h3>
    <p className={c('ops-note')}>版本 {number} · 保存于 {humanMoment(savedAt)}</p>
    <div className={c('ops-full-text')}>{document.paragraphs.length > 0
      ? document.paragraphs.map(paragraph => <p key={paragraph.id}>{paragraph.text}</p>)
      : <p>此版本未填写正文。</p>}</div>
    {document.tags.length > 0 ? <p>{document.tags.join(' · ')}</p> : null}
  </section>;
}

function previewUrl(publication: api.Publication) {
  const revision = publication.sync.lastProjectedAt;
  const key = revision ? "?source=" + encodeURIComponent(revision + (publication.cover.previous ? "-previous" : "")) : "";
  return `/ops/covers/${encodeURIComponent(publication.ref)}` + key;
}
function previewLabel(publication: api.Publication) {
  return publication.cover.source === 'collected_image' ? '正文图片预览' : '封面';
}
export function PublicationPreview({ publication, onOpen, enlargeOnHover = false }: {
  publication: api.Publication;
  onOpen: () => void;
  enlargeOnHover?: boolean;
}) {
  const label = previewLabel(publication);
  const url = previewUrl(publication);
  const [failedUrl, setFailedUrl] = useState<string | null>(null);
  const [anchor, setAnchor] = useState<DOMRect | null>(null);
  const failed = failedUrl === url;
  const closePreview = () => setAnchor(null);
  useEffect(() => {
    if (!anchor) return;
    const dismiss = () => setAnchor(null);
    const escape = (event: KeyboardEvent) => { if (event.key === "Escape") dismiss(); };
    window.addEventListener("scroll", dismiss, true);
    window.addEventListener("resize", dismiss);
    document.addEventListener("keydown", escape);
    return () => {
      window.removeEventListener("scroll", dismiss, true);
      window.removeEventListener("resize", dismiss);
      document.removeEventListener("keydown", escape);
    };
  }, [anchor]);
  return <>
    <button type="button" className={c('ops-cover')} aria-label={`查看${label === '封面' ? '封面大图' : label}`}
      title={failed ? '图片暂时无法读取，点击查看或重试' : label}
      onPointerEnter={enlargeOnHover ? event => {
        if (event.pointerType !== 'touch') setAnchor(event.currentTarget.getBoundingClientRect());
      } : undefined}
      onPointerLeave={enlargeOnHover ? closePreview : undefined}
      onFocus={enlargeOnHover ? event => {
        if (event.currentTarget.matches(':focus-visible')) setAnchor(event.currentTarget.getBoundingClientRect());
      } : undefined}
      onBlur={enlargeOnHover ? closePreview : undefined}
      onClick={() => { closePreview(); onOpen(); }}>
      {failed ? <span className={c('ops-note')}>失效</span> :
        <img src={url} alt={label} loading="lazy" onError={() => setFailedUrl(url)} />}
    </button>
    {anchor && !failed ? createPortal(
      <div className={c('ops-cover-hover')} aria-hidden="true"
        style={{
          '--ops-preview-anchor': `${anchor.top + anchor.height / 2}px`,
          left: anchor.left,
          right: window.innerWidth - anchor.right,
        } as CSSProperties}
        data-side={anchor.left >= window.innerWidth - anchor.right ? 'left' : 'right'}>
        <img src={url} alt="" />
      </div>,
      document.body,
    ) : null}
  </>;
}

export function PublicationCover({ publication, close }: { publication: api.Publication; close: () => void }) {
  const [failed, setFailed] = useState(false);
  const label = previewLabel(publication);
  const title = label === '封面' ? '封面大图' : label;
  return <Dialog label={title} outsideClose className="ops-cover-dialog" onClose={close}>
    <form method="dialog" onSubmit={event => { event.preventDefault(); close(); }}>
      <ActionButton type="submit">关闭</ActionButton>
    </form>
    {failed ? <div role="status"><p>{label}暂时无法读取，原记录仍保留。</p>
      <ActionButton onClick={() => setFailed(false)}>重新加载图片</ActionButton>
    </div> : <img id="ops-cover-large" src={previewUrl(publication)} alt={title} onError={() => setFailed(true)} />}
  </Dialog>;
}

function StatusIndicator({ label, tone, title = label }: { label: string; tone: 'success' | 'warning'; title?: string }) {
  return <span className={c('ops-status-indicator')} role="img" aria-label={label} title={title} data-tone={tone}>
    <IntelligenceIcon name={tone === 'success' ? 'check' : 'info'} size={16} />
  </span>;
}
export function HistoricalOwnerTag({ publication, compact = false }: { publication: api.Publication; compact?: boolean }) {
  if (publication.source !== "imported") return null;
  const state = publication.historicalOwnerState;
  const tone = state === "matched" ? "success" : "warning";
  const label = state === "matched" ? "归属已核实" : state === "conflict_pending" ? "归属有冲突" : "归属待核实";
  return compact ? <StatusIndicator tone={tone} label={label} /> : <Tag tone={tone}>{label}</Tag>;
}

const mediaLabels: Record<api.Publication["media"]["state"], string> = {
  unknown: "本次图片状态待核实，请刷新回执",
  not_requested: "本次暂无可核验的图片",
  author_mismatch: "作者不匹配，图片未采用",
  waiting_for_slots: "等待读取图片/视频",
  processing: "图片/视频处理中",
  partial: "媒体部分可用",
  available: "本次首图已验证",
  failed: "媒体处理失败",
  unavailable: "媒体当前不可用",
};
const compactMediaLabels: Record<api.Publication['media']['state'], string> = {
  unknown: '待核实', not_requested: '未采集',
  author_mismatch: '未采用', waiting_for_slots: '等待媒体', processing: '处理中',
  partial: '部分可用', available: '媒体可用', failed: '媒体失败', unavailable: '媒体不可用',
};
export function MediaTag({ media, besidePreview = false }: { media: api.Publication["media"]; besidePreview?: boolean }) {
  const tone = media.state === "available" ? "success" : media.state === "author_mismatch" ? "danger" : media.state === "failed" || media.state === "partial" || media.state === "unavailable" ? "warning" : undefined;
  const title = media.observed
    ? `已观察 ${media.observed} 项；本地验证 ${media.available} 项；失败 ${media.failed} 项；当前不可用 ${media.unavailable} 项。远程地址不等于可用媒体。`
    : "媒体状态独立于文字回填；远程地址不等于本地可用资源。";
  if (besidePreview) {
    return tone === 'warning' ? <StatusIndicator tone={tone} label={mediaLabels[media.state]} /> : null;
  }
  return <Tag tone={tone} title={`${mediaLabels[media.state]}。${title}`}>{compactMediaLabels[media.state]}</Tag>;
}
const adoptionNames: Record<keyof api.Publication["fieldAdoption"], string> = {
  title: "标题", body: "正文", likes: "点赞", collects: "收藏", comments: "评论", publishedAt: "发布时间",
};
function comparedFields(detail: api.Publication) {
  const rows: { name: string; current: string; observed: string }[] = [];
  const { sync } = detail;
  if (sync.platformAt && humanMoment(sync.platformAt).slice(0, 10) !== detail.businessDate) {
    rows.push({ name: "发布时间", current: detail.businessDate, observed: humanMoment(sync.platformAt) });
  }
  if (!sync.platformAt && sync.publicationTimeText && sync.publicationTimeText.slice(0, 10) !== detail.businessDate) {
    rows.push({ name: "发布日期", current: detail.businessDate, observed: sync.publicationTimeText.slice(0, 10) });
  }
  for (const [key, value] of [
    ["likes", sync.platformLikes], ["collects", sync.platformCollects], ["comments", sync.platformComments],
  ] as const) {
    if (value == null || !detail.manualFields.includes(key) || value === detail[key]) continue;
    rows.push({ name: adoptionNames[key], current: formatCountBoundary(detail[key]).exact ?? "手动清空", observed: formatCountBoundary(value).exact ?? "—" });
  }
  return rows;
}

function conflictingFields(adoption: api.Publication["fieldAdoption"]) {
  return (Object.entries(adoption) as [keyof typeof adoption, typeof adoption.title][])
    .filter(([, state]) => state === "conflict")
    .map(([field]) => adoptionNames[field]);
}
export function FieldAdoptionTag({ adoption, publication }: { adoption: api.Publication["fieldAdoption"]; publication?: api.Publication }) {
  const conflicts = [...new Set([...conflictingFields(adoption), ...(publication ? comparedFields(publication).map(row => row.name) : [])])];
  if (!conflicts.length) return null;
  return <StatusIndicator tone="warning" label="字段待核实" title={`采集观察与原生登记不一致：${conflicts.join("、")}。当前保留冲突，尚未自动覆盖。`} />;
}
function FieldAdoptionNotice({ adoption, hasTimeText }: { adoption: api.Publication["fieldAdoption"]; hasTimeText: boolean }) {
  const conflicts = conflictingFields(adoption);
  if (conflicts.length) return <p className={c("ops-note")}>字段采用：{conflicts.join("、")}待核实；当前保留原登记，尚未自动覆盖。</p>;
  const missing = (Object.entries(adoption) as [keyof typeof adoption, typeof adoption.title][])
    .filter(([key, state]) => state === "not_provided" && !(key === "publishedAt" && hasTimeText))
    .map(([field]) => adoptionNames[field]);
  return missing.length ? <p className={c("ops-note")}>{missing.join("、")}未由当前来源提供。</p> : null;
}
