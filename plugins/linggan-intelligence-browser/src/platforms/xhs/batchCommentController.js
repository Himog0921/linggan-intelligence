import { collectComments } from './commentCollector.js';
import { discoverNotesFromDOM, discoverWithScroll } from './noteCollector.js';
import { waitForPageSettle } from './antiDetect.js';
import { sendToBackground, reportProgress, reportDone } from '../../shared/messaging.js';
import { resolveXhsProfileFeedSelector } from './pageDetector.js';
import { BATCH_CONFIG, COLLECT_MODE, COMMENT_DEPTH_MODE, MSG, TASK_STATE } from '../../shared/constants.js';
import { parseCount } from '../../shared/utils.js';
import { requireBatchTargetCount } from '../../shared/batchLimits.js';
import { localExecutionStore } from '../../linggan/localExecutionStore.js';
import {
  createLocalExecutionHeartbeatReporter,
  createLocalExecutionHeartbeatLoop,
  buildLocalExecutionCreatePayload,
  buildXhsBatchCommentsProgressPatch,
  buildXhsBatchCommentsRunPatch,
  resolveBatchResumeState,
} from '../../linggan/localExecutionSupport.js';
import {
  applyXhsSearchFilters,
  hasExplicitXhsSearchFilters,
  normalizeXhsSearchFilters,
  readCurrentXhsSearchFilterSnapshot,
  summarizeXhsSearchFilters,
} from './searchFilters.js';
import {
  CLOSE_SELECTORS,
  selectXhsBatchCards,
  xhsRankLabel,
  isNoteDetailReady,
  isPopupOpen,
  isRiskControlPage,
  findNoteElementById,
  formatCompactCount,
  getActiveCommentsContext,
  shouldWaitForNoteState,
  waitForNoteState,
} from './batchShared.js';
import { BaseBatchController } from '../../shared/baseBatchController.js';

const REMOTE_NOTE_COLLECTION_TIMEOUT_MS = 120_000;
const NOTE_COLLECTION_TIMEOUT_ERROR_MESSAGE = '单篇评论采集长时间没有结束，已停止本篇并释放任务。';

async function resolveExistingBatchRun({ collectionRunId = '', externalTaskId = '', taskType = '' } = {}) {
  const explicitRunId = String(collectionRunId || '').trim();
  if (explicitRunId) {
    return localExecutionStore.getById(explicitRunId).catch(() => null);
  }
  const taskId = String(externalTaskId || '').trim();
  if (!taskId) return null;
  if (typeof localExecutionStore.getLatestResumableByExternalTaskId === 'function') {
    return localExecutionStore.getLatestResumableByExternalTaskId(taskId, { taskType }).catch(() => null);
  }
  return localExecutionStore.getLatestByExternalTaskId(taskId).catch(() => null);
}

function hydrateXhsCommentResumeState(runRecord = {}, completedTargetIds = []) {
  const completedSet = new Set((Array.isArray(completedTargetIds) ? completedTargetIds : [])
    .map((value) => String(value || '').trim().replace(/^xhs_/, ''))
    .filter(Boolean));
  const statuses = Array.isArray(runRecord?.resumeCheckpoint?.resultStatuses)
    ? runRecord.resumeCheckpoint.resultStatuses
    : [];
  const results = statuses
    .map((item) => ({
      noteId: String(item?.targetId || item?.noteId || '').trim().replace(/^xhs_/, ''),
      total: Math.max(0, Number(item?.totalComments || 0) || 0),
      collectionState: item.collectionState,
      analysisUsability: item.analysisUsability,
      error: String(item?.error || '').trim(),
    }))
    .filter((item) => item.noteId && completedSet.has(item.noteId));
  const total = results.reduce((sum, item) => sum + Number(item.total || 0), 0);
  return { results, total };
}

export function xhsCommentBatchOutcome({ itemsSucceeded, itemsPartiallyCollected, itemsFailed, totalComments }) {
  if (!itemsSucceeded && !itemsPartiallyCollected) {
    return { state: TASK_STATE.ERROR, message: itemsFailed
      ? '批量评论未取得有效结果，失败 ' + itemsFailed + ' 篇' : '没有可采集的作品' };
  }
  if (itemsFailed || itemsPartiallyCollected) {
    const parts = ['批量评论部分采集'];
    if (totalComments || itemsSucceeded) parts.push('已采集 ' + totalComments + ' 条');
    if (itemsPartiallyCollected) parts.push('范围未确认 ' + itemsPartiallyCollected + ' 篇');
    if (itemsFailed) parts.push('失败 ' + itemsFailed + ' 篇');
    return { state: TASK_STATE.DONE, partial: true, message: parts.join('，') };
  }
  return { state: TASK_STATE.DONE, message: '批量评论完成：共采集 ' + totalComments + ' 条评论' };
}

