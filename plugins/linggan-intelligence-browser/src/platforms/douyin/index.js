/**
 * 抖音平台适配器
 */
import { downloadMessage } from '../../content/mediaValidation.js';
import { manualSettings } from '../../linggan/manualBatch.js';
import { repairFields } from '../../shared/replyCoverage.js';
import { commentStore } from '../../db/commentStore.js';
import { showMediaDownloadDialog } from '../../content/components/MediaDownloadDialog.jsx';
import { batchFields, commentFields, readRememberedAllReplies, writeRememberedAllReplies } from '../../content/components/collectionFields.js';
import { reportDone, reportProgress } from '../../shared/messaging.js';
import { BATCH_CONFIG, COMMENT_DEPTH_MODE } from '../../shared/constants.js';
import {
  injectDouyinUI,
  showDouyinToast,
  hideDouyinProgressBar,
  showDouyinActionDialog,
  ensureDouyinTaskControlBar,
  updateDouyinTaskControlBar,
  hideDouyinTaskControlBar,
  cleanupDouyinInjectedUI,
} from './uiInjector.js';
import { detectDouyinPageType, DY_PAGE_TYPE, extractDouyinContentId } from './pageDetector.js';
import { collectDouyinVideo } from './videoCollector.js';
import { collectDouyinAuthor } from './authorCollector.js';
import { batchCollectDouyinProfileVideos, batchCollectDouyinProfileComments } from './batchController.js';
import { collectDouyinComments, downloadDouyinCommentImages } from './commentCollector.js';
import { commentObservationLabel, resolveDouyinSingleCommentUiTotal } from './commentTaskSupport.js';
import { detectDouyinSecurityChallenge } from './securityChallenge.js';
import { consumeSelectorHealthAlertMessage } from '../../shared/selectorHealth.js';
import {
  runDouyinSelectorBootstrapProbe,
  runDouyinSelectorPreflight,
} from './selectorHealth.js';
import { finalTaskState, resolveDouyinTaskbarRenderState } from './taskbarRenderState.js';
import { createManagedTaskController } from '../../shared/managedTaskController.js';
import { resolveDouyinBatchControlReceipt } from './controlReceipt.js';

/**
 * 抖音平台适配器实现
 */
