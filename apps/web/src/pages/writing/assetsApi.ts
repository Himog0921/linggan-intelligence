import { requestJson } from '../../shared/api';
import { decode, list, obj, ShapeError, str, strList } from '../../shared/decode';
import { stepNames, type Step } from '../workbench/workbenchModel';
import type { Guide } from './methods/guides';

export type Asset =
  | { kind: 'note'; key: string; value: { text: string; date: string } }
  | { kind: 'extract'; key: string; value: Record<string, never> }
  | { kind: 'method' | 'guide'; key: string; value: Guide };
export type AssetKey = Pick<Asset, 'kind' | 'key'>;
const endpoint = '/api/insights/writing-assets';

export function decodeAssets(raw: unknown): Asset[] {
  return decode(raw, root => list<Asset>(root, 'items', (row): Asset => {
    const kind = str(row, 'kind');
    const key = str(row, 'key');
    const value = obj(row, 'value');
    switch (kind) {
      case 'note':
        return {kind, key, value: {text:str(value,'text'), date:str(value,'date')}};
      case 'extract':
        if (Object.keys(value).length) throw new ShapeError('extract');
        return {kind, key, value: {}};
      case 'method':
      case 'guide': {
        const steps = strList(value,'steps');
        if (!steps.length || !steps.every(step => Object.hasOwn(stepNames,step))) throw new ShapeError('steps');
        return {kind, key, value: {name:str(value,'name'),steps:steps as Step[]}};
      }
      default: throw new ShapeError('kind');
    }
  }));
}

export async function getWritingAssets(domain: string, signal?: AbortSignal) {
  return decodeAssets(await requestJson(endpoint + '?' + new URLSearchParams({domain_ref:domain}), { signal }));
}

export async function changeWritingAssets(domain: string, action: 'put' | 'remove' | 'import', items: (Asset | AssetKey)[]) {
  return decodeAssets(await requestJson(endpoint, {method:'POST',body:{domain_ref:domain,action,items}}));
}
