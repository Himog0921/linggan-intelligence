import { beforeEach, expect, it } from 'vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createElement } from 'react';
import { renderHook } from '@testing-library/react';
import { rememberHandoff, useHandoffs } from './handoffHistory';
import { originQuery } from '../workbench/planOrigin';
import { guideKey, guides, saveGuides } from './methods/guides';
import { originalReference, recordUse, rememberOriginal, usageLinks } from './library/lastUse';
import { decodeReceipts, writingUrl } from './api';

const owner = 'me', domain = 'one';
const plan = '00000000-0000-4000-8000-000000000001';
const work = '00000000-0000-4000-8000-000000000002';
const row = { plan, work, revision: 3 };
beforeEach(() => localStorage.clear());

it('新稿交付记录版本，原有建稿不传来源', () => {
  expect(originQuery(row)).toBe('?writing_plan_ref=' + plan + '&writing_plan_revision=3');
  expect(originQuery()).toBe('');
  expect(decodeReceipts({items:[row]})).toEqual([row]);
  expect(() => decodeReceipts({items:[{...row,revision:0}]})).toThrow();
  expect(() => decodeReceipts({items:[{...row,work:'标题'}]})).toThrow();
});

it('同一交接稿多端读取去重，以服务端版本为准，独立保留旧服务的真实回执', () => {
  const client = new QueryClient({defaultOptions:{queries:{staleTime:Infinity}}});
  client.setQueryData(['writing',owner,'handoffs',domain],[row]);
  rememberHandoff(owner,domain,{...row,revision:1});
  rememberHandoff(owner,domain,{...row,work:'legacy'});
  rememberHandoff('other',domain,{...row,work:'private'});
  rememberHandoff(owner,'two',{...row,work:'other'});
  const {result} = renderHook(() => useHandoffs(owner,domain),{
    wrapper: ({children}) => createElement(QueryClientProvider,{client},children),
  });
  expect(result.current.receipts).toEqual([{...row,work:'legacy'},row]);
});

it('写法和上次使用只归当前成员与领域，结构提示与写案分别保存', () => {
  const key = guideKey(owner,domain);
  expect(saveGuides(key,[{name:'写法', steps:['scene','ending']}])).toBe(true);
  expect(guides(key)[0]?.steps).toEqual(['scene','ending']);
  expect(guides(guideKey(owner,domain,plan))).toEqual([]);
  expect(guides(guideKey('other',domain))).toEqual([]);
  const draft = {plan_ref:plan,domain_ref:domain,title:'第一稿',revision:1,updated_at:'today'};
  recordUse(owner,draft,['segment']);
  recordUse(owner,{...draft,title:'第二稿'},['segment']);
  expect(usageLinks(owner,domain).get('segment')).toEqual({href:writingUrl(domain,plan),label:'第二稿'});
  expect(usageLinks('other',domain).size).toBe(0);
  expect(usageLinks(owner,'other').size).toBe(0);
});

it('另写稿按成员、领域和写案保留原作定位，不依赖标题', () => {
  const draft = {plan_ref:plan,domain_ref:domain,title:'旧标题',revision:1,updated_at:'today'};
  rememberOriginal(owner,draft,'paper');
  expect(originalReference(owner,{...draft,title:'改过的标题'})).toBe('paper');
  expect(originalReference('other',draft)).toBeNull();
  expect(originalReference(owner,{...draft,plan_ref:work})).toBeNull();
  expect(originalReference(owner,{...draft,domain_ref:'other'})).toBeNull();
});
