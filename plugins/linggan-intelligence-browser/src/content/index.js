import { douyinDetailReady } from '../platforms/douyin/noteDetail.js';
import { douyinDetailForDelivery } from '../linggan/douyinExecutionTarget.js';
import '../extensionPublicPath.js';
import '../content.css';
import { COLLECT_MODE, COMMENT_DEPTH_MODE, MSG } from '../shared/constants.js';
import { buildDiscoveryExecutionSummary, discoverWithScroll } from '../platforms/xhs/noteCollector.js';
import { fetchMediaCandidate } from '../linggan/mediaTransferRuntime.js';
import { showActionDialog } from './components/ActionDialog.jsx';
import { manualSettings, prepareDiscoveryReview, sourceKey } from '../linggan/manualBatch.js';
import { collectXhsNoteDetailPackage } from '../platforms/xhs/detailPackageCollector.js';
import { readCurrentXhsSearchSurfaceContext } from '../platforms/xhs/searchFilters.js';
import { collectComments, collectCommentImages } from '../platforms/xhs/commentCollector.js';
import { collectAuthor } from '../platforms/xhs/authorCollector.js';
import { BatchNoteController, BatchCommentController } from '../platforms/xhs/batchController.js';
import { ensureXhsCommentApiBridge } from '../platforms/xhs/commentApi.js';
import {
  injectUI, toggleStopButton, togglePauseResumeButtons, showToast, showCommentLimitDialog,
  showMediaDownloadDialog, showBatchSettingsDialog, ensureTaskControlBar, updateTaskControlBar,
  hideTaskControlBar,
} from '../platforms/xhs/uiInjector.js';
import { initThemeManager } from '../themes/themeManager.js';
import { createXhsPageController } from './xhsPageController.js';
import { isContextValid, reportDone, sendToBackground } from '../shared/messaging.js';
import { extractNoteId } from '../shared/utils.js';
import { localNoteId } from '../shared/targetIdentity.js';
import { createLingganContentRuntime } from '../linggan/contentRuntimeAdapter.js';
import { packageContentDetail } from '../linggan/producerRuntime.js';
import { LINGGAN_RUNTIME_ACTION } from '../linggan/runtimeActions.js';
import { getCollectionContext } from './collectionContext.js';
import { dispatchCapture } from '../linggan/manualDelivery.js';
import { buildXhsSurfaceNoteRecords } from '../linggan/localExecutionSupport.js';
import { explicitXhsDetailPageUrlInvalid } from '../shared/deadPageSignals.js';
import { installSelectorHealthReporter } from '../shared/selectorHealth.js';
import {
  observeXhsAccountFromDocument,
  observeXhsDetailRiskFromDocument,
  reportPassiveAccountEligibility,
} from '../linggan/accountEligibilityProbe.js';
import {
  detailPageSessionExecutionReceipt,
  validateDetailPageSessionPlan,
} from '../linggan/detailPageSessionStore.js';
import { loadDouyinRuntime } from './douyinRuntime.js';
import { registerCollectorReceiptSink } from '../runtime/collectorReceiptSink.js';
import { createNoteMediaDownloadService } from './noteMediaDownload.js';
import { noteStore } from '../db/noteStore.js';
import { createPageAwareness } from './pageAwareness.js';
import { capturePresetNotice, getPresetById, readActiveProjectId, runCapturePreset } from '../shared/capturePresets.js';


function platform() {
  const host = String(location.hostname || '').toLowerCase();
  return host.includes('douyin.com') ? 'douyin' : 'xhs';
}

function localTrustedAuthorization() {
  return Promise.resolve({ mode: 'LOCAL_TRUSTED', authorized: true });
}

const runtime = createLingganContentRuntime({ platform: 'xhs' });
let activeDouyinAdapter = null;
let pageAwareness = null;

async function assignActiveProjectIfSelected(noteId) {
  const cleanId = localNoteId(noteId, platform());
  if (!cleanId) return;
  const projectId = await readActiveProjectId();
  if (!projectId) return;
  await sendToBackground(LINGGAN_RUNTIME_ACTION.PROJECTS_ACTION, {
    op: 'bulkAssignProject',
    payload: { noteIds: [cleanId], projectId },
  }, { timeoutMs: 4000 }).catch(() => {});
}

