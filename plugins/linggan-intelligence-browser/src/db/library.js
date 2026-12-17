import { mediaAssetStore } from './mediaAssetStore.js';
import { noteStore } from './noteStore.js';
import { commentStore } from './commentStore.js';
import { authorStore } from './authorStore.js';
import { collectorMethods } from './collectorStore.js';

const stores = { media: mediaAssetStore, notes: noteStore, comments: commentStore, authors: authorStore };

export async function handleLibraryRequest({ store, method, args }) {
  if (!Object.hasOwn(stores, store) || !collectorMethods[store].includes(method)) {
    throw new Error('不支持的本机数据操作');
  }
  return stores[store][method](...args);
}

async function readLibrary(method) {
  const [notes, comments, authors] = await Promise.all([
    noteStore[method](), commentStore[method](), authorStore[method](),
  ]);
  return { notes, comments, authors };
}

export const libraryStats = () => readLibrary('count');
export const librarySnapshot = () => readLibrary('getAll');