export class BatchCommentController extends BaseBatchController {
  constructor() {
    super();
    this.type = 'batchComments';
    this.results = [];
    this._containerSelector = '.feeds-container';
    this._mode = COLLECT_MODE.SEARCH;
    this._originUrl = '';
    this._topByLikes = false;
    this._allowNavigationFallback = true;
    this._commentLimit = 0;
    this._commentDepthMode = COMMENT_DEPTH_MODE.TWO_LEVEL;
    this._totalCommentsCollected = 0;
    this.stopReason = '';
    this._noteCollectionTimeoutMs = 0;
    this._blockingError = null;
    this._noteTimedOut = false;
    this._searchFilters = normalizeXhsSearchFilters();
    this._searchFilterSnapshot = null;
    this.reportHeartbeat = createLocalExecutionHeartbeatReporter({ localExecutionStore });
    this.heartbeatLoop = createLocalExecutionHeartbeatLoop({ reporter: this.reportHeartbeat });
  }

  async start(mode, onProgress, settings = {}) {
    const safeCount = requireBatchTargetCount(settings.count ?? 10);
    this.isRunning = true;
    this.isPaused = false;
    this.stopReason = '';
    this._setState(TASK_STATE.RUNNING, 'init');
    this.currentIndex = 0;
    this.results = [];
    this._totalCommentsCollected = 0;
    this._originUrl = window.location.href;
    this.onStateChange = typeof onProgress === 'function' ? onProgress : null;
    this._mode = mode;
    this._containerSelector = mode === COLLECT_MODE.PROFILE ? resolveXhsProfileFeedSelector() : '.feeds-container';
    this._topByLikes = Boolean(settings.topByLikes);
    this._allowNavigationFallback = this._containerSelector !== '#userPostedFeeds';
    this._commentLimit = Math.max(0, Number(settings.commentLimit || 0) || 0);
    this._commentDepthMode = String(settings.commentDepthMode || COMMENT_DEPTH_MODE.TWO_LEVEL).trim() || COMMENT_DEPTH_MODE.TWO_LEVEL;
    this._searchFilters = normalizeXhsSearchFilters(settings.searchFilters || {});
    this._searchFilterSnapshot = mode === COLLECT_MODE.SEARCH
      ? readCurrentXhsSearchFilterSnapshot(window)
      : null;
    const searchFilterSummary = summarizeXhsSearchFilters(this._searchFilters);
    if (mode === COLLECT_MODE.SEARCH && hasExplicitXhsSearchFilters(this._searchFilters)) {
      try {
        this._emitProgress({
          status: 'filtering',
          total: 0,
          current: 0,
          message: `正在应用小红书筛选：${searchFilterSummary}`,
        });
        const filterResult = await applyXhsSearchFilters(this._searchFilters, {
          document,
          win: window,
          onResultsWait: () => {
            this._emitProgress({
              status: 'filtering',
              total: 0,
              current: 0,
              message: `等待筛选结果加载：${searchFilterSummary}`,
            });
          },
        });
        this._searchFilterSnapshot = filterResult.snapshot;
      } catch (error) {
        const message = `小红书筛选失败：${String(error?.message || '请刷新搜索页后重试')}`;
        this.isRunning = false;
        this.isPaused = false;
        this._setState(TASK_STATE.ERROR, 'filtering');
        this._emitProgress({
          status: TASK_STATE.ERROR,
          phase: 'filtering',
          total: 0,
          current: 0,
          message,
          errorCode: 'xhs_search_filter_failed',
          reasonCode: 'xhs_search_filter_failed',
        });
        reportProgress(0, 0, message, {
          taskType: this.type,
          taskState: TASK_STATE.ERROR,
          phase: 'filtering',
          errorCode: 'xhs_search_filter_failed',
          reasonCode: 'xhs_search_filter_failed',
        });
        throw new Error(message);
      }
    }
    const triggerSource = String(settings.triggerSource || 'popup_manual').trim() || 'popup_manual';
    const externalTaskId = String(settings.externalTaskMeta?.externalTaskId || '').trim();
    const isRemoteDispatch = Boolean(externalTaskId);
    this.observationSource = isRemoteDispatch ? 'scheduled' : 'manual';
    this._noteCollectionTimeoutMs = Math.max(
      0,
      Number(settings.noteCollectionTimeoutMs ?? (isRemoteDispatch ? REMOTE_NOTE_COLLECTION_TIMEOUT_MS : 0)) || 0,
    );
    const existingCollectionRunId = String(settings.collectionRunId || '').trim();
    let existingRun = await resolveExistingBatchRun({
      collectionRunId: existingCollectionRunId,
      externalTaskId,
      taskType: this.type,
    });
    const runPayload = existingCollectionRunId || existingRun?.collectionRunId
      ? null
      : buildLocalExecutionCreatePayload({
        platform: 'xhs',
        taskType: 'batchComments',
        pageType: mode,
        triggerSource,
        pageUrl: window.location.href,
        config: {
          count: safeCount,
          topByLikes: this._topByLikes,
          commentLimit: this._commentLimit,
          commentDepthMode: this._commentDepthMode,
          searchFilters: mode === COLLECT_MODE.SEARCH ? this._searchFilters : undefined,
          searchFilterSummary: mode === COLLECT_MODE.SEARCH ? searchFilterSummary : undefined,
          searchFilterSnapshot: mode === COLLECT_MODE.SEARCH ? this._searchFilterSnapshot : undefined,
        },
        externalTaskMeta: settings.externalTaskMeta || {},
      });
    if (runPayload) {
      const run = await localExecutionStore.createRun(runPayload);
      this.collectionRunId = run.collectionRunId;
      existingRun = run;
    } else if (existingCollectionRunId || existingRun?.collectionRunId) {
      this.collectionRunId = existingCollectionRunId || existingRun.collectionRunId;
    } else {
      this.collectionRunId = '';
    }
    this.heartbeatLoop.stop();
    this.heartbeatLoop.start(this.collectionRunId, () => ({
      taskState: this.state,
      stage: this.isPaused ? 'paused' : 'collecting',
      current: this.currentIndex,
      total: this.noteList.length,
      message: this.isPaused
        ? `批量评论已暂停：第 ${this.currentIndex}/${this.noteList.length} 篇`
        : `批量评论执行中：第 ${this.currentIndex}/${this.noteList.length} 篇`,
    }));

    const pickedCards = settings.pickedIds?.length && !externalTaskId && settings.selectTargets;
    let noteList = Array.isArray(settings.noteList) ? settings.noteList.slice() : [];
    if (pickedCards) {
      if (isRiskControlPage()) {
        this.stop('risk_control');
        return this._finishStoppedBatch();
      }
      noteList = discoverNotesFromDOM(this._containerSelector);
    } else if (noteList.length === 0) {
      this._emitProgress({
        status: 'discovering',
        total: 0,
        current: 0,
        message: '正在扫描页面作品并准备评论任务...',
      });
      noteList = await discoverWithScroll(this._containerSelector, mode === COLLECT_MODE.PROFILE ? 14 : 10, {
        expectedCount: safeCount,
        rankLoadedCards: this._topByLikes && !!settings.selectTargets && !settings.externalTaskMeta?.externalTaskId,
      });
    }

    if (noteList.discoveryMeta?.stopReason === 'risk_control') {
      this.stop('risk_control');
      return this._finishStoppedBatch();
    }
    this.noteList = pickedCards ? noteList : selectXhsBatchCards(noteList, safeCount, this._topByLikes);
    if (settings.selectTargets && !settings.externalTaskMeta?.externalTaskId) {
      try {
        this.noteList = await settings.selectTargets(this.noteList, this.collectionRunId);
      } catch (error) {
        this.stop();
        throw error;
      }
      if (!this.isRunning || !this.noteList.length) {
        this.stop();
        await localExecutionStore.markStopped(this.collectionRunId, { stopReason: 'manual_stop' });
        this.state = TASK_STATE.IDLE;
        this._emitProgress({ status: this.state, message: '已取消，未执行采集' });
        return;
      }
    }
    const resumeState = resolveBatchResumeState({
      runRecord: existingRun,
      targets: this.noteList,
      getTargetId: (item) => item.noteId,
    });
    this.noteList = resumeState.targets;
    if (resumeState.resumed) {
      this.currentIndex = resumeState.nextIndex;
      const hydrated = hydrateXhsCommentResumeState(existingRun, resumeState.completedTargetIds);
      this.results = hydrated.results;
      this._totalCommentsCollected = hydrated.total;
      this._emitProgress({
        status: 'resuming',
        total: this.noteList.length,
        current: this.currentIndex,
        message: `已从本地记录恢复，前 ${this.currentIndex}/${this.noteList.length} 篇评论不重复采集`,
      });
    }

    this._emitProgress({
      status: 'started',
      total: this.noteList.length,
      current: 0,
      message: this._topByLikes
        ? `发现 ${this.noteList.length} 篇作品，已按点赞筛选，依次采集所选作品评论`
        : `发现 ${this.noteList.length} 篇作品，按当前顺位依次进入详情页采集评论${mode === COLLECT_MODE.SEARCH && hasExplicitXhsSearchFilters(this._searchFilters) ? `（页面筛选：${searchFilterSummary}）` : ''}`,
    });

    try {
      await this._collectLoop();
    } catch (error) {
      await this._cleanupAfterLoop();
      await this._markRunFailed(error);
      throw error;
    }
  }

