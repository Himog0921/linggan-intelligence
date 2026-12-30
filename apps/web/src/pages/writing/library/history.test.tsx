import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';
import type { ReactNode } from 'react';
import { readMaterialPage } from '../../insights/materialsApi';
import { readDraft, readWorkspace, type Draft } from '../../workbench/memberWorkbenchApi';
import { readWork } from '../../workbench/workbenchApi';
import { EvidenceProvider, EvidenceCount } from '../evidence';
import { noteKey, readNotes } from '../evidence/notes';
import { getHandoffs, getPlan, listPlans, type Plan } from '../api';
import { rankEvidence } from '../evidence/model';
import { draftItems, publicationItems } from './history';
import { changeWritingAssets, getWritingAssets } from '../assetsApi';
import { fakeAccount } from './testAssets';
import { HistoryPicker, PersonalCollection, useLibrary, WritingLibrary } from './index';
import { readPublication, readPublications, type Publication } from './publications';

vi.mock('../assetsApi', async load => ({
  ...await load<typeof import('../assetsApi')>(), getWritingAssets: vi.fn(), changeWritingAssets: vi.fn(),
}));
vi.mock('../../insights/materialsApi', () => ({ readMaterialPage: vi.fn(), bookmarkMaterial: vi.fn() }));
vi.mock('../../workbench/memberWorkbenchApi', () => ({ readWorkspace: vi.fn(), readDraft: vi.fn() }));
vi.mock('../../workbench/workbenchApi', () => ({ readWork: vi.fn(), listWorks: vi.fn() }));
vi.mock('../api', async load => ({ ...await load<typeof import('../api')>(), listPlans: vi.fn(), getPlan: vi.fn(), getHandoffs: vi.fn(async () => []) }));
vi.mock('./publications', async load => ({
  ...await load<typeof import('./publications')>(), readPublication: vi.fn(), readPublications: vi.fn(),
}));

const plan: Plan = {
  domain_ref: 'domain', plan_ref: 'old', revision: 2, title: '读书笔记', updated_at: '', sources: [],
  document: { paragraphs: [{ id: 'line', text: '我的读书笔记。' }], materials: [], layout: {} },
};
const draft: Draft = {
  domainRef: 'domain', workId: 'draft', revisionId: 'post-release', publications: [], editable: true, ownership: 'mine',
  sourceWithdrawn: false, restricted: false,
  document: { title: '修改版', accountRef: null, tags: [], paragraphs: [{ id: 'p', text: '改稿里新增的句子。' }] },
};
const record = {
  ref: 'release', title: '最早发布版', body: '当天的读书感受。', businessDate: '2026-11-10', editVersion: 3, creation: null,
  account: { name: '作者' }, source: 'imported', deleted: false,
} as Publication;
const member = { domain: 'domain', memberRef: 'member', role: 'operator' };
const mount = (children: ReactNode) => render(<QueryClientProvider client={new QueryClient()}>{children}</QueryClientProvider>);
const card = (text: string) => within(screen.getByText(text).closest('article')!);
const before = () => new AbortController().signal;

beforeEach(() => {
  vi.resetAllMocks();
  localStorage.clear();
  fakeAccount();
  vi.mocked(readMaterialPage).mockResolvedValue({ items: [], next: null, coverage: null });
  vi.mocked(readWorkspace).mockResolvedValue({
    works: [{ workId: 'draft', title: '修改版', ownership: 'mine', sourceWithdrawn: false,
      savedAt: null, publishedRevisionId: 'released' }], accounts: [], ideas: [],
  });
  vi.mocked(readDraft).mockResolvedValue(draft);
  vi.mocked(listPlans).mockResolvedValue({ items: [plan], next_cursor: null });
  vi.mocked(getPlan).mockResolvedValue(plan);
  vi.mocked(readPublications).mockResolvedValue({ items: [record], totalPages: 1, page: 1 } as Awaited<ReturnType<typeof readPublications>>);
  vi.mocked(readPublication).mockResolvedValue(record);
});

