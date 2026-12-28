import { commentDisplayTime } from '../../shared/commentEvidence.js';
import { commentSample, observationOrigin } from '../../db/observations.js';
import { repairReplies } from '../../shared/replyCoverage.js';
import { parseCount, parseObservedCount, getHighQualityImageCandidates } from '../../shared/utils.js';
import { normalizeXhsCommentId } from '../../db/recordNormalization.js';
import { commentStore } from '../../db/commentStore.js';
import { BATCH_CONFIG, COMMENT_DEPTH_MODE } from '../../shared/constants.js';
import { reportProgress, sendToBackground } from '../../shared/messaging.js';
import { LINGGAN_RUNTIME_ACTION } from '../../linggan/runtimeActions.js';
import { detectCaptcha, waitForPageSettle } from './antiDetect.js';
import { getActiveCommentsContext, isElementVisible, isRiskControlPage } from './batchShared.js';
import { createCollectorEvidence, createCollectorQualityMeta, joinRawDomText } from '../../shared/collectorMetadata.js';
import { emitCollectorReceipt } from '../../runtime/collectorReceiptSink.js';
import { buildXhsCommentCollectionReceipt } from './captureReceipt.js';
import {
  buildXhsCommentsFromSnapshot,
  commentPlatformTimesFromSnapshot,
  fetchXhsJsonViaBridge,
  hydrateXhsCommentSnapshot,
  isXhsCommentApiBridgeRequested,
  mergeXhsCommentSnapshots,
  readPassiveXhsCommentSnapshot,
  readXhsSsrCommentPlatformTimes,
  requestXhsCommentCaptureProbe,
  requestXhsCommentSnapshot,
  startFreshXhsCommentSnapshot,
  xhsCommentApiBridgeRequestedAt,
  xhsCommentApiResourceProbe,
} from './commentApi.js';

const DEFAULT_DOM_TOP_UP_MAX_NO_NEW = 3;
const DEFAULT_DOM_TOP_UP_SETTLE_MS = 2600;
const DEFAULT_COMMENT_ACTION_COOLDOWN_MS = 1200;
const DEFAULT_COMMENT_SCROLL_DISTANCE = 280;
const MAX_COMMENT_BOTTOM_NUDGES = 3;
const MAIN_COMMENT_ROW = '.comment-item:not(.comment-item-sub)';
// CSS layout and device scaling can leave an element a fraction of a pixel beyond the
// scroll-parent edge even after scrollIntoView({ block: 'nearest' }). Treating that as
// offscreen makes the collector reveal the same control forever without ever clicking it.
const REPLY_CONTROL_VISIBILITY_EPSILON_PX = 1;
const INLINE_TIME_TEXT_RE = /(刚刚|\d+\s*分钟前|\d+\s*小时前|\d+\s*天前|昨天\s*\d{0,2}:?\d{0,2}|前天\s*\d{0,2}:?\d{0,2}|\d{1,2}[-/]\d{1,2}(?:\s+\d{1,2}:\d{2})?|\d{4}[-/年]\d{1,2}(?:[-/月]\d{1,2})?(?:日)?(?:\s+\d{1,2}:\d{2})?)/;

function hasXhsCollectionRiskSignal() {
  return isRiskControlPage() || detectCaptcha();
}

async function waitForCondition(predicate, timeout = 500, interval = 80) {
  const startedAt = Date.now();
  while (Date.now() - startedAt < timeout) {
    if (predicate()) return true;
    await waitForPageSettle(interval);
  }
  return Boolean(predicate());
}

export function createCommentActionGate({
  minimumCooldownMs = DEFAULT_COMMENT_ACTION_COOLDOWN_MS,
  sleep = waitForPageSettle,
  now = () => Date.now(),
  shouldStop = () => false,
  waitIfPaused = async () => {},
} = {}) {
  let lastActionStartedAt = 0;
  return {
    async before() {
      await waitIfPaused();
      if (shouldStop()) return false;
      const remaining = lastActionStartedAt > 0
        ? Math.max(0, Number(minimumCooldownMs || 0) - (now() - lastActionStartedAt))
        : 0;
      if (remaining > 0) await sleep(remaining);
      await waitIfPaused();
      if (shouldStop()) return false;
      lastActionStartedAt = now();
      return true;
    },
    async after() {
      await waitIfPaused();
      return !shouldStop();
    },
  };
}

function withPageCommentCount(payload = {}, container = null) {
  const context = getActiveCommentsContext();
  const signals = readCommentSignalsSafe(context?.container || container);
  const pageCommentCount = context?.publicCommentCount ?? (signals.commentHint || null);
  return {
    ...payload,
    ...(pageCommentCount == null ? {} : { pageCommentCount }),
  };
}

function readCommentSignals(container) {
  const textSource = container?.innerText || document.body?.innerText || '';
  const text = String(textSource || '').slice(0, 6000);
  const match = text.match(/共\s*([\d,.]+(?:万|亿)?)\s*条评论/);
  const commentHint = match ? Math.floor(parseCount(String(match[1] || '').replace(/,/g, ''))) : 0;
  const end = container?.querySelector?.('.end-container');
  const hasEndMarker = end?.innerText?.trim() === '- THE END -'
    || /- THE END -\s*$/.test(String(textSource).slice(-100));
  const hasExpandableReplies = [...(container?.querySelectorAll?.('div.show-more') || [])]
    .some((el) => isExpandMoreReplyTrigger(el?.textContent));
  return {
    commentHint,
    hasEndMarker,
    hasExpandableReplies,
  };
}

function readCommentSignalsSafe(container) {
  if (!container) {
    return {
      commentHint: 0,
      hasEndMarker: false,
      hasExpandableReplies: false,
    };
  }
  return readCommentSignals(container);
}

function getCommentSurfaceFingerprint(container) {
  const items = [...(container?.querySelectorAll?.('.parent-comment, .comment-item') || [])];
  const ids = items.map((item, index) => String(item?.dataset?.commentId || item?.dataset?.id || item?.id || index)).join('|');
  const signals = readCommentSignalsSafe(container);
  return `${items.length}:${ids}:${signals.hasEndMarker ? 'end' : 'open'}`;
}

let lastScrollProbe = null;

export function xhsCommentScrollProbe() {
  return lastScrollProbe;
}

async function loadMoreCommentSurface(container, distance = DEFAULT_COMMENT_SCROLL_DISTANCE, {
  actionGate = createCommentActionGate(),
  shouldStop = () => false,
  waitIfPaused = async () => {},
} = {}) {
  const scrollParent = findScrollContainer(container);
  if (!scrollParent || typeof scrollParent.scrollBy !== 'function') return false;
  await waitIfPaused();
  if (shouldStop() || !await actionGate.before({ kind: 'dom_scroll' })) return false;
  const before = getCommentSurfaceFingerprint(container);
  const intoView = revealCommentSurface(container);
  const readTop = () => scrollParent === document.documentElement || scrollParent === document.body
    ? Number(window.scrollY || scrollParent.scrollTop || 0)
    : Number(scrollParent.scrollTop || 0);
  const beforeScrollTop = readTop();
  const beforeScrollHeight = Number(scrollParent.scrollHeight || 0);
  if (scrollParent === document.documentElement || scrollParent === document.body) {
    window.scrollBy({ top: distance, behavior: 'auto' });
  } else {
    scrollParent.scrollBy({ top: distance, behavior: 'auto' });
  }
  const changed = await waitForCondition(() => {
    if (hasXhsCollectionRiskSignal()) return true;
    const current = getActiveCommentsContext().container || container;
    const signals = readCommentSignalsSafe(current);
    const positionAdvanced = readTop() > beforeScrollTop;
    const surfaceExpanded = Number(scrollParent.scrollHeight || 0) > beforeScrollHeight;
    return signals.hasEndMarker
      || getCommentSurfaceFingerprint(current) !== before
      || positionAdvanced
      || surfaceExpanded;
  }, DEFAULT_DOM_TOP_UP_SETTLE_MS, 140);
  lastScrollProbe = {
    target: String(scrollParent.tagName || '').toLowerCase(),
    intoView,
    beforeTop: Math.round(beforeScrollTop),
    afterTop: Math.round(readTop()),
    beforeHeight: Math.round(beforeScrollHeight),
    afterHeight: Math.round(Number(scrollParent.scrollHeight || 0)),
    changed,
  };
  await actionGate.after({ kind: 'dom_scroll', changed });
  await waitIfPaused();
  return changed;
}

// The comment API request is gated on the comment panel entering the viewport, and a
// dispatched detail tab starts at the top of the note. Bring the panel in once so the
// page's own signed request can fire; later calls scroll incrementally from there.
function revealCommentSurface(container) {
  try {
    const rect = container.getBoundingClientRect();
    if (rect.bottom > 0 && rect.top < window.innerHeight) return false;
    container.scrollIntoView({ block: 'end', behavior: 'auto' });
    return true;
  } catch {
    return false;
  }
}

// Aggregate diagnostics only: no URLs, credentials, IDs or comment text. These identify
// which phase consumed a controlled Attempt without adding another result/upload path.
function createCommentDiagnostics(budgetState, enabled) {
  let lastAt = 0;
  let lastPhase = '';
  return (phase, values = {}, force = false) => {
    if (!enabled) return;
    const now = Date.now();
    if (!force && phase === lastPhase && now - lastAt < 15000) return;
    lastAt = now;
    lastPhase = phase;
    const container = getActiveCommentsContext().container;
    const scrollParent = container && findScrollContainer(container);
    console.debug('[Linggan comments]', JSON.stringify({ phase,
      roots: container?.querySelectorAll?.('.parent-comment')?.length || 0,
      replies: container?.querySelectorAll?.('.comment-item.comment-item-sub')?.length || 0,
      scrollTop: Number(scrollParent?.scrollTop || 0),
      scrollHeight: Number(scrollParent?.scrollHeight || 0),
      viewport: Number(scrollParent?.clientHeight || 0),
      remainingRounds: budgetState?.remainingRounds ?? null,
      remainingMs: budgetState ? Math.max(0, budgetState.deadline - now) : null,
      ...values,
    }));
  };
}

export function shouldNudgeCommentSurfaceFromBottom({
  scrollTop = 0,
  clientHeight = 0,
  scrollHeight = 0,
  currentTotal = 0,
  pageCommentCount = null,
  hasEndMarker = false,
  nudgeCount = 0,
  maximumNudges = MAX_COMMENT_BOTTOM_NUDGES,
} = {}) {
  const top = Number(scrollTop || 0);
  const viewport = Number(clientHeight || 0);
  const height = Number(scrollHeight || 0);
  const target = Number(pageCommentCount);
  return !hasEndMarker
    && height > viewport
    && top + viewport >= height - 2
    && Number.isFinite(target)
    && target > Number(currentTotal || 0)
    && Number(nudgeCount || 0) < Number(maximumNudges || 0);
}

async function nudgeCommentSurfaceFromBottom(container, {
  actionGate = createCommentActionGate(),
  shouldStop = () => false,
  waitIfPaused = async () => {},
} = {}) {
  const scrollParent = findScrollContainer(container);
  if (!scrollParent || typeof scrollParent.scrollBy !== 'function') return false;
  const beforeScrollTop = Number(scrollParent.scrollTop || 0);
  const distance = Math.max(
    DEFAULT_COMMENT_SCROLL_DISTANCE * 2.5,
    Math.min(Number(scrollParent.clientHeight || 0) * 0.85, 900),
  );
  await waitIfPaused();
  if (shouldStop() || !await actionGate.before({ kind: 'dom_bottom_nudge' })) return false;
  scrollParent.scrollBy({ top: -distance, behavior: 'auto' });
  const changed = await waitForCondition(
    () => Number(scrollParent.scrollTop || 0) < beforeScrollTop - 1,
    DEFAULT_DOM_TOP_UP_SETTLE_MS,
    140,
  );
  await actionGate.after({ kind: 'dom_bottom_nudge', changed });
  await waitIfPaused();
  return changed;
}