  stop(reason) {
    this.heartbeatLoop.stop();
    super.stop(reason);
  }

  async _collectLoop() {
    while (this.currentIndex < this.noteList.length && this.isRunning) {
      await this._waitIfPaused();
      this._throwIfBlockingError();
      if (!this.isRunning) break;
      if (await this._pauseForRiskControl()) continue;

      const noteInfo = this.noteList[this.currentIndex];
      this.currentIndex += 1;
      this._noteTimedOut = false;
      const rankHint = this._topByLikes
        ? `｜${xhsRankLabel(noteInfo)}（赞 ${formatCompactCount(noteInfo.__likesParsed ?? parseCount(noteInfo.likes))}）`
        : '';

      this._emitProgress({
        status: 'collecting',
        total: this.noteList.length,
        current: this.currentIndex,
        message: `正在采集第 ${this.currentIndex}/${this.noteList.length} 篇评论${rankHint}`,
      });
      reportProgress(this.currentIndex, this.noteList.length, '评论采集中', {
        taskType: this.type,
        taskState: this.state,
        phase: 'collect',
      });
      void this.reportHeartbeat.report(this.collectionRunId, {
        taskState: this.state,
        stage: 'collecting',
        current: this.currentIndex,
        total: this.noteList.length,
        message: `正在采集第 ${this.currentIndex}/${this.noteList.length} 篇评论`,
      }).catch(() => {});

      const resultsBeforeAttempt = this.results.length;
      try {
        const captured = await this._captureNoteWithTimeout(noteInfo);
        if (!this.isRunning) break;
        if (!captured) {
          this.results.push({
            noteId: noteInfo.noteId,
            total: 0,
            error: 'comment_detail_not_accessible',
            stopReason: 'detail_unavailable',
          });
        }
      } catch (err) {
        console.warn(`[灵感爆爆爆] 评论采集失败: ${noteInfo.noteId}`, err);
        if (this.results.length === resultsBeforeAttempt) {
          this.results.push({
            noteId: noteInfo.noteId,
            total: 0,
            error: String(err?.message || err || 'comment_collection_failed'),
            stopReason: this._noteTimedOut ? 'time_budget' : 'collection_error',
          });
        } else if (this._noteTimedOut) {
          const partial = this.results.at(-1);
          if (partial?.noteId === noteInfo.noteId) {
            partial.collectionState = partial.collectionState === 'complete' ? 'complete' : 'partial';
            partial.stopReason = partial.collectionState === 'complete' ? partial.stopReason : 'time_budget';
            partial.error = partial.collectionState === 'complete' ? partial.error : NOTE_COLLECTION_TIMEOUT_ERROR_MESSAGE;
          }
        }
        if (this._blockingError) throw this._blockingError;
        await this._closeNotePopup();
      } finally {
        await this._syncRunProgress();
      }

      await waitForPageSettle(1700);
    }

    if (this.stopReason) return this._finishStoppedBatch();
    await this._cleanupAfterLoop();
    const runPatch = buildXhsBatchCommentsRunPatch({
      noteList: this.noteList,
      results: this.results,
    });
    const outcome = xhsCommentBatchOutcome(runPatch);
    if (this.collectionRunId) {
      if (outcome.state === TASK_STATE.ERROR) {
        await localExecutionStore.markFailed(this.collectionRunId, outcome.message, runPatch);
      } else {
        await this._finalizeCollectionRun('done', runPatch);
      }
    }
    this.state = outcome.state;
    this._emitProgress({ status: this.state, total: this.noteList.length, current: this.results.length, message: outcome.message });
    if (this.state === TASK_STATE.ERROR || outcome.partial) {
      reportProgress(this.results.length, this.noteList.length, outcome.message, {
        taskType: this.type, taskState: this.state, phase: outcome.partial ? 'partial' : 'error',
      });
    } else {
      reportDone('batchComments', this._totalCommentsCollected, { taskType: this.type, taskState: this.state, phase: 'done' });
    }
  }

