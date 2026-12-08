import { afterEach, describe, expect, it, vi } from 'vitest';
import { opportunityV2ErrorMessage, readV2Comments, readV2Detail, readV2Status, readV2Week, readV2Works } from './api';
import { detailFixture, domainRef, rules, weekPageFixture, whyFacts } from './fixtures';
import { whyFull, whyShort } from './why';

function respond(value: unknown, status = 200) {
  return vi.fn<(path: string) => Promise<Response>>(async () => new Response(JSON.stringify(value), { status, headers: { 'Content-Type': 'application/json' } }));
}

afterEach(() => vi.unstubAllGlobals());

describe('机会卡 v2 共用接口', () => {
  it('读取独立开关并拒绝错误类型', async () => {
    const fetch = respond({ enabled: false });
    vi.stubGlobal('fetch', fetch);
    await expect(readV2Status()).resolves.toBe(false);
    expect(fetch.mock.calls[0]?.[0]).toBe('/api/local/opportunity/v2/status');
    vi.stubGlobal('fetch', respond({ enabled: 'false' }));
    await expect(readV2Status()).rejects.toMatchObject({ failure: { kind: 'invalid_response' } });
  });

  it('读取周页并保留空值和零', async () => {
    const fixture = weekPageFixture();
    vi.stubGlobal('fetch', respond(fixture));
    await expect(readV2Week(domainRef, 'current')).resolves.toEqual(fixture);
    vi.stubGlobal('fetch', respond({ ...fixture, picks: [{ ...fixture.picks[0], total: undefined }] }));
    await expect(readV2Week(domainRef, 'current')).rejects.toMatchObject({ failure: { kind: 'invalid_response' } });
  });

  it('把周次传递到详情并映射问题不可用', async () => {
    const fixture = detailFixture();
    const fetch = respond(fixture);
    vi.stubGlobal('fetch', fetch);
    await expect(readV2Detail(domainRef, fixture.problemRef, '2026-11-30')).resolves.toEqual(fixture);
    expect(fetch.mock.calls[0]?.[0]).toContain('/problems/synthetic-problem?week=2026-11-30');
    vi.stubGlobal('fetch', respond({ operation: 'read', outcome: 'rejected', code: 'problem_not_found' }, 404));
    await expect(readV2Detail(domainRef, fixture.problemRef)).rejects.toSatisfy(error => opportunityV2ErrorMessage(error).includes('详情已不可查看'));
  });

  it('分页参数保持后端枚举和游标，解析重开与合并结果', async () => {
    const page = { limit: 10, hasMore: false, nextCursor: null, asOf: '2026-12-07T00:00:00Z', restarted: true };
    const fetch = respond({ items: [], total: 0, page, redirectedFrom: 'synthetic-old' });
    vi.stubGlobal('fetch', fetch);
    const comments = await readV2Comments(domainRef, 'current-id', { scope: 'recent', sort: 'newest', cursor: 'old+/', limit: 10 });
    const works = await readV2Works(domainRef, 'current-id', { limit: 10 });
    expect(fetch.mock.calls[0]?.[0]).toContain('comments?cursor=old%2B%2F&limit=10&scope=recent&sort=newest');
    expect(fetch.mock.calls[1]?.[0]).toContain('works?limit=10');
    expect(comments.redirectedFrom).toBe('synthetic-old');
    expect(works.page.restarted).toBe(true);
  });

  it('拒绝包含已撤回文本或点赞数的评论响应', async () => {
    vi.stubGlobal('fetch', respond({ items: [{ commentRef: { contentRef: 'work', commentExternalId: 'comment' }, text: null,
      likes: 0, tombstone: true, work: { workRef: 'work', title: null }, commentedOn: null, timeBasis: null }],
      total: 1, page: { limit: 10, hasMore: false, nextCursor: null, asOf: '2026-12-07T00:00:00Z', restarted: false } }));
    await expect(readV2Comments(domainRef, 'synthetic-problem')).rejects.toMatchObject({ failure: { kind: 'invalid_response' } });
  });
});

describe('为什么选它', () => {
  it('短版和完整版沿用后端分类、规则阈值和未知读数', () => {
    const facts = whyFacts();
    facts.gap.kind = 'external_hit_adaptable';
    facts.rank.position = null;
    const custom = { ...rules, externalHitLikes: 731, recentWindowDays: 17 };
    expect(whyShort(facts, custom)).toBe('外部已过 731 赞；排名 —');
    expect(whyFull(facts, custom)).toMatchObject({
      gap: '外部爆款可改编：外部 — 篇回答，最高 — 赞，已过 731 赞爆款线',
      demand: '近 17 天新增 0 人，累计 — 人',
      rankRule: '按近 17 天新增提及人数排序，相同时比累计提及人数',
    });
  });
});
