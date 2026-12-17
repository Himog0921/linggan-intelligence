// A content script's IndexedDB belongs to its website. Only the extension origin
// can share records across tabs and keep them available when the site is closed.
export const collectorMethods = {
  notes: ['upsert', 'bulkUpsert', 'getById', 'updateById'],
  authors: ['upsert', 'bulkUpsert'],
  comments: ['observe', 'upsert', 'bulkUpsert', 'coverage', 'recordRepair'],
  media: ['bulkUpsert'],
};

export function collectorStore(store, implementation) {
  if (globalThis.location?.protocol !== 'https:' || !globalThis.chrome?.runtime?.id) return implementation;
  const result = { ...implementation };
  for (const method of collectorMethods[store]) {
    result[method] = async (...args) => {
      if (!chrome.runtime?.id) throw new Error('插件已更新，请刷新当前网页后重试。');
      const response = await chrome.runtime.sendMessage({ action: 'localLibrary', store, method, args });
      if (!response?.success) throw new Error(response?.message || '本机数据写入失败');
      return response.data;
    };
  }
  return result;
}