  async _finalizeCollectionRun(status, patch = {}) {
    if (!this.collectionRunId) return null;
    const finalizer = status === 'stopped'
      ? localExecutionStore.markStopped
      : localExecutionStore.markDone;
    const updated = await finalizer.call(localExecutionStore, this.collectionRunId, patch);
    if (!updated) {
      throw new Error(`采集运行记录最终状态写入失败：${this.collectionRunId}`);
    }
    return updated;
  }

  _throwIfBlockingError() {
    if (this._blockingError) {
      throw this._blockingError;
    }
  }

  async _captureNote(noteInfo) {
    if (this._mode === 'detail') {
      const success = await this._captureCurrentDetail(noteInfo);
      if (success || !this.isRunning) return success;
      return this._captureByNavigation(noteInfo);
    }

    const success = await this._captureByPopup(noteInfo);
    if (!success && this.isRunning && this._allowNavigationFallback) {
      return this._captureByNavigation(noteInfo);
    }
    return success;
  }

  async _captureNoteWithTimeout(noteInfo) {
    const timeoutMs = this._noteCollectionTimeoutMs;
    if (!(timeoutMs > 0)) return this._captureNote(noteInfo);

    let timer = null;
    const capture = Promise.resolve().then(() => this._captureNote(noteInfo));
    try {
      const outcome = await Promise.race([
        capture.then((value) => ({ kind: 'captured', value })),
        new Promise((resolve) => {
          timer = window.setTimeout(() => {
            this._noteTimedOut = true;
            resolve({ kind: 'timeout' });
          }, timeoutMs);
        }),
      ]);
      if (outcome.kind === 'captured') return outcome.value;

      // Timeout is a stop request, not permission to start the next note. The current collector
      // observes `_noteTimedOut` through shouldStop; wait until it has drained all page actions
      // before the loop can navigate again.
      await capture.catch(() => null);
      throw new Error(NOTE_COLLECTION_TIMEOUT_ERROR_MESSAGE);
    } finally {
      if (timer) window.clearTimeout(timer);
    }
  }