async function runCapturePresetOnPage(presetId) {
  const workId = pageAwareness?.getCurrentWorkId();
  if (!workId) return { success: false, message: '请先打开作品详情页。' };

  const result = await runCapturePreset(presetId, async (step, preset) => {
    if (pageAwareness.getCurrentWorkId() !== workId) {
      return { success: false, state: 'target_changed', message: '作品已切换，请回到原页重试。' };
    }
    const options = {
      expectedContentId: workId,
      includeComments: false,
      maxTotal: preset.commentLimit,
      commentDepthMode: preset.commentDepthMode,
      triggerSource: 'popup_manual',
    };
    switch (step) {
      case 'content_detail': {
        const detail = await dispatchProducerRuntimeAction(LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_CONTENT, options);
        if (detail?.success) void assignActiveProjectIfSelected(workId);
        return detail;
      }
      case 'media_dialog': {
        const note = await noteStore.getById(localNoteId(workId, platform()));
        if (!note) return { success: false, state: 'media_unavailable' };
        const selection = await showMediaDownloadDialog(note);
        if (!selection) return { success: false, state: 'cancelled' };
        if (pageAwareness.getCurrentWorkId() !== workId) return { success: false, state: 'target_changed' };
        const summary = await manualMediaDownloadService.downloadNoteMediaFromRecord(note, {
          mediaTypes: selection.mediaTypes,
          ...(selection.namingTemplate ? { namingTemplate: selection.namingTemplate } : {}),
        });
        return { success: summary.success > 0 && !summary.failed, state: 'media_download_finished', summary };
      }
      case 'comments':
        return dispatchProducerRuntimeAction(LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_COMMENTS, options);
      case 'comment_images':
        return dispatchProducerRuntimeAction(LINGGAN_RUNTIME_ACTION.ACQUIRE_COMMENT_MEDIA, options);
    }
  });
  void pageAwareness.refresh({ force: true });
  return result;
}

async function startRepairFromBanner(repair) {
  if (!repair?.rootCommentId) return;
  const result = await dispatchProducerRuntimeAction(LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_COMMENTS, {
    repairRoot: repair.rootCommentId,
    expectedContentId: repair.noteId,
    maxTotal: 0,
    commentDepthMode: COMMENT_DEPTH_MODE.ALL_REPLIES,
    triggerSource: 'popup_manual',
  });
  if (!result?.success) throw new Error(result?.message || '补采未启动，请回到原作品后重试。');
  void pageAwareness?.refresh({ force: true });
}

async function startPickedBatchFromPage(kind, ids = []) {
  if (!ids.length) return;
  const context = await getCollectionContext(platform()).catch(() => ({ mode: 'search' }));
  const mode = context?.mode === 'profile' ? 'profile' : 'search';
  const action = kind === 'comments'
    ? LINGGAN_RUNTIME_ACTION.START_BATCH_COMMENTS
    : LINGGAN_RUNTIME_ACTION.START_BATCH_CONTENT;
  const result = await dispatchProducerRuntimeAction(action, {
    mode,
    count: ids.length,
    pickedIds: ids,
    triggerSource: 'popup_manual',
  });
  if (!result?.success) throw new Error(result?.message || '没有启动所选作品的采集，请核对当前名单。');
  void pageAwareness?.refresh({ force: true });
}

function startPageAwarenessEngine() {
  if (pageAwareness) return;
  pageAwareness = createPageAwareness({
    platform: platform(),
    onRunPreset: (presetId) => {
      void runCapturePresetOnPage(presetId).then((result) => {
        const notice = capturePresetNotice(result, getPresetById(presetId).label);
        showToast(notice.message, notice.tone);
      }).catch((err) => showToast(String(err?.message || '配方执行失败'), 'warning'));
    },
    onStartRepair: (repair) => {
      void startRepairFromBanner(repair).catch((err) => {
        showToast(String(err?.message || '补采启动失败'), 'warning');
      });
    },
    onStartPickedBatch: (kind, ids) => {
      void startPickedBatchFromPage(kind, ids).catch((err) => {
        showToast(String(err?.message || '批量采集启动失败'), 'warning');
      });
    },
    onShowToast: (msg, tone) => showToast(msg, tone),
  });
  pageAwareness.start();
}