it('不将当前稿冒充发布原文，接受没有关联稿件的历史导入记录，限制跨领域和已删除内容', async () => {
  const items = [...publicationItems(record, 'domain'), ...await draftItems('domain', 'draft', false, before())];
  expect(rankEvidence(items, '已发布', '读书感受').map(row => row.text)).toEqual(['当天的读书感受。', '最早发布版']);
  expect(rankEvidence(items, '旧稿', '').map(row => row.text)).toEqual(['改稿里新增的句子。']);
  expect(rankEvidence(items, '积累', '')).toHaveLength(0);
  expect(publicationItems({ ...record, deleted: true }, 'domain')).toEqual([]);
  expect(publicationItems({ ...record, semanticDomainRef: 'other' }, 'domain')).toEqual([]);
  expect(await draftItems('other', 'draft', false, before())).toEqual([]);
  vi.mocked(readDraft).mockResolvedValue({ ...draft, sourceWithdrawn: true });
  expect(await draftItems('domain', 'draft', false, before())).toEqual([]);
  vi.mocked(readDraft).mockResolvedValue({ ...draft, restricted: true, document: {
    ...draft.document, paragraphs: [...draft.document.paragraphs, { id: 'x', text: '原话是[受限原话]' }, { id: 'y', text: '' }],
  } });
  expect((await draftItems('domain', 'draft', false, before())).map(item => item.text)).toEqual(['改稿里新增的句子。']);
  vi.mocked(readWork).mockResolvedValue({ workId: 'draft', domainRef: 'domain', revision: {},
    sourceStatuses: [{ state: 'unavailable' }] } as Awaited<ReturnType<typeof readWork>>);
  expect(await draftItems('domain', 'draft', true, before())).toEqual([]);
});

it('手记保存至账号，在新会话跨篇可见，按领域隔离并支持移除', async () => {
  const page = mount(<PersonalCollection {...member} role="admin" />);
  fireEvent.click(screen.getByRole('button', { name: '记一条' }));
  fireEvent.change(screen.getByLabelText('新手记'), { target: { value: '  周一收书包  ' } });
  const save = screen.getByRole('button', { name: '保存手记' });
  await waitFor(() => expect(save).toBeEnabled());
  fireEvent.click(save);
  expect(await screen.findByText('周一收书包', { selector: 'article span' })).toBeVisible();
  expect(changeWritingAssets).toHaveBeenCalledWith('domain', 'put', [{
    kind: 'note', key: expect.stringMatching(/^note:/), value: { text: '周一收书包', date: expect.any(String) },
  }]);
  expect(readWorkspace).not.toHaveBeenCalled();
  expect(JSON.stringify(localStorage)).not.toContain('周一收书包');
  page.unmount();
  const other = mount(<PersonalCollection {...member} domain="other" />);
  await screen.findByText('暂无可用积累。');
  expect(screen.queryByText('周一收书包')).toBeNull();
  other.unmount();
  const picker = mount(<HistoryPicker {...member} workId="current" title="收拾书包" context="周一" onInsert={vi.fn()} />);
  expect(await screen.findByText('周一收书包', { selector: 'article span' })).toBeVisible();
  picker.unmount();
  mount(<PersonalCollection {...member} />);
  await screen.findByText('周一收书包', { selector: 'article span' });
  fireEvent.click(card('周一收书包').getByRole('button', { name: '移除' }));
  await waitFor(() => expect(screen.queryByText('周一收书包')).toBeNull());
  expect(changeWritingAssets).toHaveBeenLastCalledWith('domain', 'remove', [
    expect.objectContaining({ kind: 'note', key: expect.stringMatching(/^note:/) }),
  ]);
});