  async _captureCurrentDetail(noteInfo) {
    if (!this._isNoteDetailPath(window.location.pathname, noteInfo.noteId)) {
      return false;
    }

    if (shouldWaitForNoteState(window.location.pathname, noteInfo.noteId)) {
      await waitForNoteState(noteInfo.noteId, 10000);
    }
    const commentsReady = await this._waitForCommentPipelineReady(noteInfo.noteId, 12000);
    if (!commentsReady) return false;

    await waitForPageSettle(170);

    const result = await this._collectOneNoteComments(noteInfo, noteInfo.url || window.location.href);
    this._totalCommentsCollected += Number(result?.total || 0);
    this.results.push({ noteId: noteInfo.noteId, ...result });
    return true;
  }

  async _captureByPopup(noteInfo) {
    const urlBefore = window.location.href;
    const element = await this._scrollToAndFindNote(noteInfo);
    const coverLink = element?.querySelector('a.cover');
    if (!coverLink) return false;

    coverLink.click();
    const pageReady = await this._waitForNoteLoad(noteInfo.noteId, 12000);
    if (!pageReady) {
      await this._goBackToList(urlBefore);
      return false;
    }

    if (shouldWaitForNoteState(window.location.pathname, noteInfo.noteId)) {
      await waitForNoteState(noteInfo.noteId, 10000);
    }
    const commentsReady = await this._waitForCommentPipelineReady(noteInfo.noteId, 12000);
    if (!commentsReady) {
      await this._goBackToList(urlBefore);
      await this._closeNotePopup();
      return false;
    }

    await waitForPageSettle(170);

    const result = await this._collectOneNoteComments(noteInfo, noteInfo.url);
    this._totalCommentsCollected += Number(result?.total || 0);
    this.results.push({ noteId: noteInfo.noteId, ...result });
    await this._goBackToList(urlBefore);
    return true;
  }

