import test from 'node:test';
import assert from 'node:assert/strict';
import { extractPlatformLinksFromText } from '../src/shared/shareLinks.js';
import { matchLinks } from '../src/linggan/manualBatch.js';

test('extractPlatformLinksFromText extracts XHS note IDs from messy mobile share copy', () => {
  const copy = `
    87 某博主发布了一篇小红书笔记，快来看吧！😆 https://www.xiaohongshu.com/explore/65a1b2c3d4e5f60708090a1b?xsec_token=abc，快复制！
    第二篇：https://xiaohongshu.com/discovery/item/65a1b2c3d4e5f60708090a1c。
    重复：https://www.xiaohongshu.com/explore/65a1b2c3d4e5f60708090a1b
  `;
  const result = extractPlatformLinksFromText(copy, 'xhs');
  assert.deepEqual(result.ids, ['65a1b2c3d4e5f60708090a1b', '65a1b2c3d4e5f60708090a1c']);
  assert.equal(result.shortLinks.length, 0);
  assert.equal(result.mismatched.length, 0);
  assert.deepEqual(matchLinks(copy, 'xhs'), ['65a1b2c3d4e5f60708090a1b', '65a1b2c3d4e5f60708090a1c']);
});

test('extractPlatformLinksFromText extracts Douyin video/note/modal IDs and flags short links honestly', () => {
  const copy = '看这个视频 https://www.douyin.com/video/7345678901234567890 和图文 https://www.douyin.com/note/7345678901234567891 以及弹窗 https://www.douyin.com/user/abc?modal_id=7345678901234567892';
  const result = extractPlatformLinksFromText(copy, 'douyin');
  assert.deepEqual(result.ids, ['7345678901234567890', '7345678901234567891', '7345678901234567892']);

  const shortOnly = '复制此链接打开抖音 https://v.douyin.com/iRNBho6M/';
  const shortRes = extractPlatformLinksFromText(shortOnly, 'douyin');
  assert.equal(shortRes.ids.length, 0);
  assert.equal(shortRes.shortLinks.length, 1);
  assert.throws(() => matchLinks(shortOnly, 'douyin'), /短链接/);
});

test('matchLinks rejects cross-platform links and plain text without URLs', () => {
  assert.throws(() => matchLinks('https://www.douyin.com/video/7345678901234567890', 'xhs'), /平台不匹配/);
  assert.throws(() => matchLinks('纯文本没有链接', 'xhs'), /完整作品链接/);
});