it('读取失败可重试，写入失败保留手记和输入，移除失败保留原卡片', async () => {
  vi.mocked(getWritingAssets).mockRejectedValueOnce(new Error('offline'));
  mount(<PersonalCollection {...member} />);
  const retry = await screen.findByRole('button', { name: '重新读取积累' });
  expect(screen.queryByText('暂无可用积累。')).toBeNull();
  fireEvent.click(retry);
  expect(await screen.findByText('暂无可用积累。')).toBeVisible();
  fireEvent.click(screen.getByRole('button', { name: '记一条' }));
  fireEvent.change(screen.getByLabelText('新手记'), { target: { value: '没存成功的句子' } });
  vi.mocked(changeWritingAssets).mockRejectedValueOnce(new Error('offline'));
  fireEvent.click(screen.getByRole('button', { name: '保存手记' }));
  expect(await screen.findByRole('alert')).toHaveTextContent('积累变更未确认');
  expect(screen.getByLabelText('新手记')).toHaveValue('没存成功的句子');
  fireEvent.click(screen.getByRole('button', { name: '保存手记' }));
  await screen.findByRole('article');
  vi.mocked(changeWritingAssets).mockRejectedValueOnce(new Error('offline'));
  fireEvent.click(screen.getByRole('button', { name: '移除' }));
  expect(await screen.findByRole('alert')).toHaveTextContent('积累变更未确认');
  expect(screen.getByText('没存成功的句子')).toBeVisible();
  fireEvent.click(screen.getByRole('button', { name: '移除' }));
  await waitFor(() => expect(screen.queryByText('没存成功的句子')).toBeNull());
});

it('旧稿编辑器仅能插入自写段落，其余收藏只存版本号和位置，源版本更新后摘录失效', async () => {
  const insert = vi.fn();
  const page = mount(<HistoryPicker {...member} workId="current" title="读书" context="读书感受" onInsert={insert} />);
  await screen.findByText('我的读书笔记。');
  fireEvent.click(card('我的读书笔记。').getByRole('button', { name: '插入' }));
  expect(insert).toHaveBeenCalledWith('我的读书笔记。');
  await screen.findByText('改稿里新增的句子。');
  expect(card('改稿里新增的句子。').queryByRole('button', { name: '插入' })).toBeNull();
  fireEvent.click(card('当天的读书感受。').getByRole('button', { name: '加入积累' }));
  await waitFor(() => expect(card('当天的读书感受。').getByRole('button', { name: '移除' })).toBeEnabled());
  expect(changeWritingAssets).toHaveBeenCalledWith('domain', 'put', [{
    kind: 'extract', key: 'published:release:3:1', value: {},
  }]);
  expect(JSON.stringify(localStorage)).not.toContain('当天的读书感受');
  page.unmount();
  const second = mount(<PersonalCollection {...member} />);
  expect(await screen.findByText('当天的读书感受。')).toBeVisible();
  second.unmount();
  vi.mocked(readPublication).mockResolvedValue({ ...record, editVersion: 4, body: '替换后的内容' });
  mount(<PersonalCollection {...member} />);
  expect(await screen.findByText(/摘录暂不可用/)).toBeVisible();
  expect(screen.queryByText('替换后的内容')).toBeNull();
  fireEvent.click(screen.getByRole('button', { name: '移除摘录' }));
  await waitFor(() => expect(screen.queryByText(/摘录暂不可用/)).toBeNull());
  expect(changeWritingAssets).toHaveBeenLastCalledWith('domain', 'remove', [
    { kind: 'extract', key: 'published:release:3:1' },
  ]);
});

it('改写时将指定原作置顶，按正文搜索，支持只挂证不插入和定位来源', async () => {
  const attach = vi.fn();
  const insert = vi.fn();
  function Editor() {
    const library = useLibrary({ ...plan, plan_ref: 'new' }, true, 'member', 'operator', { publication: record.ref });
    return <WritingLibrary library={library} initialMode="history" onClose={vi.fn()} onAttach={attach} onInsert={insert} />;
  }
  mount(<Editor />);
  await screen.findByText('当天的读书感受。');
  expect(screen.getAllByRole('article')[0]).toHaveTextContent('最早发布版');
  const input = screen.getByRole('searchbox');
  fireEvent.change(input, { target: { value: '作者 感受' } });
  expect(screen.getAllByRole('article')).toHaveLength(1);
  fireEvent.keyDown(input, { key: 'Enter', shiftKey: true });
  expect(insert).not.toHaveBeenCalled();
  expect(attach).toHaveBeenCalledWith(expect.objectContaining({ id: 'published:release:3:1', referenceOnly: true }));
  fireEvent.click(screen.getByText('出处 · 最早发布版'));
  expect(screen.getByRole('link')).toHaveAttribute('href', '/ops/publications?domain=domain&publication_ref=release');
});