// 页面上的结构自检（探过的与动作前的）统一交给 background 存：页面会随导航消失，
// 诊断不该跟着消失。这是一条只出不进的旁注——上报失败不改变页面上正在做的任何事。
installSelectorHealthReporter((snapshot) => sendToBackground(
  LINGGAN_RUNTIME_ACTION.REPORT_SELECTOR_HEALTH,
  { snapshot },
  { timeoutMs: 4000 },
));

// A dispatched detail tab begins loading while the page itself runs its signed comment request.
// The isolated world cannot see that response, so this tab asks the background once whether it
// belongs to a collection window and, only then, installs the passive MAIN-world capture before
// any page action. Ordinary browsing installs nothing.
function activatePassiveCommentCaptureForDispatchedTab() {
  if (platform() !== 'xhs') return;
  void sendToBackground(LINGGAN_RUNTIME_ACTION.IS_DISPATCHED_COLLECTION_TAB, {}, { timeoutMs: 4000 })
    .then((response) => {
      if (response?.dispatched === true) ensureXhsCommentApiBridge();
    })
    .catch(() => {});
}
activatePassiveCommentCaptureForDispatchedTab();

async function collectCurrentXhsDetailPackage(wd, options = {}) {
  // A direct detail request carries its attached comments in the same logical package.
  // The bridge remains task-triggered rather than becoming an always-on page observer.
  if (options.includeComments !== false) ensureXhsCommentApiBridge();
  const result = await collectXhsNoteDetailPackage(wd, options);
  return result.note;
}

// Human-operated media download stays available as a local, explicit action.  It is
// deliberately separate from Linggan receipt delivery, which only observes media slots.
const manualMediaDownloadService = createNoteMediaDownloadService({
  MSG,
  noteStore,
  sendToBackground,
  async readMedia(candidates) {
    try {
      return await fetchMediaCandidate(candidates, fetch);
    } catch (error) {
      if (!(error instanceof TypeError)) throw error;
      const reply = await sendToBackground(MSG.FETCH_BINARY_AS_DATA_URL, { candidates }, { timeoutMs: 60000 });
      if (!reply?.success || !reply.dataUrl) throw new Error(reply?.message || '链接不可用，请打开原作品重采。');
      return { ...reply, bytes: await (await fetch(reply.dataUrl)).blob() };
    }
  },
  collectNote: collectCurrentXhsDetailPackage,
  loadDouyinRuntime,
  extractNoteId,
});

function collectorSink(producer) {
  return {
    contentDetail: (note, { options } = {}) =>
      dispatchCapture(options?.taskSpec, () => producer.submitContentDetail(note, options)),
    mediaSlots: (note, { options } = {}) =>
      dispatchCapture(options?.taskSpec, () => producer.submitMediaSlots(note, options)),
    comments: (result, { noteId, options } = {}) =>
      dispatchCapture(options?.taskSpec, () => producer.submitComments(result, noteId || result.note?.noteId, options)),
    authorProfile: (author, { options } = {}) =>
      dispatchCapture(options?.taskSpec, () => producer.submitAuthor(author, options)),
    batchCheckpoint: (progress, { kind } = {}) =>
      dispatchCapture(null, () => producer.submitBatchCheckpoint(kind, progress)),
  };
}

class LingganBatchNoteController extends BatchNoteController {
  constructor(...args) {
    super(...args);
    // A note-detail package includes its attached comments. Install the existing bridge only
    // when a batch collection controller is actually created, never on ordinary page load.
    ensureXhsCommentApiBridge();
  }

  _emitProgress(payload) {
    super._emitProgress(payload);
    void dispatchCapture(null, () => runtime.submitBatchCheckpoint('xhs_batch_notes', payload)).catch(() => {});
  }
}

class LingganBatchCommentController extends BatchCommentController {
  constructor(...args) {
    super(...args);
    // The page bridge is needed by the mature comment collector, not by the passive
    // current-surface discovery control.  Keep initialization at the actual comment action.
    ensureXhsCommentApiBridge();
  }

  _emitProgress(payload) {
    super._emitProgress(payload);
    void dispatchCapture(null, () => runtime.submitBatchCheckpoint('xhs_batch_comments', payload)).catch(() => {});
  }
}

