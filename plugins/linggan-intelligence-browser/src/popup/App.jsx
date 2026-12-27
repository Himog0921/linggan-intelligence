import { capturePresetNotice } from '../shared/capturePresets.js';
import React, { useState, useEffect, useCallback, useMemo, useRef } from 'react';
import '../extensionPublicPath.js';
import { MSG, COMMENT_DEPTH_MODE } from '../shared/constants.js';
import { formatLingganRuntimeNotice } from '../linggan/adapter.js';
import { LINGGAN_RUNTIME_ACTION } from '../linggan/runtimeActions.js';
import { requireControlReceipt } from '../linggan/controlReceipt.js';
import { BRAND_ASSETS, getBrandAssetUrl } from '../shared/brandAssets.js';
import { initThemeManager, setTheme, getCurrentTheme } from '../themes/themeManager.js';
import {
  PLATFORM, PAGE_MODE,
  detectPlatformByUrl, getModeFromUrl, getPageCapabilities,
  getPrimaryActionWarning, getSecondaryActionWarning, getBatchActionWarning,
  toFriendlyError, inferProgressStage,
  sendToTab, sendToBackground, exportLocalData,
  unwrapTabResponseData,
  getPageContextText,
  isDouyinVideoUrl, isDouyinStrictDetailUrl,
} from './utils.js';

import TabNav from './components/TabNav.jsx';
import StatsSection from './components/StatsSection.jsx';
import ActionButtons from './components/ActionButtons.jsx';
import ProgressSection from './components/ProgressSection.jsx';
import PageContextInfo from './components/PageContextInfo.jsx';
import Notice from './components/Notice.jsx';
import FlywheelSection from './components/FlywheelSection.jsx';
import { PUBLIC_BROWSER_ORIGIN } from '../linggan/browserConfig.js';
import { extractDouyinContentId } from '../platforms/douyin/pageDetector.js';
import BatchSettingsModal from './components/BatchSettingsModal.jsx';
import ConfirmModal from './components/ConfirmModal.jsx';

const TABS = [
  { id: 'tab-collect', label: '采集', ariaControls: 'panel-collect' },
  { id: 'tab-data', label: '数据', ariaControls: 'panel-data' },
  { id: 'tab-config', label: '配置', ariaControls: 'panel-config' },
];

const BRAND_BANNER_SRC = getBrandAssetUrl(BRAND_ASSETS.banner);

const TASK_LEASE_STORAGE_KEY = 'lingganAdapterPendingTask';

function loadIdleClaimSnapshot(value = null) {
  if (!value || typeof value !== 'object') return null;
  const hasReason = Boolean(
    String(value.idleReasonCode || '').trim()
    || String(value.idleReasonMessage || '').trim()
    || String(value.reason?.code || '').trim()
    || String(value.reason?.message || '').trim(),
  );
  if (!hasReason) return null;
  return { ...value };
}

