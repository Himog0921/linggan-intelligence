import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router';
import { beforeEach, expect, it, vi } from 'vitest';
import { readTopic, readTopics, type TopicDetail } from '../insights/topicsApi';
import { emptyDocument, getHandoffs, getPlan, listPlans } from './api';
import { HubDrafts } from './HubDrafts';

vi.mock('./api', async original => ({ ...await original<typeof import('./api')>(),
  getPlan: vi.fn(), listPlans: vi.fn(), getHandoffs: vi.fn(),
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