const xhsPageController = createXhsPageController({
  MSG,
  assertPluginAuthorized: localTrustedAuthorization,
  collectNote: collectCurrentXhsDetailPackage,
  collectComments: async (...args) => {
    // Do not install the old page bridge when a search/profile page merely loads.  It is only
    // needed if a user explicitly starts comment collection.
    ensureXhsCommentApiBridge();
    return collectComments(...args);
  },
  submitCommentCheckpoint: (result, noteId, settings) => dispatchCapture(settings?.taskSpec, () => runtime.submitComments(result, noteId, settings)),
  collectAuthor,
  collectCommentImages: async (...args) => collectCommentImages(...args),
  BatchNoteController: LingganBatchNoteController,
  BatchCommentController: LingganBatchCommentController,
  injectUI,
  toggleStopButton,
  togglePauseResumeButtons,
  showToast,
  showCommentLimitDialog,
  // This dialog is only reached by the explicit human media-download action.
  showMediaDownloadDialog,
  showBatchSettingsDialog,
  prepareDiscoveryReview: () => prepareDiscoveryReview(showActionDialog),
  manualBatchSettings: (kind, configure) => manualSettings('xhs', kind, showActionDialog, configure),
  ensureTaskControlBar,
  updateTaskControlBar,
  hideTaskControlBar,
  isContextValid,
  reportDone,
  extractNoteId,
  sendToBackground,
  downloadNoteMediaFromRecord: (note, options) => manualMediaDownloadService.downloadNoteMediaFromRecord(note, options),
  discoverSurface: async ({ mode, maximumQuota, scrollRounds, incrementalSearchBudget }) => {
    const expectedCount = Math.max(1, Number(maximumQuota) || 20);
    // 下拉次数由服务端的采样口径决定；没给就沿用采集器自己的默认。
    // **按次数控制，不按条数控制**：页面每次加载出多少条不由我们决定，
    // 只有「拉了几次」是能说准的事实，也只有它能被回执如实记下来。
    const rounds = Number(scrollRounds);
    const cards = await discoverWithScroll(
      mode === 'profile' ? '#userPostedFeeds' : '.feeds-container',
      Number.isFinite(rounds) && rounds >= 0 ? rounds : undefined,
      { expectedCount, incrementalSearchBudget },
    );
    const executionSummary = buildDiscoveryExecutionSummary(cards.discoveryMeta);
    if (mode === 'profile') {
      return {
        cards,
        pageFacts: {
          kind: 'xhs_profile_surface',
          requestedLimit: expectedCount,
          loadedCount: cards.length,
          ...executionSummary,
        },
        discoveryMeta: cards.discoveryMeta,
      };
    }
    return {
      cards,
      pageFacts: readCurrentXhsSearchSurfaceContext({
        requestedLimit: expectedCount,
        loadedCount: cards.length,
        stopReason: cards.discoveryMeta?.stopReason,
        ...executionSummary,
      }),
      discoveryMeta: cards.discoveryMeta,
    };
  },
  submitDiscovery: async (cards, context) => {
    if (!context.taskSpec) {
      await noteStore.bulkUpsert(buildXhsSurfaceNoteRecords(cards, {
        sourcePageUrl: location.href, searchKeyword: context.query, limit: context.maximumQuota,
        searchPageUrl: context.batchSelectionMode === 'search_order' ? sourceKey(location.href) : '',
        batchSelectionMode: context.batchSelectionMode, candidateCount: context.candidateCount,
      }));
    }
    return dispatchCapture(context.taskSpec, () => runtime.submitDiscovery(cards, context));
  },
});

async function initXhs() {
  registerCollectorReceiptSink(collectorSink(runtime));
  xhsPageController.initPage();
  void reportPassiveAccountEligibility({
    document,
    sendMessage: (message) => chrome.runtime.sendMessage(message),
  }).catch(() => {});
  console.info('[Linggan Intelligence Browser] XHS collector runtime active.');
}

async function initDouyin() {
  // Keep mature page readers and interaction locations. Its collector bridge uses the same
  // background contract; no Workbench runtime, authorization, station or poller is revived.
  const module = await loadDouyinRuntime();
  const douyinRuntime = createLingganContentRuntime({ platform: 'douyin' });
  module.DouyinAdapter.setRuntimeSink({
    ...collectorSink(douyinRuntime),
    download: (note, options) => manualMediaDownloadService.downloadNoteMediaFromRecord(note, options),
  });
  activeDouyinAdapter = module.DouyinAdapter;
  module.DouyinAdapter.init();
  document.addEventListener('click', (event) => {
    const button = event.target.closest('.lgboom-dy-btn, .lgboom-dy-task-btn');
    if (!button) return;
    event.preventDefault();
    const params = button.dataset.params ? JSON.parse(button.dataset.params) : {};
    Promise.resolve(module.DouyinAdapter.handleButtonClick(button.dataset.action, params)).catch((error) => {
      console.error('[Linggan Intelligence Browser] Douyin collector action failed', error);
    });
  });
  console.info('[Linggan Intelligence Browser] Douyin collector runtime active.');
}

