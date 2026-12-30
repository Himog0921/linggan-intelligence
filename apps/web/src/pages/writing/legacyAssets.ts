import { changeWritingAssets, type Asset } from './assetsApi';
import { guideKey, guides } from './methods/guides';

function readCollection(raw: string): Asset[] {
  const { notes, refs } = JSON.parse(raw);
  if (!Array.isArray(notes) || !Array.isArray(refs)) throw new Error('无法读取旧积累');
  return [
    ...notes.map(({id, text, date}): Asset => {
      if (typeof id !== 'string' || typeof text !== 'string' || typeof date !== 'string') throw new Error('手记格式异常');
      return {kind:'note', key:id, value:{text,date}};
    }),
    ...refs.map((id): Asset => {
      if (typeof id !== 'string') throw new Error('摘录格式异常');
      return {kind:'extract',key:id,value:{}};
    }),
  ];
}

function readMethods(storageKey: string, raw: string, plan?: string): Asset[] {
  const rows = guides(storageKey);
  const parsed = JSON.parse(raw);
  if (!Array.isArray(parsed) || parsed.length !== rows.length) throw new Error('写法格式异常');
  return rows.map(value => plan ? { kind:'guide',key:plan,value } : { kind:'method',key:value.name,value });
}

async function upload(domain: string, rows: Asset[]) {
  // Legacy lists are newest first. Import older groups first to preserve that order.
  const groups: Asset[][] = [];
  const encoder = new TextEncoder();
  let group: Asset[] = [];
  let size = 0;
  for (const row of rows) {
    const bytes = encoder.encode(JSON.stringify(row)).length;
    if (group.length && (group.length >= 40 || size + bytes > 80000)) {
      groups.push(group);
      group = [];
      size = 0;
    }
    group.push(row);
    size += bytes;
  }
  if (group.length) groups.push(group);
  let latest: Asset[] | undefined;
  for (const items of groups.reverse()) latest = await changeWritingAssets(domain,'import',items);
  return latest;
}

export async function importLocalAssets(member: string, domain: string, current: Asset[]) {
  const collection = 'writing-collection:v1:' + JSON.stringify([member,domain]);
  const saved = guideKey(member,domain);
  const prefix = guideKey(member,domain,'');
  let items = current;
  let importFailed = false;
  let keys: string[];
  try {
    keys = Object.keys(localStorage).filter(k => k === collection || k.startsWith(prefix));
  } catch { return {items, importFailed}; }
  for (const key of keys) {
    try {
      const raw = localStorage.getItem(key);
      if (!raw) continue;
      const rows = key === collection ? readCollection(raw) :
        readMethods(key,raw,key === saved ? undefined : key.slice(prefix.length));
      items = await upload(domain,rows) ?? items;
      // An import never overwrites an existing account entry or revives a removed one.
      if (localStorage.getItem(key) === raw) localStorage.removeItem(key);
    } catch {
      importFailed = true;
    }
  }
  return {items,importFailed};
}