export default function App() {
  const [currentTheme, setCurrentThemeState] = useState('default');
  const [activeTab, setActiveTab] = useState('tab-collect');

  const [tabId, setTabId] = useState(null);
  const [windowId, setWindowId] = useState(null);
  const [tabUrl, setTabUrl] = useState('');
  const [platform, setPlatform] = useState(PLATFORM.UNKNOWN);
  const [mode, setMode] = useState(PAGE_MODE.UNKNOWN);
  const [isDyVideoPage, setIsDyVideoPage] = useState(false);
  const [isDyStrictDetailPage, setIsDyStrictDetailPage] = useState(false);
  const [isStableSearchList, setIsStableSearchList] = useState(false);
  const [capabilities, setCapabilities] = useState({});

  const [manualDelivery, setManualDelivery] = useState(false);
  const [stats, setStats] = useState({ notes: null, comments: null, authors: null, statsState: 'unknown' });

  const [progressVisible, setProgressVisible] = useState(false);
  const [progressCurrent, setProgressCurrent] = useState(0);
  const [progressTotal, setProgressTotal] = useState(0);
  const [progressStatus, setProgressStatus] = useState('');
  const [progressStage, setProgressStage] = useState({ label: '', className: '', description: '' });
  const [progressDepthMode, setProgressDepthMode] = useState(null);

  const [batchControlsVisible, setBatchControlsVisible] = useState(false);
  const [batchPaused, setBatchPaused] = useState(false);
  const [batchStopping, setBatchStopping] = useState(false);
  const [busyActions, setBusyActions] = useState({});

  const [notice, setNotice] = useState({ message: '', type: 'info', visible: false });
  const [idleClaimSnapshot, setIdleClaimSnapshot] = useState(null);

  const [flywheelStatus, setFlywheelStatus] = useState('unconfigured');
  const [executionStation, setExecutionStation] = useState({
    registered: false,
    stationState: 'unknown',
    stationName: '',
    stationAccepting: null,
    authorizationMessage: '尚未读取 Linggan 工位状态。',
  });

  const [batchModalOpen, setBatchModalOpen] = useState(false);
  const [batchModalType, setBatchModalType] = useState('notes');
  const [batchModalPlatform, setBatchModalPlatform] = useState(PLATFORM.XHS);
  const [batchModalMode, setBatchModalMode] = useState('single');
  const [commentLimitOptions, setCommentLimitOptions] = useState(null);
  const batchModalResolveRef = useRef(null);

  const [confirmDialog, setConfirmDialog] = useState({
    open: false,
    title: '',
    message: '',
    detail: '',
    confirmText: '',
    confirmTone: 'danger',
    onConfirm: null,
  });
  const noticeTimerRef = useRef(null);
  const busyActionsRef = useRef({});

  useEffect(() => {
    let mounted = true;

    async function init() {
      try { await initThemeManager(); } catch {}
      const theme = (() => { try { return getCurrentTheme(); } catch { return 'default'; } })();
      if (mounted) {
        setCurrentThemeState(theme);
        if (theme === 'ac-ui') {
          document.body.setAttribute('data-theme', 'ac-ui');
        }
      }

      const [tab] = await chrome?.tabs?.query?.({ active: true, currentWindow: true }) || [];
      const url = tab?.url || '';
      const id = tab?.id;
      if (!mounted) return;

      setTabId(id);
      setWindowId(tab?.windowId ?? null);
      setTabUrl(url);

      let detectedPlatform = detectPlatformByUrl(url);
      let detectedMode = getModeFromUrl(url, detectedPlatform);
      let detectedIsDyVideo = detectedPlatform === PLATFORM.DOUYIN && isDouyinVideoUrl(url);
      let detectedIsDyStrict = detectedPlatform === PLATFORM.DOUYIN && isDouyinStrictDetailUrl(url);
      let detectedIsStableSearch = detectedMode === PAGE_MODE.SEARCH;

      if (id && detectedPlatform !== PLATFORM.UNKNOWN) {
        try {
          const response = await sendToTab(id, { action: MSG.GET_PAGE_CONTEXT }, { timeoutMs: 1800, autoReconnect: false });
          const pageContext = unwrapTabResponseData(response, response?.context || null) || response?.context || null;
          if (pageContext?.platform) {
            detectedPlatform = pageContext.platform;
            detectedMode = pageContext.mode || detectedMode;
            detectedIsDyVideo = Boolean(pageContext.isDyVideoPage);
            detectedIsDyStrict = Boolean(pageContext.isDyStrictDetailPage);
            detectedIsStableSearch = Boolean(pageContext.isStableSearchList);
          }
        } catch {}
      }

      const caps = {
        ...getPageCapabilities(detectedPlatform, detectedMode, {
          isDyVideoPage: detectedIsDyVideo,
          isDyStrictDetailPage: detectedIsDyStrict,
          isStableSearchList: detectedIsStableSearch,
        }),
      };

      if (!mounted) return;
      setPlatform(detectedPlatform);
      setMode(detectedMode);
      setIsDyVideoPage(detectedIsDyVideo);
      setIsDyStrictDetailPage(detectedIsDyStrict);
      setIsStableSearchList(detectedIsStableSearch);
      setCapabilities(caps);

      if (!id) {
        showNotice('没有找到当前页面，请切回小红书或抖音页面后重试。', 'warning');
        return;
      }
      if (detectedPlatform === PLATFORM.UNKNOWN) {
        showNotice('当前页面暂不支持，请打开小红书或抖音页面。', 'warning');
      }

      loadStats();

      setFlywheelStatus('configured');
    }

    init();
    return () => { mounted = false; };
  }, []);

  useEffect(() => {
    let mounted = true;
    const readExecutionStation = async () => {
      try {
        const status = await sendToBackground(LINGGAN_RUNTIME_ACTION.GET_EXECUTION_STATION_STATUS);
        if (!mounted) return;
        setExecutionStation({
          lastPollAt: status?.lastPollAt,
          lastClaimAt: status?.lastClaimAt,
          xhsCooldownUntilMs: status?.xhsCooldownUntilMs,
          lastReceipt: status?.lastReceipt,
          deliverySummary: status?.deliverySummary,
          registered: status?.registered === true,
          stationState: String(status?.stationState || 'unknown'),
          stationName: String(status?.stationName || '').trim(),
          stationAccepting: typeof status?.stationAccepting === 'boolean'
            ? status.stationAccepting
            : null,
          authorizationMessage: String(status?.authorizationMessage ?? 'Linggan 工位状态当前未读取。'),
        });
      } catch {
        if (mounted) {
          setExecutionStation((current) => ({
            ...current,
            authorizationMessage: 'Linggan 工位状态当前未读取。',
          }));
        }
      }
    };
    readExecutionStation();
    return () => { mounted = false; };
  }, []);

  useEffect(() => {
    let mounted = true;
    const readTaskLeaseSnapshot = async () => {
      try {
        const data = await chrome?.storage?.local?.get?.(TASK_LEASE_STORAGE_KEY);
        if (!mounted) return;
        setIdleClaimSnapshot(loadIdleClaimSnapshot(data?.[TASK_LEASE_STORAGE_KEY] || null));
      } catch {
        if (mounted) setIdleClaimSnapshot(null);
      }
    };

    readTaskLeaseSnapshot();

    const handleStorageChange = (changes, areaName) => {
      if (areaName !== 'local' || !changes?.[TASK_LEASE_STORAGE_KEY]) return;
      setIdleClaimSnapshot(loadIdleClaimSnapshot(changes[TASK_LEASE_STORAGE_KEY]?.newValue || null));
    };

    chrome?.storage?.onChanged?.addListener?.(handleStorageChange);
    return () => {
      mounted = false;
      chrome?.storage?.onChanged?.removeListener?.(handleStorageChange);
    };
  }, []);

  useEffect(() => {
    if (!chrome?.runtime?.onMessage) return;
    const listener = (message) => {
      if (message.action === MSG.PROGRESS) {
        setProgressVisible(true);
        setProgressCurrent(message.current || 0);
        setProgressTotal(message.total || 0);
        const displayStatus = message.message || message.progressEvent?.message || message.status || '';
        setProgressStatus(displayStatus);
        setProgressDepthMode(message.commentDepthMode || null);
        const stage = inferProgressStage({
          statusText: displayStatus,
          taskState: message.taskState || message.progressEvent?.status,
          stage: message.stage || message.phase || message.progressEvent?.stage,
          current: message.current || 0,
          total: message.total || 0,
          error: message.error || message.progressEvent?.error,
        });
        setProgressStage(stage);
        const paused = message.taskState === 'paused';
        setBatchControlsVisible(!['idle', 'done', 'error'].includes(message.taskState));
        setBatchPaused(paused);
        setBatchStopping(false);
        if (message.taskState === 'error' && message.error?.message) {
          showNoticeRef.current(message.error.message, 'warning');
        } else {
          hideNoticeRef.current?.();
        }
      }
      if (message.action === MSG.COLLECT_DONE || message.action === MSG.LOCAL_CAPTURE_READ) {
        setProgressVisible(false);
        setBatchControlsVisible(false);
        setBatchPaused(false);
        setBatchStopping(false);
        // A page-side reader finishing is not a Linggan admission receipt.  The active runtime
        // reports delivery separately; never turn this legacy progress event into success.
        showNotice('页面读取已结束，请在本机数据面板查看结果。', 'info');
        chrome.tabs.query({ active: true, currentWindow: true }).then(([t]) => {
          if (t?.id) loadStats(t.id);
        });
      }
    };
    chrome.runtime.onMessage.addListener(listener);
    return () => chrome.runtime.onMessage.removeListener(listener);
  }, []);

  const showNotice = useCallback((message, type = 'info') => {
    if (noticeTimerRef.current) clearTimeout(noticeTimerRef.current);
    setNotice({ message, type, visible: true });
    noticeTimerRef.current = setTimeout(() => {
      setNotice((current) => ({ ...current, visible: false }));
      noticeTimerRef.current = null;
    }, type === 'error' ? 5000 : 3600);
  }, []);

  const hideNotice = useCallback(() => {
    if (noticeTimerRef.current) {
      clearTimeout(noticeTimerRef.current);
      noticeTimerRef.current = null;
    }
    setNotice({ message: '', type: 'info', visible: false });
  }, []);

  const showNoticeRef = useRef(showNotice);
  const hideNoticeRef = useRef(hideNotice);
  showNoticeRef.current = showNotice;
  hideNoticeRef.current = hideNotice;

  useEffect(() => () => {
    if (noticeTimerRef.current) clearTimeout(noticeTimerRef.current);
  }, []);

  const setBusyActionState = useCallback((key, busy) => {
    const next = { ...busyActionsRef.current };
    if (busy) next[key] = true;
    else delete next[key];
    busyActionsRef.current = next;
    setBusyActions(next);
  }, []);

  const withBusyAction = useCallback(async (key, job) => {
    if (!key) return job();
    if (busyActionsRef.current[key]) return undefined;
    setBusyActionState(key, true);
    try {
      return await job();
    } finally {
      setBusyActionState(key, false);
    }
  }, [setBusyActionState]);

  const showConfirmDialog = useCallback(({ title, message, detail = '', confirmText = '确认', confirmTone = 'danger' }) => {
    return new Promise((resolve) => {
      setConfirmDialog({
        open: true,
        title,
        message,
        detail,
        confirmText,
        confirmTone,
        onConfirm: resolve,
      });
    });
  }, []);

  const handleConfirmResolve = useCallback((result) => {
    if (confirmDialog.onConfirm) confirmDialog.onConfirm(result);
    setConfirmDialog({
      open: false,
      title: '',
      message: '',
      detail: '',
      confirmText: '',
      confirmTone: 'danger',
      onConfirm: null,
    });
  }, [confirmDialog]);

  const idleClaimNotice = useMemo(
    () => formatLingganRuntimeNotice(idleClaimSnapshot),
    [idleClaimSnapshot],
  );
  const displayNotice = notice.visible ? notice : (idleClaimNotice?.message ? idleClaimNotice : null);

  const loadStats = useCallback(async () => {
    try {
      const response = await sendToBackground(MSG.GET_STATS);
      const stats = unwrapTabResponseData(response, response) || {};
      if (stats) {
        setStats({
          notes: Number.isFinite(stats.notes) ? stats.notes : null,
          comments: Number.isFinite(stats.comments) ? stats.comments : null,
          authors: Number.isFinite(stats.authors) ? stats.authors : null,
          statsState: stats.statsState || 'unknown',
        });
      }
    } catch {
      setStats({ notes: null, comments: null, authors: null, statsState: 'unknown' });
    }
  }, []);

  useEffect(() => {
    if (activeTab === 'tab-data') {
      loadStats();
      chrome.storage.local.get('manualDelivery').then(value => setManualDelivery(value.manualDelivery === true));
    }
  }, [activeTab, loadStats]);

  const sendCollection = useCallback(async payload => {
    const result = await sendToTab(tabId, payload);
    if (!result?.success) throw new Error(result?.message || '页面未能启动采集，请刷新后重试。');
    if (payload.action === LINGGAN_RUNTIME_ACTION.START_BATCH_CONTENT && result.state === 'page_read_partial') {
      setProgressVisible(false);
      loadStats();
      showNotice(result.message, 'warning');
    } else if (result.state === 'page_read_completed') {
      setProgressVisible(false);
      loadStats();
      const rejected = [result.delivery, result.mediaDelivery, result.replyDelivery]
        .some(value => ['rejected', 'terminal', 'partial_delivery_failure'].includes(value));
      showNotice(rejected ? '已保存到本机，部分数据未能交付。' : '已保存到本机数据面板。', rejected ? 'warning' : 'success');
    }
    return result;
  }, [tabId, loadStats, showNotice]);

  const handleThemeToggle = useCallback(async () => {
    const next = currentTheme === 'ac-ui' ? 'default' : 'ac-ui';
    try { await setTheme(next); } catch {}
    setCurrentThemeState(next);
    document.body.setAttribute('data-theme', next === 'ac-ui' ? 'ac-ui' : '');
  }, [currentTheme]);

  const handleOpenSidePanel = useCallback(async () => {
    if (!chrome.sidePanel?.open) {
      showNotice('当前浏览器暂不支持侧边栏工作台。', 'warning');
      return;
    }
    try {
      // Chrome requires this call in the click handler, before crossing any async boundary.
      await chrome.sidePanel.open({ windowId });
      window.close();
    } catch {
      showNotice('打开侧边栏工作台失败，请重试。', 'warning');
    }
  }, [showNotice, windowId]);

  const handleRunPreset = useCallback(async (presetId, label) => {
    await withBusyAction(`preset:${presetId}`, async () => {
      hideNotice();
      try {
        const result = await sendToTab(tabId, {
          action: LINGGAN_RUNTIME_ACTION.RUN_CAPTURE_PRESET,
          presetId,
        });
        const notice = capturePresetNotice(result, label);
        showNotice(notice.message, notice.tone);
        loadStats();
      } catch (err) {
        showNotice(toFriendlyError(err), 'warning');
      }
    });
  }, [tabId, hideNotice, showNotice, withBusyAction, loadStats]);

  const handleToggleCardPicker = useCallback(async () => {
    try {
      const result = await sendToTab(tabId, { action: LINGGAN_RUNTIME_ACTION.TOGGLE_CARD_PICKER });
      if (!result?.success) throw new Error(result?.message || '请刷新列表页后重试。');
      showNotice(result.active ? '已开启页面卡片挑选模式。' : '已退出卡片挑选模式。', 'info');
      if (result.active) window.close();
    } catch (err) {
      showNotice(toFriendlyError(err), 'warning');
    }
  }, [tabId, showNotice]);

  const handleCollectNote = useCallback(async () => {
    if (!capabilities.canCollectPrimary) {
      showNotice(getPrimaryActionWarning(platform, mode, capabilities), 'warning');
      return;
    }
    await withBusyAction('collectPrimary', async () => {
      hideNotice();
      setProgressVisible(true);
      setProgressCurrent(0);
      setProgressTotal(1);
      setProgressStatus('正在采集作品…');
      try {
        await sendCollection({ action: LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_CONTENT });
      } catch (err) {
        setProgressVisible(false);
        showNotice(toFriendlyError(err), 'warning');
      }
    });
  }, [capabilities, platform, mode, tabId, hideNotice, showNotice, withBusyAction, sendCollection]);

  const handleMedia = async () => {
    try {
      const result = await sendToTab(tabId, { action: LINGGAN_RUNTIME_ACTION.OPEN_MEDIA_DIALOG });
      if (!result?.success) throw new Error(result?.message || '请刷新作品页后重试。');
      window.close();
    } catch (error) {
      showNotice(toFriendlyError(error), 'warning');
    }
  };

  const handleCollectSecondary = useCallback(async () => {
    if (!capabilities.canCollectSecondary) {
      showNotice(getSecondaryActionWarning(platform, mode, capabilities), 'warning');
      return;
    }
    const isCommentScene = capabilities.secondaryAction === 'comment';
    let payload = { action: isCommentScene ? LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_COMMENTS : LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_AUTHOR };
    if (isCommentScene) {
      const settings = await openCommentLimitSettings({
        title: '采集评论',
        confirmText: '开始采集',
      });
      if (!settings) return;
      const commentDepthMode = settings.commentDepthMode === COMMENT_DEPTH_MODE.ALL_REPLIES
        ? COMMENT_DEPTH_MODE.ALL_REPLIES
        : COMMENT_DEPTH_MODE.TWO_LEVEL;
      payload = {
        action: LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_COMMENTS,
        ...(platform === PLATFORM.DOUYIN ? { expectedContentId: extractDouyinContentId(tabUrl) } : {}),
        maxTotal: settings.maxTotal,
        maxSubComments: commentDepthMode === COMMENT_DEPTH_MODE.ALL_REPLIES ? 0 : undefined,
        sortMode: 'hot',
        triggerSource: 'popup_manual',
        commentDepthMode,
      };
    }
    await withBusyAction('collectSecondary', async () => {
      hideNotice();
      setProgressVisible(true);
      setProgressCurrent(0);
      setProgressTotal(1);
      const action = isCommentScene ? LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_COMMENTS : LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_AUTHOR;
      setProgressStatus(isCommentScene ? '正在发起评论采集...' : '正在发起博主采集...');
      try {
        await sendCollection(isCommentScene ? payload : { action });
      } catch (err) {
        setProgressVisible(false);
        showNotice(toFriendlyError(err), 'warning');
      }
    });
  }, [capabilities, platform, mode, tabUrl, hideNotice, showNotice, withBusyAction, sendCollection]);

  const handleCommentImages = useCallback(async () => {
    if (!capabilities.canDownloadCommentImages) {
      showNotice('请先进入作品详情页，再执行评论图片区下载。', 'warning');
      return;
    }
    const settings = platform === PLATFORM.XHS ? {} : await openCommentLimitSettings({
      title: '下载评论图片',
      confirmText: '开始扫描',
    });
    if (!settings) return;
    const commentDepthMode = settings.commentDepthMode === COMMENT_DEPTH_MODE.ALL_REPLIES
      ? COMMENT_DEPTH_MODE.ALL_REPLIES
      : COMMENT_DEPTH_MODE.TWO_LEVEL;
    await withBusyAction('commentImages', async () => {
      hideNotice();
      setProgressVisible(true);
      setProgressCurrent(0);
      setProgressTotal(1);
      setProgressStatus('正在扫描评论图片…');
      try {
        const result = await sendToTab(tabId, {
          action: LINGGAN_RUNTIME_ACTION.ACQUIRE_COMMENT_MEDIA,
          maxTotal: settings.maxTotal,
          maxSubComments: commentDepthMode === COMMENT_DEPTH_MODE.ALL_REPLIES ? 0 : undefined,
          commentDepthMode,
        });
        setProgressVisible(false);
        if (!result?.success) throw new Error(result?.message || result?.error || '没有可下载的评论图片');
        showNotice(result.state === 'page_read_started' ? '评论图片扫描已启动，进度请看页面任务栏。'
          : `已打包 ${result.downloaded}/${result.total} 张评论图片。`, 'info');
      } catch (err) {
        setProgressVisible(false);
        showNotice(toFriendlyError(err), 'warning');
      }
    });
  }, [capabilities, platform, tabId, hideNotice, showNotice, withBusyAction, sendCollection]);

  const handleBatchNotes = useCallback(async () => {
    if (!capabilities.canBatchNotes) {
      showNotice(getBatchActionWarning(platform, mode, capabilities), 'warning');
      return;
    }
    const settings = await openBatchSettings('notes', platform);
    if (!settings) return;
    await withBusyAction('batchNotes', async () => {
      hideNotice();
      try {
        const result = await sendCollection({
          action: LINGGAN_RUNTIME_ACTION.START_BATCH_CONTENT,
          mode,
          count: settings.count,
          topByLikes: settings.topByLikes,
          searchFilters: settings.searchFilters,
        });
        if (result.state === 'page_read_completed' || result.state === 'page_read_partial') return;
        setProgressVisible(true);
        setProgressCurrent(0);
        setProgressTotal(settings.count);
        setProgressStatus('批量作品采集已启动，结果保存在本机');
        setBatchControlsVisible(true);
        setBatchPaused(false);
        setBatchStopping(false);
        showNotice(`批量作品已开始页面读取：本轮最多 ${settings.count} 条，可在本机数据面板查看。`, 'info');
      } catch (err) {
        setProgressVisible(false);
        setBatchControlsVisible(false);
        showNotice(toFriendlyError(err), 'warning');
      }
    });
  }, [capabilities, platform, mode, tabId, hideNotice, showNotice, withBusyAction, sendCollection]);

  const handleBatchComments = useCallback(async () => {
    if (!capabilities.canBatchComments) {
      showNotice(getBatchActionWarning(platform, mode, capabilities), 'warning');
      return;
    }
    const settings = await openBatchSettings('comments', platform);
    if (!settings) return;
    await withBusyAction('batchComments', async () => {
      hideNotice();
      try {
        const result = await sendCollection({
          action: LINGGAN_RUNTIME_ACTION.START_BATCH_COMMENTS,
          mode,
          count: settings.count,
          topByLikes: settings.topByLikes,
          searchFilters: settings.searchFilters,
          commentLimit: settings.commentLimit,
          commentDepthMode: settings.commentDepthMode,
        });
        if (result.state === 'page_read_completed') return;
        setProgressVisible(true);
        setProgressCurrent(0);
        setProgressTotal(settings.count || 0);
        setProgressStatus('批量评论采集已启动，结果保存在本机');
        setProgressDepthMode(settings.commentDepthMode);
        setBatchControlsVisible(true);
        setBatchPaused(false);
        setBatchStopping(false);
        showNotice(`批量评论已开始页面读取：本轮最多 ${settings.count} 条，可在本机数据面板查看。`, 'info');
      } catch (err) {
        setProgressVisible(false);
        setBatchControlsVisible(false);
        showNotice(toFriendlyError(err), 'warning');
      }
    });
  }, [capabilities, platform, mode, tabId, hideNotice, showNotice, withBusyAction, sendCollection]);

  const handlePause = useCallback(async () => {
    await withBusyAction('pauseBatch', async () => {
      hideNotice();
      try {
        const result = await sendToTab(tabId, { action: LINGGAN_RUNTIME_ACTION.PAUSE_ACTIVE_BATCH });
        requireControlReceipt(result, 'paused');
        setBatchPaused(true);
        showNotice('任务已暂停，可随时继续。', 'info');
      } catch (err) {
        showNotice(toFriendlyError(err), 'warning');
      }
    });
  }, [tabId, hideNotice, showNotice, withBusyAction]);

  const handleResume = useCallback(async () => {
    await withBusyAction('resumeBatch', async () => {
      hideNotice();
      try {
        const result = await sendToTab(tabId, { action: LINGGAN_RUNTIME_ACTION.RESUME_ACTIVE_BATCH });
        requireControlReceipt(result, 'running');
        setBatchPaused(false);
        showNotice('任务继续执行中。', 'info');
      } catch (err) {
        showNotice(toFriendlyError(err), 'warning');
      }
    });
  }, [tabId, hideNotice, showNotice, withBusyAction]);

  const handleStop = useCallback(async () => {
    const confirmed = await showConfirmDialog({
      title: '确认停止当前任务',
      message: '停止后会结束当前批量执行，本轮未处理完的内容不会继续自动采集。',
      detail: '如果只是暂时离开，优先使用“暂停”，这样可以稍后继续当前进度。',
      confirmText: '确认停止',
      confirmTone: 'danger',
    });
    if (!confirmed) return;
    await withBusyAction('stopBatch', async () => {
      hideNotice();
      setBatchStopping(true);
      try {
        const result = await sendToTab(tabId, { action: LINGGAN_RUNTIME_ACTION.STOP_ACTIVE_BATCH });
        requireControlReceipt(result, 'stopped');
        setBatchControlsVisible(false);
        setProgressVisible(false);
        setBatchStopping(false);
        showNotice('任务已停止。', 'warning');
      } catch (err) {
        setBatchStopping(false);
        showNotice(toFriendlyError(err), 'warning');
      }
    });
  }, [tabId, hideNotice, showNotice, withBusyAction, showConfirmDialog]);

  const handleDashboard = useCallback(async (exportAll = false) => {
    await withBusyAction(exportAll ? 'quickExport' : 'openDashboard', async () => {
      try {
        if (exportAll) {
          const total = await exportLocalData();
          showNotice(`已导出 ${total} 条本机记录。`, 'success');
          return;
        }
        const result = await sendToBackground(LINGGAN_RUNTIME_ACTION.TOGGLE_DASHBOARD);
        if (!result?.success) throw new Error(result?.message || '本机数据面板未打开');
      } catch (err) {
        showNotice(toFriendlyError(err), 'warning');
      }
    });
  }, [showNotice, withBusyAction]);

  /**
   * 领一个 Linggan 派下来的任务并执行。
   *
   * 结果如实呈现三种情况：执行了、被拦下（闸门关着、额度触顶等）、或没有任务。
   * 「被拦下」不是错误——闸门默认关着就是正常状态，用提示而不是报错说明它。
   */
  const handleRunDispatchedTask = useCallback(async () => {
    await withBusyAction('runDispatchedTask', async () => {
      hideNotice();
      try {
        const result = await sendToBackground(LINGGAN_RUNTIME_ACTION.RUN_DISPATCHED_TASK);
        if (result?.executed) {
          showNotice(result.message, 'info');
        } else if (result?.success) {
          showNotice(result.message || '当前没有可执行的任务。', 'warning');
        } else {
          showNotice(result?.message || '未能领取任务。', 'warning');
        }
      } catch (error) {
        showNotice(String(error?.message || error), 'warning');
      }
    });
  }, [hideNotice, showNotice, withBusyAction]);

  const handleFlywheelTest = useCallback(async () => {
    await withBusyAction('flywheelTest', async () => {
      hideNotice();
      setFlywheelStatus('testing');
      if (PUBLIC_BROWSER_ORIGIN) {
        try {
          const status = await sendToBackground(LINGGAN_RUNTIME_ACTION.TEST_FLYWHEEL_CONNECTION);
          setExecutionStation(status);
        } catch (error) {
          showNotice(toFriendlyError(error), 'warning');
        }
        return;
      }
      try {
        const result = await sendToBackground(LINGGAN_RUNTIME_ACTION.TEST_FLYWHEEL_CONNECTION);
        if (result?.readiness?.deliveryReady === true) {
          setFlywheelStatus('connected');
          showNotice('Linggan 本机服务可访问，完整 Producer 交付合同已就绪。', 'info');
        } else if (result?.readiness?.reachable) {
          setFlywheelStatus('producer_not_ready');
          showNotice(result.readiness.message, 'warning');
        } else {
          setFlywheelStatus('disconnected');
          showNotice(result?.readiness?.message || 'Linggan 本机服务当前不可访问。', 'warning');
        }
      } catch (err) {
        setFlywheelStatus('disconnected');
        showNotice(`Linggan 本机检查失败：${err.message || '无法连接'}`, 'warning');
      }
    });
  }, [hideNotice, showNotice, withBusyAction]);

  const openBatchSettings = useCallback((type, plat) => {
    return new Promise((resolve) => {
      batchModalResolveRef.current = resolve;
      setBatchModalType(type);
      setBatchModalPlatform(plat);
      setBatchModalMode(mode);
      setBatchModalOpen(true);
    });
  }, [mode]);

  const openCommentLimitSettings = useCallback((options) => {
    return new Promise((resolve) => {
      batchModalResolveRef.current = resolve;
      setBatchModalType('comments');
      setBatchModalPlatform(platform);
      setBatchModalMode('single');
      setCommentLimitOptions(options);
      setBatchModalOpen(true);
    });
  }, [platform]);

  const handleBatchModalConfirm = useCallback((settings) => {
    setBatchModalOpen(false);
    setCommentLimitOptions(null);
    if (batchModalResolveRef.current) {
      batchModalResolveRef.current(settings);
      batchModalResolveRef.current = null;
    }
  }, []);

  const handleBatchModalCancel = useCallback(() => {
    setBatchModalOpen(false);
    if (batchModalResolveRef.current) {
      batchModalResolveRef.current(null);
      batchModalResolveRef.current = null;
    }
    setCommentLimitOptions(null);
  }, []);

  const { scene, hint } = getPageContextText(platform, mode, { isDyVideoPage, isDyStrictDetailPage, isStableSearchList });

  const platformLabel = platform === PLATFORM.XHS ? '小红书' : platform === PLATFORM.DOUYIN ? '抖音' : '未识别';
  const nextThemeLabel = currentTheme === 'ac-ui' ? '默认' : 'AC';
  const nextThemeTitle = currentTheme === 'ac-ui' ? '切换到默认主题' : '切换到 AC 主题';

  return (
    <div className="popup-container" data-theme={currentTheme === 'ac-ui' ? 'ac-ui' : undefined}>
      <header className="popup-header">
        <div className="header-brand-stage">
          <div className="header-brand-banner-shell" aria-hidden="true">
            <img className="header-brand-banner" src={BRAND_BANNER_SRC} alt="" />
          </div>
        </div>
        <div className="header-side">
          <div className="header-controls">
            <span className="header-badge" id="platformBadge">{platformLabel}</span>
            <button
              id="btnOpenSidePanel"
              className="theme-toggle-btn"
              onClick={handleOpenSidePanel}
              disabled={windowId === null}
              title="打开常驻侧边栏工作台（快捷键 Alt+Shift+S）"
              aria-label="打开常驻侧边栏工作台"
            >
              侧边栏
            </button>
            <button
              id="themeToggle"
              className="theme-toggle-btn"
              onClick={handleThemeToggle}
              title={nextThemeTitle}
              aria-label={nextThemeTitle}
            >
              {nextThemeLabel}
            </button>
          </div>
          <div className="header-copy">
            <h1>灵感爆爆爆</h1>
          </div>
        </div>
      </header>

      <TabNav tabs={TABS} activeTab={activeTab} onTabChange={setActiveTab} />

      <main>
        {activeTab === 'tab-collect' && (
          <div id="panel-collect" className="tab-panel" role="tabpanel" aria-labelledby="tab-collect">
            <PageContextInfo scene={scene} hint={hint} capabilities={capabilities} />

            {(capabilities.canCollectPrimary || capabilities.canCollectSecondary || capabilities.canBatchNotes || capabilities.canBatchComments) && <div className="action-card">
              <div className="actions-section">
                <ActionButtons
                  capabilities={capabilities}
                  onCollectNote={handleCollectNote}
                  onMedia={handleMedia}
                  onCollectSecondary={handleCollectSecondary}
                  onCommentImages={handleCommentImages}
                  busyPrimary={Boolean(busyActions.collectPrimary)}
                  busySecondary={Boolean(busyActions.collectSecondary)}
                  busyCommentImages={Boolean(busyActions.commentImages)}
                />
                {(capabilities.canBatchNotes || capabilities.canBatchComments) && <div className="btn-row">
                  <button
                    id="btnBatchNotes"
                    className={`popup-btn primary small${busyActions.batchNotes ? ' is-busy' : ''}`}
                    disabled={!capabilities.canBatchNotes || Boolean(busyActions.batchNotes)}
                    onClick={handleBatchNotes}
                  >
                    {busyActions.batchNotes ? '启动中...' : '批量作品'}
                  </button>
                  <button
                    id="btnBatchComments"
                    className={`popup-btn primary small${busyActions.batchComments ? ' is-busy' : ''}`}
                    disabled={!capabilities.canBatchComments || Boolean(busyActions.batchComments)}
                    onClick={handleBatchComments}
                  >
                    {busyActions.batchComments ? '启动中...' : '批量评论'}
                  </button>
                </div>}
                {capabilities.canCollectPrimary && (
                  <div className="btn-row">
                    <button
                      type="button"
                      className="popup-btn outline small"
                      disabled={Boolean(busyActions['preset:quick_archive'])}
                      onClick={() => handleRunPreset('quick_archive', '快速收档')}
                    >
                      一键快收
                    </button>
                    <button
                      type="button"
                      className="popup-btn outline small"
                      disabled={Boolean(busyActions['preset:deep_viral'])}
                      onClick={() => handleRunPreset('deep_viral', '深挖爆款')}
                    >
                      一键深挖
                    </button>
                  </div>
                )}
                {(capabilities.canBatchNotes || capabilities.canBatchComments) && (
                  <div className="btn-row">
                    <button
                      type="button"
                      className="popup-btn outline small"
                      onClick={handleToggleCardPicker}
                    >
                      卡片挑选
                    </button>
                  </div>
                )}
              </div>
            </div>}

            <ProgressSection
              visible={progressVisible}
              current={progressCurrent}
              total={progressTotal}
              status={progressStatus}
              stage={progressStage}
              depthMode={progressDepthMode}
            />

            {batchControlsVisible && (
              <div id="batchControlRow" className="btn-row">
                {batchStopping ? (
                  <button className="popup-btn small" disabled>
                    停止中...
                  </button>
                ) : (
                  <>
                    <button
                      id="btnPause"
                      className={`popup-btn secondary small${busyActions.pauseBatch ? ' is-busy' : ''}`}
                      onClick={handlePause}
                      disabled={Boolean(busyActions.pauseBatch)}
                      style={{ display: batchPaused ? 'none' : 'block' }}
                    >
                      {busyActions.pauseBatch ? '暂停中...' : '暂停'}
                    </button>
                    <button
                      id="btnResume"
                      className={`popup-btn primary small${busyActions.resumeBatch ? ' is-busy' : ''}`}
                      onClick={handleResume}
                      disabled={Boolean(busyActions.resumeBatch)}
                      style={{ display: batchPaused ? 'block' : 'none' }}
                    >
                      {busyActions.resumeBatch ? '继续中...' : '继续'}
                    </button>
                    <button
                      id="btnStop"
                      className={`popup-btn danger small${busyActions.stopBatch ? ' is-busy' : ''}`}
                      onClick={handleStop}
                      disabled={Boolean(busyActions.stopBatch)}
                    >
                      {busyActions.stopBatch ? '停止中...' : '停止'}
                    </button>
                  </>
                )}
              </div>
            )}

            <div className="bottom-section">
              <button className={`popup-btn outline${busyActions.openDashboard ? ' is-busy' : ''}`} id="btnDashboard" onClick={() => handleDashboard()} disabled={Boolean(busyActions.openDashboard)}>
                {busyActions.openDashboard ? '打开中...' : '数据面板'}
              </button>
              <button className={`popup-btn outline${busyActions.quickExport ? ' is-busy' : ''}`} id="btnExport" onClick={() => handleDashboard(true)} disabled={Boolean(busyActions.quickExport)}>
                {busyActions.quickExport ? '导出中...' : '快速导出'}
              </button>
            </div>
          </div>
        )}

        {activeTab === 'tab-data' && (
          <div id="panel-data" className="tab-panel" role="tabpanel" aria-labelledby="tab-data">
            <StatsSection stats={stats} />
            <section className="station-panel">
              {!PUBLIC_BROWSER_ORIGIN && <label>
                <input type="checkbox" checked={manualDelivery} onChange={async event => {
                  const enabled = event.target.checked;
                  await chrome.storage.local.set({ manualDelivery: enabled });
                  setManualDelivery(enabled);
                }} /> 手动采集同步到本机 Linggan
              </label>}
              <button className="popup-btn primary" onClick={() => handleDashboard()}>打开数据面板</button>
            </section>
          </div>
        )}

        {activeTab === 'tab-config' && (
          <div id="panel-config" className="tab-panel" role="tabpanel" aria-labelledby="tab-config">
            <FlywheelSection
              flywheelStatus={flywheelStatus}
              executionStation={executionStation}
              onTest={handleFlywheelTest}
              onExport={async () => {
                const result = await sendToBackground(LINGGAN_RUNTIME_ACTION.EXPORT_PUBLIC_BROWSER_OUTBOX);
                if (!result?.success || !result?.submissions?.length) return false;
                const url = URL.createObjectURL(new Blob([JSON.stringify(result.submissions)], { type: 'application/json' }));
                const link = document.createElement('a');
                link.href = url;
                link.download = 'intelligence-待交付材料.json';
                link.click();
                setTimeout(() => URL.revokeObjectURL(url), 1000);
                return true;
              }}
              onPair={async (code) => {
                const result = await sendToBackground(LINGGAN_RUNTIME_ACTION.PAIR_PUBLIC_BROWSER, { code });
                if (result?.success) setExecutionStation(result.status);
                return result;
              }}
              testing={Boolean(busyActions.flywheelTest)}
            />
            {(!PUBLIC_BROWSER_ORIGIN || executionStation?.registered === true) && <section className="station-panel">
              <button
                type="button"
                className="popup-btn primary"
                onClick={handleRunDispatchedTask}
                disabled={Boolean(busyActions.runDispatchedTask)}
              >
                {busyActions.runDispatchedTask ? '正在领取…' : '领取并执行派发任务'}
              </button>
            </section>}
          </div>
        )}
      </main>

      {displayNotice && <Notice {...displayNotice} onClose={notice.visible ? hideNotice : null} />}

      <BatchSettingsModal
        open={batchModalOpen}
        type={batchModalType}
        platform={batchModalPlatform}
        mode={batchModalMode}
        commentLimitOptions={commentLimitOptions}
        onConfirm={handleBatchModalConfirm}
        onCancel={handleBatchModalCancel}
      />

      <ConfirmModal
        open={confirmDialog.open}
        title={confirmDialog.title}
        message={confirmDialog.message}
        detail={confirmDialog.detail}
        confirmText={confirmDialog.confirmText}
        confirmTone={confirmDialog.confirmTone}
        onConfirm={() => handleConfirmResolve(true)}
        onCancel={() => handleConfirmResolve(false)}
      />
    </div>
  );
}