async function init() {
  await initThemeManager().catch(() => {});
  if (platform() === 'douyin') await initDouyin();
  else await initXhs();
  startPageAwarenessEngine();
}

function dispatchXhsRuntimeAction(nextAction, params = {}) {
  // Reuse the mature XHS page controller without allowing Popup to invoke the old message
  // catalogue.  The synthetic element only supplies the existing UI action contract.
  const button = { dataset: { action: nextAction, params: JSON.stringify(params || {}) } };
  return xhsPageController.handleButtonClick({
    target: { closest: (selector) => selector === '.lgboom-btn' ? button : null },
  });
}

async function collectApprovedDetailPageSession(message = {}) {
  if (platform() !== message.taskSpec?.platform) throw new Error('detail_page_session_platform_not_supported');
  const taskSpec = message.taskSpec || {};
  const contentExternalId = String(taskSpec?.target?.contentExternalId || '').trim();
  const leaseRef = String(message.leaseRef || '').trim();
  if (!leaseRef || !contentExternalId) throw new Error('detail_page_session_identity_required');
  const plan = validateDetailPageSessionPlan(message.pageSessionPlan, contentExternalId);
  if (platform() === 'douyin') {
    const module = await loadDouyinRuntime();
    if (module.extractDouyinContentId(location.href) !== contentExternalId
        || module.detectDouyinSecurityChallenge({ root: document, href: location.href })) {
      throw new Error('detail_page_session_content_not_collected');
    }
    const result = await module.collectDouyinVideo({ expectedId: contentExternalId, triggerSource: 'scheduled' });
    const note = douyinDetailForDelivery(result.data, plan);
    return finishDetailSession({ note, taskSpec, plan, leaseRef, producer: createLingganContentRuntime({ platform: 'douyin' }) });
  }
  if (explicitXhsDetailPageUrlInvalid({
    currentUrl: location.href,
    title: document.title,
    expectedContentExternalId: contentExternalId,
  })) {
    return {
      success: false,
      state: 'detail_page_url_invalid',
      message: '当前详情链接已落到平台失效页；不会自动重新打开该链接。',
    };
  }
  let contentDelivery = null;
  let contentDeliveryFailure = null;
  let contentPackage = null;
  let observedNote = null;
  const queueDetailBeforeComments = async (note) => {
    observedNote = note;
    if (contentDelivery || contentDeliveryFailure) return;
    try {
      contentPackage ||= packageContentDetail({ platform: taskSpec.platform, note });
      contentDelivery = await runtime.submitContentDetail(note, {
        taskSpec,
        capturePackage: contentPackage,
        idempotencyKey: `detail-session:${taskSpec.taskId}:content_detail`,
      });
    } catch (error) {
      // The note stays in the page/local store.  Do not fail the page session
      // or trigger navigation; after comments finish we make one local-only
      // retry against that same immutable note before reporting the receipt.
      contentDeliveryFailure = error;
    }
  };

  const controller = new LingganBatchNoteController();
  await controller.start(COLLECT_MODE.DETAIL, null, {
    count: 1,
    targetNoteId: contentExternalId,
    includeComments: plan.lanes.includes('comments') || plan.lanes.includes('replies'),
    commentLimit: plan.commentLimit,
    commentDepthMode: plan.commentMode==='sample_30' ? COMMENT_DEPTH_MODE.TWO_LEVEL : plan.incrementalCommentBudget ? COMMENT_DEPTH_MODE.ALL_REPLIES : COMMENT_DEPTH_MODE.TWO_LEVEL,
    incrementalCommentBudget: plan.incrementalCommentBudget,
    commentSessionKey: message.commentSessionKey || '',
    resumeCommentSessionKey: message.resumeCommentSessionKey || '',
    maxSubComments: plan.commentMode === 'all_public' ? 0 : plan.replyExpandLimit,
    expandSampledReplies: message.expandSampledReplies !== false
      && plan.commentMode !== 'all_public' && plan.lanes.includes('replies'),
    taskSpec: plan.commentMode ? { ...taskSpec, commentMode: plan.commentMode, incrementalCommentBudget: plan.incrementalCommentBudget } : taskSpec,
    deferLingganDelivery: true,
    onDetailReady: queueDetailBeforeComments,
    onCommentSnapshot: async (snapshot) => {
      if (!observedNote || !taskSpec.collectionRunRef) return;
      // Each bounded page persists to the extension-owned cache. Recovery packages these
      // already obtained facts before another platform action, using prepared lane IDs.
      const stored = await sendToBackground(LINGGAN_RUNTIME_ACTION.STORE_DETAIL_PAGE_SESSION, {
        leaseRef, plan, note: observedNote, commentResult: snapshot,
        receipt: snapshot.collectionReceipt, detailTaskId: taskSpec.taskId,
        detailPackage: contentPackage, collecting: true,
      });
      if (stored?.success !== true) throw new Error('comment_checkpoint_not_persisted');
    },
    triggerSource: 'linggan_detail_page_session',
  });

  const note = controller.collected[0];
  if (!note || String(note.noteId || '').trim() !== contentExternalId) {
    throw new Error('detail_page_session_content_not_collected');
  }
  return finishDetailSession({ note, taskSpec, plan, leaseRef, producer: runtime, contentDelivery, contentPackage });
}

