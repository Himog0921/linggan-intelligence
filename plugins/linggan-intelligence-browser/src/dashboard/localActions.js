import { createDashboardBridge } from '../content/dashboardBridge.js';
import { createNoteMediaDownloadService } from '../content/noteMediaDownload.js';
import { noteStore } from '../db/noteStore.js';
import { commentStore } from '../db/commentStore.js';
import { authorStore } from '../db/authorStore.js';
import { createLingganContentRuntime } from '../linggan/contentRuntimeAdapter.js';
import { PUBLIC_BROWSER_ORIGIN } from '../linggan/browserConfig.js';
import { fetchMediaCandidate } from '../linggan/mediaTransferRuntime.js';
import { MSG } from '../shared/constants.js';
import { downloadBlob, basenameFromPath } from '../content/mediaDownloadUtils.js';

const downloads = createNoteMediaDownloadService({
  MSG, noteStore,
  async sendToBackground(action, { candidates, filename }) {
    const { bytes, candidateIndex, candidate } = await fetchMediaCandidate(candidates, fetch);
    if (action === MSG.FETCH_BINARY_AS_DATA_URL) {
      const dataUrl = await new Promise((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(reader.result);
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(bytes);
      });
      return { success: true, dataUrl, candidateIndex, candidate };
    }
    downloadBlob(bytes, basenameFromPath(filename));
    return { success: true, quality: candidateIndex === 0 ? 'HD' : 'SD', sourceUrl: candidate };
  },
});

const dashboard = createDashboardBridge({
  noteStore, commentStore, authorStore,
  async downloadNoteMediaFromRecord({ noteId }, options) {
    const note = await noteStore.getById(noteId);
    if (!note) throw new Error('记录已移除，请刷新面板。');
    const summary = await downloads.downloadNoteMediaFromRecord(note, {
      ...options, retryOnRefresh: false, packageAsZip: options.mediaTypes?.includes('images'),
    });
    if (!summary.total) throw new Error('没有可下载的媒体，请重新采集作品。');
    return { summary };
  },
  async syncAuthorsToObservationTargets(authors) {
    if (PUBLIC_BROWSER_ORIGIN) throw new Error('正式工位只交付已派发任务。');
    const producer = createLingganContentRuntime({ platform: 'xhs' });
    const settled = await Promise.allSettled(authors.map(async author => {
      if (author.platform !== 'xhs') throw new Error('观察目标仅支持小红书博主。');
      return producer.submitAuthor(author);
    }));
    const rejected = settled.filter(result => result.status === 'rejected');
    return { queued: settled.length - rejected.length, rejected };
  },
});

export const runLocalAction = dashboard.runAction;
