import React, { useCallback, useEffect, useState } from 'react';
import { MSG, COMMENT_DEPTH_MODE } from '../shared/constants.js';
import { LINGGAN_RUNTIME_ACTION } from '../linggan/runtimeActions.js';
import { PUBLIC_BROWSER_ORIGIN } from '../linggan/browserConfig.js';
import {
  CAPTURE_PRESETS,
  capturePresetNotice,
  readActiveProjectId,
  writeActiveProjectId,
} from '../shared/capturePresets.js';
import { formatNoteMarkdown } from '../shared/markdownExport.js';
import { sendToTab } from '../shared/messaging.js';
import {
  PLATFORM,
  PAGE_MODE,
  detectPlatformByUrl,
  getModeFromUrl,
  getPageCapabilities,
  getPageContextText,
  isDouyinStrictDetailUrl,
  isDouyinVideoUrl,
  sendToBackground,
  toFriendlyError,
  unwrapTabResponseData,
  exportLocalData,
} from '../popup/utils.js';
import { isTerminalTaskState } from '../shared/taskUi.js';
import { pageWorkId } from '../shared/targetIdentity.js';
import NeoSelect from '../shared/NeoSelect.jsx';

function formatStat(value) {
  return Number.isFinite(value) ? value.toLocaleString('zh-CN') : '—';
}

function formatClock(ts) {
  if (!ts) return '—';
  return new Date(ts).toLocaleString('zh-CN', {
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  });
}

