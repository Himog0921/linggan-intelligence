// These values intentionally match the existing Popup and Dashboard UI
// protocol. Keeping this small map separate prevents the active Linggan
// runtime from loading any retired action catalogue.
export const LINGGAN_RUNTIME_ACTION = {
  GET_STATS: 'getStats',
  GET_PAGE_CONTEXT: 'getPageContext',
  TOGGLE_DASHBOARD: 'toggleDashboard',
  GET_FLYWHEEL_CONFIG: 'getFlywheelConfig',
  SAVE_FLYWHEEL_CONFIG: 'saveFlywheelConfig',
  TEST_FLYWHEEL_CONNECTION: 'testFlywheelConnection',
  GET_EXECUTION_STATION_STATUS: 'getExecutionStationStatus',
  REPORT_XHS_SLIDER: 'lingganReportXhsSlider',
  REPORT_ACCOUNT_ELIGIBILITY: 'lingganReportAccountEligibility',
  CHECK_RUN_CONTROL: 'lingganCheckCollectionRunControl',
  // 页面每次结构自检的受限快照。诊断是旁注：收下与拒收都不改变页面上正在做的事。
  REPORT_SELECTOR_HEALTH: 'lingganReportSelectorHealth',
  // A dispatched detail page asks once, immediately after its own content script starts,
  // whether this tab belongs to a collection window. Only that tab installs the passive
  // API capture bridge early enough to see the page's own first signed comment request.
  IS_DISPATCHED_COLLECTION_TAB: 'lingganIsDispatchedCollectionTab',
  // Sent only to the one already-claimed task page after it has reached a stable document.
  // This is a DOM fact query, never a background tab scan or platform navigation command.
  OBSERVE_CLAIMED_TASK_ACCOUNT: 'lingganObserveClaimedTaskAccount',
  OBSERVE_CLAIMED_TASK_RISK: 'lingganObserveClaimedTaskRisk',
  CREATE_MANUAL_TASK: 'lingganCreateManualTask',
  GET_PRODUCER_INSTANCE: 'lingganGetProducerInstance',
  SUBMIT_CAPTURE_PACKAGE: 'lingganSubmitCapturePackage',
  SUBMIT_MEDIA_SLOTS: 'lingganSubmitMediaSlots',
  CREATE_SCHEDULED_TASK: 'lingganCreateScheduledTask',
  FLUSH_LOCAL_OUTBOX: 'lingganFlushLocalOutbox',
  // The page reads the platform DOM, but the background owns the durable
  // cross-task session cache.  Content-script IndexedDB is page-origin scoped
  // and cannot be read by the MV3 service worker.
  STORE_DETAIL_PAGE_SESSION: 'lingganStoreDetailPageSession',
  MARK_DETAIL_PAGE_SESSION_TASK_QUEUED: 'lingganMarkDetailPageSessionTaskQueued',
  // Popup commands are intentionally separate from the retired MSG.COLLECT_* catalogue.
  // They only reach the active page runtime, which owns the eventual package/receipt boundary.
  COLLECT_CURRENT_CONTENT: 'lingganCollectCurrentContent',
  // 服务端固定作品深化的单页全量读取。它只预取同一 Work Order 已批准的 lane；
  // 每个 lane 仍等待自己的 TaskSpec 后才形成 Package/Receipt。
  COLLECT_NOTE_FULL: 'lingganCollectNoteFull',
  COLLECT_CURRENT_COMMENTS: 'lingganCollectCurrentComments',
  COLLECT_CURRENT_AUTHOR: 'lingganCollectCurrentAuthor',
  // 表层发现面：作者页的作品清单。它只读页面已可见的卡片，**不打开任何详情**。
  DISCOVER_SURFACE: 'lingganDiscoverSurface',
  // 领取并执行服务端派下来的一个任务。
  EXPORT_PUBLIC_BROWSER_OUTBOX: 'lingganExportPublicBrowserOutbox',
  PAIR_PUBLIC_BROWSER: 'lingganPairPublicBrowser',
  RUN_DISPATCHED_TASK: 'lingganRunDispatchedTask',
  START_BATCH_CONTENT: 'lingganStartBatchContent',
  START_BATCH_COMMENTS: 'lingganStartBatchComments',
  OPEN_MEDIA_DIALOG: 'lingganOpenMediaDialog',
  ACQUIRE_COMMENT_MEDIA: 'lingganAcquireCommentMedia',
  PAUSE_ACTIVE_BATCH: 'lingganPauseActiveBatch',
  RESUME_ACTIVE_BATCH: 'lingganResumeActiveBatch',
  STOP_ACTIVE_BATCH: 'lingganStopActiveBatch',
  // UX 工作台扩展动作（只读本机 IndexedDB 或本地工作台交互，不绕过任何平台/服务端门禁）
  LOOKUP_LOCAL_STATUS: 'lingganLookupLocalStatus',
  GET_NOTE_AGGREGATE: 'lingganGetNoteAggregate',
  GET_RESUMABLE_RUNS: 'lingganGetResumableRuns',
  DISMISS_RESUMABLE_RUN: 'lingganDismissResumableRun',
  OPEN_SIDE_PANEL: 'lingganOpenSidePanel',
  OPEN_REPAIR_TARGET: 'lingganOpenRepairTarget',
  PROJECTS_ACTION: 'lingganProjectsAction',
  RUN_CAPTURE_PRESET: 'lingganRunCapturePreset',
  TOGGLE_CARD_PICKER: 'lingganToggleCardPicker',
  SYNC_NOTES_TO_LINGGAN: 'lingganSyncNotesToLinggan',
  DEEPEN_NOTES_IN_LINGGAN: 'lingganDeepenNotesInLinggan',
  BROWSE_RADAR_ACTION: 'lingganBrowseRadarAction',
};