const DouyinAdapter = {
  platformId: 'douyin',
  id: 'douyin',
  platformName: '抖音',
  hostPattern: /douyin\.com/,
  _shareCaptureState: {
    collecting: false,
    lastKey: '',
    lastAt: 0,
  },
  _batchTaskState: {
    controller: null,
    taskType: '',
    current: 0,
    total: 0,
    paused: false,
    cleanupIndicator: null,
  },
  _selectorProbeTimer: null,
  _initialized: false,
  _urlObserver: null,
  _reinjectTimer: null,
  _fallbackReinjectTimer: null,
  _nativeShareClickHandler: null,
  _apiBridgeCleanup: null,
  _runtimeSink: null,

  async _ensurePluginAuthorized() {
    // LOCAL_TRUSTED is a test-stage transport boundary, not an old Workbench authorization.
    return { mode: 'LOCAL_TRUSTED', authorized: true };
  },

  setRuntimeSink(sink) { this._runtimeSink = sink && typeof sink === 'object' ? sink : null; },

  async _submitRuntimeReceipt(kind, payload, context = {}) {
    const submit = this._runtimeSink?.[kind];
    if (typeof submit !== 'function') return { delivery: 'adapter_unavailable' };
    return submit(payload, { platform: 'douyin', ...context });
  },

  _deliveryMessage(label, receipt) {
    if (receipt?.delivery === 'local') return label + '，已保存到本机';
    if (receipt?.delivery === 'rejected') return label + '，已保存在本机，未能加入交付队列';
    return receipt?.delivery === 'acknowledged'
      ? `${label}，Linggan 已接纳`
      : `${label}，待本机 Linggan 交付`;
  },

  /**
   * 初始化：设置 SPA 路由监听 + MutationObserver
   */
  init() {
    if (this._initialized) {
      this._tryInject();
      this._scheduleSelectorBootstrapProbe(420);
      return;
    }

    // Legacy API capture source is retained, but no page-context interception
    // runs until Linggan has a matching, reviewed adapter contract.

    // 首次注入
    this._tryInject();
    ensureDouyinTaskControlBar();
    this._scheduleSelectorBootstrapProbe(420);

    // 保留旧分享采集源码以便后续 adapter 接通时复用；当前不绑定，避免任何自动平台访问。

    // SPA 路由变化监听（抖音是 React SPA，URL 会变但不触发 load 事件）
    let lastUrl = window.location.href;
    let lastSecurityChallenge = detectDouyinSecurityChallenge({ root: document, href: window.location.href });
    this._urlObserver = new MutationObserver(() => {
      if (window.__lgboom_dy_injecting) return;
      const currentUrl = window.location.href;
      const currentSecurityChallenge = detectDouyinSecurityChallenge({ root: document, href: currentUrl });
      if (currentUrl !== lastUrl || currentSecurityChallenge !== lastSecurityChallenge) {
        lastUrl = currentUrl;
        lastSecurityChallenge = currentSecurityChallenge;
        console.log('[灵感爆爆爆] 抖音页面状态变化，重新注入 UI:', currentUrl);
        if (this._reinjectTimer) clearTimeout(this._reinjectTimer);
        this._reinjectTimer = setTimeout(() => {
          this._reinjectTimer = null;
          this._tryInject();
          this._scheduleSelectorBootstrapProbe(420);
        }, 200);
        // 二次兜底：200ms 后首次注入，600ms 后再补一次防止漏掉
        if (this._fallbackReinjectTimer) clearTimeout(this._fallbackReinjectTimer);
        this._fallbackReinjectTimer = setTimeout(() => {
          this._fallbackReinjectTimer = null;
          this._tryInject();
          this._scheduleSelectorBootstrapProbe(220);
        }, 600);
      }
    });

    this._urlObserver.observe(document.body, { childList: true, subtree: true });

    this._initialized = true;
    console.log('[灵感爆爆爆] 抖音平台适配器已初始化');
  },

  cleanupLifecycleListeners() {
    if (this._selectorProbeTimer) clearTimeout(this._selectorProbeTimer);
    if (this._reinjectTimer) clearTimeout(this._reinjectTimer);
    if (this._fallbackReinjectTimer) clearTimeout(this._fallbackReinjectTimer);
    this._selectorProbeTimer = null;
    this._reinjectTimer = null;
    this._fallbackReinjectTimer = null;

    this._urlObserver?.disconnect();
    this._urlObserver = null;

    if (this._nativeShareClickHandler) {
      document.removeEventListener('click', this._nativeShareClickHandler, true);
      this._nativeShareClickHandler = null;
      window.__lgboom_dy_native_share_bound = false;
    }

    if (typeof this._apiBridgeCleanup === 'function') {
      this._apiBridgeCleanup();
      this._apiBridgeCleanup = null;
    }

    cleanupDouyinInjectedUI();
    this._initialized = false;
  },

  async _readClipboardShareText() {
    try {
      if (!navigator.clipboard?.readText) return '';
      const text = await navigator.clipboard.readText();
      return String(text || '').trim();
    } catch {
      return '';
    }
  },

  _isNativeShareTrigger(target) {
    if (!target?.closest) return false;
    if (target.closest('.lgboom-dy-btn-group, .lgboom-dy-taskbar, .lgboom-dy-dialog-overlay, .lgboom-dy-progress, .lgboom-dy-work-indicator, .lgboom-dy-toast')) {
      return false;
    }
    const directMatch = target.closest(
      [
        '[data-e2e=\"video-player-share\"]',
        '[data-e2e=\"share-icon\"]',
        '[data-e2e=\"share-button\"]',
        'button[aria-label*=\"分享\"]',
        '[role=\"button\"][aria-label*=\"分享\"]',
      ].join(','),
    );
    return Boolean(directMatch);
  },

  _buildShareCaptureKey() {
    const url = new URL(window.location.href);
    const modalId = url.searchParams.get('modal_id') || '';
    const vid = url.searchParams.get('vid') || '';
    const activeVid = document.querySelector('[data-e2e="feed-active-video"]')?.getAttribute('data-e2e-vid') || '';
    const awemeId = document.querySelector('[data-e2e="video-info"]')?.getAttribute('data-e2e-aweme-id') || '';
    return [window.location.pathname, modalId, vid, activeVid, awemeId].filter(Boolean).join('|');
  },

  _bindNativeShareCapture() {
    if (this._nativeShareClickHandler || window.__lgboom_dy_native_share_bound) return;
    window.__lgboom_dy_native_share_bound = true;

    this._nativeShareClickHandler = async (event) => {
      if (!this._isNativeShareTrigger(event.target)) return;

      const page = detectDouyinPageType();
      if (page.type !== DY_PAGE_TYPE.VIDEO_DETAIL && page.type !== DY_PAGE_TYPE.NOTE_DETAIL) return;

      const captureKey = this._buildShareCaptureKey();
      const now = Date.now();
      if (this._shareCaptureState.collecting) return;
      if (captureKey && this._shareCaptureState.lastKey === captureKey && now - this._shareCaptureState.lastAt < 1800) {
        return;
      }

      this._shareCaptureState.collecting = true;
      this._shareCaptureState.lastKey = captureKey;
      this._shareCaptureState.lastAt = now;

      showDouyinToast('已识别分享动作，正在匹配当前视频...', 'info');

      try {
        await new Promise((resolve) => setTimeout(resolve, 900));
        const shareText = await this._readClipboardShareText();
        const result = await collectDouyinVideo({
          triggerSource: 'native_share',
          shareText,
        });

        if (result.ok) {
          const receipt = await this._submitRuntimeReceipt('contentDetail', result.data);
          await this._submitRuntimeReceipt('mediaSlots', result.data);
          showDouyinToast(this._deliveryMessage(`已按分享动作读取：${result.data.title?.slice(0, 20) || result.data.noteId}`, receipt), receipt?.delivery === 'acknowledged' ? 'success' : 'info');
        } else {
          showDouyinToast(`分享采集失败：${result.error}`, 'error');
        }
      } catch (err) {
        showDouyinToast(`分享采集失败：${String(err?.message || err)}`, 'error');
      } finally {
        this._shareCaptureState.collecting = false;
      }
    };
    document.addEventListener('click', this._nativeShareClickHandler, true);
  },

  _clearBatchIndicator() {
    if (typeof this._batchTaskState.cleanupIndicator === 'function') {
      this._batchTaskState.cleanupIndicator();
    }
    this._batchTaskState.cleanupIndicator = null;
  },

  _syncBatchTaskUI({
    taskType = '',
    taskState = 'running',
    current = 0,
    total = 0,
    message = '',
    target = null,
    accessDenied = false,
  } = {}) {
    this._batchTaskState.taskType = taskType || this._batchTaskState.taskType;
    this._batchTaskState.current = current;
    this._batchTaskState.total = total;
    // A reply already being read may report progress after the user paused.
    // Keep its count, but never replace the resume button or a verification prompt.
    if (taskState === 'running' && this._batchTaskState.controller?.isPaused) return;
    const renderState = resolveDouyinTaskbarRenderState({ taskState, message });
    this._batchTaskState.paused = renderState.taskState === 'paused';
    ensureDouyinTaskControlBar();
    updateDouyinTaskControlBar({
      visible: renderState.visible,
      taskType: this._batchTaskState.taskType,
      taskState: renderState.taskState,
      current,
      total,
      message: renderState.message,
    });

    if (taskState === 'done') reportDone(taskType, current);
    else reportProgress(current, total, message, { taskType, taskState });

    // Progress is not merely a page decoration.  It is a durable, typed checkpoint for the
    // Linggan runtime so pause/reload/recovery has a provenance trail independent of the UI.
    void this._submitRuntimeReceipt('batchCheckpoint', {
      taskType: this._batchTaskState.taskType || 'douyin_batch',
      taskState: renderState.taskState,
      current,
      total,
      message: renderState.message,
      observedAt: new Date().toISOString(),
    }, { kind: this._batchTaskState.taskType || 'douyin_batch' }).catch(() => {});

    if (renderState.shouldHideAfterRender) {
      hideDouyinProgressBar();
      hideDouyinTaskControlBar({ immediate: renderState.hideImmediate && !accessDenied });
      this._clearBatchIndicator();
      return;
    }
  },

  syncTaskUI(progress = {}) {
    this._syncBatchTaskUI({
      taskType: progress.taskType || this._batchTaskState.taskType,
      taskState: progress.taskState || progress.status || 'running',
      current: progress.current || 0,
      total: progress.total || 0,
      message: progress.message || '',
    });
  },

  startBatchTask(taskType) {
    this._batchTaskState.taskType = taskType || '';
    ensureDouyinTaskControlBar();
    updateDouyinTaskControlBar({
      visible: true,
      taskType: this._batchTaskState.taskType,
      taskState: 'running',
      current: 0,
      total: 0,
      message: '准备中',
    });
  },

  hideTaskControlBar() {
    hideDouyinTaskControlBar();
  },

  setActiveTaskType(value) {
    this._batchTaskState.taskType = value || '';
  },

  attachExternalBatchController(controller = null) {
    this._batchTaskState.controller = controller || null;
  },

  pauseBatch() {
    this._pauseBatchTask();
  },

  resumeBatch() {
    this._resumeBatchTask();
  },

  stopBatch() {
    this._stopBatchTask();
  },

  _createManagedBatchController(runTask) {
    return createManagedTaskController(async controls => {
      let message = '';
      let failure;
      let accessDenied = false;
      try {
        const result = await runTask(controls);
        accessDenied = result?.accessDenied === true;
        message = accessDenied ? result.message || result.error : result || '';
        if (accessDenied && result.totalVideos) {
          this._batchTaskState.current = result.successVideos + result.partialVideos;
          this._batchTaskState.total = result.totalVideos;
        }
      } catch (error) {
        if (error?.code === 'access_denied') {
          accessDenied = true;
          message = '平台拒绝访问，已停止。请在原页面确认登录或访问权限。';
          return;
        }
        failure = error;
        message = /context invalidated/i.test(error.message) ? '插件已更新，请刷新当前网页后重试。'
          : error instanceof SyntaxError ? '平台未返回有效数据，请确认页面已加载后重试。'
          : /HTTP (403|401)/.test(error.message) ? '平台拒绝访问，请在原页面确认登录或访问权限。'
          : error.message;
        message = '任务未完成：' + message;
      } finally {
        this._batchTaskState.controller = null;
        this._syncBatchTaskUI({
          taskType: this._batchTaskState.taskType,
          taskState: finalTaskState(failure, controls.shouldStop() || accessDenied),
          accessDenied,
          message: controls.shouldStop() ? '已停止本次任务' : message,
          current: this._batchTaskState.current,
          total: this._batchTaskState.total,
        });
      }
    });
  },

  _startManagedTask(taskType, total, runner) {
    if (this._batchTaskState.controller?.isRunning) {
      showDouyinToast('已有任务正在执行，请先停止或等待完成。', 'warning');
      return false;
    }
    this._batchTaskState.taskType = taskType;
    this._batchTaskState.current = 0;
    this._batchTaskState.total = total;
    this._batchTaskState.paused = false;
    this._batchTaskState.startedAt = Date.now();
    const controller = this._createManagedBatchController(runner);
    this._batchTaskState.controller = controller;
    this._syncBatchTaskUI({
      taskType,
      taskState: 'running',
      current: 0,
      total,
      message: '任务已启动，可在右下角管理',
    });
    console.log(`[灵感爆爆爆] 任务启动: ${taskType}, total=${total}`);
    controller.start();
    return true;
  },

  _pauseBatchTask({
    taskType = this._batchTaskState.taskType,
    current = this._batchTaskState.current,
    total = this._batchTaskState.total,
    message = '已暂停，可点击继续恢复',
    toastMessage = '任务已暂停',
  } = {}) {
    const receipt = resolveDouyinBatchControlReceipt(this._batchTaskState.controller, 'paused');
    if (!receipt.success) return receipt;
    this._batchTaskState.controller.pause();
    this._syncBatchTaskUI({
      taskType,
      taskState: 'paused',
      current,
      total,
      message,
    });
    showDouyinToast(toastMessage, 'warning');
    return receipt;
  },

  _pauseForSecurityChallenge({
    taskType = this._batchTaskState.taskType,
    current = this._batchTaskState.current,
    total = this._batchTaskState.total,
    message = '检测到抖音安全验证，请先完成验证后点击“继续”。',
  } = {}) {
    this._pauseBatchTask({
      taskType,
      current,
      total,
      message,
      toastMessage: '检测到抖音安全验证，任务已自动暂停',
    });
  },

  _resumeBatchTask() {
    const receipt = resolveDouyinBatchControlReceipt(this._batchTaskState.controller, 'running');
    if (!receipt.success) return receipt;
    this._batchTaskState.controller.resume();
    this._syncBatchTaskUI({
      taskType: this._batchTaskState.taskType,
      taskState: 'running',
      current: this._batchTaskState.current,
      total: this._batchTaskState.total,
      message: '任务继续执行中...',
    });
    showDouyinToast('任务继续中...', 'info');
    return receipt;
  },

  _stopBatchTask() {
    const receipt = resolveDouyinBatchControlReceipt(this._batchTaskState.controller, 'stopped');
    if (!receipt.success) return receipt;
    this._batchTaskState.controller.stop();
    this._syncBatchTaskUI({
      taskType: this._batchTaskState.taskType,
      taskState: 'stopping',
      current: this._batchTaskState.current,
      total: this._batchTaskState.total,
      message: '正在停止并收尾当前任务，请稍候...',
    });
    showDouyinToast('已请求停止，正在收尾当前任务...', 'warning');
    return receipt;
  },

  _injectApiCapture() {
    if (document.getElementById('__lgboom_dy_api_capture')) return;
    const script = document.createElement('script');
    script.id = '__lgboom_dy_api_capture';
    script.src = chrome.runtime.getURL('injected/douyinApiCapture.js');
    script.onload = () => script.remove();
    (document.head || document.documentElement).appendChild(script);
  },

  _bindApiBridge() {
    if (this._apiBridgeCleanup || window.__lgboom_dy_bridge_bound) return;
    window.__lgboom_dy_bridge_bound = true;

    const BRIDGE_EVENT = '__lgboom_dy_api_data__';
    const SEARCH_BRIDGE_EVENT = '__lgboom_dy_search_data__';
    const BRIDGE_SOURCE = 'lgboom-dy-api-capture';
    const REQUEST_SOURCE = 'lgboom-dy-content';
    const REQUEST_TYPE = '__lgboom_dy_api_data_request__';

    window.__lgboom_dy_video_data = window.__lgboom_dy_video_data || {};
    window.__lgboom_dy_search_pages = window.__lgboom_dy_search_pages || [];
    window.__lgboom_dy_bridge_stats = window.__lgboom_dy_bridge_stats || {
      eventCount: 0,
      messageCount: 0,
      mergedCount: 0,
      searchEventCount: 0,
      searchMessageCount: 0,
      searchMergedCount: 0,
      lastAt: 0,
      lastSource: '',
      lastIds: [],
    };

    const MAX_VIDEO_CACHE = 200;

    const evictOldVideoData = () => {
      const keys = Object.keys(window.__lgboom_dy_video_data);
      if (keys.length <= MAX_VIDEO_CACHE) return;
      const toRemove = keys.slice(0, keys.length - MAX_VIDEO_CACHE);
      for (const key of toRemove) {
        delete window.__lgboom_dy_video_data[key];
      }
    };

    const mergeItems = (items, source = '') => {
      const list = Array.isArray(items) ? items : [];
      if (list.length === 0) return;
      let merged = 0;
      const ids = [];

      for (const item of list) {
        const id = String(item?.id || '').trim();
        const data = item?.data && typeof item.data === 'object' ? item.data : null;
        if (!id || !data) continue;
        window.__lgboom_dy_video_data[id] = {
          ...(window.__lgboom_dy_video_data[id] || {}),
          ...data,
        };
        merged += 1;
        if (ids.length < 8) ids.push(id);
      }

      evictOldVideoData();

      if (merged > 0) {
        window.__lgboom_dy_bridge_stats.mergedCount += merged;
        window.__lgboom_dy_bridge_stats.lastAt = Date.now();
        window.__lgboom_dy_bridge_stats.lastSource = source || '';
        window.__lgboom_dy_bridge_stats.lastIds = ids;
      }
    };

    const mergeSearchPages = (pages, source = '') => {
      const list = Array.isArray(pages) ? pages : [];
      if (list.length === 0) return;

      let merged = 0;
      for (const page of list) {
        const keyword = String(page?.keyword || '').trim();
        const searchChannel = String(page?.searchChannel || '').trim() || 'aweme_general';
        const offset = Number(page?.offset || 0);
        const items = Array.isArray(page?.items) ? page.items : [];
        if (!keyword || items.length === 0) continue;

        const nextPage = {
          ...page,
          keyword,
          searchChannel,
          offset,
          sourceUrl: String(page?.sourceUrl || source || '').trim(),
          capturedAt: Number(page?.capturedAt || Date.now()),
        };
        const pageId = `${keyword}::${searchChannel}::${offset}`;
        const existing = Array.isArray(window.__lgboom_dy_search_pages)
          ? window.__lgboom_dy_search_pages
          : [];
        const filtered = existing.filter((entry) => {
          const entryId = `${String(entry?.keyword || '').trim()}::${String(entry?.searchChannel || '').trim() || 'aweme_general'}::${Number(entry?.offset || 0)}`;
          return entryId !== pageId;
        });
        filtered.push(nextPage);
        filtered.sort((a, b) => Number(a?.capturedAt || 0) - Number(b?.capturedAt || 0));
        window.__lgboom_dy_search_pages = filtered.slice(-20);
        merged += 1;
      }

      if (merged > 0) {
        window.__lgboom_dy_bridge_stats.searchMergedCount += merged;
        window.__lgboom_dy_bridge_stats.lastAt = Date.now();
        window.__lgboom_dy_bridge_stats.lastSource = source || '';
      }
    };

    const handleWindowBridgeEvent = (event) => {
      window.__lgboom_dy_bridge_stats.eventCount += 1;
      const detail = event?.detail || {};
      mergeItems(detail.items, detail.sourceUrl || '__event_window__');
    };

    const handleWindowSearchBridgeEvent = (event) => {
      window.__lgboom_dy_bridge_stats.searchEventCount += 1;
      const detail = event?.detail || {};
      mergeSearchPages(detail.pages, detail.sourceUrl || '__search_event_window__');
    };

    const handleDocumentBridgeEvent = (event) => {
      window.__lgboom_dy_bridge_stats.eventCount += 1;
      const detail = event?.detail || {};
      mergeItems(detail.items, detail.sourceUrl || '__event_document__');
    };

    const handleDocumentSearchBridgeEvent = (event) => {
      window.__lgboom_dy_bridge_stats.searchEventCount += 1;
      const detail = event?.detail || {};
      mergeSearchPages(detail.pages, detail.sourceUrl || '__search_event_document__');
    };

    const handleWindowMessage = (event) => {
      try {
        if (event.source !== window) return;
        const data = event.data || {};
        if (data.source !== BRIDGE_SOURCE) return;
        if (data.type === BRIDGE_EVENT) {
          window.__lgboom_dy_bridge_stats.messageCount += 1;
          mergeItems(data.payload?.items, data.payload?.sourceUrl || '__postmessage__');
          return;
        }
        if (data.type === SEARCH_BRIDGE_EVENT) {
          window.__lgboom_dy_bridge_stats.searchMessageCount += 1;
          mergeSearchPages(data.payload?.pages, data.payload?.sourceUrl || '__search_postmessage__');
        }
      } catch {
        // ignore
      }
    };

    window.addEventListener(BRIDGE_EVENT, handleWindowBridgeEvent);
    window.addEventListener(SEARCH_BRIDGE_EVENT, handleWindowSearchBridgeEvent);
    document.addEventListener(BRIDGE_EVENT, handleDocumentBridgeEvent);
    document.addEventListener(SEARCH_BRIDGE_EVENT, handleDocumentSearchBridgeEvent);
    window.addEventListener('message', handleWindowMessage);

    const requestSnapshotSync = () => {
      try {
        window.postMessage({ source: REQUEST_SOURCE, type: REQUEST_TYPE }, '*');
      } catch {
        // ignore
      }
    };

    requestSnapshotSync();
    const requestTimers = [
      setTimeout(requestSnapshotSync, 500),
      setTimeout(requestSnapshotSync, 1500),
    ];
    this._apiBridgeCleanup = () => {
      window.removeEventListener(BRIDGE_EVENT, handleWindowBridgeEvent);
      window.removeEventListener(SEARCH_BRIDGE_EVENT, handleWindowSearchBridgeEvent);
      document.removeEventListener(BRIDGE_EVENT, handleDocumentBridgeEvent);
      document.removeEventListener(SEARCH_BRIDGE_EVENT, handleDocumentSearchBridgeEvent);
      window.removeEventListener('message', handleWindowMessage);
      requestTimers.forEach((timerId) => clearTimeout(timerId));
      window.__lgboom_dy_bridge_bound = false;
    };
  },

  _tryInject() {
    const page = detectDouyinPageType();
    const securityChallenge = detectDouyinSecurityChallenge({ root: document, href: window.location.href });
    if (securityChallenge || (page.type !== DY_PAGE_TYPE.UNKNOWN && page.type !== DY_PAGE_TYPE.HOME)) {
      injectDouyinUI();
    }
  },

  _runSelectorBootstrapProbe() {
    const result = runDouyinSelectorBootstrapProbe({
      document,
      win: window,
    });
    // A successful background probe can still carry a stale verification date.
    // Its snapshot is already recorded. Keep the current action's feedback visible.
    if (result.ok && !result.missingChecks.length && document.querySelector('.lgboom-dy-toast')) return result;
    const alertMessage = consumeSelectorHealthAlertMessage(result, { win: window });
    if (alertMessage) {
      showDouyinToast(alertMessage, 'warning');
    }
    return result;
  },

  _scheduleSelectorBootstrapProbe(delayMs = 420) {
    if (this._selectorProbeTimer) clearTimeout(this._selectorProbeTimer);
    this._selectorProbeTimer = setTimeout(() => {
      this._selectorProbeTimer = null;
      this._runSelectorBootstrapProbe();
    }, delayMs);
  },

  /**
   * 注入当前页面的操作按钮
   */
  injectUI() {
    injectDouyinUI();
  },

  /**
   * 处理按钮点击
   * @param {string} action
   * @param {Object} params
   */
  async handleButtonClick(action, params = {}) {
    console.log(`[灵感爆爆爆] 抖音按钮点击: ${action}`, params);

    if (!globalThis.chrome?.runtime?.id) {
      const message = '插件已更新，请刷新当前网页后重试。';
      showDouyinToast(message, 'warning');
      return { success: false, state: 'reload_required', message };
    }
    const preflight = runDouyinSelectorPreflight(action, {
      params,
      document,
      win: window,
    });
    if (preflight.ok === false) {
      showDouyinToast(preflight.message || '当前页面结构未通过预检，请刷新后重试。', 'warning');
      return { success: false, state: preflight.code, message: preflight.message };
    }

    const popup = params.triggerSource?.startsWith('popup_');
    const settings = popup ? {
      maxTotal: params.maxTotal, maxCount: params.count, topByLikes: params.topByLikes,
      repairRoot: params.repairRoot, pickedIds: params.pickedIds,
      maxCommentsPerVideo: params.commentLimit, allReplies: params.commentDepthMode === COMMENT_DEPTH_MODE.ALL_REPLIES,
    } : null;
    const startedReceipt = started => started
      ? { success: true, state: 'page_read_started' }
      : { success: false, message: '已有任务进行中，请先停止或等待完成。' };

    switch (action) {
      case 'dy_pauseBatch':
        return this._pauseBatchTask();

      case 'dy_resumeBatch':
        return this._resumeBatchTask();

      case 'dy_stopBatch':
        return this._stopBatchTask();

      case 'dy_collectVideo': {
        await this._ensurePluginAuthorized();
        showDouyinToast('采集中...', 'info');
        const result = await collectDouyinVideo();
        if (result.ok) {
          const receipt = await this._submitRuntimeReceipt('contentDetail', result.data);
          const media = await this._submitRuntimeReceipt('mediaSlots', result.data);
          showDouyinToast(this._deliveryMessage(`已读取${result.data.type === 'normal' ? '图文' : '视频'}：${result.data.title?.slice(0, 20) || result.data.noteId}`, receipt), 'success');
          return { success: true, state: 'page_read_completed', delivery: receipt.delivery, mediaDelivery: media.delivery };
        } else {
          showDouyinToast(`采集失败：${result.error}`, 'error');
          return { success: false, message: result.error };
        }
      }

      case 'dy_downloadVideo': {
        await this._ensurePluginAuthorized();
        const result = await collectDouyinVideo();
        if (!result.ok) {
          showDouyinToast(result.error, 'error');
          return { success: false, message: result.error };
        }
        const selection = await showMediaDownloadDialog(result.data);
        if (!selection) return { success: false, state: 'cancelled' };
        if (extractDouyinContentId(window.location.href) !== result.data.platformContentId) {
          showDouyinToast('作品已切换，请重新选择下载内容。', 'warning');
          return { success: false, state: 'target_changed' };
        }
        const summary = await this._runtimeSink.download(result.data, {
          mediaTypes: selection.mediaTypes,
          ...(selection.namingTemplate ? { namingTemplate: selection.namingTemplate } : {}),
        });
        const message = downloadMessage(summary);
        showDouyinToast(message, summary.success && !summary.failed ? 'success' : 'warning');
        return { success: summary.success > 0, message };
      }

      case 'dy_collectComments': {
        await this._ensurePluginAuthorized();
        const detailId = extractDouyinContentId(window.location.href);
        const coverage = !settings && detailId ? await commentStore.coverage('dy_' + detailId) : [];
        const values = settings || await showDouyinActionDialog({
          title: '采集评论', confirmText: '开始采集', fields: [...commentFields({ allReplies: readRememberedAllReplies() }), ...repairFields(coverage)],
        });
        if (!values) {
          console.log('[灵感爆爆爆] 采集评论：用户取消对话框');
          return { success: false, state: 'cancelled' };
        }
        if (!settings) writeRememberedAllReplies(Boolean(values.allReplies));
        if ((params.expectedContentId && params.expectedContentId !== detailId)
            || detailId !== extractDouyinContentId(window.location.href)) {
          showDouyinToast('作品已切换，请重新选择采集范围。', 'warning');
          return { success: false, state: 'target_changed' };
        }
        const maxTotal = Math.max(0, parseInt(String(values.maxTotal || '').trim(), 10) || 0);
        const maxSubComments = values.allReplies ? 0 : BATCH_CONFIG.maxSubComments;
        const started = this._startManagedTask('singleComments', maxTotal || 0, async ({ shouldStop, waitIfPaused }) => {
          const result = await collectDouyinComments({
            repairRoot: values.repairRoot,
            expectedContentId: detailId,
            maxTotal,
            maxSubComments,
            shouldStop,
            waitIfPaused,
            onSecurityPause: ({ message, current, total }) => {
              this._pauseForSecurityChallenge({
                taskType: 'singleComments',
                current,
                total: total || resolveDouyinSingleCommentUiTotal({ maxTotal }),
                message,
              });
            },
            onProgress: (p) => {
              this._syncBatchTaskUI({
                taskType: 'singleComments',
                taskState: 'running',
                current: p.current || 0,
                total: resolveDouyinSingleCommentUiTotal({ maxTotal }),
                message: p.message || '正在采集当前评论...',
              });
            },
          });
          if (result.repairMessage) return result.repairMessage;
          const receipt = await this._submitRuntimeReceipt('comments', result, { noteId: result.note?.noteId || result.noteId, options: { maxTotal, maxSubComments } });
          if (result?.stopped) {
            showDouyinToast('当前评论采集已停止', 'warning');
          } else {
            if (result.stopReason === 'confirmed_empty') {
              return this._deliveryMessage('当前作品暂无评论', receipt);
            }
            const label = result.visibleOnly ? `仅读取页面已加载的评论 ${result.total} 条` : `已读取评论 ${result.total} 条`;
            if (!result.visibleOnly && result.observation?.partial) {
              const message = this._deliveryMessage('部分采集 · ' + commentObservationLabel(result.observation), receipt);
              return result.stopReason === 'access_denied' ? { accessDenied: true, message } : message;
            }
            return this._deliveryMessage(label, receipt);
          }
        });
        return startedReceipt(started);
      }

      case 'dy_collectCommentImages': {
        const detailId = extractDouyinContentId(window.location.href);
        const values = settings || await showDouyinActionDialog({
          title: '下载评论图片', confirmText: '开始扫描', fields: commentFields({ scan: true }),
        });
        if (!values) return { success: false, state: 'cancelled' };
        if (detailId !== extractDouyinContentId(window.location.href)) {
          showDouyinToast('作品已切换，请重新选择扫描范围。', 'warning');
          return { success: false, state: 'target_changed' };
        }
        const maxTotal = Math.max(0, Number(values.maxTotal) || 0);
        return startedReceipt(this._startManagedTask('commentImageDownload', maxTotal, async controls => {
          const result = await downloadDouyinCommentImages({
            ...controls, maxTotal, maxSubComments: values.allReplies ? 0 : BATCH_CONFIG.maxSubComments,
            onSecurityPause: info => this._pauseForSecurityChallenge({ ...info, taskType: 'commentImageDownload' }),
            onProgress: progress => this._syncBatchTaskUI({ ...progress, taskType: 'commentImageDownload' }),
          });
          const message = result.message || `已打包 ${result.downloaded}/${result.total} 张评论图片`;
          if (!result.success && result.failed) throw new Error(message);
          if (result.observation?.partial && result.observation.stopReason !== 'visible_comments_only') {
            return '部分采集 · ' + commentObservationLabel(result.observation) + ' · ' + message;
          }
          return message;
        }));
      }

      case 'dy_collectAuthor': {
        await this._ensurePluginAuthorized();
        showDouyinToast('采集博主信息...', 'info');
        const result = await collectDouyinAuthor();
        if (result.ok) {
          const receipt = await this._submitRuntimeReceipt('authorProfile', result.data);
          showDouyinToast(this._deliveryMessage(`已读取博主：${result.data.name || result.data.userId}`, receipt), 'success');
          return { success: true, state: 'page_read_completed', delivery: receipt.delivery };
        } else {
          showDouyinToast(`采集失败：${result.error}`, 'error');
          return { success: false, message: result.error };
        }
      }

      case 'dy_batchVideos': {
        await this._ensurePluginAuthorized();
        const values = await manualSettings('douyin', 'batchNotes', showDouyinActionDialog, () => settings || showDouyinActionDialog({
          title: '批量作品', confirmText: '开始采集', fields: batchFields({ max: 50, count: 20 }),
        }));
        if (!values) return { success: false, state: 'cancelled' };
        const maxCount = Math.min(50, Math.max(1, parseInt(String(values.maxCount || '').trim(), 10) || 20));
        const topByLikes = Boolean(values.topByLikes);
        hideDouyinProgressBar();
        hideDouyinTaskControlBar();
        this._clearBatchIndicator();
        const started = this._startManagedTask('batchVideos', maxCount, async ({ shouldStop, waitIfPaused }) => {
          const result = await batchCollectDouyinProfileVideos({
            selectTargets: values.selectTargets, pickedIds: values.pickedIds, maxCount, topByLikes, shouldStop, waitIfPaused,
            onProgress: (progress) => this._syncBatchTaskUI({ taskType: 'batchVideos', taskState: progress.taskState || 'running', current: progress.current || 0, total: progress.total || maxCount, message: progress.message || '正在读取作品…' }),
            onCollected: async (content) => {
              await this._submitRuntimeReceipt('contentDetail', content);
              await this._submitRuntimeReceipt('mediaSlots', content);
            },
          });
          if (result.stopped) return;
          if (!result.ok) throw new Error(result.error || '未读取到作品');
          const message = result.results?.some(row => row.cardOnly)
            ? `已保存 ${result.success} 条作品摘要，详情及原图请打开作品采集。`
            : `批量作品成功 ${result.success} 条，失败 ${result.failed} 条`;
          return message;
        });
        return startedReceipt(started);
      }

      case 'dy_batchComments': {
        await this._ensurePluginAuthorized();
        const values = await manualSettings('douyin', 'batchComments', showDouyinActionDialog, () => settings || showDouyinActionDialog({
          title: '批量评论', confirmText: '开始采集',
          fields: batchFields({ max: 20, count: 10, withComments: true, withDepth: true, allReplies: readRememberedAllReplies() }),
        }));
        if (!values) return { success: false, state: 'cancelled' };
        if (!settings) writeRememberedAllReplies(Boolean(values.allReplies));
        const maxCount = Math.min(20, Math.max(1, parseInt(String(values.maxCount || '').trim(), 10) || 10));
        const topByLikes = Boolean(values.topByLikes);
        const maxCommentsPerVideo = Math.max(0, parseInt(String(values.maxCommentsPerVideo || '').trim(), 10) || 0);
        const maxSubComments = values.allReplies ? 0 : BATCH_CONFIG.maxSubComments;
        hideDouyinProgressBar();
        hideDouyinTaskControlBar();
        this._clearBatchIndicator();
        const started = this._startManagedTask('batchComments', maxCount, async ({ shouldStop, waitIfPaused }) => {
          const result = await batchCollectDouyinProfileComments({
            selectTargets: values.selectTargets, pickedIds: values.pickedIds, maxCount, topByLikes, maxCommentsPerVideo, maxSubComments, shouldStop, waitIfPaused,
            onProgress: (progress) => this._syncBatchTaskUI({ taskType: 'batchComments', taskState: progress.taskState || 'running', current: progress.current || 0, total: progress.total || maxCount, message: progress.message || '正在读取评论...' }),
            onCollected: async (comments) => this._submitRuntimeReceipt('comments', comments, { noteId: comments?.note?.noteId || comments?.noteId || '', options: { maxTotal: maxCommentsPerVideo, maxSubComments } }),
          });
          if (result.stopped) return;
          if (result.accessDenied) return result;
          if (!result.ok) throw new Error(result.error || '未读取到作品');
          return result.message;
        });
        return startedReceipt(started);
      }

      default:
        console.warn('[灵感爆爆爆] 未知抖音操作:', action);
    }
  },

  /**
   * 处理来自 popup/background 的消息
   */
  async handleMessage(message) {
    console.log('[灵感爆爆爆] 抖音平台收到消息:', message.action);
    return { ok: true, platform: 'douyin' };
  },

};

export default DouyinAdapter;