export async function rewindCommentSurface(container, {
  actionGate = createCommentActionGate(),
  shouldStop = () => false,
  waitIfPaused = async () => {},
} = {}) {
  const scrollParent = findScrollContainer(container);
  if (!scrollParent || Number(scrollParent.scrollTop || 0) <= 0) return false;
  await waitIfPaused();
  if (shouldStop() || !await actionGate.before({ kind: 'dom_rewind' })) return false;
  if (typeof scrollParent.scrollTo === 'function') {
    scrollParent.scrollTo({ top: 0, behavior: 'auto' });
  } else {
    scrollParent.scrollTop = 0;
  }
  const changed = await waitForCondition(
    () => Number(scrollParent.scrollTop || 0) <= 1,
    DEFAULT_DOM_TOP_UP_SETTLE_MS,
    140,
  );
  await actionGate.after({ kind: 'dom_rewind', changed });
  await waitIfPaused();
  return changed;
}

/**
 * 采集单篇笔记的所有评论（含子评论）
 * 技术路径：DOM 解析 + 自动滚动加载 + 子评论展开
 *
 * @param {Object} options
 * @param {string} options.noteId - 笔记 ID
 * @param {string} options.noteUrl - 笔记 URL
 * @param {number} options.maxTotal - 最多采集总评论数（0=不限）
 * @param {number} options.maxSubComments - 每条主评论最多采集的子评论数（0=不限）
 * @param {Function} options.onProgress - 进度回调
 * @param {Function} options.shouldStop - 返回 true 时停止采集
 * @param {string} options.commentDepthMode - 评论深度：twoLevel / allReplies
 * @param {string} options.collectionRunId - 采集批次 ID
 */
export function normalizeIncrementalCommentBudget(value, commentMode = '') {
  if (value == null) return null;
  const ids = value.knownCommentIds;
  if (!Array.isArray(ids) || (ids.length > 5000 && commentMode !== 'all_public') || ids.some((id) => typeof id !== 'string' || !id.trim() || id.length > 256)
    || new Set(ids).size !== ids.length || !Number.isInteger(value.newUniqueLimit) || value.newUniqueLimit < 1 || value.newUniqueLimit > 30
    || !Number.isInteger(value.maxScrollRounds) || value.maxScrollRounds < 1 || value.maxScrollRounds > 50
    || !Number.isInteger(value.maxDurationSeconds) || value.maxDurationSeconds < 1 || value.maxDurationSeconds > 600) throw new Error('incremental_comment_budget_invalid');
  if (value.knownReplyCounts && (commentMode!=='sample_30' || Object.entries(value.knownReplyCounts).some(([id,n])=>!id.trim() || id.length>256 || !Number.isInteger(n) || n<0 || n>2))) throw new Error('incremental_comment_budget_invalid');
  return { ...value, knownCommentIds: [...ids] };
}

export function boundedNewCommentSelection(comments, budget) {
  const b = normalizeIncrementalCommentBudget(budget);
  if (!b) return comments;
  const seen = new Set(b.knownCommentIds);
  const selected = [];
  for (const c of comments || []) {
    const id = String(c?.platformCommentId || c?.commentId || '').trim();
    if (!id || seen.has(id) || c?.qualityReason === 'synthetic_comment_id') continue;
    if (selected.length >= b.newUniqueLimit) break;
    seen.add(id); selected.push(c);
  }
  return selected;
}

// Completion concerns every observed root, including known identities skipped from delivery.
export function apiReplyTraversalExhausted(snapshot = {}) {
  const roots = (snapshot.pages || []).flatMap(page => page.comments || []);
  const latest = new Map();
  for (const page of snapshot.subPages || []) {
    const id = String(page.rootCommentId || '').trim();
    if (!id) return false;
    latest.set(id, page.hasMore);
  }
  // A later reply page takes precedence over the count on the original root.
  // Continuation or missing end evidence cannot prove the replies were exhausted.
  for (const hasMore of latest.values()) if (hasMore !== false) return false;
  return roots.every(root => {
    const id = String(root.id || root.comment_id || root.commentId || '').trim();
    if (!id) return false;
    if (latest.has(id)) return true;
    if (root.sub_comment_has_more === true || root.has_more_sub_comment === true) return false;
    return root.sub_comment_has_more === false || root.has_more_sub_comment === false
      || root.sub_comment_count === 0;
  });
}

const reusableApiSessions=new Map();

function commentDisplayTimeTextSamples(comments = [], limit = 8) {
  const counts = new Map();
  (Array.isArray(comments) ? comments : []).forEach((comment) => {
    if (Number(comment?.publishedAt) > 0) return;
    const text = String(comment?.publishedAtText || comment?.time || '').trim();
    if (text) counts.set(text, (counts.get(text) || 0) + 1);
  });
  return [...counts.entries()]
    .sort((a, b) => b[1] - a[1])
    .slice(0, limit)
    .map(([text, count]) => ({ text, count }));
}

// The DOM only shows a day-precision or relative time. When the page's own API response (or
// its remaining SSR payload) carried a numeric time for the same comment id, attach that epoch
// while keeping the display text untouched. The probe records which source actually answered.
async function attachCommentTimeEvidence(result = {}, { noteId = '', apiProbe = {} } = {}) {
  const comments = Array.isArray(result?.comments) ? result.comments : [];
  const bridgeRequested = isXhsCommentApiBridgeRequested();
  const capture = bridgeRequested
    ? await requestXhsCommentCaptureProbe(noteId).catch(() => null)
    : null;
  const snapshot = bridgeRequested
    ? await readPassiveXhsCommentSnapshot(noteId).catch(() => null)
    : null;
  const passiveTimes = commentPlatformTimesFromSnapshot(snapshot || {});
  const passiveReplies = new Map(buildXhsCommentsFromSnapshot(snapshot || {}, { noteId })
    .filter(row => row.replyToCommentId)
    .map(row => [normalizeXhsCommentId(row.commentId), row]));
  for (const row of comments) {
    const observation = passiveReplies.get(normalizeXhsCommentId(row.commentId));
    if (row.level > 1 && !row.replyToCommentId && observation
        && row.rootCommentId === observation.rootCommentId) {
      row.parentCommentId = observation.parentCommentId;
      row.replyToCommentId = observation.replyToCommentId;
      row.replyTargetSource = observation.replyTargetSource;
      row.replyToUserName ||= observation.replyToUserName;
    }
  }
  let ssr = { present: false, commentCount: 0, epochTimes: 0, times: new Map() };
  try {
    ssr = readXhsSsrCommentPlatformTimes(noteId);
  } catch {
    // SSR reading is optional evidence; absence is not a collection failure.
  }

  let fromPassiveApi = 0;
  let fromInitialState = 0;
  comments.forEach((comment) => {
    if (!comment || Number(comment?.publishedAt) > 0) return;
    const id = String(comment?.commentId || '').trim();
    if (!id) return;
    if (passiveTimes.has(id)) {
      comment.publishedAt = passiveTimes.get(id);
      comment.timeSource = 'passive_api';
      fromPassiveApi += 1;
      return;
    }
    if (ssr.times.has(id)) {
      comment.publishedAt = ssr.times.get(id);
      comment.timeSource = 'initial_state';
      fromInitialState += 1;
    }
  });

  const withEpoch = comments.filter((comment) => Number(comment?.publishedAt) > 0).length;
  result.commentTimeProbe = {
    bridgeRequestedAt: xhsCommentApiBridgeRequestedAt(),
    api: apiProbe,
    capture: capture || { unavailable: true },
    snapshot: {
      pages: Array.isArray(snapshot?.pages) ? snapshot.pages.length : 0,
      subPages: Array.isArray(snapshot?.subPages) ? snapshot.subPages.length : 0,
      epochTimes: passiveTimes.size,
    },
    ssr: { present: ssr.present, comments: ssr.commentCount, epochTimes: ssr.epochTimes, shape: ssr.shape || null },
    comments: {
      total: comments.length,
      withEpoch,
      fromPassiveApi,
      fromInitialState,
      displayOnly: comments.length - withEpoch,
      timeTextSamples: commentDisplayTimeTextSamples(comments),
    },
    resource: xhsCommentApiResourceProbe(),
    scroll: xhsCommentScrollProbe(),
  };
  return result;
}

// THE END describes the main list. The last reply control can disappear
// before its rows arrive, even when no other expand button remains.
async function waitForReplyRows(kind, beforeCount, findParent, shouldStop) {
  if (kind === 'dom_reveal_reply') return waitForPageSettle(420);
  await waitForCondition(() => shouldStop()
    || findParent()?.querySelectorAll('.comment-item.comment-item-sub').length > beforeCount,
  DEFAULT_DOM_TOP_UP_SETTLE_MS, 100);
}

async function repairXhsThread({ noteId, noteUrl, repairRoot, maxTotal, shouldStop, waitIfPaused }) {
  const valid = () => !shouldStop() && !detectCaptcha() && !isRiskControlPage()
    && strictNoteIdFromLocation(window.location.href) === noteId;
  return repairReplies(commentStore, noteId, repairRoot, async known => {
    if (!valid()) return '作品已切换或页面受限';
    const scope = getActiveCommentsContext().container;
    const findParent = () => [...(scope?.querySelectorAll('.parent-comment') || [])].find(node =>
      normalizeXhsCommentId(readDomCommentId(findMainCommentItem(node))) === repairRoot);
    if (!findParent()) return '请滚动到该主评后重试';
    const available = () => valid() && scope === getActiveCommentsContext().container;
    const seen = new Set();
    while (available()) {
      await waitIfPaused();
      if (!available()) break;
      const parent = findParent();
      if (!parent) return '请滚动到该主评后重试';
      const rows = [];
      for (const el of parent.querySelectorAll('.comment-item.comment-item-sub')) {
        if (maxTotal && seen.size >= maxTotal) break;
        const row = parseCommentNode(el);
        if (!row || !readDomCommentId(el) || known.has(row.commentId) || seen.has(row.commentId)) continue;
        seen.add(row.commentId);
        rows.push({ ...row, platform: 'xhs', noteId, noteUrl, replyTargetSource: 'unconfirmed',
          rootCommentId: repairRoot, level: 2, sourceTier: 'dom' });
      }
      if (rows.length) await commentStore.bulkUpsert(rows);
      if (!available() || (maxTotal && seen.size >= maxTotal)) break;
      const action = await expandNextReply(parent, {
        shouldStop: () => !available() || findParent() !== parent, waitIfPaused,
        waitAfterAction: ({ kind, beforeCount }) =>
          waitForReplyRows(kind, beforeCount, findParent, () => !available()),
      });
      if (!action.acted && findParent() === parent) break;
    }
    return available() ? '' : '已停止或作品已切换';
  }, shouldStop);
}