  async _captureByNavigation(noteInfo) {
    const urlBefore = window.location.href;
    const noteUrl = noteInfo.url || '/explore/' + noteInfo.noteId;
    const fullUrl = noteUrl.startsWith('http') ? noteUrl : 'https://www.xiaohongshu.com' + noteUrl;

    window.location.href = fullUrl;
    await this._waitForPageLoad(15000);
    if (shouldWaitForNoteState(window.location.pathname, noteInfo.noteId)) {
      await waitForNoteState(noteInfo.noteId, 10000);
    }
    const ready = await this._waitForCommentPipelineReady(noteInfo.noteId, 12000);
    if (!ready) {
      await this._goBackToList(urlBefore);
      return false;
    }

    await waitForPageSettle(170);

    const result = await this._collectOneNoteComments(noteInfo, fullUrl);
    this._totalCommentsCollected += Number(result?.total || 0);
    this.results.push({ noteId: noteInfo.noteId, ...result });
    await this._goBackToList(urlBefore);
    await waitForPageSettle(230);
    return true;
  }

  async _cleanupAfterLoop() {
    this.heartbeatLoop.stop();
    if (this.stopReason !== 'risk_control') await this._closeNotePopup();
    await sendToBackground(MSG.UNBLOCK_MEDIA).catch(() => {});
    this.isRunning = false;
    this.isPaused = false;
    if (this._pauseResolve) {
      this._pauseResolve();
      this._pauseResolve = null;
    }
  }

  async _pauseForRiskControl() {
    if (this.stopReason === 'risk_control') return true;
    if (!isRiskControlPage()) return false;
    this.stop('risk_control');
    this._emitProgress({
      status: TASK_STATE.STOPPING, phase: 'risk_control',
      total: this.noteList.length, current: this.currentIndex,
      message: '小红书要求安全验证，正在停止采集。',
    });
    return true;
  }

  _emitProgress(payload) {
    this.onStateChange?.({
      taskType: this.type,
      taskState: this.state,
      phase: payload.status || 'running',
      ...payload,
    });
  }

  _reportHeartbeat(message = '', patch = {}) {
    void this.reportHeartbeat.report(this.collectionRunId, {
      taskState: this.state,
      stage: patch.stage || 'collecting',
      current: Number(patch.current ?? this.currentIndex ?? 0),
      total: Number(patch.total ?? this.noteList.length ?? 0),
      message: String(message || '').trim(),
      force: Boolean(patch.force),
    }).catch(() => {});
  }

  async _syncRunProgress() {
    if (!this.collectionRunId) return;
    const runPatch = buildXhsBatchCommentsProgressPatch({
      noteList: this.noteList,
      results: this.results,
      processedCount: this.currentIndex,
    });
    await localExecutionStore.updateById(this.collectionRunId, runPatch).catch(() => {});
  }

  _buildPartialRunPatch() {
    return buildXhsBatchCommentsProgressPatch({
      noteList: this.noteList,
      results: this.results,
      processedCount: this.results.length,
    });
  }

  async _persistPausedState() {
    if (!this.collectionRunId || !localExecutionStore?.markPaused) return;
    await localExecutionStore.markPaused(this.collectionRunId, this._buildPartialRunPatch()).catch(() => {});
  }

  async _persistRunningState() {
    if (!this.collectionRunId) return;
    await localExecutionStore.updateById(this.collectionRunId, {
      ...this._buildPartialRunPatch(),
      status: 'running',
      finishedAt: undefined,
    }).catch(() => {});
  }

  async _persistStoppedState() {
    if (!this.collectionRunId) return;
    await localExecutionStore.markStopped(this.collectionRunId, { ...this._buildPartialRunPatch(), stopReason: this.stopReason }).catch(() => {});
  }

  _setState(state, phase = 'running') {
    this.state = state;
    this._emitProgress({
      status: state,
      phase,
      current: this.currentIndex,
      total: this.noteList.length,
      message: '',
    });
  }

