import { detailDelivery } from '../shared/detailDelivery.js';
import { stopForXhsSlider } from '../platforms/xhs/sliderObservation.js';
import { readXhsKeyword } from '../shared/xhsSearch.js';
import { downloadMessage } from './mediaValidation.js';
import { createCommentTaskController } from './commentTaskController.js';
import { createCommentImageTaskController } from './commentImageTask.js';
import { COLLECT_MODE, COMMENT_DEPTH_MODE, TASK_STATE } from '../shared/constants.js';
import { isTerminalTaskState, resolveTaskState } from '../shared/taskUi.js';
import {
  runXhsSelectorBootstrapProbe,
  runXhsSelectorPreflight,
} from '../platforms/xhs/selectorHealth.js';
import {
  applyXhsSearchFilters,
  hasExplicitXhsSearchFilters,
  normalizeXhsSearchFilters,
  readXhsSearchFilterSnapshotByInject,
} from '../platforms/xhs/searchFilters.js';
import { parseCount } from '../shared/utils.js';
import { parseXhsCountValue } from '../platforms/xhs/noteCollector.js';


/**
 * 把服务端下发的采样口径翻成页面筛选。
 *
 * 服务端用「几天内」表达时间范围，而平台只提供四档（不限／一天内／一周内／半年内）。
 * 这里向上取到**不小于**请求的那一档：要 3 天却给「一天内」会漏掉第 2、3 天的内容，
 * 给「一周内」只是多采了一些——多采可以在读取时筛掉，漏采则无从补回。
 *
 * 这层映射是有损的，所以采完之后回写的是**页面上实际生效的筛选**，不是这里请求的值。
 */
function samplingFiltersFromTaskSpec(taskSpec) {
  const filters = {};
  const ranking = String(taskSpec?.ranking || '').trim();
  // 服务端的排序词与筛选表的取值是同一套（most_liked / most_commented / most_collected /
  // latest / comprehensive→general）；认不出来的一概不设，让页面保持当前排序。
  const RANKING_TO_SORT = {
    most_liked: 'most_liked',
    most_collected: 'most_collected',
    most_commented: 'most_commented',
    latest: 'latest',
    comprehensive: 'general',
  };
  if (RANKING_TO_SORT[ranking]) filters.sortBasis = RANKING_TO_SORT[ranking];
  const days = Number(taskSpec?.publishedWithinDays);
  if (Number.isFinite(days) && days > 0) {
    filters.publishTime = days <= 1 ? 'one_day' : (days <= 7 ? 'one_week' : 'half_year');
  }
  return filters;
}

/**
 * 从加载出来的内容里取点赞最高的前 N 篇。
 *
 * **Top N 只决定「采哪几篇」，返回顺序仍按页面原始位置**——按名次重排会让后续逐篇打开
 * 时来回滚动。名次单独记在 `__topRank` 上，它就是「爆」徽章的依据。
 */
function pickTopByLikes(cards, topByLikes) {
  const limit = Number(topByLikes);
  if (!Number.isFinite(limit) || limit <= 0 || !Array.isArray(cards) || cards.length <= limit) {
    return cards;
  }
  const ranked = cards
    .map((card, index) => ({ card, likes: parseCount(card?.likes), position: index }))
    .sort((a, b) => (b.likes || 0) - (a.likes || 0) || a.position - b.position)
    .slice(0, limit)
    .map((entry, rank) => ({ ...entry, rank: rank + 1 }))
    .sort((a, b) => a.position - b.position);
  return ranked.map((entry) => ({ ...entry.card, __topRank: entry.rank }));
}

function batchNoticeTone(state, message) {
  if (state === TASK_STATE.IDLE) return 'stopped';
  if (state === TASK_STATE.ERROR) return 'error';
  if (state !== TASK_STATE.DONE) return 'info';
  return message.includes('部分采集') ? 'warning' : 'success';
}