async function finishDetailSession({ note, taskSpec, plan, leaseRef, producer, contentDelivery, contentPackage }) {
  const packaged = note.__xhsDetailPackage || {};
  // The first durable deliverable is the detail lane itself.  A later cache
  // failure must not discard an already obtained body/media snapshot or force
  // another page visit just to make the other lanes convenient.
  contentPackage ||= packageContentDetail({ platform: taskSpec.platform, note });
  // The content script has the XHS origin; its IndexedDB is not shared with
  // the extension service worker.  Hand the bounded page facts to background,
  // which owns the cache used by the later independently claimed lanes.
  const stored = await sendToBackground(LINGGAN_RUNTIME_ACTION.STORE_DETAIL_PAGE_SESSION, {
    leaseRef, plan, note, commentResult: packaged.commentResult, receipt: packaged.receipt,
    detailTaskId: taskSpec.taskId, detailPackage: contentPackage,
  }).catch(() => null);
  if (stored?.success !== true) {
    return { success: false, state: 'detail_page_session_recovery_required',
      message: '同页通道缓存未能持久保存；已入队的正文继续交付，其余材料需处理。' };
  }
  const queued = contentDelivery || await producer.submitContentDetail(note, {
    taskSpec, capturePackage: contentPackage,
    idempotencyKey: `detail-session:${taskSpec.taskId}:content_detail`,
  });
  if (stored?.success === true && String(stored.cacheKey || '').trim()) {
    // A queue-marker failure may be replayed safely through the deterministic
    // outbox key. It must not turn this already persisted content package into
    // a reason to reopen the page.
    await sendToBackground(LINGGAN_RUNTIME_ACTION.MARK_DETAIL_PAGE_SESSION_TASK_QUEUED, {
      cacheKey: stored.cacheKey, taskId: taskSpec.taskId,
    }).catch(() => null);
  }
  return detailPageSessionExecutionReceipt({
    action: LINGGAN_RUNTIME_ACTION.COLLECT_NOTE_FULL,
    taskSpec,
    delivery: queued.delivery,
    submissionId: queued.submissionId,
  });
}