  async _collectOneNoteComments(noteInfo, noteUrl) {
    const makeOptions = () => ({
      noteId: noteInfo.noteId,
      noteUrl,
      maxTotal: this._commentLimit,
      observationSource: this.observationSource,
      maxSubComments: this._commentDepthMode === COMMENT_DEPTH_MODE.ALL_REPLIES ? 0 : BATCH_CONFIG.maxSubComments,
      commentDepthMode: this._commentDepthMode,
      shouldStop: () => !this.isRunning || this._noteTimedOut,
      waitIfPaused: () => this._waitIfPaused(),
      collectionRunId: this.collectionRunId,
      onProgress: (progress) => {
        this._reportHeartbeat(progress?.message || `第 ${this.currentIndex}/${this.noteList.length} 篇评论采集中`, {
          stage: 'collecting',
          current: this.currentIndex,
          total: this.noteList.length,
        });
      },
    });

    const read = async () => {
      const result = await collectComments(makeOptions());
      if (result.stopReason === 'risk_control') this.stop('risk_control');
      return result;
    };
    let result = await read();
    if (!this.isRunning) return result;
    if (Number(result?.total || 0) > 0) return result;

    if (this._hasExplicitNoCommentsState()) {
      return result;
    }

    let commentHint = this._readVisibleCommentHint();
    if (commentHint > 0 || this._hasVisibleCommentItems()) {
      await this._waitForCommentPipelineReady(noteInfo.noteId, 3200);
      if (!this.isRunning) return result;
      await waitForPageSettle(340);
      result = await read();
      if (!this.isRunning || Number(result?.total || 0) > 0 || this._hasExplicitNoCommentsState()) return result;
    }

    await this._waitForCommentPipelineReady(noteInfo.noteId, 4200);
    if (!this.isRunning) return result;
    commentHint = this._readVisibleCommentHint();
    if (commentHint > 0 || this._hasVisibleCommentItems() || !this._hasExplicitNoCommentsState()) {
      await waitForPageSettle(420);
      result = await read();
    }

    return result;
  }

  async _waitForCommentPipelineReady(noteId, timeout = 12000) {
    const startedAt = Date.now();
    let stableRounds = 0;
    while (Date.now() - startedAt < timeout) {
      this._throwIfBlockingError();
      if (this._noteTimedOut) return false;
      if (await this._pauseForRiskControl()) return;
      const pathname = window.location.pathname || '';
      const inDetail = this._isNoteDetailPath(pathname, noteId) || isPopupOpen() || isNoteDetailReady();
      const context = getActiveCommentsContext();
      const hasContainer = Boolean(context.container);
      const hasCommentItems = Boolean(context.hasCommentItems);
      const hasCommentMeta = Boolean(context.hasCommentMeta || context.hasExplicitEmptyState);

      if (inDetail && hasContainer && (hasCommentItems || hasCommentMeta)) {
        stableRounds += 1;
        if (stableRounds >= 2) return true;
      } else {
        stableRounds = 0;
      }

      this._reportHeartbeat(`正在等待第 ${this.currentIndex}/${this.noteList.length} 篇评论上下文稳定`, {
        stage: 'context_check',
        current: this.currentIndex,
        total: this.noteList.length,
      });
      await waitForPageSettle(180);
    }
    return false;
  }

  async _settleAfterDetailReady() {
    const startedAt = Date.now();
    while (Date.now() - startedAt < 700) {
      const context = getActiveCommentsContext();
      const hasContainer = Boolean(context.container);
      const hasCommentItems = context.hasCommentItems;
      const hasCommentMeta = context.hasCommentMeta || context.hasExplicitEmptyState;
      if (hasContainer || hasCommentItems || hasCommentMeta) return;
      await waitForPageSettle(95);
    }
    await waitForPageSettle(210);
  }

  _waitForPageLoad(timeout) {
    return new Promise((resolve) => {
      if (document.readyState === 'complete') {
        resolve();
        return;
      }
      const timer = setTimeout(resolve, timeout);
      window.addEventListener('load', () => {
        clearTimeout(timer);
        resolve();
      }, { once: true });
    });
  }

  async _waitForNoteLoad(noteId, timeout = 15000) {
    const start = Date.now();
    while (Date.now() - start < timeout) {
      this._throwIfBlockingError();
      if (this._noteTimedOut) return false;
      if (await this._pauseForRiskControl()) return false;
      this._reportHeartbeat(`正在等待第 ${this.currentIndex}/${this.noteList.length} 篇详情页加载`, {
        stage: 'context_check',
        current: this.currentIndex,
        total: this.noteList.length,
      });
      const path = window.location.pathname || '';
      if (this._isNoteDetailPath(path, noteId)) {
        return true;
      }
      if (isPopupOpen() || isNoteDetailReady()) {
        return true;
      }
      await waitForPageSettle(290);
    }
    return false;
  }

  async _waitForCommentsReady(noteId, timeout = 12000) {
    const start = Date.now();
    while (Date.now() - start < timeout) {
      this._throwIfBlockingError();
      if (this._noteTimedOut) return false;
      if (await this._pauseForRiskControl()) return false;
      this._reportHeartbeat(`正在等待第 ${this.currentIndex}/${this.noteList.length} 篇评论区加载`, {
        stage: 'context_check',
        current: this.currentIndex,
        total: this.noteList.length,
      });
      const pathname = window.location.pathname || '';
      const inDetail = this._isNoteDetailPath(pathname, noteId);
      const context = getActiveCommentsContext();
      const hasContainer = Boolean(context.container);
      const hasCommentItems = context.hasCommentItems;
      const hasCommentMeta = context.hasCommentMeta || context.hasExplicitEmptyState;
      if (hasContainer && ((inDetail && (hasCommentItems || hasCommentMeta)) || hasCommentItems || hasCommentMeta)) {
        return true;
      }
      await waitForPageSettle(270);
    }
    return false;
  }