/** Keep the dispatched ranking when trimming a searched page to its sample size. */
function pickSearchSample(cards, limit, ranking) {
  if (!Array.isArray(cards)) return cards;
  const count = Number(limit);
  if (!Number.isInteger(count) || count <= 0 || cards.length <= count) return cards;
  if (ranking === 'most_liked' || !ranking) return pickTopByLikes(cards, count);
  const metric = ranking === 'most_commented' ? 'comments'
    : (ranking === 'most_collected' ? 'collects' : null);
  if (!metric || cards.some((card) => parseXhsCountValue(card?.[metric]) === null)) {
    // Search cards do not always expose comment/collect counts. In that case
    // the applied platform order is the only observed ranking, not a made-up 0.
    return cards.slice(0, count);
  }
  return cards
    .map((card, position) => ({ card, position, value: parseXhsCountValue(card[metric]) }))
    .sort((a, b) => b.value - a.value || a.position - b.position)
    .slice(0, count)
    .sort((a, b) => a.position - b.position)
    .map(({ card }) => card);
}

/**
 * 把这一轮**实际发生**的采样情况附到页面事实上。
 *
 * 记的是生效值而不是请求值：平台改了筛选文案、筛选没点上、时间档位被向上取整——
 * 这些都会让实际口径与下发的口径不同。只回写「我请求了什么」，回执就会替一次并未
 * 发生的采样背书。`snapshot` 直接读页面自己的筛选状态，是这里唯一可信的一手事实。
 *
 * `loadedCount` 与 `retained` 也一并记下：规格要求「实际取得数」不可省略，
 * 采不满是已知会发生的情况，只记目标数会让后续复核的基数是错的。
 */
async function withAppliedSampling(pageFacts, { filterOutcome, requested, loadedCount, retained }) {
  const requestedKeys = Object.keys(requested || {});
  if (!requestedKeys.length && !filterOutcome) return pageFacts;
  // 注入读取：`__INITIAL_STATE__` 是页面自己的变量，content script 在隔离世界里看不见它。
  // 直接读的那一版恒返回默认值，把一次真的按最多点赞采回的样本写成了「筛选没生效」。
  const effective = await readXhsSearchFilterSnapshotByInject(window);
  return {
    ...(pageFacts || {}),
    appliedSampling: {
      requested: requested || {},
      // 请求了筛选却没能应用时，reason 会说明为什么——那比默默采一轮有用。
      applied: Boolean(filterOutcome?.applied),
      reason: filterOutcome?.reason || null,
      // 读不到就说读不到。一份看起来像「什么都没选」的默认值会反过来污蔑一次正常采集。
      effective,
      loadedCount,
      retained,
    },
  };
}

const XHS_CONTEXT_REFRESH_MESSAGE = '插件刚更新，请刷新当前页面后再点一次，刷新后即可继续。';

export function formatXhsDetailDeliveryMessage(packageDelivery = {}) {
  const { state, message } = detailDelivery(packageDelivery?.lanes);
  const allAccepted = state === 'acknowledged' && packageDelivery?.state === 'acknowledged';
  return { allAccepted, message: allAccepted || state === 'local' ? message : '笔记详情已读取。' + message };
}

function hasDownloadableNoteMedia(note = {}) {
  return Boolean(
    (Array.isArray(note.images) && note.images.length > 0)
    || note.video
    || note.cover
    || note.coverUrl
    || (Array.isArray(note.livePhotoStreams) && note.livePhotoStreams.length > 0),
  );
}

function getDownloadableNoteMediaCount(note = {}) {
  return (note.cover || note.coverUrl || note.coverImg || note.thumbnail ? 1 : 0)
    + (note.images?.length || 0)
    + (note.video ? 1 : 0)
    + (note.livePhotoStreams?.length || 0);
}

function collectionFeedbackTone(delivery) {
  if (delivery === 'rejected') return 'warning';
  if (delivery === 'local' || delivery === 'acknowledged') return 'success';
  return 'info';
}

