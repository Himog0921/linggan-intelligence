// A content script's IndexedDB belongs to its website. Only the extension origin
// can share records across tabs and keep them available when the site is closed.
export const collectorMethods = {
  notes: ['upsert', 'bulkUpsert', 'getById', 'updateById'],
  authors: ['upsert', 'bulkUpsert'],
  comments: ['upsert', 'bulkUpsert'],
};

export function collectorStore(store, implementation) {
  if (globalThis.location?.protocol !== 'https:' || !globalThis.chrome?.runtime?.id) return implementation;
  const result = { ...implementation };
  for (const method of collectorMethods[store]) {
    result[method] = async (...args) => {
      const response = await chrome.runtime.sendMessage({ action: 'localLibrary', store, method, args });
      if (!response?.success) throw new Error(response?.message || '本机数据写入失败');
      return response.data;
    };
  }
  return result;
}
