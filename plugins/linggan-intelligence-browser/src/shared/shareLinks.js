const URL_CANDIDATE_RE = /https?:\/\/[^\s"'<>()（）【】[\]「」『』,，。；;！!]+/gi;

function stripTrailingPunctuation(raw = '') {
  return String(raw || '').replace(/[.,!?;:，。！？；：）)】\]"'”’]+$/, '');
}

function parsePlatformUrl(rawUrl, platform) {
  let url;
  try {
    url = new URL(rawUrl);
  } catch {
    return { kind: 'invalid', raw: rawUrl };
  }
  const host = url.hostname.toLowerCase();
  if (platform === 'douyin') {
    if (host === 'v.douyin.com') {
      return { kind: 'short', url: url.toString(), host };
    }
    if (!['douyin.com', 'www.douyin.com'].includes(host) || url.protocol !== 'https:') {
      return { kind: 'mismatch', url: url.toString(), host };
    }
    const id = url.searchParams.get('modal_id') || url.pathname.match(/^\/(?:video|note)\/(\d+)\/?$/)?.[1] || '';
    if (!id || !/^\d+$/.test(id)) {
      return { kind: 'mismatch', url: url.toString(), host };
    }
    return { kind: 'full', id, url: url.toString() };
  }

  if (host === 'xhslink.com' || host.endsWith('.xhslink.com')) {
    return { kind: 'short', url: url.toString(), host };
  }
  if (!['xiaohongshu.com', 'www.xiaohongshu.com'].includes(host) || url.protocol !== 'https:') {
    return { kind: 'mismatch', url: url.toString(), host };
  }
  const id = url.pathname.match(/^\/(?:explore|search_result|discovery\/item|user\/profile\/[\da-f]{24})\/([\da-f]{24})\/?$/i)?.[1] || '';
  if (!id) {
    return { kind: 'mismatch', url: url.toString(), host };
  }
  return { kind: 'full', id, url: url.toString() };
}

/**
 * Extract platform work IDs from either clean line-separated URLs or messy
 * mobile share copy (e.g. "87 某博主发布了一篇小红书笔记... https://...").
 * Never fabricates short-link resolution: short links are reported separately.
 */
export function extractPlatformLinksFromText(rawText = '', platform = 'xhs') {
  const text = String(rawText || '').trim();
  if (!text) return { ids: [], urls: [], shortLinks: [], mismatched: [], hasUrls: false };

  const rawMatches = text.match(URL_CANDIDATE_RE) || [];
  const ids = [];
  const seenIds = new Set();
  const urls = [];
  const shortLinks = [];
  const mismatched = [];

  for (const match of rawMatches) {
    const cleaned = stripTrailingPunctuation(match);
    const parsed = parsePlatformUrl(cleaned, platform);
    if (parsed.kind === 'full') {
      if (!seenIds.has(parsed.id)) {
        seenIds.add(parsed.id);
        ids.push(parsed.id);
        urls.push(parsed.url);
      }
    } else if (parsed.kind === 'short') {
      shortLinks.push(parsed.url);
    } else if (parsed.kind === 'mismatch') {
      mismatched.push(parsed.url);
    }
  }

  return {
    ids,
    urls,
    shortLinks,
    mismatched,
    hasUrls: rawMatches.length > 0,
  };
}
