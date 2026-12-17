import db from '../db/index.js';

// Durable browser-local staging for pause/resume. It is deliberately not a
// Linggan Evidence store and is never uploaded as an alternative result path.
function text(value = '') { return String(value || '').trim(); }
function now() { return Date.now(); }
function createId(kind = 'local_execution') {
  const random = globalThis.crypto?.randomUUID?.() || `${Math.random().toString(36).slice(2)}${now().toString(36)}`;
  return `${text(kind) || 'local_execution'}_${random}`;
}
function terminal(status = '') { return new Set(['done', 'stopped', 'failed']).has(text(status).toLowerCase()); }
function normalize(run = {}, preserveCreatedAt = false) {
  const createdAt = preserveCreatedAt && Number.isFinite(Number(run.createdAt)) ? Number(run.createdAt) : now();
  return {
    ...run,
    collectionRunId: text(run.collectionRunId || createId(run.taskType)),
    platform: text(run.platform), taskType: text(run.taskType), pageType: text(run.pageType), triggerSource: text(run.triggerSource),
    status: text(run.status || 'running') || 'running', resultUploadStatus: text(run.resultUploadStatus || 'local_staging') || 'local_staging',
    config: run.config && typeof run.config === 'object' && !Array.isArray(run.config) ? run.config : {},
    meta: run.meta && typeof run.meta === 'object' && !Array.isArray(run.meta) ? run.meta : {},
    createdAt, updatedAt: now(), startedAt: Number.isFinite(Number(run.startedAt)) ? Number(run.startedAt) : createdAt,
    finishedAt: Number.isFinite(Number(run.finishedAt)) ? Number(run.finishedAt) : undefined,
    lastHeartbeatAt: Number.isFinite(Number(run.lastHeartbeatAt)) ? Number(run.lastHeartbeatAt) : 0,
  };
}

export const localExecutionStore = {
  async createRun(input = {}) {
    const run = normalize({ ...input, collectorVersion: globalThis.chrome?.runtime?.getManifest?.()?.version, collectionRunId: input.collectionRunId || createId(input.taskType), status: input.status || 'running' });
    await db.collectionRuns.put(run);
    return run;
  },
  async latestManual(platform, taskType, page) {
    return db.collectionRuns.orderBy('startedAt').reverse()
      .filter(row => row.platform === platform && row.taskType === taskType && row.manualScope?.page === page)
      .first();
  },
  async getById(id = '') { return db.collectionRuns.get(text(id)); },
  async getLatestByExternalTaskId(externalTaskId = '') {
    const id = text(externalTaskId); if (!id) return null;
    // Existing profiles index startedAt, not externalTaskId. Check the newest
    // matching run even if terminal so an older pause cannot revive a closed task.
    return (await db.collectionRuns.orderBy('startedAt').reverse()
      .filter(run => run.externalTaskId === id).first()) || null;
  },
  async getLatestResumableByExternalTaskId(externalTaskId = '', { taskType = '' } = {}) {
    const run = await this.getLatestByExternalTaskId(externalTaskId);
    return run && (!taskType || text(run.taskType) === text(taskType)) && !terminal(run.status) ? run : null;
  },
  async updateById(id = '', patch = {}, heartbeat = false) {
    // The discovery heartbeat and the first target checkpoint can start together.
    // Read inside the write transaction so neither restores a stale whole row.
    return db.transaction('rw', db.collectionRuns, async () => {
      const current = await this.getById(id);
      if (!current || (heartbeat && terminal(current.status))) return current || null;
      const next = normalize({ ...current, ...patch, collectionRunId: text(id), createdAt: current.createdAt }, true);
      await db.collectionRuns.put(next);
      return next;
    });
  },
  async markDone(id, patch = {}) { return this.updateById(id, { ...patch, status: 'done', finishedAt: now() }); },
  async markStopped(id, patch = {}) { return this.updateById(id, { ...patch, status: 'stopped', finishedAt: now() }); },
  async markPaused(id, patch = {}) { return this.updateById(id, { ...patch, status: 'paused', finishedAt: undefined }); },
  async markFailed(id, error, patch = {}) { return this.updateById(id, { ...patch, status: 'failed', error: text(error?.message || error), finishedAt: now() }); },
  async markHeartbeat(id, timestamp = now(), patch = {}) {
    return this.updateById(id, { ...patch, lastHeartbeatAt: Number.isFinite(Number(timestamp)) ? Number(timestamp) : now() }, true);
  },
};

export function isTerminalLocalExecutionStatus(status = '') { return terminal(status); }