export default function SidePanelApp() {
  const [tabInfo, setTabInfo] = useState({
    id: null,
    url: '',
    platform: PLATFORM.UNKNOWN,
    mode: PAGE_MODE.UNKNOWN,
    capabilities: {},
    workId: '',
    scene: '打开小红书或抖音页面',
  });
  const [localStatus, setLocalStatus] = useState(null);
  const [stats, setStats] = useState({ notes: null, comments: null, authors: null });
  const [projects, setProjects] = useState([]);
  const [activeProjectId, setActiveProjectIdState] = useState('');
  const [resumableRuns, setResumableRuns] = useState([]);
  const [station, setStation] = useState(null);
  const [progressByTab, setProgressByTab] = useState({});
  const [pickerActive, setPickerActive] = useState(false);
  const [radarEnabled, setRadarEnabled] = useState(false);
  const [radarCount, setRadarCount] = useState(0);
  const [busy, setBusy] = useState('');
  const [notice, setNotice] = useState(null);

  const showToast = useCallback((message, tone = 'info') => {
    setNotice({ message, tone });
  }, []);

  const refreshGlobalData = useCallback(async () => {
    try {
      const [statsRes, projRes, resumeRes, stationRes, activeProj, radarRes] = await Promise.all([
        sendToBackground(MSG.GET_STATS).catch(() => null),
        sendToBackground(LINGGAN_RUNTIME_ACTION.PROJECTS_ACTION, { op: 'listProjects' }).catch(() => null),
        sendToBackground(LINGGAN_RUNTIME_ACTION.GET_RESUMABLE_RUNS).catch(() => null),
        sendToBackground(LINGGAN_RUNTIME_ACTION.GET_EXECUTION_STATION_STATUS).catch(() => null),
        readActiveProjectId(),
        sendToBackground(LINGGAN_RUNTIME_ACTION.BROWSE_RADAR_ACTION, { op: 'status' }).catch(() => null),
      ]);
      const unwrapped = unwrapTabResponseData(statsRes, statsRes) || {};
      setStats({
        notes: Number.isFinite(unwrapped.notes) ? unwrapped.notes : null,
        comments: Number.isFinite(unwrapped.comments) ? unwrapped.comments : null,
        authors: Number.isFinite(unwrapped.authors) ? unwrapped.authors : null,
      });
      setProjects(Array.isArray(projRes?.data) ? projRes.data : []);
      setResumableRuns(Array.isArray(resumeRes?.runs) ? resumeRes.runs : []);
      if (stationRes) setStation(stationRes);
      setActiveProjectIdState(activeProj || '');
      if (radarRes?.success) {
        setRadarEnabled(Boolean(radarRes.enabled));
        setRadarCount(Array.isArray(radarRes.items) ? radarRes.items.length : 0);
      }
    } catch {
      // keep existing values
    }
  }, []);

  const refreshActiveTab = useCallback(async () => {
    try {
      const [tab] = (await chrome?.tabs?.query?.({ active: true, currentWindow: true })) || [];
      const url = tab?.url || '';
      const id = tab?.id || null;
      let platform = detectPlatformByUrl(url);
      let mode = getModeFromUrl(url, platform);
      let isDyVideo = platform === PLATFORM.DOUYIN && isDouyinVideoUrl(url);
      let isDyStrict = platform === PLATFORM.DOUYIN && isDouyinStrictDetailUrl(url);
      let isStableSearch = mode === PAGE_MODE.SEARCH;

      if (id && platform !== PLATFORM.UNKNOWN) {
        try {
          const resp = await sendToTab(id, { action: MSG.GET_PAGE_CONTEXT }, { timeoutMs: 1500 });
          const ctx = unwrapTabResponseData(resp, resp?.context || null) || resp?.context || null;
          if (ctx?.platform) {
            platform = ctx.platform;
            mode = ctx.mode || mode;
            isDyVideo = Boolean(ctx.isDyVideoPage);
            isDyStrict = Boolean(ctx.isDyStrictDetailPage);
            isStableSearch = Boolean(ctx.isStableSearchList);
          }
        } catch {
          // tab content script may still be loading
        }
      }

      const capabilities = getPageCapabilities(platform, mode, {
        isDyVideoPage: isDyVideo,
        isDyStrictDetailPage: isDyStrict,
        isStableSearchList: isStableSearch,
      });
      const { scene } = getPageContextText(platform, mode, {
        isDyVideoPage: isDyVideo,
        isDyStrictDetailPage: isDyStrict,
        isStableSearchList: isStableSearch,
      });
      const workId = pageWorkId(url, platform);
      setTabInfo({ id, url, platform, mode, capabilities, workId, scene });
      setPickerActive(false);

      if (workId) {
        const res = await sendToBackground(LINGGAN_RUNTIME_ACTION.LOOKUP_LOCAL_STATUS, { noteIds: [workId], platform }).catch(() => null);
        setLocalStatus(res?.success ? (res.statuses?.[workId] || { collected: false, noteId: workId }) : null);
      } else {
        setLocalStatus(null);
      }
    } catch {
      // ignore transient tab query failure
    }
  }, []);

  useEffect(() => {
    void refreshActiveTab();
    void refreshGlobalData();

    const onActivated = () => { void refreshActiveTab(); };
    const onUpdated = (_tabId, changeInfo, tab) => {
      if (tab?.active && (changeInfo.url || changeInfo.status === 'complete')) {
        void refreshActiveTab();
      }
    };
    const onMessage = (message, sender) => {
      const tabId = sender?.tab?.id;
      if (message?.action === MSG.PROGRESS && tabId) {
        if (isTerminalTaskState(message.taskState)) {
          setProgressByTab((previous) => ({ ...previous, [tabId]: null }));
          void refreshGlobalData();
          return;
        }
        setProgressByTab((previous) => ({ ...previous, [tabId]: {
          current: Number.isFinite(message.current) ? message.current : null,
          total: Number.isFinite(message.total) ? message.total : null,
          message: message.message || message.status || '',
          taskState: message.taskState || 'running',
        } }));
      }
      if (message?.action === MSG.COLLECT_DONE || message?.action === MSG.LOCAL_CAPTURE_READ) {
        if (tabId && (message.action === MSG.COLLECT_DONE || message.type)) {
          setProgressByTab((previous) => ({ ...previous, [tabId]: null }));
        }
        void refreshActiveTab();
        void refreshGlobalData();
      }
    };

    chrome?.tabs?.onActivated?.addListener?.(onActivated);
    chrome?.tabs?.onUpdated?.addListener?.(onUpdated);
    chrome?.runtime?.onMessage?.addListener?.(onMessage);
    return () => {
      chrome?.tabs?.onActivated?.removeListener?.(onActivated);
      chrome?.tabs?.onUpdated?.removeListener?.(onUpdated);
      chrome?.runtime?.onMessage?.removeListener?.(onMessage);
    };
  }, [refreshActiveTab, refreshGlobalData]);

  const runTabAction = async (key, payload, label) => {
    const control = [LINGGAN_RUNTIME_ACTION.PAUSE_ACTIVE_BATCH, LINGGAN_RUNTIME_ACTION.RESUME_ACTIVE_BATCH,
      LINGGAN_RUNTIME_ACTION.STOP_ACTIVE_BATCH].includes(payload.action);
    if (!tabInfo.id || (busy && !control)) return;
    if (!control) setBusy(key);
    try {
      const res = await sendToTab(tabInfo.id, payload);
      if (payload.action === LINGGAN_RUNTIME_ACTION.RUN_CAPTURE_PRESET) {
        const resultNotice = capturePresetNotice(res, label);
        showToast(resultNotice.message, resultNotice.tone);
      } else {
        if (!res?.success) throw new Error(res?.message || '请刷新当前页面后重试。');
        if (control) {
          setProgressByTab((previous) => {
            const progress = previous[tabInfo.id];
            if (!progress) return previous;
            return { ...previous, [tabInfo.id]: res.state === 'stopped' ? null : { ...progress, taskState: res.state } };
          });
        }
        if (key === 'batchNotes' && res.state === 'page_read_partial') showToast(res.message, 'warning');
        else if (label) showToast(label, res.state === 'page_read_started' ? 'info' : 'success');
      }
      void refreshActiveTab();
      void refreshGlobalData();
    } catch (error) {
      showToast(toFriendlyError(error), 'warning');
    } finally {
      if (!control) setBusy('');
    }
  };

  const handleCopyMarkdown = async () => {
    if (!tabInfo.workId) return;
    setBusy('copyMd');
    try {
      const res = await sendToBackground(LINGGAN_RUNTIME_ACTION.GET_NOTE_AGGREGATE, { noteId: tabInfo.workId, platform: tabInfo.platform });
      if (!res?.success || !res.data?.note) {
        showToast('尚未采集该作品。', 'warning');
        return;
      }
      await navigator.clipboard.writeText(formatNoteMarkdown(res.data));
      showToast('已复制 Markdown', 'success');
    } catch (error) {
      showToast(toFriendlyError(error), 'warning');
    } finally {
      setBusy('');
    }
  };

  const handleProjectChange = async (projectId) => {
    if (tabInfo.workId && localStatus?.collected) {
      try {
        const result = await sendToBackground(LINGGAN_RUNTIME_ACTION.PROJECTS_ACTION, {
          op: 'bulkAssignProject',
          payload: { noteIds: [localStatus.noteId], projectId },
        });
        if (result?.success !== true || result.data !== 1) {
          throw new Error(result?.message || '项目未更新，请刷新后重试。');
        }
      } catch (error) {
        showToast(toFriendlyError(error), 'warning');
        return;
      }
      void refreshActiveTab();
      showToast(projectId ? '已归入项目' : '已移出项目', 'success');
    }
    setActiveProjectIdState(projectId);
    await writeActiveProjectId(projectId);
  };

  const handleOpenDashboard = async () => {
    await sendToBackground(LINGGAN_RUNTIME_ACTION.TOGGLE_DASHBOARD).catch(() => {});
  };

  const handleQuickExport = async () => {
    setBusy('export');
    try {
      const total = await exportLocalData();
      showToast(`已导出 ${total} 条`, 'success');
    } catch (err) {
      showToast(toFriendlyError(err), 'warning');
    } finally {
      setBusy('');
    }
  };

  const handleTogglePicker = async () => {
    if (!tabInfo.id) return;
    try {
      const res = await sendToTab(tabInfo.id, { action: LINGGAN_RUNTIME_ACTION.TOGGLE_CARD_PICKER });
      if (res?.success) {
        setPickerActive(Boolean(res.active));
        showToast(res.active ? '已开启卡片挑选' : '已退出卡片挑选', 'info');
      }
    } catch (error) {
      showToast(toFriendlyError(error), 'warning');
    }
  };

  const handleDirectRepair = async (rootCommentId) => {
    if (!tabInfo.id || !rootCommentId) return;
    await runTabAction(
      `repair:${rootCommentId}`,
      {
        action: LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_COMMENTS,
        repairRoot: rootCommentId,
        expectedContentId: tabInfo.workId,
        maxTotal: 0,
        commentDepthMode: COMMENT_DEPTH_MODE.ALL_REPLIES,
        triggerSource: 'popup_manual',
      },
      '已启动单楼补采',
    );
  };

  const handleDismissResume = async (collectionRunId) => {
    await sendToBackground(LINGGAN_RUNTIME_ACTION.DISMISS_RESUMABLE_RUN, { collectionRunId }).catch(() => {});
    void refreshGlobalData();
  };

  const platformName = tabInfo.platform === PLATFORM.XHS
    ? '小红书'
    : tabInfo.platform === PLATFORM.DOUYIN ? '抖音' : '未识别';
  const cooldownUntil = station?.xhsCooldownUntilMs;
  const inCooldown = Number.isSafeInteger(cooldownUntil) && cooldownUntil > Date.now();
  const isDetailPage = Boolean(tabInfo.workId);
  const isListPage = tabInfo.capabilities?.canBatchNotes || tabInfo.capabilities?.canBatchComments;
  const progress = progressByTab[tabInfo.id];
  const pct = progress?.total > 0 && progress.current != null
    ? Math.min(100, Math.round((progress.current / progress.total) * 100)) : null;

  return (
    <div className="sp-shell">
      <header className="sp-header">
        <div className="sp-brand">
          <h1>灵感爆爆爆</h1>
          <span className="sp-badge">{platformName}</span>
        </div>
        <div className="sp-row">
          <button type="button" className="sp-btn sp-btn--sm" onClick={() => { void refreshActiveTab(); void refreshGlobalData(); }}>刷新</button>
          <button type="button" className="sp-btn sp-btn--primary sp-btn--sm" onClick={handleOpenDashboard}>数据面板</button>
        </div>
      </header>

      {notice && (
        <div className={`sp-notice sp-notice--${notice.tone}`} role="status">
          {notice.message}
        </div>
      )}

      {/* 当前页面 */}
      <section className="sp-card">
        <div className="sp-card-head">
          <h2 className="sp-card-title">{tabInfo.scene}</h2>
          {isDetailPage && (
            localStatus?.collected
              ? (localStatus.seedOnly
                ? <span className="sp-badge sp-badge--info">仅摘要</span>
                : localStatus.gapRootCount > 0
                  ? <span className="sp-badge sp-badge--warn">缺 {localStatus.gapRootCount} 楼</span>
                  : <span className="sp-badge sp-badge--ok">已采</span>)
              : <span className="sp-badge sp-badge--neutral">{localStatus ? '未采' : '待核对'}</span>
          )}
        </div>

        {isDetailPage && localStatus?.collected && (
          <>
            {localStatus.title && <div className="sp-work-title">{localStatus.title}</div>}
            <div className="sp-meta">
              {formatClock(localStatus.collectedAt)} · 评论 {formatStat(localStatus.storedCommentCount)}
              {Number.isFinite(localStatus.pageCommentCount) ? ` / ${localStatus.pageCommentCount}` : ''}
            </div>
          </>
        )}

        <div className="sp-field-row">
          <span className="sp-meta">项目</span>
          <NeoSelect
            ariaLabel="项目"
            compact
            value={activeProjectId}
            options={[
              { value: '', label: '未分组' },
              ...projects.map((p) => ({ value: p.projectId, label: p.name })),
            ]}
            style={{ flex: 1, minWidth: 0 }}
            onChange={(val) => void handleProjectChange(val)}
          />
        </div>

        <div className="sp-field-row" style={{ justifyContent: 'space-between' }}>
          <span className="sp-meta">
            浏览雷达 · {radarEnabled ? `已开启 (${radarCount})` : `已关闭 (${radarCount})`}
          </span>
          <button
            type="button"
            className={`sp-btn sp-btn--sm${radarEnabled ? ' sp-btn--accent' : ''}`}
            onClick={async () => {
              const res = await sendToBackground(LINGGAN_RUNTIME_ACTION.BROWSE_RADAR_ACTION, {
                op: 'setEnabled',
                enabled: !radarEnabled,
              }).catch(() => null);
              if (res?.success) {
                setRadarEnabled(Boolean(res.enabled));
                showToast(res.enabled ? '已开启浏览雷达' : '已关闭浏览雷达', 'info');
              }
            }}
          >
            {radarEnabled ? '关闭' : '开启'}
          </button>
        </div>

        {isDetailPage && (
          <>
            <div className="sp-preset-grid">
              {CAPTURE_PRESETS.map((preset) => (
                <button
                  key={preset.id}
                  type="button"
                  className="sp-preset-btn"
                  disabled={Boolean(busy)}
                  onClick={() => void runTabAction(`preset:${preset.id}`, {
                    action: LINGGAN_RUNTIME_ACTION.RUN_CAPTURE_PRESET,
                    presetId: preset.id,
                  }, preset.label)}
                >
                  <strong>{preset.label}</strong>
                  <span>{preset.description}</span>
                </button>
              ))}
            </div>
            <div className="sp-grid-2">
              <button type="button" className="sp-btn sp-btn--primary" disabled={Boolean(busy)} onClick={() => void runTabAction('collect', { action: LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_CONTENT }, '已保存')}>采集作品</button>
              <button type="button" className="sp-btn" disabled={Boolean(busy)} onClick={() => void runTabAction('media', { action: LINGGAN_RUNTIME_ACTION.OPEN_MEDIA_DIALOG })}>下载媒体</button>
              <button type="button" className="sp-btn" disabled={Boolean(busy)} onClick={() => void runTabAction('comment', { action: LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_COMMENTS })}>采集评论</button>
              <button type="button" className="sp-btn" disabled={Boolean(busy) || !localStatus?.collected} onClick={() => void handleCopyMarkdown()}>复制 MD</button>
            </div>
            {localStatus?.gapRoots?.length > 0 && (
              <div className="sp-list">
                {localStatus.gapRoots.slice(0, 5).map((gap) => (
                  <div key={gap.rootCommentId} className="sp-list-item">
                    <div className="sp-card-head">
                      <span className="sp-meta">尾号 {gap.rootCommentId.slice(-6)} · 缺 {gap.missing} 条</span>
                      <button
                        type="button"
                        className="sp-btn sp-btn--accent sp-btn--sm"
                        disabled={Boolean(busy)}
                        onClick={() => void handleDirectRepair(gap.rootCommentId)}
                      >
                        补采
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </>
        )}

        {!isDetailPage && isListPage && (
          <>
            <button
              type="button"
              className={`sp-btn ${pickerActive ? 'sp-btn--accent' : 'sp-btn--primary'}`}
              onClick={() => void handleTogglePicker()}
            >
              {pickerActive ? '退出卡片挑选' : '卡片挑选'}
            </button>
            <div className="sp-grid-2">
              {tabInfo.capabilities.secondaryAction === 'author' && (
                <button type="button" className="sp-btn" disabled={Boolean(busy)} onClick={() => void runTabAction('author', { action: LINGGAN_RUNTIME_ACTION.COLLECT_CURRENT_AUTHOR }, '博主已保存')}>采集博主</button>
              )}
              {tabInfo.capabilities.canBatchNotes && (
                <button type="button" className="sp-btn" disabled={Boolean(busy)} onClick={() => void runTabAction('batchNotes', { action: LINGGAN_RUNTIME_ACTION.START_BATCH_CONTENT, mode: tabInfo.mode })}>批量作品</button>
              )}
              {tabInfo.capabilities.canBatchComments && (
                <button type="button" className="sp-btn" disabled={Boolean(busy)} onClick={() => void runTabAction('batchComments', { action: LINGGAN_RUNTIME_ACTION.START_BATCH_COMMENTS, mode: tabInfo.mode })}>批量评论</button>
              )}
            </div>
          </>
        )}
      </section>

      {/* 任务与断点 */}
      {(progress || resumableRuns.length > 0) && (
        <section className="sp-card">
          <div className="sp-card-head">
            <h2 className="sp-card-title">任务与断点</h2>
            {progress && <span className="sp-badge sp-badge--info">{progress.taskState === 'paused' ? '已暂停' : '运行中'}</span>}
          </div>
          {progress && (
            <div className="sp-list-item">
              <div className="sp-meta">{progress.message || '采集中…'} ({progress.current ?? '—'}{progress.total > 0 ? `/${progress.total}` : ''})</div>
              {pct !== null && <div className="sp-progress-bar"><div className="sp-progress-fill" style={{ width: `${pct}%` }} /></div>}
              <div className="sp-row">
                {progress.taskState === 'paused'
                  ? <button type="button" className="sp-btn sp-btn--primary sp-btn--sm" onClick={() => void runTabAction('resume', { action: LINGGAN_RUNTIME_ACTION.RESUME_ACTIVE_BATCH })}>继续</button>
                  : <button type="button" className="sp-btn sp-btn--sm" onClick={() => void runTabAction('pause', { action: LINGGAN_RUNTIME_ACTION.PAUSE_ACTIVE_BATCH })}>暂停</button>}
                <button type="button" className="sp-btn sp-btn--danger sp-btn--sm" onClick={() => void runTabAction('stop', { action: LINGGAN_RUNTIME_ACTION.STOP_ACTIVE_BATCH })}>停止</button>
              </div>
            </div>
          )}
          {resumableRuns.map((run) => (
            <div key={run.collectionRunId} className="sp-list-item">
              <div className="sp-card-head">
                <strong>{run.platform === 'douyin' ? '抖音' : '小红书'} · {run.taskType === 'batchComments' ? '批量评论' : '批量作品'}</strong>
                <span className="sp-badge sp-badge--warn">剩 {run.remainingCount}/{run.totalCount}</span>
              </div>
              <div className="sp-row">
                {run.pageUrl && (
                  <button
                    type="button"
                    className="sp-btn sp-btn--primary sp-btn--sm"
                    onClick={() => void chrome.tabs.create({ url: run.pageUrl, active: true })}
                  >
                    回原页续采
                  </button>
                )}
                <button type="button" className="sp-btn sp-btn--sm" onClick={() => void handleDismissResume(run.collectionRunId)}>放弃</button>
              </div>
            </div>
          ))}
        </section>
      )}

      {/* 工位状态 */}
      <section className="sp-card">
        <div className="sp-card-head">
          <h2 className="sp-card-title">工位</h2>
          <span className={`sp-badge ${inCooldown ? 'sp-badge--warn' : station?.registered ? 'sp-badge--ok' : 'sp-badge--neutral'}`}>
            {inCooldown ? '冷却中' : station?.registered ? (station.stationAccepting ? '自动接活' : '已暂停') : '本机模式'}
          </span>
        </div>
        {inCooldown && (
          <div className="sp-notice sp-notice--warning">
            小红书冷却至 {formatClock(cooldownUntil)}
          </div>
        )}
        <dl className="sp-kv">
          <dt>名称</dt><dd>{station?.stationName || '未匹配'}</dd>
          <dt>签到</dt><dd>{formatClock(station?.lastPollAt)}</dd>
          {PUBLIC_BROWSER_ORIGIN && (
            <>
              <dt>待交付</dt>
              <dd>{station?.deliverySummary ? `${station.deliverySummary.pending}` : '待确认'}</dd>
            </>
          )}
        </dl>
        <div className="sp-grid-2">
          <button
            type="button"
            className="sp-btn sp-btn--sm"
            disabled={Boolean(busy)}
            onClick={async () => {
              setBusy('stationCheck');
              try {
                await sendToBackground(LINGGAN_RUNTIME_ACTION.TEST_FLYWHEEL_CONNECTION);
                await refreshGlobalData();
                showToast('状态已刷新', 'info');
              } catch (err) {
                showToast(toFriendlyError(err), 'warning');
              } finally {
                setBusy('');
              }
            }}
          >
            检查连接
          </button>
          <button
            type="button"
            className="sp-btn sp-btn--sm"
            disabled={Boolean(busy)}
            onClick={async () => {
              setBusy('dispatch');
              try {
                const r = await sendToBackground(LINGGAN_RUNTIME_ACTION.RUN_DISPATCHED_TASK);
                showToast(r?.message || '已检查派单', r?.executed ? 'success' : 'info');
                await refreshGlobalData();
              } catch (err) {
                showToast(toFriendlyError(err), 'warning');
              } finally {
                setBusy('');
              }
            }}
          >
            领取派单
          </button>
        </div>
      </section>

      {/* 本机统计 */}
      <section className="sp-card">
        <div className="sp-card-head">
          <h2 className="sp-card-title">本机资料</h2>
          <button type="button" className="sp-btn sp-btn--sm" disabled={Boolean(busy)} onClick={() => void handleQuickExport()}>快速导出</button>
        </div>
        <div className="sp-grid-3">
          <div className="sp-stat-box"><strong>{formatStat(stats.notes)}</strong><span>作品</span></div>
          <div className="sp-stat-box"><strong>{formatStat(stats.comments)}</strong><span>评论</span></div>
          <div className="sp-stat-box"><strong>{formatStat(stats.authors)}</strong><span>博主</span></div>
        </div>
      </section>
    </div>
  );
}