export async function collectComments({
  repairRoot,
  observationSource,
  noteId = '',
  noteUrl = '',
  commentSessionKey = '',
  resumeCommentSessionKey = '',
  maxTotal = 0,
  maxSubComments = BATCH_CONFIG.maxSubComments,
  onProgress = null,
  onSnapshot = null,
  shouldStop = () => false,
  waitIfPaused = async () => {},
  commentDepthMode = COMMENT_DEPTH_MODE.TWO_LEVEL,
  collectionRunId = '',
  persist = true,
  emitReceipt = true,
  taskSpec = undefined,
  publicCommentCount = null,
  observedNoteId = '',
  executionPolicy = {},
  expandSampledReplies = false,
} = {}) {
  if (repairRoot && !taskSpec) return repairXhsThread({ noteId, noteUrl, repairRoot, maxTotal, shouldStop, waitIfPaused });
  const commentMode = taskSpec?.commentMode;
  const readPublicCommentCount = () => {
    if (!expandSampledReplies) return publicCommentCount;
    const context = getActiveCommentsContext();
    if (context.publicCommentCount != null) return context.publicCommentCount;
    // A footer count of zero cannot establish an empty discussion when the page has comment rows.
    return context.hasCommentItems && Number(publicCommentCount) === 0 ? null : publicCommentCount;
  };
  if (taskSpec?.collectionRunRef) {
    const localPause=waitIfPaused,localStop=shouldStop;
    let controlBlocked=false;
    shouldStop=()=>controlBlocked || localStop();
    waitIfPaused=async()=>{
      await localPause();
      if (controlBlocked) return;
      const control=await sendToBackground(LINGGAN_RUNTIME_ACTION.CHECK_RUN_CONTROL,{ taskId:taskSpec.taskId }).catch(()=>null);
      if (control?.mayAct!==true) controlBlocked=true;
    };
  }
  if (commentMode !== undefined && !['sample_30', 'all_public'].includes(commentMode)) throw new Error('comment_mode_invalid');
  if (commentMode === 'all_public') {
    maxSubComments = 0;
    commentDepthMode = COMMENT_DEPTH_MODE.ALL_REPLIES;
  }
  const incrementalBudget = normalizeIncrementalCommentBudget(taskSpec?.incrementalCommentBudget, commentMode);
  if (onSnapshot && commentMode) {
    const persistSnapshot=onSnapshot;
    onSnapshot=snapshot=>persistSnapshot(withCommentCollectionReceipt({...snapshot,commentMode}, {noteId,maxTotal,publicCommentCount:readPublicCommentCount(),observedNoteId,incrementalBudget,commentMode}));
  }
  const budgetState = incrementalBudget ? { remainingRounds: incrementalBudget.maxScrollRounds, deadline: Date.now() + incrementalBudget.maxDurationSeconds * 1000, exhausted: false } : null;
  if (incrementalBudget) maxTotal = incrementalBudget.newUniqueLimit;
  // The note counter and the page header both describe the public set. Prefer the
  // active comment header when it arrives later, and retain the frozen per-root cap
  // when the platform has supplied no usable count.
  const sampleReplyLimit = expandSampledReplies && commentMode !== 'all_public'
    ? () => {
        const count = readPublicCommentCount();
        const numericCount = count == null || String(count).trim() === '' ? NaN : Number(count);
        return Number.isInteger(numericCount) && numericCount >= 0 && numericCount <= 30
          ? 0
          : maxSubComments;
      }
    : null;
  if (sampleReplyLimit) maxTotal = Math.min(maxTotal || 30, 30);
  async function finish(result) {
    if (persist && result.targetIdentity === 'matched') {
      await commentStore.observe({
        platform: 'xhs', noteId, collectionRunId, origin: observationSource || observationOrigin(taskSpec),
        limit: maxTotal, depth: [commentDepthMode, maxSubComments, Boolean(expandSampledReplies)],
        sort: 'platform', incremental: Boolean(incrementalBudget),
        pageCount: result.publicCommentCount, partial: result.collectionState !== 'complete',
        stopReason: result.explicitEmptyState ? 'explicit_empty_state' : result.stopReason,
        rows: commentSample(result.comments || []),
        // A full traversal reported through incremental delivery does not describe one local read.
        ...(!incrementalBudget && { collectionReceipt: result.collectionReceipt }),
      });
    }
    if (emitReceipt) {
      result.lingganDelivery = await emitCollectorReceipt('comments', result, { platform: 'xhs', noteId, options: { maxTotal, maxSubComments, commentDepthMode, taskSpec } });
    }
    return result;
  }
  const diagnose = createCommentDiagnostics(budgetState, Boolean(taskSpec?.collectionRunRef));
  const budgetShouldStop = () => shouldStop() || Boolean(budgetState && Date.now() >= budgetState.deadline);
  const actionGate = createCommentActionGate({
    minimumCooldownMs: executionPolicy.minimumCooldownMs ?? DEFAULT_COMMENT_ACTION_COOLDOWN_MS,
    shouldStop: budgetShouldStop,
    waitIfPaused,
  });
  const apiResult = await collectCommentsViaApi({
    noteId,
    commentSessionKey,
    resumeCommentSessionKey,
    noteUrl,
    maxTotal,
    incrementalBudget,
    budgetState,
    diagnose,
    maxSubComments,
    sampleReplyLimit,
    onProgress,
    onSnapshot,
    shouldStop: budgetShouldStop,
    waitIfPaused,
    commentDepthMode,
    collectionRunId,
    persist,
    actionGate,
    publicCommentCount,
  });
  if (apiResult.stopReason === 'risk_control' || apiResult.stopReason === 'explicit_empty_state'
      || (!apiResult.needsDomContinuation && (apiResult.apiObserved || apiResult.total > 0))) {
    const result = await attachCommentTimeEvidence(withCommentCollectionReceipt({
      total: apiResult.total,
      comments: apiResult.comments,
      stopReason: apiResult.stopReason,
      traversal: apiResult.traversal,
      commentMode,
    }, { noteId, maxTotal, publicCommentCount: readPublicCommentCount(), observedNoteId, incrementalBudget }), {
      noteId,
      apiProbe: apiResult.probe,
    });
    return finish(result);
  }

  if (apiResult.needsDomContinuation) {
    onProgress?.({
      status: 'collecting',
      current: apiResult.total || 0,
      message: `页面 API 未完整覆盖更多回复，继续展开页面中的回复链路（当前 ${apiResult.total || 0} 条）`,
    });
  }

  const result = await attachCommentTimeEvidence(await collectCommentsFromDom({
    noteId,
    noteUrl,
    maxTotal,
    incrementalBudget,
    commentMode,
    budgetState,
    diagnose,
    maxSubComments,
    sampleReplyLimit,
    onProgress,
    onSnapshot,
    shouldStop: budgetShouldStop,
    waitIfPaused,
    commentDepthMode,
    collectionRunId,
    initialComments: apiResult.comments,
    publicCommentCount,
    initialIdentityReliable: apiResult.traversal?.identityReliable !== false,
    persist,
    actionGate,
  }), {
    noteId,
    apiProbe: apiResult.probe,
  });
  const normalizedResult = withCommentCollectionReceipt(result, {
    noteId,
    maxTotal,
    publicCommentCount: readPublicCommentCount(),
    observedNoteId,
    incrementalBudget,
    commentMode,
  });
  return finish(normalizedResult);
}

function strictNoteIdFromLocation(value = '') {
  const match = String(value || '').match(/\/(?:explore|discovery\/item|search_result)\/([a-z0-9]+)/i)
    || String(value || '').match(/\/user\/profile\/[a-z0-9]+\/([a-z0-9]+)/i);
  return String(match?.[1] || '').trim();
}

export function resolveXhsCommentTargetIdentity({
  expectedNoteId = '',
  observedNoteId = '',
  currentUrl = '',
} = {}) {
  const expected = String(expectedNoteId || '').trim();
  const observed = String(observedNoteId || strictNoteIdFromLocation(currentUrl)).trim();
  if (!observed) return 'unverified';
  return observed === expected ? 'matched' : 'mismatched';
}

function withCommentCollectionReceipt(result = {}, {
  commentMode = result.commentMode,
  incrementalBudget = null,
  noteId = '',
  maxTotal = 0,
  publicCommentCount = null,
  observedNoteId = '',
} = {}) {
  const context = getActiveCommentsContext();
  const total = Number(result?.total ?? (Array.isArray(result?.comments) ? result.comments.length : 0)) || 0;
  const explicitEmptyState = total === 0 && context.hasExplicitEmptyState && !(publicCommentCount > 0)
    && !['manual_stop', 'risk_control'].includes(result.stopReason);
  const stopReason = String(result?.stopReason || '').trim()
    || (explicitEmptyState ? 'explicit_empty_state' : 'collector_returned_partial');
  const targetIdentity = resolveXhsCommentTargetIdentity({
    expectedNoteId: noteId,
    observedNoteId: observedNoteId || result?.observedNoteId,
    currentUrl: window.location?.href,
  });
  const receipt = buildXhsCommentCollectionReceipt({
    commentMode,
    traversal: result.traversal,
    incrementalBudget,
    noteId,
    maxTotal,
    publicCommentCount: publicCommentCount ?? context?.publicCommentCount,
    actual: total,
    explicitEmptyState,
    stopReason,
    targetIdentity,
  });
  return {
    ...result,
    noteId,
    total,
    explicitEmptyState,
    ordering: 'unknown',
    publicCommentCount: receipt.pageCommentCount,
    collectionReceipt: receipt,
    collectionScope: receipt.scope,
    collectionState: receipt.state,
    analysisUsability: receipt.analysisUsability,
    targetIdentity: receipt.targetIdentity,
    stopReason,
  };
}

function buildCommentSeenId(comment) {
  return String(comment?.platformCommentId || comment?.commentId || '').trim();
}

export function initializeCollectedComments(initialComments = [], normalizeId = id => id) {
  const allComments = [];
  const seenIds = new Set();
  const list = Array.isArray(initialComments) ? initialComments : [];
  list.forEach((comment) => {
    const seenId = normalizeId(buildCommentSeenId(comment));
    if (!seenId || seenIds.has(seenId)) return;
    seenIds.add(seenId);
    allComments.push(comment);
  });
  return { allComments, seenIds };
}

export function shouldContinueDomAfterApi({
  depthMode = COMMENT_DEPTH_MODE.TWO_LEVEL,
  hydrationDegraded = false,
  repliesIncomplete = false,
  hasExpandableReplies = false,
  currentTotal = 0,
  maxTotal = 0,
  commentHint = 0,
  hasDomComments = false,
} = {}) {
  const wantsReplyContinuation = String(depthMode || COMMENT_DEPTH_MODE.TWO_LEVEL).trim() === COMMENT_DEPTH_MODE.ALL_REPLIES
    && Boolean(hydrationDegraded || repliesIncomplete)
    && Boolean(hasExpandableReplies);
  const requestedTotal = Number(maxTotal || 0);
  const observedTotal = Number(currentTotal || 0);
  const visibleTotalHint = Number(commentHint || 0);
  // An unlimited run means “collect the current public set”, not “accept the first API
  // window”. XHS can expose the initial comments without a reusable API cursor; in that
  // case the public page count is the concrete target for DOM continuation.
  const expectedTotal = requestedTotal > 0 ? requestedTotal : visibleTotalHint;
  const needsVisibleTopUp = expectedTotal > 0
    && observedTotal < expectedTotal
    && Boolean(hasDomComments)
    && (!visibleTotalHint || visibleTotalHint > observedTotal || requestedTotal > 0);
  return wantsReplyContinuation || needsVisibleTopUp;
}

export function shouldFallbackToDomAfterFreshApiFailure({
  freshAttemptStarted = false,
  freshAttemptReady = false,
  apiObserved = false,
  currentTotal = 0,
} = {}) {
  return Boolean(freshAttemptStarted)
    && !freshAttemptReady
    && !apiObserved
    && Number(currentTotal || 0) === 0;
}

export function resolveCommentContinuationHint(pageCommentCount = 0, publicCommentCount = null) {
  const pageCount = Number(pageCommentCount || 0);
  if (Number.isFinite(pageCount) && pageCount > 0) return Math.floor(pageCount);
  const suppliedCount = Number(publicCommentCount);
  return Number.isFinite(suppliedCount) && suppliedCount >= 0 ? Math.floor(suppliedCount) : 0;
}