export function createXhsPageController({
  MSG,
  assertPluginAuthorized,
  collectComments,
  submitCommentCheckpoint,
  collectCommentImages,
  collectNote,
  collectAuthor,
  BatchNoteController,
  BatchCommentController,
  injectUI,
  toggleStopButton,
  togglePauseResumeButtons,
  showToast,
  showCommentLimitDialog,
  showMediaDownloadDialog,
  showBatchSettingsDialog,
  prepareDiscoveryReview,
  manualBatchSettings = (_, configure) => configure(),
  ensureTaskControlBar,
  updateTaskControlBar,
  hideTaskControlBar,
  isContextValid,
  reportDone,
  extractNoteId,
  sendToBackground,
  downloadNoteMediaFromRecord,
  discoverSurface,
  submitDiscovery,
} = {}) {
  let batchNoteCtrl = null;
  let batchCommentCtrl = null;
  let singleCommentCtrl = null;
  let lastUrl = '';
  let activeTaskType = null;
  let selectorProbeTimer = null;
  let lastTaskSnapshot = null;
  let pageInitialized = false;
  let pageObserver = null;
  let reinjectTimer = null;
  let reinjectPending = false;

  async function ensurePluginAuthorized() {
    if (typeof assertPluginAuthorized === 'function') {
      return assertPluginAuthorized();
    }
    return null;
  }

  function syncTaskUI(progress = {}) {
    const taskType = progress.taskType || activeTaskType;
    if (taskType == null) return;
    const taskState = resolveTaskState({
      taskState: progress.taskState,
      status: progress.status,
      fallback: TASK_STATE.RUNNING,
    });
    activeTaskType = taskType;
    lastTaskSnapshot = {
      taskType,
      taskState,
      total: progress.total || 0,
      current: progress.current || 0,
      message: progress.message || '',
    };
    updateTaskControlBar({
      visible: true,
      taskType,
      taskState: lastTaskSnapshot.taskState,
      total: lastTaskSnapshot.total,
      current: lastTaskSnapshot.current,
      message: lastTaskSnapshot.message,
    });

    if (progress.status === TASK_STATE.DONE || isTerminalTaskState(taskState)) {
      toggleStopButton(false);
      activeTaskType = null;
      lastTaskSnapshot = null;
      hideTaskControlBar();
    }
  }

  function startBatchTask(taskType) {
    activeTaskType = taskType;
    toggleStopButton(true);
    syncTaskUI({
      taskType,
      taskState: TASK_STATE.RUNNING,
      total: 0,
      current: 0,
      message: '准备中',
    });
  }

  const commentImageController = createCommentImageTaskController({
    MSG,
    collectCommentImages,
    sendToBackground,
    extractNoteId,
    showToast,
    syncTaskUI,
    startBatchTask,
    toggleStopButton,
    hideTaskControlBar,
    setActiveTaskType: (value) => {
      activeTaskType = value;
    },
  });

  singleCommentCtrl = createCommentTaskController({
    collectComments,
    submitCommentCheckpoint,
    showToast,
    syncTaskUI,
    startBatchTask,
    toggleStopButton,
    hideTaskControlBar,
    setActiveTaskType: (value) => {
      activeTaskType = value;
    },
  });

  function pauseActiveTask() {
    const running = [
      singleCommentCtrl?.isRunning() ? singleCommentCtrl : null,
      batchNoteCtrl?.isRunning ? batchNoteCtrl : null,
      batchCommentCtrl?.isRunning ? batchCommentCtrl : null,
      commentImageController?.isRunning() ? commentImageController : null,
    ].filter(Boolean);
    if (running.length === 0) return { success: false, state: 'no_active_task' };
    running.forEach((controller) => controller.pause());
    togglePauseResumeButtons(true);
    if (commentImageController?.isRunning() || singleCommentCtrl?.isRunning()) return { success: true, state: 'paused' };
    const current = Number(lastTaskSnapshot?.current || 0);
    const total = Number(lastTaskSnapshot?.total || 0);
    syncTaskUI({
      taskType: lastTaskSnapshot?.taskType || activeTaskType || (batchCommentCtrl?.isRunning ? 'batchComments' : 'batchNotes'),
      taskState: TASK_STATE.PAUSED,
      message: '已暂停',
      total,
      current,
    });
    return { success: true, state: 'paused' };
  }

  function resumeActiveTask() {
    const running = [
      singleCommentCtrl?.isRunning() ? singleCommentCtrl : null,
      batchNoteCtrl?.isRunning ? batchNoteCtrl : null,
      batchCommentCtrl?.isRunning ? batchCommentCtrl : null,
      commentImageController?.isRunning() ? commentImageController : null,
    ].filter(Boolean);
    if (running.length === 0) return { success: false, state: 'no_active_task' };
    running.forEach((controller) => controller.resume());
    togglePauseResumeButtons(false);
    if (commentImageController?.isRunning() || singleCommentCtrl?.isRunning()) return { success: true, state: 'running' };
    const current = Number(lastTaskSnapshot?.current || 0);
    const total = Number(lastTaskSnapshot?.total || 0);
    syncTaskUI({
      taskType: lastTaskSnapshot?.taskType || activeTaskType || (batchCommentCtrl?.isRunning ? 'batchComments' : 'batchNotes'),
      taskState: TASK_STATE.RUNNING,
      message: '继续采集',
      total,
      current,
    });
    return { success: true, state: 'running' };
  }

  function stopActiveTask() {
    const running = [
      singleCommentCtrl?.isRunning() ? singleCommentCtrl : null,
      batchNoteCtrl?.isRunning ? batchNoteCtrl : null,
      batchCommentCtrl?.isRunning ? batchCommentCtrl : null,
      commentImageController?.isRunning() ? commentImageController : null,
    ].filter(Boolean);
    if (running.length === 0) return { success: false, state: 'no_active_task' };
    running.forEach((controller) => controller.stop());
    toggleStopButton(false);
    hideTaskControlBar();
    activeTaskType = null;
    return { success: true, state: 'stopped' };
  }

  function scheduleSelectorBootstrapProbe(delayMs = 420) {
    clearTimeout(selectorProbeTimer);
    selectorProbeTimer = setTimeout(() => {
      selectorProbeTimer = null;
      runXhsSelectorBootstrapProbe({
        document,
        win: window,
      });
    }, delayMs);
  }

  function clearLifecycleTimers() {
    clearTimeout(selectorProbeTimer);
    clearTimeout(reinjectTimer);
    selectorProbeTimer = null;
    reinjectTimer = null;
    reinjectPending = false;
  }

  async function collectCurrentNoteToLinggan(options = {}) {
    showToast('正在采集笔记…', 'info');
    const note = await collectNote(window, options);
    if (note?.lingganDelivery?.delivery === 'local') {
      const failed = note.__xhsDetailPackage?.commentResult?.error;
      showToast(failed ? '笔记已保存到本机，评论未能读取。' : '笔记已保存到本机数据面板。', failed ? 'warning' : 'success');
      return note;
    }
    const delivery = formatXhsDetailDeliveryMessage(note?.lingganDetailPackageDelivery);
    showToast(delivery.message, delivery.allAccepted ? 'success' : 'info');
    return note;
  }

  async function downloadSelectedNoteMedia(note) {
    if (!hasDownloadableNoteMedia(note)) {
      showToast('当前笔记未发现可供人工下载的媒体。', 'info');
      return;
    }

    try {
      const selection = await showMediaDownloadDialog(note);
      const mediaTypes = selection === true ? undefined : selection?.mediaTypes;
      if (!selection || (selection !== true && mediaTypes?.length === 0)) return;

      const mediaCount = getDownloadableNoteMediaCount(note);
      showToast(`正在下载 ${selection?.count || mediaCount} 个媒体文件…`, 'info');
      const summary = await downloadNoteMediaFromRecord(note, {
        mediaTypes,
        ...(selection?.namingTemplate ? { namingTemplate: selection.namingTemplate } : {}),
      });
      showToast(
        downloadMessage(summary),
        summary?.failed > 0 ? 'warning' : 'success',
      );
    } catch (error) {
      if (error?.message) showToast('下载未完成：' + error.message, 'warning');
    }
  }

  async function handleButtonClick(e) {
    const btn = e.target.closest('.lgboom-btn');
    if (btn == null) return;

    const action = btn.dataset.action;
    const params = btn.dataset.params ? JSON.parse(btn.dataset.params) : {};

    if (isContextValid() === false) {
      showToast(XHS_CONTEXT_REFRESH_MESSAGE, 'warning');
      return { success: false, state: 'context_invalid', message: XHS_CONTEXT_REFRESH_MESSAGE };
    }

    if (!['stopBatch', 'pauseBatch', 'resumeBatch'].includes(action)) {
      try {
        await ensurePluginAuthorized();
      } catch (error) {
        const message = String(error?.message || 'Linggan 采集 adapter 尚未接通。');
        showToast(message, 'warning');
        return { success: false, state: 'authorization_unavailable', message };
      }
    }

    if (action !== 'stopBatch' && stopForXhsSlider(document)) {
      showToast('小红书要求安全验证，未开始采集。', 'stopped');
      return { success: false, state: 'blocked' };
    }
    const preflight = runXhsSelectorPreflight(action, {
      params,
      document,
      win: window,
    });
    if (preflight.ok === false) {
      showToast(preflight.message || '当前页面结构未通过预检，请刷新后重试。', 'warning');
      return {
        success: false,
        state: preflight.code || 'selector_preflight_failed',
        message: preflight.message || '当前页面结构未通过预检，请刷新后重试。',
      };
    }

    try {
      switch (action) {
        case 'collectNote': {
          const note = await collectCurrentNoteToLinggan({
            taskSpec: params.taskSpec,
            expectedNoteId: params.taskSpec?.target?.contentExternalId || params.expectedContentId,
            ...(params.taskSpec ? {} : { includeComments: params.includeComments }),
          });
          return {
            success: true,
            state: 'page_read_completed',
            delivery: note?.lingganDetailPackageDelivery?.state || note?.lingganDelivery?.delivery || 'pending',
          };
        }

        case 'collectNoteWithManualMedia': {
          const note = await collectCurrentNoteToLinggan();
          await downloadSelectedNoteMedia(note);
          break;
        }

        case 'collectComment': {
          await ensurePluginAuthorized();
          let commentSettings;
          if (params.taskSpec?.source === 'scheduled') {
            const capability = params.taskSpec.capabilitiesRequested?.[0];
            commentSettings = {
              // Background already decoded the server TaskSpec into the collector's execution
              // value. Zero means all public comments until a real stop, never "one comment".
              maxComments: Math.max(0, Number(params.maxTotal || 0) || 0),
              commentDepthMode: capability === 'replies' ? COMMENT_DEPTH_MODE.ALL_REPLIES : COMMENT_DEPTH_MODE.TWO_LEVEL,
              maxSubComments: Number(params.taskSpec.replyExpandLimit) || 0,
            };
          } else if (params.triggerSource === 'popup_manual') {
            commentSettings = {
              maxComments: params.maxTotal,
              commentDepthMode: params.commentDepthMode,
              repairRoot: params.repairRoot,
              noteId: params.expectedContentId,
            };
          } else {
            try {
              commentSettings = await showCommentLimitDialog({ noteId: extractNoteId(window.location.href) });
            } catch {
              break;
            }
          }
          if (commentSettings.noteId && commentSettings.noteId !== extractNoteId(window.location.href)) {
            showToast('作品已切换，请重新选择采集范围。', 'warning');
            return { success: false, state: 'target_changed' };
          }
          const commentResult = await singleCommentCtrl.start({
            repairRoot: commentSettings.repairRoot,
            noteId: params.taskSpec?.target?.contentExternalId || extractNoteId(window.location.href),
            noteUrl: window.location.href,
            maxTotal: commentSettings.maxComments,
            maxSubComments: params.taskSpec?.source === 'scheduled'
              ? commentSettings.maxSubComments
              : (commentSettings.commentDepthMode === COMMENT_DEPTH_MODE.ALL_REPLIES ? 0 : 200),
            commentDepthMode: commentSettings.commentDepthMode,
            taskSpec: params.taskSpec,
          });
          if (commentResult?.success === false) return commentResult;
          const receipt = commentResult?.lingganDelivery;
          const collectionState = commentResult?.collectionState;
          // Scheduled callers need the accepted page-action receipt independently of lane coverage.
          const manual = !params.taskSpec;
          const stopped = manual && ['risk_control', 'manual_stop'].includes(commentResult?.stopReason);
          const invalid = manual && collectionState === 'invalid_target';
          const partial = manual && collectionState === 'partial' && commentResult?.stopReason !== 'comment_cap_reached';
          return {
            success: !stopped && !invalid,
            state: stopped ? 'stopped' : invalid ? 'target_changed' : partial ? 'page_read_partial' : 'page_read_completed',
            collectionState,
            delivery: receipt?.delivery || (commentResult?.repairMessage ? 'local' : 'unknown'),
            replyDelivery: receipt?.replies?.delivery,
          };
        }

        case 'collectAuthor': {
          await ensurePluginAuthorized();
          showToast('正在采集博主信息...', 'info');
          const author = await collectAuthor({ taskSpec: params.taskSpec });
          showToast(author?.lingganDelivery?.delivery === 'local'
            ? `博主资料已保存到本机：${author.name}`
            : author?.lingganDelivery?.delivery === 'rejected' ? '博主资料已保存到本机，交付失败。'
            : author?.lingganDelivery?.delivery === 'acknowledged'
            ? `博主资料已被 Linggan 接纳：${author.name}`
            : `博主资料已读取，待本机 Linggan 交付：${author.name}`, collectionFeedbackTone(author?.lingganDelivery?.delivery));
          return {
            success: true,
            state: 'page_read_completed',
            delivery: author?.lingganDelivery?.delivery || 'pending',
          };
        }

        case 'discoverSurface': {
          if (typeof discoverSurface !== 'function' || typeof submitDiscovery !== 'function') {
            throw new Error('linggan_discovery_adapter_unavailable');
          }
          const mode = String(params.mode || '').trim();
          const suppliedQuota = Number(params.maximumQuota || params.limit || 0);
          // 服务端派下来的任务自带采样口径；此前这里恒为空筛选，于是排序从来没被设过，
          // 采回来的永远是页面当时碰巧的排序——回执里那句「按最多点赞采」是假的。
          const dispatchedSampling = samplingFiltersFromTaskSpec(params.taskSpec);
          let discoverySettings = {
            count: Number.isFinite(suppliedQuota) && suppliedQuota > 0 ? suppliedQuota : 0,
            searchFilters: normalizeXhsSearchFilters(dispatchedSampling),
          };
          // Page buttons ask for a real target.  Runtime dispatches may supply a quota directly
          // and therefore do not open another dialog.
          if (!discoverySettings.count) {
            try {
              discoverySettings = await showBatchSettingsDialog({
                title: mode === COLLECT_MODE.PROFILE ? '博主页发现设置' : '搜索发现设置',
                enableTopLikes: false,
                enableSearchFilters: mode === COLLECT_MODE.SEARCH,
              });
            } catch {
              break;
            }
          }
          const maximumQuota = Math.max(1, Number(discoverySettings.count || 20));
          const searchFilters = normalizeXhsSearchFilters(discoverySettings.searchFilters || {});
          let filterOutcome = null;
          if (mode === COLLECT_MODE.SEARCH && hasExplicitXhsSearchFilters(searchFilters)) {
            filterOutcome = await applyXhsSearchFilters(searchFilters, { document, win: window });
          }
          showToast(`正在按目标加载，最多 ${maximumQuota} 条…`, 'info');
          const review = !params.taskSpec && discoverySettings.reviewTargets ? prepareDiscoveryReview() : null;
          const discovered = await discoverSurface({
            mode,
            maximumQuota,
            scrollRounds: params.taskSpec?.scrollRounds,
            incrementalSearchBudget: params.taskSpec?.incrementalSearchBudget,
          });
          const loaded = Array.isArray(discovered) ? discovered : (Array.isArray(discovered?.cards) ? discovered.cards : []);
          // The historical topByLikes field supplies the retained sample size;
          // the frozen ranking decides which cards are retained.
          let cards = mode === COLLECT_MODE.SEARCH
            ? pickSearchSample(loaded, params.taskSpec?.topByLikes, params.taskSpec?.ranking)
            : loaded;
          if (!params.taskSpec) {
            cards = cards.slice(0, maximumQuota);
            if (!cards.length) {
              const blocked = discovered?.discoveryMeta?.stopReason === 'risk_control';
              showToast(blocked ? '页面访问受限，未保存摘要。' : '未发现作品，请确认列表已加载。', 'warning');
              return { success: false, state: blocked ? 'blocked' : 'no_candidates' };
            }
            if (review) {
              cards = await review(cards);
              if (!cards.length) {
                showToast('已取消，未保存摘要。', 'stopped');
                return { success: false, state: 'cancelled' };
              }
            }
          }
          const target = new URL(window.location.href);
          const query = readXhsKeyword(target.searchParams);
          const authorExternalId = mode === COLLECT_MODE.PROFILE
            ? (target.pathname.match(/\/user\/profile\/([^/?#]+)/)?.[1] || '')
            : '';
          const delivery = await submitDiscovery(cards, {
            query,
            ...(!params.taskSpec && {
              candidateCount: Math.min(loaded.length, maximumQuota),
              batchSelectionMode: mode === COLLECT_MODE.SEARCH ? 'search_order' : 'profile_order',
            }),
            authorExternalId,
            surface: 'target_driven_surface',
            pageFacts: await withAppliedSampling(
              Array.isArray(discovered) ? undefined : discovered?.pageFacts,
              { filterOutcome, requested: dispatchedSampling, loadedCount: loaded.length, retained: cards.length },
            ),
            maximumQuota,
            taskSpec: params.taskSpec,
          });
          const stopReason = Array.isArray(discovered) ? '' : discovered?.discoveryMeta?.stopReason;
          const stopCopy = {
            scroll_budget_completed: `已执行 ${discovered?.discoveryMeta?.scrollActions || 0} 次下拉`,
            bottom_confirmed: '已到页面底部',
            target_reached: '候选上限已达到',
            risk_control: '页面限制已触发',
            no_progress: '页面未继续加载',
          }[stopReason] || '页面加载已停止';
          const sampleLimit = mode === COLLECT_MODE.SEARCH
            ? (Number(params.taskSpec?.topByLikes) || maximumQuota) : maximumQuota;
          const resultText = review
            ? '已选 ' + cards.length + ' 篇摘要' + (stopReason === 'risk_control' ? '，页面访问受限' : '')
            : mode === COLLECT_MODE.SEARCH
            ? `发现 ${loaded.length}/${maximumQuota} 条候选，保留 ${cards.length}/${sampleLimit} 条；${stopCopy}`
            : `已采集 ${cards.length}/${maximumQuota} 条；${stopCopy}`;
          showToast(delivery?.delivery === 'local'
            ? `${resultText}，已保存到本机`
            : delivery?.delivery === 'rejected' ? `${resultText}，交付失败`
            : delivery?.delivery === 'acknowledged'
            ? `Linggan 已接纳：${resultText}`
            : `${resultText}，待本机 Linggan 交付`, stopReason === 'risk_control' ? 'warning' : collectionFeedbackTone(delivery?.delivery));
          return {
            success: true,
            state: 'page_read_completed',
            delivery: delivery?.delivery || 'pending',
          };
        }

        case 'batchNotes': {
          await ensurePluginAuthorized();
          let batchSettings;
          try {
            batchSettings = await manualBatchSettings('batchNotes', () => params.count ? params : showBatchSettingsDialog({
              title: '批量作品',
              enableTopLikes: params.mode !== COLLECT_MODE.SEARCH,
              enableSearchFilters: params.mode === COLLECT_MODE.SEARCH,
            }));
            if (!batchSettings) break;
          } catch (error) {
            if (error.message !== '用户已取消') showToast(error.message, 'warning');
            break;
          }
          batchNoteCtrl = new BatchNoteController();
          startBatchTask('batchNotes');
          const summary = await batchNoteCtrl.start(params.mode, (p) => {
            const taskState = resolveTaskState({
              taskState: p.taskState,
              status: p.status,
              fallback: TASK_STATE.RUNNING,
            });
            if (p.message) showToast(p.message, batchNoticeTone(taskState, p.message));
            syncTaskUI({ ...p, taskState });
            if (isTerminalTaskState(taskState)) {
              toggleStopButton(false);
              hideTaskControlBar();
              activeTaskType = null;
            }
          }, batchSettings);
          if (batchNoteCtrl.stopReason) {
            return { success: false, state: batchNoteCtrl.stopReason === 'risk_control' ? 'blocked' : 'stopped' };
          }
          if (summary?.itemsFailed) {
            return { success: true, state: 'page_read_partial', ...summary };
          }
          return { success: true, state: 'page_read_completed' };
        }

        case 'batchComments': {
          await ensurePluginAuthorized();
          let batchSettings;
          try {
            batchSettings = await manualBatchSettings('batchComments', () => params.count ? params : showBatchSettingsDialog({
              title: '批量评论',
              enableTopLikes: params.mode !== COLLECT_MODE.SEARCH,
              enableSearchFilters: params.mode === COLLECT_MODE.SEARCH,
              enableCommentDepth: true,
              enableCommentLimit: true,
            }));
            if (!batchSettings) break;
          } catch (error) {
            if (error.message !== '用户已取消') showToast(error.message, 'warning');
            break;
          }
          batchCommentCtrl = new BatchCommentController();
          startBatchTask('batchComments');
          await batchCommentCtrl.start(params.mode, (p) => {
            const taskState = resolveTaskState({
              taskState: p.taskState,
              status: p.status,
              fallback: TASK_STATE.RUNNING,
            });
            if (p.message) showToast(p.message, batchNoticeTone(taskState, p.message));
            syncTaskUI({ ...p, taskState });
            if (isTerminalTaskState(taskState)) {
              toggleStopButton(false);
              hideTaskControlBar();
              activeTaskType = null;
            }
          }, {
            selectTargets: batchSettings.selectTargets,
            pickedIds: batchSettings.pickedIds,
            count: batchSettings.count || 10,
            topByLikes: Boolean(batchSettings.topByLikes),
            searchFilters: batchSettings.searchFilters,
            commentLimit: Number(batchSettings.commentLimit || 0) || 0,
            commentDepthMode: batchSettings.commentDepthMode || COMMENT_DEPTH_MODE.TWO_LEVEL,
          });
          if (batchCommentCtrl.state === TASK_STATE.ERROR) return { success: false, state: 'page_read_failed' };
          if (batchCommentCtrl.stopReason) {
            return { success: false, state: batchCommentCtrl.stopReason === 'risk_control' ? 'blocked' : 'stopped' };
          }
          return { success: true, state: 'page_read_completed' };
        }

        case 'stopBatch':
          return stopActiveTask();

        case 'pauseBatch':
          return pauseActiveTask();

        case 'resumeBatch':
          return resumeActiveTask();

        case 'collectCommentImages':
          return await commentImageController.start();
      }
    } catch (err) {
      console.error('[灵感爆爆爆]', err);
      const errMsg = String(err?.message || '');
      if (/Extension context invalidated|context invalidated/i.test(errMsg) || isContextValid() === false) {
        showToast(XHS_CONTEXT_REFRESH_MESSAGE, 'warning');
        return { success: false, state: 'context_invalid', message: XHS_CONTEXT_REFRESH_MESSAGE };
      }
      if (action === 'batchNotes' || action === 'batchComments') {
        toggleStopButton(false);
        hideTaskControlBar();
        activeTaskType = null;
      }
      showToast(`操作失败：${err.message}`, 'error');
      return { success: false, state: 'page_read_failed', message: errMsg || '页面采集失败' };
    }
  }

  function initPage() {
    if (pageInitialized) return;
    pageInitialized = true;
    lastUrl = window.location.href;
    injectUI();
    ensureTaskControlBar();
    scheduleSelectorBootstrapProbe(420);

    pageObserver = new MutationObserver(() => {
      if (window.__lgboom_injecting) return;
      const urlChanged = window.location.href !== lastUrl;
      const uiMissing = !document.querySelector('.lgboom-btn-group');
      if (urlChanged === false && uiMissing === false) return;
      if (reinjectPending) return;

      reinjectPending = true;
      clearTimeout(reinjectTimer);
      reinjectTimer = setTimeout(() => {
        lastUrl = window.location.href;
        reinjectPending = false;
        injectUI();
        scheduleSelectorBootstrapProbe(urlChanged ? 420 : 760);
      }, urlChanged ? 280 : 680);
    });
    pageObserver.observe(document.body, { childList: true, subtree: true });

    document.addEventListener('click', handleButtonClick);
  }

  function cleanupPage() {
    clearLifecycleTimers();
    pageObserver?.disconnect();
    pageObserver = null;
    if (pageInitialized) {
      document.removeEventListener('click', handleButtonClick);
    }
    pageInitialized = false;
    lastUrl = '';
  }

  return {
    initPage,
    cleanupPage,
    handleButtonClick,
    syncTaskUI,
    startBatchTask,
    pauseActiveTask,
    resumeActiveTask,
    stopActiveTask,
    getBatchNoteCtrl: () => batchNoteCtrl,
    setBatchNoteCtrl: (value) => {
      batchNoteCtrl = value;
    },
    getBatchCommentCtrl: () => batchCommentCtrl,
    setBatchCommentCtrl: (value) => {
      batchCommentCtrl = value;
    },
    setActiveTaskType: (value) => {
      activeTaskType = value;
    },
  };
}
