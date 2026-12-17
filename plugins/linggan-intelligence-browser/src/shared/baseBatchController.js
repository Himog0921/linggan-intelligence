import { reportProgress } from './messaging.js';
import { TASK_STATE } from './constants.js';

export class BaseBatchController {
  constructor() {
    this.state = TASK_STATE.IDLE;
    this.isRunning = false;
    this.isPaused = false;
    this._pauseResolve = null;
    this.onStateChange = null;
    this.collectionRunId = '';
    this.currentIndex = 0;
    this.noteList = [];
  }

  stop(reason = 'manual_stop') {
    this.stopReason = reason;
    this.isRunning = false;
    this.isPaused = false;
    this._setState(TASK_STATE.STOPPING, 'stopping');
    this._onStop();
    void this._persistStoppedState();
    if (this._pauseResolve) {
      this._pauseResolve();
      this._pauseResolve = null;
    }
  }

  async _finishStoppedBatch() {
    const patch = this._buildPartialRunPatch();
    const processed = patch.processedCount ?? (patch.itemsSucceeded + (patch.itemsPartiallyCollected ?? 0) + patch.itemsFailed);
    const remaining = Math.max(0, this.noteList.length - processed);
    await this._finalizeCollectionRun('stopped', {
      ...patch, stopReason: this.stopReason, itemsUnfinished: remaining,
    });
    await this._cleanupAfterLoop();
    this.state = TASK_STATE.IDLE;
    const reason = this.stopReason === 'risk_control' ? '平台要求验证或限制访问，已停止' : '已停止采集';
    const message = reason + (processed ? '，已处理 ' + processed + ' 篇' : '')
      + (remaining ? '，未完成 ' + remaining + ' 篇' : '');
    this._emitProgress({ status: this.state, phase: this.stopReason, current: processed, total: this.noteList.length, message });
    reportProgress(processed, this.noteList.length, message, {
      taskType: this.type, taskState: this.state, phase: this.stopReason,
    });
  }

  pause() {
    if (!this.isRunning) return;
    this.isPaused = true;
    this._setState(TASK_STATE.PAUSED, 'pause');
    void this._persistPausedState();
  }

  resume() {
    if (!this.isRunning) return;
    this.isPaused = false;
    this._setState(TASK_STATE.RUNNING, 'resume');
    void this._persistRunningState();
    if (this._pauseResolve) {
      this._pauseResolve();
      this._pauseResolve = null;
    }
  }

  async _waitIfPaused() {
    if (!this.isPaused) return;
    await new Promise((resolve) => { this._pauseResolve = resolve; });
  }

  _setState(state, phase = 'running') {
    this.state = state;
    this._emitProgress({ status: state, phase, current: this.currentIndex, total: this.noteList.length, message: '' });
  }

  _emitProgress(payload) {
    this.onStateChange?.({ taskType: this.type, taskState: this.state, ...payload });
  }

  _onStop() {}
  async _persistPausedState() {}
  async _persistRunningState() {}
  async _persistStoppedState() {}
}