async function collectCommentsViaApi({
  commentSessionKey = '', resumeCommentSessionKey = '',
  incrementalBudget = null, budgetState = null,
  diagnose = () => {},
  noteId = '',
  noteUrl = '',
  maxTotal = 0,
  maxSubComments = BATCH_CONFIG.maxSubComments,
  sampleReplyLimit = null,
  onProgress = null,
  onSnapshot = null,
  shouldStop = () => false,
  waitIfPaused = async () => {},
  commentDepthMode = COMMENT_DEPTH_MODE.TWO_LEVEL,
  collectionRunId = '',
  persist = true,
  actionGate = createCommentActionGate({ shouldStop, waitIfPaused }),
  publicCommentCount = null,
} = {}) {
  noteUrl = noteUrl || window.location.href;
  noteId = noteId || noteUrl.split('/').pop()?.split('?')[0] || '';
  const contentId = noteId ? `xhs_${noteId}` : '';

  const resolveContainer = () => getActiveCommentsContext().container;
  let container = resolveContainer();

  const allComments = [];
  const normalizeId = normalizeXhsCommentId;
  const requiresStableId = Boolean(incrementalBudget || sampleReplyLimit);
  const seenIds = new Set((incrementalBudget?.knownCommentIds || []).map(normalizeId));
  const replyCounts = new Map(Object.entries(incrementalBudget?.knownReplyCounts || {})
    .map(([id, count]) => [normalizeId(id), count]));
  const depthMode = String(commentDepthMode || COMMENT_DEPTH_MODE.TWO_LEVEL).trim() || COMMENT_DEPTH_MODE.TWO_LEVEL;
  let noNewCount = 0;
  const maxNoNew = depthMode === COMMENT_DEPTH_MODE.ALL_REPLIES ? 8 : 4;
  const shouldExpandReplies = depthMode === COMMENT_DEPTH_MODE.ALL_REPLIES;
  const shouldHydrateApiReplies = shouldExpandReplies || Boolean(sampleReplyLimit) || Boolean(incrementalBudget);
  const stalledReplyControls = new WeakSet();
  const stalledReplySurfaces = new Set();
  let apiObserved = false;
  let hydrationDegradedEver = false;
  let unreliableIdentitySeen = false;
  let consecutiveHydrationFailures = 0;
  let riskStopped = false;
  let retainedSnapshot = null;
  let lastApiProgressKey = null;
  let repeatedApiPages = 0;
  let apiNeedsDomFallback = false;
  let freshAttemptStarted = false;
  let freshAttemptReady = false;
  let passiveSnapshotUsed = false;
  let freshFetchAttempted = false;
  let freshFetchError = '';
  const savedSession=reusableApiSessions.get(noteId);
  if (incrementalBudget && resumeCommentSessionKey && savedSession?.key===resumeCommentSessionKey && savedSession.page===window && savedSession.expiresAt>Date.now()) {
    retainedSnapshot=savedSession.snapshot;
    freshAttemptStarted=true;freshAttemptReady=true;
  } else reusableApiSessions.delete(noteId);
  let observedPublicCommentCount = publicCommentCount !== null
    && publicCommentCount !== undefined
    && (typeof publicCommentCount === 'number' || typeof publicCommentCount === 'string')
    && String(publicCommentCount).trim() !== ''
    && Number.isFinite(Number(publicCommentCount))
    ? Math.max(0, Math.floor(Number(publicCommentCount)))
    : null;
  const apiProbePayload = () => ({
    passiveSnapshotUsed,
    freshFetchAttempted,
    freshFetchError,
    snapshotPages: Array.isArray(retainedSnapshot?.pages) ? retainedSnapshot.pages.length : 0,
    snapshotSubPages: Array.isArray(retainedSnapshot?.subPages) ? retainedSnapshot.subPages.length : 0,
    snapshotEpochTimes: commentPlatformTimesFromSnapshot(retainedSnapshot || {}).size,
  });
  const publishCountedProgress = (payload) => {
    const enriched = withPageCommentCount(payload, container);
    if (enriched.pageCommentCount != null && Number.isFinite(Number(enriched.pageCommentCount))) {
      observedPublicCommentCount = Math.max(0, Math.floor(Number(enriched.pageCommentCount)));
    }
    onProgress?.(enriched);
    return enriched;
  };

  while (!shouldStop()) {
    if (budgetState && (budgetState.remainingRounds-- <= 0 || Date.now() >= budgetState.deadline)) { budgetState.exhausted = true; break; }
    container = resolveContainer() || container;
    await waitIfPaused();
    if (shouldStop()) break;
    if (maxTotal > 0 && allComments.length >= maxTotal) {
      onProgress?.({ status: 'done', message: `已达到设定上限 ${maxTotal} 条，停止采集` });
      break;
    }

    publishCountedProgress({
      status: 'collecting',
      current: allComments.length,
      message: `正在扫描评论区，当前已采集 ${allComments.length} 条评论`,
    });

    if (hasXhsCollectionRiskSignal()) {
      riskStopped = true;
      publishCountedProgress({
        status: 'blocked',
        current: allComments.length,
        message: `检测到安全验证或访问受限，已停止本次评论采集（当前 ${allComments.length} 条）`,
      });
      break;
    }

    if (!allComments.length && !incrementalBudget && !(observedPublicCommentCount > 0)
        && getActiveCommentsContext().hasExplicitEmptyState && strictNoteIdFromLocation(window.location.href) === noteId) {
      return { total: 0, comments: [], apiObserved, stopReason: 'explicit_empty_state', probe: apiProbePayload() };
    }
    diagnose('api', { captured: allComments.length, repeatedApiPages });
    let foundNew = false;
    let hydrationActionsPerformed = 0;
    let hydrationActionAttempted = false;
    let observedSnapshot = null;
    if (!freshAttemptStarted) {
      freshAttemptStarted = true;
      // A response the page itself requested carries its own signature headers; prefer that
      // passively captured snapshot over a call this content script would have to synthesize.
      observedSnapshot = isXhsCommentApiBridgeRequested()
        ? await readPassiveXhsCommentSnapshot(noteId)
        : null;
      if (observedSnapshot) {
        passiveSnapshotUsed = true;
        freshAttemptReady = true;
        hydrationActionsPerformed = 1;
      } else {
        freshFetchAttempted = true;
        hydrationActionAttempted = true;
        observedSnapshot = await startFreshXhsCommentSnapshot(noteId, {
          fetchJson: fetchXhsJsonViaBridge,
          beforeExternalAction: async () => {
            if (!await actionGate.before({ kind: 'api_page' })) throw new Error('comment_collection_stopped');
          },
          afterExternalAction: () => actionGate.after({ kind: 'api_page' }),
        }).then((snapshot) => {
          hydrationActionsPerformed = 1;
          freshAttemptReady = true;
          return snapshot;
        }).catch((error) => {
          hydrationActionsPerformed = 1;
          freshAttemptReady = false;
          hydrationDegradedEver = true;
          consecutiveHydrationFailures += 1;
          freshFetchError = String(error?.message || error || '').slice(0, 160);
          return null;
        });
      }
    } else if (freshAttemptReady) {
      observedSnapshot = await requestXhsCommentSnapshot(noteId).catch(() => null);
    }
    if (observedSnapshot) {
      retainedSnapshot = mergeXhsCommentSnapshots(retainedSnapshot || {}, observedSnapshot);
      let hydrationDegraded = false;
      const hydratedSnapshot = hydrationActionsPerformed > 0 || consecutiveHydrationFailures >= 2
        ? retainedSnapshot
        : await hydrateXhsCommentSnapshot(retainedSnapshot, {
          noteId,
          fetchJson: fetchXhsJsonViaBridge,
          shouldStop,
          waitIfPaused,
          hydrateReplies: shouldHydrateApiReplies,
          maxSubPagesPerRoot: shouldExpandReplies ? 30 : 6,
          maxExternalActions: 1,
          beforeExternalAction: async () => {
            hydrationActionAttempted = true;
            await actionGate.before({ kind: 'api_page' });
          },
          afterExternalAction: async () => {
            await actionGate.after({ kind: 'api_page' });
          },
        }).then((value) => {
          consecutiveHydrationFailures = 0;
          return value;
        }).catch(() => {
          hydrationDegraded = true;
          hydrationDegradedEver = true;
          consecutiveHydrationFailures += 1;
          return retainedSnapshot;
        });
      hydrationActionsPerformed = Number(hydratedSnapshot?.hydrationMeta?.actionsPerformed || 0);
      retainedSnapshot = mergeXhsCommentSnapshots(retainedSnapshot, hydratedSnapshot);
      retainedSnapshot.hydrationMeta = hydratedSnapshot.hydrationMeta;
      if (commentSessionKey) reusableApiSessions.set(noteId,{key:commentSessionKey,page:window,snapshot:retainedSnapshot,expiresAt:Date.now()+600000});
      apiObserved = apiObserved
        || hydratedSnapshot.pages.length > 0
        || hydratedSnapshot.subPages.length > 0;
      const perRootLimit = sampleReplyLimit?.() ?? maxSubComments;
      const apiComments = buildXhsCommentsFromSnapshot(hydratedSnapshot, {
        noteId,
        noteUrl,
        url: noteUrl,
        contentId,
      }, {
        // Standard detail applies its per-root limit after merging API and DOM identities.
        maxSubComments: sampleReplyLimit || depthMode === COMMENT_DEPTH_MODE.ALL_REPLIES ? 0 : maxSubComments,
        sortMode: 'unknown',
        collectionRunId,
        qualityMeta: hydrationDegraded
          ? {
              dataQuality: 'degraded',
              qualityReason: 'api_snapshot_partial',
              sourceTier: 'api',
            }
          : {},
      });

      // A successful request is not pagination progress. Repeated cursors and stable IDs
      // must yield to DOM while this Attempt still has time and rounds to scan it.
      const apiProgressKey = JSON.stringify([
        apiComments.map(comment => comment.commentId).sort(),
        [retainedSnapshot.pages, retainedSnapshot.subPages].map(pages =>
          pages.map(page => [page.rootCommentId || '', page.cursor || '', page.hasMore]).sort()),
      ]);
      repeatedApiPages = apiProgressKey === lastApiProgressKey ? repeatedApiPages + 1 : 0;
      lastApiProgressKey = apiProgressKey;
      if (repeatedApiPages >= 2 && (hydrationActionsPerformed > 0 || hydrationActionAttempted)) {
        apiNeedsDomFallback = true;
      }
      unreliableIdentitySeen ||= apiComments.some(c=>c.qualityReason==='synthetic_comment_id');
      for (const comment of apiComments) {
        await waitIfPaused();
        if (shouldStop()) break;
        if (maxTotal > 0 && allComments.length >= maxTotal) break;
        const key = requiresStableId
          ? normalizeId(buildCommentSeenId(comment))
          : `${comment.commentId}|${comment.parentCommentId || ''}|${comment.level || 1}`;
        if (!key || seenIds.has(key) || (requiresStableId && comment.qualityReason === 'synthetic_comment_id')) continue;
        if (comment.level > 1) {
          const root = normalizeId(String(comment.rootCommentId || comment.parentCommentId));
          const limit = sampleReplyLimit ? perRootLimit : incrementalBudget?.knownReplyCounts ? 2 : 0;
          const count = replyCounts.get(root) || 0;
          if (limit > 0 && count >= limit) continue;
          replyCounts.set(root, count + 1);
        }
        seenIds.add(key);
        allComments.push(comment);
        foundNew = true;
      }
      if (foundNew) {
        const context = getActiveCommentsContext();
        if (persist) await commentStore.bulkUpsert(allComments);
        await onSnapshot?.(withCommentCollectionReceipt({
          total: allComments.length,
          comments: [...allComments],
          stopReason: 'in_progress',
        }, {
          noteId,
          maxTotal,
          publicCommentCount: context?.publicCommentCount ?? observedPublicCommentCount,
        }));
      }
    }

    if (foundNew) {
      publishCountedProgress({
        status: 'collecting',
        current: allComments.length,
        message: `已通过页面 API 同步 ${allComments.length} 条评论${maxTotal > 0 ? `（上限 ${maxTotal}）` : ''}`,
      });
    }

    // A failed fresh-page request means this Attempt has no API state it can advance.
    // In allReplies mode, staying in this loop would repeatedly click the same visible
    // expand control before any DOM comment is parsed, leaving real page comments at 0.
    // Return to the shared DOM collector immediately; it owns parsing, reply expansion,
    // pacing, pause/stop boundaries and immutable snapshots for this fallback path.
    if (shouldFallbackToDomAfterFreshApiFailure({
      freshAttemptStarted,
      freshAttemptReady,
      apiObserved,
      currentTotal: allComments.length,
    })) {
      publishCountedProgress({
        status: 'collecting',
        current: 0,
        message: '本轮页面 API 未返回评论，切换到页面评论树采集',
      });
      break;
    }

    if (apiNeedsDomFallback) {
      diagnose('api_fallback', { captured: allComments.length, repeatedApiPages }, true);
      publishCountedProgress({ status: 'collecting', current: allComments.length,
        message: '页面 API 连续返回相同分页，切换到页面评论树采集',
      });
      break;
    }

    // The API hydrator is deliberately stepwise: after one network page this loop yields,
    // re-reads state and chooses the next single action instead of racing DOM scrolling.
    if (hydrationActionsPerformed > 0 || hydrationActionAttempted) {
      noNewCount = foundNew ? 0 : noNewCount;
      continue;
    }

    if (shouldExpandReplies && (hydrationDegradedEver || (Boolean(retainedSnapshot) && !apiReplyTraversalExhausted(retainedSnapshot))) && container) {
      const expandableTarget = findNextExpandableReplyTarget(container, { stalledReplyControls, stalledReplySurfaces });
      if (expandableTarget) {
        const expanded = await expandNextReply(expandableTarget.parentEl, {
          control: expandableTarget.control,
          waitIfPaused,
          shouldStop,
          waitBeforeAction: () => actionGate.before({ kind: 'dom_expand_reply' }),
          waitAfterAction: async ({ kind, beforeCount }) => {
            await waitForReplyRows(kind, beforeCount, () => expandableTarget.parentEl, shouldStop);
            await actionGate.after({ kind });
          },
        });
        if (expanded.acted) continue;
        if (expanded.reason === 'reply_expand_no_progress') {
          stalledReplyControls.add(expandableTarget.control);
          if (expandableTarget.surfaceKey) stalledReplySurfaces.add(expandableTarget.surfaceKey);
          if (findNextExpandableReplyTarget(container, { stalledReplyControls, stalledReplySurfaces })) continue;
        }
      }
    }

    if (!foundNew) {
      noNewCount++;
      publishCountedProgress({
        status: 'collecting',
        current: allComments.length,
        message: `本轮未同步到新评论，准备继续滚动加载（第 ${noNewCount}/${maxNoNew} 次）`,
      });
      if (noNewCount >= maxNoNew) {
        if (!apiObserved && allComments.length === 0) {
          return { total: 0, comments: [], apiObserved: false, stopReason: 'api_unobserved', probe: apiProbePayload() };
        }
        break;
      }
    } else {
      noNewCount = 0;
    }

    const nextSignals = readCommentSignalsSafe(resolveContainer() || container);
    if (nextSignals.hasEndMarker && noNewCount > 0) {
      onProgress?.({
        status: 'done',
        current: allComments.length,
        message: `检测到评论区已到底，停止采集（当前 ${allComments.length} 条）`,
      });
      break;
    }

    if (foundNew) {
      continue;
    }

    const nextContainer = resolveContainer() || container;
    if (nextContainer) {
      const surfaceProgressed = await loadMoreCommentSurface(nextContainer, DEFAULT_COMMENT_SCROLL_DISTANCE, {
        actionGate,
        shouldStop,
        waitIfPaused,
      });
      if (surfaceProgressed) noNewCount = 0;
    } else {
      await waitForPageSettle(500);
    }
  }

  if (persist && allComments.length > 0) {
    await commentStore.bulkUpsert(allComments);
  }

  const finalContainer = resolveContainer() || container;
  const finalSignals = readCommentSignalsSafe(finalContainer);
  if (riskStopped || shouldStop()) reusableApiSessions.delete(noteId);
  const finalContext = getActiveCommentsContext();
  const hasDomComments = Boolean(finalContainer?.querySelector?.('.parent-comment, .comment-item'));
  return {
    total: allComments.length,
    comments: allComments,
    apiObserved,
    probe: apiProbePayload(),
    traversal: {
      mainExhausted: retainedSnapshot?.pages?.at(-1)?.hasMore === false && !(maxTotal > 0 && allComments.length >= maxTotal),
      repliesExhausted: retainedSnapshot?.hydrationMeta?.pending === false && apiReplyTraversalExhausted(retainedSnapshot) && !finalSignals.hasExpandableReplies,
      identityReliable: !unreliableIdentitySeen && allComments.every(c => c.qualityReason !== 'synthetic_comment_id'),
    },
    needsDomContinuation: (apiNeedsDomFallback && hasDomComments)
      || (Boolean(sampleReplyLimit) && allComments.length < maxTotal && finalSignals.hasExpandableReplies)
      || shouldContinueDomAfterApi({
      depthMode,
      hydrationDegraded: hydrationDegradedEver,
      repliesIncomplete: shouldExpandReplies && Boolean(retainedSnapshot)
        && (!apiReplyTraversalExhausted(retainedSnapshot) || retainedSnapshot?.hydrationMeta?.pending === true),
      hasExpandableReplies: finalSignals.hasExpandableReplies,
      currentTotal: allComments.length,
      maxTotal,
      commentHint: resolveCommentContinuationHint(
        finalSignals.commentHint,
        publicCommentCount ?? finalContext?.publicCommentCount ?? observedPublicCommentCount,
      ),
      hasDomComments,
    }),
    stopReason: riskStopped
      ? 'risk_control'
      : (shouldStop()
        ? 'manual_stop'
        : (maxTotal > 0 && allComments.length >= maxTotal
        ? 'comment_cap_reached'
        : (finalSignals.hasEndMarker ? 'comment_area_end' : 'no_progress'))),
  };
}