async function dispatchProducerRuntimeAction(action, message) {
  if (action === LINGGAN_RUNTIME_ACTION.COLLECT_NOTE_FULL) {
    return collectApprovedDetailPageSession(message);
  }
  const isDouyin = platform() === 'douyin';
  const map = isDouyin
    ? {
      [LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_CONTENT]: 'dy_collectVideo',
      [LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_COMMENTS]: 'dy_collectComments',
      [LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_AUTHOR]: 'dy_collectAuthor',
      [LINGGAN_RUNTIME_ACTION.START_BATCH_CONTENT]: 'dy_batchVideos',
      [LINGGAN_RUNTIME_ACTION.START_BATCH_COMMENTS]: 'dy_batchComments',
      [LINGGAN_RUNTIME_ACTION.OPEN_MEDIA_DIALOG]: 'dy_downloadVideo',
      [LINGGAN_RUNTIME_ACTION.ACQUIRE_COMMENT_MEDIA]: 'dy_collectCommentImages',
      [LINGGAN_RUNTIME_ACTION.PAUSE_ACTIVE_BATCH]: 'dy_pauseBatch',
      [LINGGAN_RUNTIME_ACTION.RESUME_ACTIVE_BATCH]: 'dy_resumeBatch',
      [LINGGAN_RUNTIME_ACTION.STOP_ACTIVE_BATCH]: 'dy_stopBatch',
    }
    : {
      [LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_CONTENT]: 'collectNote',
      [LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_COMMENTS]: 'collectComment',
      [LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_AUTHOR]: 'collectAuthor',
      [LINGGAN_RUNTIME_ACTION.DISCOVER_SURFACE]: 'discoverSurface',
      [LINGGAN_RUNTIME_ACTION.START_BATCH_CONTENT]: 'batchNotes',
      [LINGGAN_RUNTIME_ACTION.START_BATCH_COMMENTS]: 'batchComments',
      [LINGGAN_RUNTIME_ACTION.OPEN_MEDIA_DIALOG]: 'collectNoteWithManualMedia',
      [LINGGAN_RUNTIME_ACTION.ACQUIRE_COMMENT_MEDIA]: 'collectCommentImages',
      [LINGGAN_RUNTIME_ACTION.PAUSE_ACTIVE_BATCH]: 'pauseBatch',
      [LINGGAN_RUNTIME_ACTION.RESUME_ACTIVE_BATCH]: 'resumeBatch',
      [LINGGAN_RUNTIME_ACTION.STOP_ACTIVE_BATCH]: 'stopBatch',
    };
  const pageAction = map[action];
  if (!pageAction) return null;
  const params = {
    mode: message.mode,
    count: message.count,
    pickedIds: message.pickedIds,
    repairRoot: message.repairRoot,
    includeComments: message.includeComments,
    topByLikes: message.topByLikes,
    searchFilters: message.searchFilters,
    commentLimit: message.commentLimit,
    commentDepthMode: message.commentDepthMode,
    maxTotal: message.maxTotal,
    expectedContentId: message.expectedContentId,
    maxSubComments: message.maxSubComments,
    maximumQuota: message.maximumQuota ?? message.count,
    taskSpec: message.taskSpec,
    sortMode: message.sortMode,
    triggerSource: message.triggerSource || 'popup_linggan_runtime',
  };
  const isControl = [
    LINGGAN_RUNTIME_ACTION.PAUSE_ACTIVE_BATCH,
    LINGGAN_RUNTIME_ACTION.RESUME_ACTIVE_BATCH,
    LINGGAN_RUNTIME_ACTION.STOP_ACTIVE_BATCH,
  ].includes(action);
  let pageResult;
  if (isDouyin) {
    if (message.taskSpec) throw new Error('抖音暂不支持工位派单，请使用手动采集。');
    if (!activeDouyinAdapter) throw new Error('linggan_douyin_runtime_not_ready');
    pageResult = await activeDouyinAdapter.handleButtonClick(pageAction, params);
  } else {
    pageResult = await dispatchXhsRuntimeAction(pageAction, params);
  }
  if (pageResult?.success !== true) {
    return pageResult && typeof pageResult === 'object'
      ? pageResult
      : { success: false, state: 'page_action_receipt_missing' };
  }
  // This means the page reader actually accepted the action. It is deliberately not an
  // admission receipt; Popup must continue to describe delivery as pending until one exists.
  if (isControl || !message.taskSpec) {
    // Do not infer controls from a dispatched message. The controller is the only authority on
    // whether an active task actually transitioned state.
    return pageResult && typeof pageResult === 'object'
      ? pageResult
      : { success: false, state: 'no_active_task' };
  }
  const capability = Array.isArray(message?.taskSpec?.capabilitiesRequested)
    ? String(message.taskSpec.capabilitiesRequested[0] || '')
    : '';
  return {
    success: true,
    state: 'page_read_started',
    delivery: 'pending',
    action,
    capability,
    taskId: String(message?.taskSpec?.taskId || ''),
  };
}

