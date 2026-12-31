import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter } from 'react-router';
import { beforeEach, expect, it, vi } from 'vitest';
import { readTopic, readTopics, type TopicDetail } from '../insights/topicsApi';
import { emptyDocument, getHandoffs, getPlan, listPlans, setPlanVisibility } from './api';
import { HubDrafts } from './HubDrafts';

vi.mock('./api', async original => ({ ...await original<typeof import('./api')>(),
  getPlan: vi.fn(), listPlans: vi.fn(), getHandoffs: vi.fn(), setPlanVisibility: vi.fn(),
}));
vi.mock('../insights/topicsApi', async original => ({ ...await original<typeof import('../insights/topicsApi')>(),
  readTopics: vi.fn(), readTopic: vi.fn(),
}));

const scope = { memberRef: 'member', domain: 'domain' };
const drafts = Array.from({ length: 8 }, (_, i) => ({
  plan_ref: String(i), title: '稿件' + i, domain_ref: scope.domain, revision: 1,
  updated_at: '2026-06-0' + (8-i) + 'T03:20:00Z',
}));
const topics: TopicDetail[] = drafts.slice(0,5).map(({ plan_ref }) => ({
  ref: plan_ref, domain: scope.domain, status: 'formal', leadSource: 'reader', onHold: false,
  reader: '家长', bookmarked: false, scene: '出门前', decision: '选题' + plan_ref, scope: '检查书包',
  revision: 'r', paths: [], changes: [], themes: [], questions: [], feedback: null, angles: [], evidence: [],
}));
beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(getPlan).mockImplementation(async ref => ({
    ...drafts[Number(ref)]!, document: emptyDocument(), sources: [],
  }));
  vi.mocked(getHandoffs).mockResolvedValue([{ plan: '1', revision: 1, work: 'work' }]);
  vi.mocked(listPlans).mockResolvedValue({ items: drafts, next_cursor: null });
  vi.mocked(readTopics).mockResolvedValue({items: topics, next: null});
  vi.mocked(readTopic).mockImplementation(async ref => topics[Number(ref)]!);
});

function home() {
  render(<QueryClientProvider client={new QueryClient()}><MemoryRouter>
    <HubDrafts scope={scope} />
  </MemoryRouter></QueryClientProvider>);
}
const click = (name: string) => fireEvent.click(screen.getByRole('button',{ name }));
const titles = () => screen.getAllByRole('link').map(link => link.getAttribute('aria-label'));

it('多稿首页按服务端最近编辑顺序只预览三篇，并保留四个可点击选题', async () => {
  home();
  const first = await screen.findByRole('link',{ name: '稿件0' });
  expect(titles()).toEqual(['稿件0','稿件1','稿件2']);
  expect(screen.getByRole('heading',{ name: '我的创作 8' })).toBeVisible();
  expect(await screen.findAllByRole('button',{ name: /选题\d/ })).toHaveLength(4);
  expect(first.compareDocumentPosition(screen.getByRole('heading',{name:'从选题开始'})))
    .toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  expect(vi.mocked(getPlan).mock.calls.map(([ref]) => ref)).toEqual(['0','1','2']);
  click('更早的稿件');
  expect(titles()).toHaveLength(8);
  click('收起稿件');
  expect(titles()).toHaveLength(3);
  click('更早的稿件');
  click('写作中');
  expect(titles()).toEqual(['稿件0','稿件2','稿件3']);
  click('已交付');
  expect(titles()).toEqual(['稿件1']);
  expect(screen.queryByRole('button',{name:'更早的稿件'})).toBeNull();
});

it('已经预览完本页的三篇时仍能加载更早的稿件', async () => {
  vi.mocked(listPlans).mockResolvedValueOnce({ items: drafts.slice(0,3), next_cursor: 'next' })
    .mockResolvedValueOnce({ items: drafts.slice(3), next_cursor: null });
  home();
  await screen.findByRole('link',{ name:'稿件2' });
  click('更早的稿件');
  expect(await screen.findByRole('link',{name:'稿件7'})).toBeVisible();
  expect(vi.mocked(listPlans).mock.calls[1]?.[1]).toBe('next');
  expect(titles()).toHaveLength(8);
});

function enableChanges() {
  const hidden = new Set<string>();
  vi.mocked(listPlans).mockImplementation(async (_domain,_cursor,_signal,removed = false) => ({
    items:drafts.filter(draft => hidden.has(draft.plan_ref) === removed), next_cursor:null,
  }));
  vi.mocked(setPlanVisibility).mockImplementation(async (_domain,ref,removed) => {
    if (removed) hidden.add(ref);
    else hidden.delete(ref);
    return {ref,removed};
  });
}

it('移除草稿后由第四篇补位，支持即时撤销，不改交付回执', async () => {
  enableChanges();
  home();
  await screen.findByRole('link',{name:'稿件0'});
  click('移除稿件：稿件0');
  await screen.findByRole('button',{name:'撤销'});
  expect(setPlanVisibility).toHaveBeenCalledWith('domain','0',true);
  expect(titles()).toEqual(['稿件1','稿件2','稿件3']);
  click('撤销');
  await screen.findByText('已恢复到所有稿件');
  expect(setPlanVisibility).toHaveBeenCalledWith('domain','0',false);
  expect(titles()).toEqual(['稿件0','稿件1','稿件2']);
  expect(getHandoffs).toHaveBeenCalledTimes(1);
});

it('已交付稿件可在已移除列表中恢复，切换状态后仍归到已交付', async () => {
  enableChanges();
  home();
  await screen.findByRole('link',{name:'稿件1'});
  click('已交付');
  click('移除稿件：稿件1');
  await screen.findByText('还没有这类稿件。');
  click('已移除');
  await screen.findByRole('button',{name:'恢复稿件：稿件1'});
  expect(listPlans).toHaveBeenLastCalledWith('domain',null,expect.any(AbortSignal),true);
  expect(screen.queryByRole('button',{name:'另写一篇'})).toBeNull();
  click('恢复稿件：稿件1');
  await screen.findByText('没有已移除的稿件。');
  click('已交付');
  await screen.findByRole('link',{name:'稿件1'});
  expect(titles()).toEqual(['稿件1']);
});

it('移除失败保留稿件，可重试同一条请求', async () => {
  enableChanges();
  vi.mocked(setPlanVisibility).mockRejectedValueOnce(new Error('offline'));
  home();
  await screen.findByRole('link',{name:'稿件0'});
  click('移除稿件：稿件0');
  expect(await screen.findByRole('alert')).toHaveTextContent('请重试');
  expect(titles()).toContain('稿件0');
  click('重试');
  await waitFor(()=>expect(titles()).not.toContain('稿件0'));
  expect(vi.mocked(setPlanVisibility).mock.calls).toEqual([['domain','0',true],['domain','0',true]]);
});