async function collectCommentsFromDom({
  incrementalBudget = null, budgetState = null,
  diagnose = () => {},
  noteId = '',
  noteUrl = '',
  maxTotal = 0,
  maxSubComments = BATCH_CONFIG.maxSubComments,
  sampleReplyLimit = null,
  onProgress = null,
  onSnapshot = null,
  shouldStop = () => false,
  waitIfPaused = async () => {},
  commentDepthMode = COMMENT_DEPTH_MODE.TWO_LEVEL,
  collectionRunId = '',
  initialComments = [],
  publicCommentCount = null,
  initialIdentityReliable = true,
  persist = true,
  actionGate = createCommentActionGate({ shouldStop, waitIfPaused }),
} = {}) {
  noteUrl = noteUrl || window.location.href;
  noteId = noteId || noteUrl.split('/').pop()?.split('?')[0] || '';
  const contentId = noteId ? `xhs_${noteId}` : '';

  const resolveContainer = () => getActiveCommentsContext().container;
  let container = resolveContainer();
  if (!container) {
    throw new Error('未找到评论区域，请确认当前页面有评论');
  }

  await rewindCommentSurface(container, { actionGate, shouldStop, waitIfPaused });

  const normalizeId = normalizeXhsCommentId;
  const seeded = initializeCollectedComments(initialComments, normalizeId);
  const { allComments, seenIds } = seeded;
  const replyCounts = new Map(Object.entries(incrementalBudget?.knownReplyCounts || {})
    .map(([id, count]) => [normalizeId(id), count]));
  const seededRootIds = new Map();
  for (const comment of allComments) {
    if (comment.level > 1) {
      const root = normalizeId(comment.rootCommentId || comment.parentCommentId);
      replyCounts.set(root, (replyCounts.get(root) || 0) + 1);
    } else if (sampleReplyLimit) {
      seededRootIds.set(normalizeId(comment.commentId), comment.commentId);
    }
  }
  for (const id of incrementalBudget?.knownCommentIds || []) seenIds.add(normalizeId(id));
  const depthMode = String(commentDepthMode || COMMENT_DEPTH_MODE.TWO_LEVEL).trim() || COMMENT_DEPTH_MODE.TWO_LEVEL;
  let noNewCount = 0;
  const maxNoNew = depthMode === COMMENT_DEPTH_MODE.ALL_REPLIES ? 8 : DEFAULT_DOM_TOP_UP_MAX_NO_NEW;
  const shouldExpandReplies = Boolean(sampleReplyLimit) || depthMode === COMMENT_DEPTH_MODE.ALL_REPLIES;
  const stalledReplyControls = new WeakSet();
  const stalledReplySurfaces = new Set();
  const retriedSampleReplySurfaces = new Set();
  let unreliableIdentitySeen = !initialIdentityReliable;
  let bottomNudgeCount = 0;
  let riskStopped = false;
  let lastScannedSurface = null;

  while (!shouldStop()) {
    if (budgetState && (budgetState.remainingRounds-- <= 0 || Date.now() >= budgetState.deadline)) { budgetState.exhausted = true; break; }
    container = resolveContainer() || container;
    if (!container) break;
    await waitIfPaused();
    if (shouldStop()) break;
    if (maxTotal > 0 && allComments.length >= maxTotal) {
      onProgress?.({ status: 'done', message: `已达到设定上限 ${maxTotal} 条，停止采集` });
      break;
    }

    onProgress?.(withPageCommentCount({
      status: 'collecting',
      current: allComments.length,
      message: `正在扫描评论区，当前已采集 ${allComments.length} 条评论`,
    }, container));

    if (hasXhsCollectionRiskSignal()) {
      riskStopped = true;
      onProgress?.(withPageCommentCount({
        status: 'blocked',
        current: allComments.length,
        message: `检测到安全验证或访问受限，已停止本次评论采集（当前 ${allComments.length} 条）`,
      }, container));
      break;
    }

    if (!allComments.length && !incrementalBudget && !(publicCommentCount > 0)
        && getActiveCommentsContext().hasExplicitEmptyState) {
      return { total: 0, comments: [], stopReason: 'explicit_empty_state' };
    }
    diagnose('dom', { captured: allComments.length });
    const scannedSurface = getCommentSurfaceFingerprint(container);
    const parentComments = commentThreadRoots(container);
    const perRootLimit = sampleReplyLimit?.() ?? maxSubComments;
    const requiresStableId = Boolean(incrementalBudget || sampleReplyLimit);
    let foundNew = false;

    for (const parentEl of parentComments) {
      await waitIfPaused();
      if (shouldStop()) break;
      if (maxTotal > 0 && allComments.length >= maxTotal) break;

      const mainItemEl = findMainCommentItem(parentEl);
      const mainComment = parseCommentNode(mainItemEl);
      unreliableIdentitySeen ||= Boolean(mainItemEl && (!mainComment || mainComment.qualityReason==='synthetic_comment_id'));
      const mainId = normalizeId(mainComment?.commentId || '');
      const mainIsNew = Boolean(mainId && (!requiresStableId || mainComment.qualityReason !== 'synthetic_comment_id') && !seenIds.has(mainId));

      if (mainComment) {
        mainComment.noteId = noteId;
        mainComment.noteUrl = noteUrl;
        mainComment.contentId = contentId;
        mainComment.commentEntityId = `xhs_${noteId}_${mainComment.commentId}`;
        mainComment.platformCommentId = mainComment.commentId;
        mainComment.parentCommentId = '';
        mainComment.rootCommentId = mainComment.commentId;
        mainComment.level = 1;
        const declared = parentEl.querySelector('div.show-more')?.innerText?.match(/展开\s*(\d+)\s*条回复/);
        if (declared && !parentEl.querySelector('.comment-item-sub')) mainComment.reportedReplyCount = Number(declared[1]);
        mainComment.replyToCommentId = '';
        mainComment.replyToUserName = '';
        mainComment.sortMode = 'unknown';
        mainComment.platform = 'xhs';
        mainComment.collectionRunId = collectionRunId;
        mainComment.dataQuality = mainComment.dataQuality || 'degraded';
        mainComment.qualityReason = mainComment.qualityReason || 'api_unobserved_dom_fallback';
        mainComment.sourceTier = mainComment.sourceTier || 'dom';
      }

      if (mainIsNew) {
        foundNew = true;
        seenIds.add(mainId);
        allComments.push(mainComment);
      }

      const subItems = parentEl.querySelectorAll('.comment-item.comment-item-sub');
      let subCount = 0;

      for (const subEl of subItems) {
        await waitIfPaused();
        if (!sampleReplyLimit && perRootLimit > 0 && subCount >= perRootLimit) break;
        if (maxTotal > 0 && allComments.length >= maxTotal) break;

        const subComment = parseCommentNode(subEl);
        const subId = normalizeId(subComment?.commentId || '');
        unreliableIdentitySeen ||= !subComment || subComment.qualityReason === 'synthetic_comment_id';
        if (!subId || seenIds.has(subId) || (requiresStableId && (!mainComment
          || subComment.qualityReason === 'synthetic_comment_id' || mainComment.qualityReason === 'synthetic_comment_id'))) continue;

        const limit = sampleReplyLimit ? perRootLimit : incrementalBudget?.knownReplyCounts ? 2 : 0;
        const count = replyCounts.get(mainId) || 0;
        if (limit > 0 && count >= limit) break;
        replyCounts.set(mainId, count + 1);
        seenIds.add(subId);
        foundNew = true;
        const parentId = seededRootIds.get(mainId) || mainComment?.commentId || '';
        subComment.noteId = noteId;
        subComment.noteUrl = noteUrl;
        subComment.contentId = contentId;
        subComment.commentEntityId = `xhs_${noteId}_${subComment.commentId}`;
        subComment.platformCommentId = subComment.commentId;
        subComment.rootCommentId = parentId;
        subComment.level = 2;
        subComment.replyTargetSource = 'unconfirmed';
        subComment.sortMode = 'unknown';
        subComment.platform = 'xhs';
        subComment.collectionRunId = collectionRunId;
        subComment.dataQuality = subComment.dataQuality || 'degraded';
        subComment.qualityReason = subComment.qualityReason || 'api_unobserved_dom_fallback';
        subComment.sourceTier = subComment.sourceTier || 'dom';

        allComments.push(subComment);
        subCount++;
      }

      if (mainIsNew || subCount > 0) {
        onProgress?.(withPageCommentCount({
          status: 'collecting',
          current: allComments.length,
          message: `已采集 ${allComments.length} 条评论${maxTotal > 0 ? `（上限 ${maxTotal}）` : ''}`,
        }, container));
      }
    }

    lastScannedSurface = scannedSurface;
    if (foundNew) {
      bottomNudgeCount = 0;
      const context = getActiveCommentsContext();
      if (persist) await commentStore.bulkUpsert(allComments);
      await onSnapshot?.(withCommentCollectionReceipt({
        total: allComments.length,
        comments: [...allComments],
        stopReason: 'in_progress',
      }, {
        noteId,
        maxTotal,
        publicCommentCount: context?.publicCommentCount,
      }));
    }

    if (shouldExpandReplies && (!maxTotal || allComments.length < maxTotal)) {
      const expansionOptions = { stalledReplyControls, stalledReplySurfaces };
      if (sampleReplyLimit && perRootLimit > 0) {
        expansionOptions.mayExpandParent = (parent) => {
          const rootId = normalizeId(readDomCommentId(findMainCommentItem(parent)));
          return Boolean(rootId) && (replyCounts.get(rootId) || 0) < perRootLimit;
        };
      }
      const expandableTarget = findNextExpandableReplyTarget(container, expansionOptions);
      if (expandableTarget) {
        onProgress?.(withPageCommentCount({
          status: 'collecting',
          current: allComments.length,
          message: `正在按页展开回复（当前已取得 ${allComments.length} 条）`,
        }, container));
        const expanded = await expandNextReply(expandableTarget.parentEl, {
          control: expandableTarget.control,
          waitIfPaused,
          shouldStop,
          waitBeforeAction: () => actionGate.before({ kind: 'dom_expand_reply' }),
          waitAfterAction: async ({ kind, beforeCount }) => {
            await waitForReplyRows(kind, beforeCount, () => expandableTarget.parentEl, shouldStop);
            await actionGate.after({ kind });
          },
        });
        diagnose('dom_reply', { captured: allComments.length, action: expanded.reason });
        if (expanded.acted) {
          noNewCount = foundNew ? 0 : noNewCount;
          continue;
        }
        if (expanded.reason === 'reply_expand_no_progress') {
          // Re-scan before retrying so the next action uses the current control on this page.
          if (sampleReplyLimit && expandableTarget.surfaceKey
            && !retriedSampleReplySurfaces.has(expandableTarget.surfaceKey)) {
            retriedSampleReplySurfaces.add(expandableTarget.surfaceKey);
            noNewCount = 0;
            continue;
          }
          stalledReplyControls.add(expandableTarget.control);
          if (expandableTarget.surfaceKey) stalledReplySurfaces.add(expandableTarget.surfaceKey);
          onProgress?.(withPageCommentCount({
            status: 'collecting',
            current: allComments.length,
            message: `当前回复入口未产生新数据，继续检查其他楼层（已取得 ${allComments.length} 条）`,
          }, container));
          if (findNextExpandableReplyTarget(container, expansionOptions)) continue;
        }
      }
    }

    // querySelectorAll returns a static NodeList. A scroll/reply request can append the
    // final page while the awaited scan is still reading the previous list. Consume that
    // changed surface before THE END or the no-progress limit can terminate this Attempt.
    if (getCommentSurfaceFingerprint(resolveContainer() || container) !== scannedSurface) {
      noNewCount = 0;
      continue;
    }

    if (!foundNew) {
      const current = resolveContainer() || container;
      const currentSignals = readCommentSignalsSafe(current);
      const currentContext = getActiveCommentsContext();
      const scrollParent = findScrollContainer(current);
      if (shouldNudgeCommentSurfaceFromBottom({
        scrollTop: scrollParent?.scrollTop,
        clientHeight: scrollParent?.clientHeight,
        scrollHeight: scrollParent?.scrollHeight,
        currentTotal: allComments.length,
        pageCommentCount: currentContext?.publicCommentCount ?? currentSignals.commentHint,
        hasEndMarker: currentSignals.hasEndMarker,
        nudgeCount: bottomNudgeCount,
      })) {
        const nudged = await nudgeCommentSurfaceFromBottom(current, {
          actionGate,
          shouldStop,
          waitIfPaused,
        });
        if (nudged) {
          bottomNudgeCount++;
          onProgress?.(withPageCommentCount({
            status: 'collecting',
            current: allComments.length,
            message: `已到当前底部但目标尚未完成，回拉后继续加载（第 ${bottomNudgeCount}/${MAX_COMMENT_BOTTOM_NUDGES} 次）`,
          }, current));
          continue;
        }
      }
      noNewCount++;
      onProgress?.(withPageCommentCount({
        status: 'collecting',
        current: allComments.length,
        message: `本轮未发现新评论，准备继续滚动加载（第 ${noNewCount}/${maxNoNew} 次）`,
      }, container));
      if (noNewCount >= maxNoNew) break;
    } else {
      noNewCount = 0;
    }

    const nextSignals = readCommentSignals(resolveContainer() || container);
    if (nextSignals.hasEndMarker && noNewCount > 0) {
      onProgress?.({
        status: 'done',
        current: allComments.length,
        message: `检测到评论区已到底，停止采集（当前 ${allComments.length} 条）`,
      });
      break;
    }

    if (foundNew) {
      continue;
    }

    const nextContainer = resolveContainer() || container;
    const surfaceProgressed = await loadMoreCommentSurface(nextContainer, DEFAULT_COMMENT_SCROLL_DISTANCE, {
      actionGate,
      shouldStop,
      waitIfPaused,
    });
    if (surfaceProgressed) noNewCount = 0;
  }

  if (persist && allComments.length > 0) {
    await commentStore.bulkUpsert(allComments);
  }

  const finalContainer = resolveContainer() || container;
  const finalSignals = readCommentSignalsSafe(finalContainer);
  diagnose('dom_end', { captured: allComments.length, endMarker: finalSignals.hasEndMarker }, true);
  const finalSurfaceScanned = lastScannedSurface === getCommentSurfaceFingerprint(finalContainer)
    && !shouldStop() && !(maxTotal > 0 && allComments.length >= maxTotal);
  return {
    total: allComments.length,
    comments: allComments,
    traversal: {
      mainExhausted: finalSurfaceScanned && finalSignals.hasEndMarker,
      repliesExhausted: finalSurfaceScanned && finalSignals.hasEndMarker && !finalSignals.hasExpandableReplies,
      identityReliable: !unreliableIdentitySeen && allComments.every(c => c.qualityReason !== 'synthetic_comment_id'),
    },
    stopReason: riskStopped
      ? 'risk_control'
      : (shouldStop()
        ? 'manual_stop'
        : (maxTotal > 0 && allComments.length >= maxTotal
        ? 'comment_cap_reached'
        : (finalSurfaceScanned && finalSignals.hasEndMarker ? 'comment_area_end' : 'no_progress'))),
  };
}