chrome.runtime.onMessage.addListener((message = {}, _sender, sendResponse) => {
  const action = String(message.action || '');
  if (action === LINGGAN_RUNTIME_ACTION.GET_PAGE_CONTEXT) {
    getCollectionContext(platform()).then(context => sendResponse({
      success: true, context,
      ...(message.douyinDetailId && platform() === 'douyin'
        ? { detailReady: douyinDetailReady(document, location.pathname, message.douyinDetailId) } : {}),
    }))
      .catch(error => sendResponse({ success: false, message: error.message }));
    return true;
  }
  if (action === LINGGAN_RUNTIME_ACTION.OBSERVE_CLAIMED_TASK_ACCOUNT && platform() === 'douyin') {
    getCollectionContext('douyin').then(context => sendResponse({
      success: true, platformBlocked: context.platformBlocked === true, observation: null,
    })).catch(() => sendResponse({ success: false }));
    return true;
  }
  if (action === LINGGAN_RUNTIME_ACTION.OBSERVE_CLAIMED_TASK_ACCOUNT && platform() === 'xhs') {
    sendResponse({ success: true, observation: observeXhsAccountFromDocument(document) });
    return true;
  }
  if (action === LINGGAN_RUNTIME_ACTION.OBSERVE_CLAIMED_TASK_RISK && platform() === 'xhs') {
    sendResponse({ success: true, observation: observeXhsDetailRiskFromDocument(document) });
    return true;
  }
  if (action === LINGGAN_RUNTIME_ACTION.TOGGLE_DASHBOARD || action === LINGGAN_RUNTIME_ACTION.GET_STATS) {
    sendToBackground(action).then(sendResponse).catch(error => sendResponse({ success: false, message: error.message }));
    return true;
  }
  if (action === LINGGAN_RUNTIME_ACTION.OPEN_MEDIA_DIALOG && !message.taskSpec) {
    // The chooser lives on the page and stays open after the toolbar popup closes.
    void dispatchProducerRuntimeAction(action, message).catch(error => showToast(error.message, 'error'));
    sendResponse({ success: true, state: 'media_dialog_requested' });
    return true;
  }
  if (action === LINGGAN_RUNTIME_ACTION.RUN_CAPTURE_PRESET) {
    runCapturePresetOnPage(message.presetId)
      .then((result) => sendResponse(result || { success: true }))
      .catch((error) => sendResponse({ success: false, message: String(error?.message || error) }));
    return true;
  }
  if (action === LINGGAN_RUNTIME_ACTION.TOGGLE_CARD_PICKER) {
    const state = pageAwareness?.togglePicker?.(message.active) || { active: false, selectedCount: 0 };
    sendResponse({ success: true, ...state });
    return true;
  }
  if ([
    LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_CONTENT,
    LINGGAN_RUNTIME_ACTION.COLLECT_NOTE_FULL,
    LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_COMMENTS,
    LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_AUTHOR,
    LINGGAN_RUNTIME_ACTION.DISCOVER_SURFACE,
    LINGGAN_RUNTIME_ACTION.START_BATCH_CONTENT,
    LINGGAN_RUNTIME_ACTION.START_BATCH_COMMENTS,
    LINGGAN_RUNTIME_ACTION.ACQUIRE_COMMENT_MEDIA,
    LINGGAN_RUNTIME_ACTION.PAUSE_ACTIVE_BATCH,
    LINGGAN_RUNTIME_ACTION.RESUME_ACTIVE_BATCH,
    LINGGAN_RUNTIME_ACTION.STOP_ACTIVE_BATCH,
  ].includes(action)) {
    dispatchProducerRuntimeAction(action, message)
      .then((result) => {
        if (!message.taskSpec && result?.success && action === LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_CONTENT) {
          const workId = pageAwareness?.getCurrentWorkId?.();
          if (workId) void assignActiveProjectIfSelected(workId);
        }
        if (!message.taskSpec) void pageAwareness?.refresh({ force: true });
        sendResponse(result || { success: false, code: 'linggan_page_action_unavailable' });
      })
      .catch((error) => {
        // A detail session that cannot yield the exact server-approved note is
        // not a generic selector or extension failure.  Report the bounded
        // page-unavailable fact; background.js never transmits the raw error.
        const code = String(error?.message || '') === 'detail_page_session_content_not_collected'
          ? 'page_unavailable'
          : 'linggan_page_action_failed';
        sendResponse({ success: false, code, message: String(error?.message || error) });
      });
    return true;
  }
  return false;
});

if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', () => { void init(); }, { once: true });
else void init();