it('正文检索按批读取较早稿件，跨越写案和台账分页，不会在打开时逐一拉取所有文档', async () => {
  const summaries = Array.from({ length: 9 }, (_, i) => ({ ...plan, plan_ref: 'p' + i }));
  vi.mocked(listPlans).mockImplementation(async (_, cursor) =>
    cursor ? { items: summaries.slice(6), next_cursor: null } : { items: summaries.slice(0, 6), next_cursor: 'cursor' });
  vi.mocked(getPlan).mockImplementation(async ref => ({
    ...plan, plan_ref: ref, document: { ...plan.document, paragraphs: [{ id: 'p', text: '段落' + ref }] },
  }));
  vi.mocked(readPublications).mockImplementation(async (_, page) => ({
    items: [page === 1 ? record : { ...record, ref: 'later', body: '更早发布页' }], page, totalPages: 2,
  }) as Awaited<ReturnType<typeof readPublications>>);
  mount(<HistoryPicker {...member} workId="current" title="读书" context="" onInsert={vi.fn()} />);
  await screen.findByText('段落p2');
  expect(getPlan).toHaveBeenCalledTimes(3);
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: '段落p8' } });
  fireEvent.click(screen.getByRole('button', { name: '检索全部历史正文' }));
  expect(await screen.findByText('段落p8')).toBeVisible();
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: '更早发布页' } });
  expect(await screen.findByText('更早发布页')).toBeVisible();
  expect(getPlan).toHaveBeenCalledTimes(9);
});

it('全文误作标题时搜「桌」只显示一个命中片段，展开、收藏、挂证均保留真实片段和原作出处', async () => {
  const target = '早上出门前，我试过把需要带的东西都摆在一起。'.repeat(4) + '最后发现，问题在于桌子总是堆得太满了。';
  const body = ['周一出门的细节', '周一要记得带好书本。'.repeat(32), target, '下周再试一次。'.repeat(40)].join('\n');
  const post = { ...record, title: body.replaceAll('\n', ' '), body };
  vi.mocked(readPublications).mockResolvedValue({ items: [post], page: 1, totalPages: 1 } as Awaited<ReturnType<typeof readPublications>>);
  vi.mocked(readPublication).mockResolvedValue(post);
  const attach = vi.fn();
  function Editor() {
    const library = useLibrary({ ...plan, plan_ref: 'new' }, true, 'member');
    return <WritingLibrary library={library} initialMode="history" onClose={vi.fn()} onAttach={attach} onInsert={vi.fn()} />;
  }
  const first = mount(<Editor />);
  fireEvent.click(screen.getByRole('button', { name: '已发布' }));
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: '桌' } });
  const hit = await screen.findByText(/桌子总是/);
  expect(hit.textContent!.length).toBeLessThanOrEqual(88);
  expect(screen.getAllByRole('article')).toHaveLength(1);
  expect(screen.queryByText(body)).toBeNull();
  expect(screen.queryByRole('combobox', { name: '选择旧稿' })).toBeNull();
  fireEvent.click(screen.getByRole('button', { name: '展开片段' }));
  expect(screen.getByText(target)).toBeVisible();
  fireEvent.click(screen.getByText('出处 · 周一出门的细节'));
  expect(screen.getByRole('link')).toHaveAttribute('href', '/ops/publications?domain=domain&publication_ref=release');
  fireEvent.click(screen.getByRole('button', { name: '挂到本段' }));
  expect(attach).toHaveBeenCalledWith(expect.objectContaining({ text: target, id: 'published:release:3:3' }));
  fireEvent.click(screen.getByRole('button', { name: '加入积累' }));
  await screen.findByRole('button', { name: '移除' });
  first.unmount();
  mount(<PersonalCollection {...member} />);
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: '桌' } });
  await screen.findByText(/桌子总是/);
  fireEvent.click(screen.getByRole('button', { name: '展开片段' }));
  expect(screen.getByText(target)).toBeVisible();
});

