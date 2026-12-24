import db from './index.js';

const DEFAULT_PROJECT_COLORS = ['#2f6f9f', '#2f855a', '#b7791f', '#9b2c2c', '#6b46c1', '#2c7a7b'];

function cleanTag(raw) {
  return String(raw || '').trim().replace(/^#+/, '').slice(0, 32);
}

function normalizeTags(tags = []) {
  const unique = new Set();
  for (const tag of Array.isArray(tags) ? tags : []) {
    const cleaned = cleanTag(tag);
    if (cleaned) unique.add(cleaned);
  }
  return [...unique];
}

function createProjectId() {
  if (globalThis.crypto?.randomUUID) return 'proj_' + globalThis.crypto.randomUUID().slice(0, 12);
  return 'proj_' + Date.now().toString(36) + '_' + Math.random().toString(36).slice(2, 8);
}

export const projectStore = {
  async listProjects() {
    return db.projects.orderBy('createdAt').reverse().toArray();
  },

  async createProject({ name, color = '' } = {}) {
    const trimmed = String(name || '').trim().slice(0, 40);
    if (!trimmed) throw new Error('项目名称不能为空。');
    const existing = await db.projects.toArray();
    const duplicate = existing.find((p) => p.name.toLowerCase() === trimmed.toLowerCase());
    if (duplicate) return duplicate;
    const project = {
      projectId: createProjectId(),
      name: trimmed,
      color: color || DEFAULT_PROJECT_COLORS[existing.length % DEFAULT_PROJECT_COLORS.length],
      createdAt: Date.now(),
    };
    await db.projects.put(project);
    return project;
  },

  async renameProject(projectId, name) {
    const id = String(projectId || '').trim();
    const trimmed = String(name || '').trim().slice(0, 40);
    if (!id || !trimmed) throw new Error('项目名称不能为空。');
    const current = await db.projects.get(id);
    if (!current) throw new Error('未找到对应项目。');
    const next = { ...current, name: trimmed };
    await db.projects.put(next);
    return next;
  },

  async deleteProject(projectId) {
    const id = String(projectId || '').trim();
    if (!id) return false;
    await db.transaction('rw', db.projects, db.noteMeta, async () => {
      await db.projects.delete(id);
      const linked = await db.noteMeta.where('projectId').equals(id).toArray();
      if (linked.length) {
        const now = Date.now();
        await db.noteMeta.bulkPut(linked.map((row) => ({ ...row, projectId: '', updatedAt: now })));
      }
    });
    return true;
  },

  async getNoteMeta(noteId) {
    const id = String(noteId || '').trim();
    if (!id) return null;
    return (await db.noteMeta.get(id)) || null;
  },

  async getAllNoteMeta() {
    const rows = await db.noteMeta.toArray();
    const map = {};
    for (const row of rows) {
      if (row?.noteId) map[row.noteId] = row;
    }
    return map;
  },

  async setNoteMeta(noteId, patch = {}) {
    const id = String(noteId || '').trim();
    if (!id) throw new Error('缺少作品编号。');
    const existing = (await db.noteMeta.get(id)) || { noteId: id, projectId: '', tags: [] };
    const next = {
      noteId: id,
      projectId: patch.projectId !== undefined ? String(patch.projectId || '').trim() : (existing.projectId || ''),
      tags: patch.tags !== undefined ? normalizeTags(patch.tags) : normalizeTags(existing.tags),
      memo: patch.memo !== undefined ? String(patch.memo || '').slice(0, 500) : (existing.memo || ''),
      updatedAt: Date.now(),
    };
    await db.noteMeta.put(next);
    return next;
  },

  async bulkAssignProject(noteIds = [], projectId = '') {
    const ids = [...new Set((noteIds || []).map((v) => String(v || '').trim()).filter(Boolean))];
    if (!ids.length) return 0;
    const pid = String(projectId || '').trim();
    const now = Date.now();
    await db.transaction('rw', db.noteMeta, async () => {
      const existing = await db.noteMeta.bulkGet(ids);
      const rows = ids.map((noteId, idx) => ({
        noteId,
        projectId: pid,
        tags: normalizeTags(existing[idx]?.tags),
        memo: existing[idx]?.memo || '',
        updatedAt: now,
      }));
      await db.noteMeta.bulkPut(rows);
    });
    return ids.length;
  },

  async bulkAddTag(noteIds = [], rawTag = '') {
    const tag = cleanTag(rawTag);
    const ids = [...new Set((noteIds || []).map((v) => String(v || '').trim()).filter(Boolean))];
    if (!tag || !ids.length) return 0;
    const now = Date.now();
    await db.transaction('rw', db.noteMeta, async () => {
      const existing = await db.noteMeta.bulkGet(ids);
      const rows = ids.map((noteId, idx) => ({
        noteId,
        projectId: existing[idx]?.projectId || '',
        tags: normalizeTags([...(existing[idx]?.tags || []), tag]),
        memo: existing[idx]?.memo || '',
        updatedAt: now,
      }));
      await db.noteMeta.bulkPut(rows);
    });
    return ids.length;
  },

  async removeTagFromNote(noteId, rawTag = '') {
    const id = String(noteId || '').trim();
    const tag = cleanTag(rawTag);
    if (!id || !tag) return null;
    const existing = await db.noteMeta.get(id);
    if (!existing) return null;
    const next = {
      ...existing,
      tags: normalizeTags(existing.tags).filter((t) => t !== tag),
      updatedAt: Date.now(),
    };
    await db.noteMeta.put(next);
    return next;
  },
};

export async function handleProjectsAction({ op, payload = {} } = {}) {
  switch (op) {
    case 'listProjects': return projectStore.listProjects();
    case 'createProject': return projectStore.createProject(payload);
    case 'renameProject': return projectStore.renameProject(payload.projectId, payload.name);
    case 'deleteProject': return projectStore.deleteProject(payload.projectId);
    case 'getAllNoteMeta': return projectStore.getAllNoteMeta();
    case 'getNoteMeta': return projectStore.getNoteMeta(payload.noteId);
    case 'setNoteMeta': return projectStore.setNoteMeta(payload.noteId, payload.patch || payload);
    case 'bulkAssignProject': return projectStore.bulkAssignProject(payload.noteIds, payload.projectId);
    case 'bulkAddTag': return projectStore.bulkAddTag(payload.noteIds, payload.tag);
    case 'removeTagFromNote': return projectStore.removeTagFromNote(payload.noteId, payload.tag);
    default:
      throw new Error('不支持的项目资料操作');
  }
}