  async _scrollToAndFindNote(noteInfo) {
    this._reportHeartbeat(`正在定位第 ${this.currentIndex}/${this.noteList.length} 篇卡片`, {
      stage: 'discovering',
      current: this.currentIndex,
      total: this.noteList.length,
    });
    let element = findNoteElementById(noteInfo.noteId, this._containerSelector);
    if (element && document.body.contains(element)) {
      element.scrollIntoView({ behavior: 'auto', block: 'center' });
      await waitForPageSettle(170);
      return element;
    }

    const targetY = Math.max(Math.round((noteInfo._top || 0) - window.innerHeight * 0.8), 0);
    if (Math.abs(window.scrollY - targetY) > window.innerHeight) {
      window.scrollTo({ top: targetY, behavior: 'auto' });
      await waitForPageSettle(170);
    }

    const maxScrollAttempts = 18;
    const scrollStep = Math.round(window.innerHeight * 0.52);
    for (let i = 0; i < maxScrollAttempts; i += 1) {
      element = findNoteElementById(noteInfo.noteId, this._containerSelector);
      if (element && document.body.contains(element)) {
        element.scrollIntoView({ behavior: 'auto', block: 'center' });
        await waitForPageSettle(170);
        return element;
      }
      window.scrollBy({ top: scrollStep, behavior: 'auto' });
      await waitForPageSettle(190);
      if (window.scrollY > targetY + window.innerHeight * 3) break;
    }

    element = findNoteElementById(noteInfo.noteId, this._containerSelector);
    return element && document.body.contains(element) ? element : null;
  }

  async _goBackToList(originalUrl) {
    if (this.stopReason === 'risk_control') return;
    const currentUrl = window.location.href;
    if (currentUrl !== originalUrl) {
      window.history.back();
      for (let i = 0; i < 30; i += 1) {
        await waitForPageSettle(220);
        if (!this._isNoteDetailPath(window.location.pathname)) {
          await waitForPageSettle(210);
          return;
        }
      }
      window.location.href = originalUrl;
      await waitForPageSettle(1700);
    } else {
      await this._closeNotePopup();
    }
  }

  _isNoteDetailPath(pathname = window.location.pathname, noteId = '') {
    const path = String(pathname || '');
    const id = String(noteId || '').trim();
    if (/\/explore\/[a-z0-9]+/i.test(path) || /\/discovery\/item\/[a-z0-9]+/i.test(path) || /\/search_result\/[a-z0-9]+/i.test(path)) {
      return !id || path.includes(id);
    }
    return false;
  }


  _readVisibleCommentHint() {
    const context = getActiveCommentsContext();
    const text = String(context.text || document.body?.innerText || '').slice(0, 3000);
    const match = text.match(/共\s*(\d+)\s*条评论/);
    return match ? Number(match[1] || 0) : 0;
  }

  _hasVisibleCommentItems() {
    return Boolean(getActiveCommentsContext().hasCommentItems);
  }

  _hasExplicitNoCommentsState() {
    return Boolean(getActiveCommentsContext().hasExplicitEmptyState);
  }

  async _closeNotePopup() {
    if (this.stopReason === 'risk_control') return;
    for (const sel of CLOSE_SELECTORS) {
      try {
        const el = document.querySelector(sel);
        if (el && el.offsetWidth > 0 && el.offsetHeight > 0) {
          el.click();
          await waitForPageSettle(170);
          if (!isPopupOpen()) return;
        }
      } catch {
        // ignore selector failures
      }
    }

    try {
      await sendToBackground(MSG.DISPATCH_ESC);
      await waitForPageSettle(170);
    } catch {
      // ignore
    }
  }

  async _markRunFailed(error) {
    this.heartbeatLoop.stop();
    if (!this.collectionRunId) return;
    await localExecutionStore.markFailed(this.collectionRunId, error, {
      ...buildXhsBatchCommentsRunPatch({
        noteList: this.noteList,
        results: this.results,
      }),
      error: String(error?.message || error),
    }).catch(() => {});
  }
}