it('同一个长段误作标题和正文时按句切分，搜第一句只返回命中的正文，取材可还原', () => {
  const text = '桌上的书包。' + '每次都问一遍有没有带作业。'.repeat(72);
  const rows = publicationItems({ ...record, title: text, body: text }, 'domain');
  expect(rows.filter(row => row.text.includes('桌'))).toHaveLength(1);
  expect(rows.every(row => row.title.length <= 29 && row.text.length <= 160 && row.id.includes('3:1.'))).toBe(true);
  expect(rows.every(row => row.label === '已发布 · 正文')).toBe(true);
});

it('只浏览运营稿时，其他来源不出现额外分页或检索控件', async () => {
  vi.mocked(readPublications).mockResolvedValue({ items: [record], page: 1, totalPages: 8 } as Awaited<ReturnType<typeof readPublications>>);
  mount(<HistoryPicker {...member} workId="current" title="读书" context="" onInsert={vi.fn()} />);
  await screen.findByText('改稿里新增的句子。');
  fireEvent.click(screen.getByRole('button', { name: '运营稿' }));
  expect(screen.queryByText(/检索全部|继续读取已发布/)).toBeNull();
  expect(screen.getAllByRole('article')).toHaveLength(1);
  fireEvent.click(screen.getByRole('button', { name: '已发布' }));
  expect(screen.getByRole('button', { name: '检索全部已发布正文' })).toBeVisible();
});

it('旧积累导入失败保留账号手记，重试成功后可同时查看两份手记', async () => {
  const key = 'writing-collection:v1:' + JSON.stringify(['member', 'domain']);
  const date = '2026-12-27T08:00:00Z';
  localStorage.setItem(key, JSON.stringify({ notes: [{ id: 'note:previous', text: '旧手记', date }], refs: [] }));
  fakeAccount().set('domain', [{ kind: 'note', key: 'note:current', value: { text: '账号手记', date } }]);
  vi.mocked(changeWritingAssets).mockRejectedValueOnce(new Error('offline'));
  mount(<PersonalCollection {...member} />);
  const retry = await screen.findByRole('button', { name: '重试导入' });
  expect(screen.getByText(/旧积累导入未完成/)).toBeVisible();
  expect(screen.getByText('账号手记')).toBeVisible();
  expect(localStorage.getItem(key)).toContain('旧手记');
  fireEvent.click(retry);
  expect(await screen.findByText('旧手记')).toBeVisible();
  expect(screen.getByText('账号手记')).toBeVisible();
  expect(screen.queryByText(/旧积累导入未完成/)).toBeNull();
  expect(localStorage.getItem(key)).toBeNull();
});

it('速搜根据交付回执排除本篇的运营副本，保留无回执同名写案', async () => {
  vi.mocked(getHandoffs).mockResolvedValue([{ plan: 'current', revision: 1, work: 'draft' }]);
  function Editor() {
    const library = useLibrary({ ...plan, plan_ref: 'current' }, true, 'member');
    return <WritingLibrary library={library} initialMode="search" onClose={vi.fn()} onAttach={vi.fn()} onInsert={vi.fn()} />;
  }
  mount(<Editor />);
  await screen.findByText('我的读书笔记。');
  expect(screen.queryByText('改稿里新增的句子。')).toBeNull();
});

it('段旁出处仅在同一稿件同一段落可读时提供新版，用户确认后替换且可撤销', async () => {
  const key = noteKey('member', 'current');
  const old = { no: 1, paragraphId: 'line', sourceId: 'plan:old:1:line' };
  localStorage.setItem(key, JSON.stringify([old]));
  function Editor() {
    const current = { ...plan, plan_ref: 'current' };
    const library = useLibrary(current, true, 'member');
    return <EvidenceProvider draft={current} owner="member" library={library}><EvidenceCount /></EvidenceProvider>;
  }
  mount(<Editor />);
  fireEvent.click(screen.getByText('证据 1'));
  expect(await screen.findByText('我的读书笔记。')).toBeVisible();
  expect(readNotes(key)).toEqual([old]);
  fireEvent.click(screen.getByRole('button', { name: '换到新版' }));
  expect(readNotes(key)).toEqual([{ ...old, sourceId: 'plan:old:2:line' }]);
  fireEvent.click(screen.getByRole('button', { name: '撤销证据修改' }));
  expect(readNotes(key)).toEqual([old]);
});