// Signed prefixes can change as the thread loads. The /comment/ asset ID stays stable.
function commentImageKey(url) {
  const asset = url.match(/^https?:\/\/[^/]+\.xhscdn\.com\/(?:[^/]+\/)*comment\/([a-zA-Z0-9_-]{20,})(?:!|$)/);
  return asset?.[1] || url;
}

function commentPhotoSources(img) {
  if (img.closest?.('a.name, .avatar, .author-wrapper, .xhs-comment-video__cover, [class*="emoji"], [class*="sticker"]')) return [];
  if ((img.width > 0 && img.width < 30) || (img.height > 0 && img.height < 30)) return [];
  return extractImageSources(img);
}

/**
 * 采集评论区所有图片 URL（不含文字，仅图片）
 * @param {Object} options
 * @param {string} options.noteId
 * @param {Function} options.onProgress
 * @param {Function} options.shouldStop
 * @returns {Promise<{total: number, images: string[]}>}
 */
export async function collectCommentImages({
  noteId = '',
  onProgress = null,
  shouldStop = () => false,
  waitIfPaused = async () => {},
} = {}) {
  const resolveContainer = () => getActiveCommentsContext().container;
  let container = resolveContainer();
  if (!container) {
    throw new Error('未找到评论区域，请确认当前页面有评论');
  }

  const imagesByKey = new Map();
  const pageOrder = new Set();
  const actionGate = createCommentActionGate({ shouldStop, waitIfPaused });

  function addImage(img) {
    const sources = commentPhotoSources(img);
    const candidates = [...new Set(sources.flatMap(getHighQualityImageCandidates))];
    const url = candidates[0];
    if (!url) return false;
    const item = img.closest?.('.comment-item');
    const parent = item?.closest?.('.parent-comment');
    const commentId = normalizeXhsCommentId(readDomCommentId(item));
    const rootCommentId = normalizeXhsCommentId(readDomCommentId(findMainCommentItem(parent)));
    const key = commentId + '/' + commentImageKey(url);
    pageOrder.add(key);
    const existing = imagesByKey.get(key);
    if (existing) {
      existing.candidates = [...new Set([...existing.candidates, ...candidates])];
      return false;
    }
    imagesByKey.set(key, { commentId, rootCommentId, url, candidates, originalUrl: sources[0] });
    return true;
  }
  let noNewCount = 0;
  const maxNoNew = 4;
  let scanReason = 'no_progress';

  while (!shouldStop()) {
    container = resolveContainer() || container;
    if (!container) break;
    await waitIfPaused();
    if (shouldStop()) break;
    onProgress?.({
      status: 'collecting',
      current: imagesByKey.size,
      message: `正在扫描评论图片区，当前已发现 ${imagesByKey.size} 张`,
    });
    if (hasXhsCollectionRiskSignal()) {
      scanReason = 'risk_control';
      onProgress?.({
        status: 'blocked',
        current: imagesByKey.size,
        message: `检测到安全验证或访问受限，已停止本次评论图片采集（当前 ${imagesByKey.size} 张）`,
      });
      break;
    }

    const context = getActiveCommentsContext();
    if (!context.hasCommentItems && context.hasExplicitEmptyState && !(context.publicCommentCount > 0)) {
      scanReason = 'collector_complete';
      break;
    }
    const before = getCommentSurfaceFingerprint(container);
    for (const parent of container.querySelectorAll('.parent-comment')) {
      if (shouldStop()) break;
      if (parent.querySelector('div.show-more')) {
        await expandAllReplies(parent, 10, {
          shouldStop: () => shouldStop() || hasXhsCollectionRiskSignal(), waitIfPaused,
        });
      }
    }

    const images = container.querySelectorAll(
      '.comment-item img, .comment-item-sub img, .comment-image img, .note-image img, [class*="comment-img"] img'
    );
    let foundNew = false;
    pageOrder.clear();
    for (const img of images) {
      await waitIfPaused();
      if (shouldStop()) break;
      if (addImage(img)) foundNew = true;
    }
    onProgress?.({
      status: 'collecting', current: imagesByKey.size,
      message: `已发现 ${imagesByKey.size} 张评论图片`,
    });
    if (shouldStop()) break;
    if (hasXhsCollectionRiskSignal()) { scanReason = 'risk_control'; break; }
    const current = resolveContainer() || container;
    if (getCommentSurfaceFingerprint(current) !== before) {
      noNewCount = 0;
      continue;
    }
    const signals = readCommentSignals(current);
    if (signals.hasEndMarker) {
      scanReason = signals.hasExpandableReplies ? 'reply_gap' : 'collector_complete';
      break;
    }
    // Several screens of text can separate two photos. Only stalled scrolling counts.
    const moved = await loadMoreCommentSurface(current, 600, { actionGate, shouldStop, waitIfPaused });
    noNewCount = moved || foundNew ? 0 : noNewCount + 1;
    if (noNewCount >= maxNoNew) break;
  }

  // Newly expanded replies can insert photos before previously scanned ones.
  // Keep any earlier photos no longer mounted in the list.
  for (const key of imagesByKey.keys()) pageOrder.add(key);
  return {
    total: imagesByKey.size,
    images: [...pageOrder].map(key => imagesByKey.get(key)),
    stopReason: shouldStop() ? 'manual_stop' : scanReason,
  };
}

