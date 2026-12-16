import { detectPageType } from '../platforms/xhs/pageDetector.js';
import { createDouyinPlatformAdapter } from '../platforms/douyin/adapter.js';
import { detectDouyinPageType, detectDouyinSearchBatchContext, isStrictDouyinDetailPage } from '../platforms/douyin/pageDetector.js';
import { detectDouyinSecurityChallenge } from '../platforms/douyin/securityChallenge.js';

const douyin = createDouyinPlatformAdapter({
  detectDouyinPageType, detectDouyinSearchBatchContext, isStrictDouyinDetailPage, detectDouyinSecurityChallenge,
});

export async function getCollectionContext(platform) {
  if (platform === 'douyin') return douyin.checkCapability();
  const { type, url } = detectPageType();
  return { platform, url, mode: type === 'noteDetail' ? 'detail' : type };
}