/**
 * 从评论 DOM 节点提取数据（含点赞数）
 */
function normalizeInlineText(value = '') {
  return String(value || '').replace(/\s+/g, ' ').trim();
}

function readElementText(el) {
  return String(el?.innerText || el?.textContent || '').trim();
}

function isTimeText(text = '') {
  return Boolean(commentDisplayTime(text));
}

function isLikeText(text = '') {
  const value = normalizeInlineText(text);
  if (!value || value === '回复') return false;
  if (value === '赞') return true;
  return /^[\d,.]+(?:\.\d+)?(?:万|亿|千|w|W|k|K)?\+?$/.test(value);
}

function isLikelyLocationText(text = '') {
  const value = normalizeInlineText(text);
  if (!value || isTimeText(value) || isLikeText(value)) return false;
  if (/回复|展开|评论|赞|作者|博主/.test(value)) return false;
  return /^[\u4e00-\u9fa5A-Za-z·]{2,16}$/.test(value);
}

function normalizeXhsUrl(url = '') {
  const value = String(url || '').trim();
  if (!value || /^javascript:/i.test(value)) return '';
  if (/^https?:\/\//i.test(value)) return value;
  if (value.startsWith('//')) return `https:${value}`;
  if (value.startsWith('/')) return `https://www.xiaohongshu.com${value}`;
  return value;
}

function extractUserIdFromProfileUrl(url = '') {
  const match = String(url || '').match(/\/user\/profile\/([^/?#]+)/i);
  return match ? match[1] : '';
}

function stripLeadingAuthor(text = '', author = '') {
  let value = normalizeInlineText(text);
  const name = normalizeInlineText(author);
  if (name && value.startsWith(name)) {
    value = normalizeInlineText(value.slice(name.length));
  }
  return value;
}

function splitTailTokens(text = '') {
  return normalizeInlineText(text)
    .split(/\s+/)
    .map((item) => item.trim())
    .filter(Boolean);
}

function readTailAfterTime(afterTimeText = '') {
  const tokens = splitTailTokens(afterTimeText);
  let ipLocation = '';
  let likeText = '';
  let replyCount = 0;
  let replyCountText = '';

  for (const token of tokens) {
    if (!ipLocation && isLikelyLocationText(token)) {
      ipLocation = token;
      continue;
    }
    if (!likeText && isLikeText(token)) {
      likeText = token;
      continue;
    }
    const replyMatch = token.match(/^(\d+)\s*条回复$/);
    if (replyMatch) {
      replyCountText = token;
      replyCount = Number(replyMatch[1] || 0) || 0;
    }
  }

  const joined = normalizeInlineText(afterTimeText);
  if (!replyCount) {
    const replyMatch = joined.match(/(\d+)\s*条回复/);
    if (replyMatch) {
      replyCountText = replyMatch[0];
      replyCount = Number(replyMatch[1] || 0) || 0;
    }
  }

  return {
    ipLocation,
    likeText,
    replyCount,
    replyCountText,
  };
}

function extractReplyTarget(contentText = '', author = '') {
  const value = stripLeadingAuthor(contentText, author);
  const directReply = value.match(/^回复\s+(.{1,40}?)\s*[:：]\s*(.+)$/);
  if (directReply) {
    return {
      replyToNickname: normalizeInlineText(directReply[1]),
      text: normalizeInlineText(directReply[2]),
    };
  }
  const namedReply = value.match(/^(.{1,40}?)\s+回复\s+(.{1,40}?)\s*[:：]\s*(.+)$/);
  if (namedReply) {
    return {
      replyToNickname: normalizeInlineText(namedReply[2]),
      text: normalizeInlineText(namedReply[3]),
    };
  }
  return {
    replyToNickname: '',
    text: value,
  };
}

export function parseCommentTextTail(rawText = '', author = '') {
  const lines = String(rawText || '')
    .split(/\n+/)
    .map((line) => normalizeInlineText(line))
    .filter(Boolean);
  const authorText = normalizeInlineText(author);
  let contentText = '';
  let timeText = '';
  let tailText = '';

  const timeLineIndex = lines.findIndex((line) => isTimeText(line));
  if (timeLineIndex >= 0) {
    timeText = lines[timeLineIndex];
    const contentLines = lines
      .slice(0, timeLineIndex)
      .filter((line, index) => !(index === 0 && authorText && line === authorText));
    contentText = normalizeInlineText(contentLines.join(' '));
    tailText = lines.slice(timeLineIndex + 1).join(' ');
  } else {
    const inlineText = normalizeInlineText(rawText);
    const match = inlineText.match(INLINE_TIME_TEXT_RE);
    if (match) {
      timeText = normalizeInlineText(match[1]);
      contentText = stripLeadingAuthor(inlineText.slice(0, match.index), authorText);
      tailText = inlineText.slice((match.index || 0) + match[0].length);
    } else {
      contentText = stripLeadingAuthor(inlineText, authorText);
    }
  }

  const replyParts = extractReplyTarget(contentText, authorText);
  const tail = readTailAfterTime(tailText);
  return {
    contentText: replyParts.text,
    replyToNickname: replyParts.replyToNickname,
    timeText,
    ...tail,
  };
}

function readDomCommentBody(el) {
  const innerContainer = el.querySelector('.comment-inner-container') || el;
  const body = [...innerContainer.querySelectorAll('.note-text')]
    .find((node) => node.closest('.comment-item') === el && !node.closest('.author-wrapper'));
  // An unrecognized body stays unknown. The full row includes the author badge
  // and remains available as raw evidence for diagnosing selector changes.
  const commentEmojiUrls = [...(body?.querySelectorAll?.('img.note-content-emoji') || [])]
    .map(img => img.currentSrc || img.src).filter(url => /^https?:/.test(url));
  return { text: readElementText(body), commentEmojiUrls };
}

function extractCommentImageUrls(el) {
  const images = new Map();
  for (const img of el.querySelectorAll('img')) {
    const [url] = commentPhotoSources(img);
    if (url && !images.has(commentImageKey(url))) images.set(commentImageKey(url), url);
  }
  return [...images.values()];
}

function extractMentionLinks(el, profileUrl = '') {
  const currentProfile = normalizeXhsUrl(profileUrl);
  return [...(el.querySelectorAll?.('a[href]') || [])]
    .map((link) => normalizeXhsUrl(link.getAttribute('href')))
    .filter((url, index, list) => url && url !== currentProfile && list.indexOf(url) === index);
}

function findMainCommentItem(parent) {
  if (parent?.matches?.(MAIN_COMMENT_ROW)) return parent;
  return parent?.querySelector(`:scope > ${MAIN_COMMENT_ROW}`)
    || parent?.querySelector(MAIN_COMMENT_ROW);
}

function commentThreadRoots(container) {
  const wrapped = Array.from(container.querySelectorAll('.parent-comment'));
  const direct = Array.from(container.querySelectorAll(MAIN_COMMENT_ROW)).filter(row =>
    !row.closest('.parent-comment') && !row.parentElement?.closest('.comment-item')
    && readDomCommentId(row) && isElementVisible(row));
  return [...wrapped, ...direct];
}

function readDomCommentId(el) {
  const platformId = el?.dataset?.commentId || el?.getAttribute?.('data-comment-id');
  if (platformId) return String(platformId).trim();
  const elementId = el?.dataset?.id || el?.getAttribute?.('data-id') || el?.id || '';
  return String(elementId).trim();
}

export function parseCommentNode(el) {
  if (!el) return null;

  const rawId = normalizeXhsCommentId(readDomCommentId(el));
  const authorEl = el.querySelector('.author-wrapper a.name')
    || el.querySelector('.author-wrapper a[href*="/user/profile/"]');
  const avatarLinkEl = el.querySelector('.avatar a') || authorEl;
  const author = normalizeInlineText(authorEl?.textContent || authorEl?.innerText || '');
  const rawText = readElementText(el);
  const parsedTail = parseCommentTextTail(rawText, author);
  const { text, commentEmojiUrls } = readDomCommentBody(el);
  if (!rawId && !text) return null;

  const commentId = rawId || `${author}_${text.slice(0, 50)}`;

  // 采集点赞数
  const likesEl = el.querySelector('.like-wrapper .count')
    || el.querySelector('.like .count')
    || el.querySelector('[class*="like"] .count')
    || el.querySelector('.comment-like .count');
  const likesText = normalizeInlineText(likesEl?.textContent || parsedTail.likeText || '');
  const likes = parseObservedCount(likesText);
  const date = el.querySelector('.date');
  const timeEl = [...(date?.querySelectorAll('span') || el.querySelectorAll?.('span') || [])]
    .filter((span) => !span.closest?.('.note-text, .author-wrapper'))
    .find((span) => isTimeText(span.textContent));
  const timeText = commentDisplayTime(timeEl?.textContent)
    || (!date ? commentDisplayTime(parsedTail.timeText) : '');
  const ipLocation = normalizeInlineText(el.querySelector('.date .location')?.textContent || parsedTail.ipLocation || '');
  const avatarUrl = el.querySelector('.avatar img.avatar-item')?.src
    || el.querySelector('.avatar img')?.src
    || '';
  const profileUrl = normalizeXhsUrl(authorEl?.getAttribute('href') || avatarLinkEl?.getAttribute('href') || '');
  const authorId = avatarLinkEl?.dataset?.userId
    || avatarLinkEl?.getAttribute?.('data-user-id')
    || extractUserIdFromProfileUrl(profileUrl)
    || '';
  const commentImageUrls = extractCommentImageUrls(el);
  const mentionLinks = extractMentionLinks(el, profileUrl);
  const replyHeader = el.querySelector('.comment-inner-container .content');
  const marker = replyHeader?.firstElementChild;
  const nickname = marker?.nextElementSibling;
  const replyToNickname = marker?.textContent.trim() === '回复' && nickname?.classList.contains('nickname')
    ? nickname.textContent.trim()
    : (replyHeader ? '' : parsedTail.replyToNickname);

  return {
    commentId,
    text,
    author,
    authorName: author,
    profileUrl,
    location: ipLocation,
    ipLocation,
    avatarUrl,
    authorId,
    time: timeText,
    publishedAt: null,
    publishedAtText: timeText,
    likes,
    likeText: likesText,
    replyCount: parsedTail.replyCount || 0,
    replyCountText: parsedTail.replyCountText || '',
    replyToNickname,
    replyToUserName: replyToNickname,
    commentImageUrls,
    commentEmojiUrls,
    mentionLinks,
    collectedAt: Date.now(),
    createdAt: Date.now(),
    syncStatus: 'pending',
    ...createCollectorQualityMeta({
      dataQuality: rawId ? 'degraded' : 'degraded',
      qualityReason: rawId ? 'api_unobserved_dom_fallback' : 'synthetic_comment_id',
      sourceTier: 'dom',
    }),
    ...createCollectorEvidence({
      rawPayload: {
        rawId,
        author,
        text,
        rawText,
        time: timeText,
        likesText,
        replyCount: parsedTail.replyCount || 0,
        replyCountText: parsedTail.replyCountText || '',
        replyToNickname,
        ipLocation,
        authorId,
        profileUrl,
        commentImageUrls,
        commentEmojiUrls,
        mentionLinks,
      },
      rawDomText: joinRawDomText([
        author,
        rawText,
        text,
        timeText,
        ipLocation,
      ]),
      rawUrl: window.location.href,
      rawSource: 'xhs.comments.dom.structured-body',
    }),
  };
}

/**
 * 展开所有子评论回复（递归版）
 * 支持多层级：每次点击展开按钮后重新扫描所有层级的「展开更多回复」
 */
export function isExpandMoreReplyTrigger(text = '') {
  return /展开/.test(String(text || '').trim());
}

function replyExpansionSurfaceKey(parentEl) {
  const main = parentEl?.querySelector?.(':scope > .comment-item:not(.comment-item-sub)')
    || parentEl?.querySelector?.('.comment-item:not(.comment-item-sub)');
  const rootId = String(main?.dataset?.commentId || main?.dataset?.id || main?.id || parentEl?.id || '');
  if (!rootId) return '';
  const replyIds = [...parentEl.querySelectorAll('.comment-item.comment-item-sub')]
    .map((item, index) => String(item?.dataset?.commentId || item?.dataset?.id || item?.id || index));
  return JSON.stringify([rootId, replyIds]);
}

export function findNextExpandableReplyTarget(container, {
  stalledReplyControls = new WeakSet(),
  stalledReplySurfaces = new Set(),
  mayExpandParent = () => true,
} = {}) {
  if (!container?.querySelectorAll) return null;
  for (const parentEl of container.querySelectorAll('.parent-comment')) {
    if (!mayExpandParent(parentEl)) continue;
    const surfaceKey = replyExpansionSurfaceKey(parentEl);
    if (surfaceKey && stalledReplySurfaces.has(surfaceKey)) continue;
    const control = [...parentEl.querySelectorAll('div.show-more')]
      .find((el) => isExpandMoreReplyTrigger(el?.textContent) && !stalledReplyControls.has(el));
    if (control) return { parentEl, control, surfaceKey };
  }
  return null;
}

function replyControlIsVisible(button) {
  if (typeof button?.getBoundingClientRect !== 'function') return true;
  const rect = button.getBoundingClientRect();
  const scrollParent = findScrollContainer(button);
  const parentRect = typeof scrollParent?.getBoundingClientRect === 'function'
    ? scrollParent.getBoundingClientRect()
    : { top: 0, bottom: globalThis.innerHeight || 0 };
  return rect.top >= parentRect.top - REPLY_CONTROL_VISIBILITY_EPSILON_PX
    && rect.bottom <= parentRect.bottom + REPLY_CONTROL_VISIBILITY_EPSILON_PX;
}

export async function expandNextReply(parentCommentEl, {
  control = null,
  waitIfPaused = async () => {},
  shouldStop = () => false,
  waitBeforeAction = () => waitForPageSettle(90),
  waitAfterAction = null,
} = {}) {
  await waitIfPaused();
  if (shouldStop()) return { acted: false, reason: 'stopped' };
  const button = control && isExpandMoreReplyTrigger(control?.textContent)
    ? control
    : [...parentCommentEl.querySelectorAll('div.show-more')]
      .find((el) => isExpandMoreReplyTrigger(el?.textContent));
  if (!button) return { acted: false, reason: 'no_expand_control' };

  const beforeCount = parentCommentEl.querySelectorAll('.comment-item.comment-item-sub').length;
  await waitBeforeAction({ kind: 'dom_expand_reply' });
  await waitIfPaused();
  if (shouldStop()) return { acted: false, reason: 'stopped' };
  if (!replyControlIsVisible(button)) {
    button.scrollIntoView({ behavior: 'auto', block: 'nearest' });
    if (typeof waitAfterAction === 'function') {
      await waitAfterAction({ kind: 'dom_reveal_reply', beforeCount });
    } else {
      await waitForPageSettle(420);
    }
    await waitIfPaused();
    return replyControlIsVisible(button)
      ? { acted: true, reason: 'reply_control_revealed' }
      : { acted: false, reason: 'reply_expand_no_progress', control: button };
  }
  button.click();
  if (typeof waitAfterAction === 'function') {
    await waitAfterAction({ kind: 'dom_expand_reply', beforeCount });
  } else {
    await waitForCondition(() => {
      const currentCount = parentCommentEl.querySelectorAll('.comment-item.comment-item-sub').length;
      const stillHasExpand = [...parentCommentEl.querySelectorAll('div.show-more')]
        .some((el) => isExpandMoreReplyTrigger(el?.textContent));
      return currentCount > beforeCount || !stillHasExpand;
    }, 800, 70);
  }
  await waitIfPaused();
  const afterCount = parentCommentEl.querySelectorAll('.comment-item.comment-item-sub').length;
  const stillExpandable = [...parentCommentEl.querySelectorAll('div.show-more')]
    .some((el) => isExpandMoreReplyTrigger(el?.textContent));
  if (afterCount <= beforeCount && stillExpandable) {
    return {
      acted: false,
      reason: 'reply_expand_no_progress',
      control: button,
      beforeCount,
      afterCount,
    };
  }
  return {
    acted: true,
    reason: 'reply_expanded',
    control: button,
    beforeCount,
    afterCount,
  };
}

export async function expandAllReplies(parentCommentEl, maxAttempts = 10, controls = {}) {

  while (maxAttempts > 0) {
    const result = await expandNextReply(parentCommentEl, controls);
    if (!result.acted) break;
    maxAttempts--;
  }
}

function findScrollContainer(element) {
  // Some note layouts scroll the comment panel itself. A wrapper can have
  // overflow-y: auto without any vertical range to load the next comment page.
  for (let candidate = element; candidate; candidate = candidate.parentElement) {
    if (!(candidate.scrollHeight > candidate.clientHeight)) continue;
    const overflowY = window.getComputedStyle(candidate).overflowY;
    if (overflowY === 'auto' || overflowY === 'scroll') return candidate;
  }
  return document.documentElement;
}

function extractImageSources(img) {
  if (!img) return [];
  const attrCandidates = [
    img.currentSrc,
    img.src,
    img.dataset?.src,
    img.dataset?.origin,
    img.dataset?.originSrc,
    img.getAttribute('data-src'),
    img.getAttribute('data-origin'),
    img.getAttribute('data-origin-src'),
    img.getAttribute('src'),
  ].filter(Boolean);

  const srcset = img.getAttribute('srcset') || '';
  if (srcset) {
    srcset.split(',').forEach((item) => {
      const [url] = item.trim().split(/\s+/);
      if (url) attrCandidates.push(url);
    });
  }

  // 采集图片节点及其祖先（最多 5 层）上的 href/data-*/style 背景图
  let cursor = img;
  for (let depth = 0; cursor && depth < 5; depth++) {
    const href = cursor.getAttribute?.('href') || '';
    if (href) attrCandidates.push(href);

    const style = cursor.getAttribute?.('style') || '';
    const bgUrls = extractUrlsFromBackground(style);
    bgUrls.forEach((value) => attrCandidates.push(value));

    const dataset = cursor.dataset || {};
    Object.keys(dataset).forEach((key) => {
      const value = dataset[key];
      if (typeof value !== 'string') return;
      const trimmed = value.trim();
      if (!trimmed) return;
      if (/^https?:\/\//i.test(trimmed) || /^\/\//.test(trimmed) || /^\/[^/]/.test(trimmed)) {
        attrCandidates.push(trimmed);
      }
    });
    cursor = cursor.parentElement;
  }

  const dedup = [];
  attrCandidates.forEach((value) => {
    if (!value) return;
    const normalized = String(value).trim();
    if (!normalized || dedup.includes(normalized)) return;
    if (!isLikelyImageUrl(normalized)) return;
    dedup.push(normalized);
  });
  return dedup;
}

function extractUrlsFromBackground(styleText) {
  if (!styleText || !styleText.includes('url(')) return [];
  const urls = [];
  const re = /url\((['"]?)(.*?)\1\)/g;
  let m;
  while ((m = re.exec(styleText)) !== null) {
    if (m[2]) urls.push(m[2].trim());
  }
  return urls;
}

function isLikelyImageUrl(url) {
  if (!url || /^data:|^javascript:/i.test(url)) return false;
  if (/\.(jpg|jpeg|png|gif|webp|avif)(\?|$)/i.test(url)) return true;
  if (/xhscdn|xhsimg|xhslink/i.test(url)) return true;
  if (/x-oss-process|imageView2|imageslim|thumbnail/i.test(url)) return true;
  return false;
}
