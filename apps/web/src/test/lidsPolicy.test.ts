import { readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { describe, expect, it } from 'vitest';

// Executable LIDS language & asset policy checks replacing prose in
// docs/design/lids/language-policy.md (LANG-05) and docs/design/lids/typography.md.
const webRoot = path.resolve(process.cwd());
const srcRoot = path.join(webRoot, 'src');

const EXTERNAL_FONT_CDN = /fonts\.googleapis\.com|fonts\.gstatic\.com|cdn\.jsdelivr\.net/i;

// Banned 4th-category descriptive English labels enumerated in LANG-05.
const BANNED_DESCRIPTIVE_ENGLISH_LABELS = [
  'MONITOR TARGET',
  'LOCAL MATERIAL PROJECTION',
  'NO LEGACY FALLBACK',
  'SINCE LAST PATROL',
  'ACCEPTED DISCOVERY',
  'LOCAL READ ONLY',
  'NO MATERIAL READ',
  'SYSTEM VIEWS',
  'MY VIEWS',
];

function walkFiles(dir: string, predicate: (rel: string) => boolean): string[] {
  return readdirSync(dir, { recursive: true, encoding: 'utf8' })
    .filter(predicate)
    .map(rel => path.join(dir, rel));
}

export function findExternalFontCdns(text: string): string[] {
  const match = text.match(EXTERNAL_FONT_CDN);
  return match ? [match[0]] : [];
}

export function findBannedEnglishLabels(text: string): string[] {
  const stripped = text
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/^\s*\/\/.*$/gm, '');
  return BANNED_DESCRIPTIVE_ENGLISH_LABELS.filter(label => stripped.includes(label));
}

describe('LIDS 运行时字体与中文界面策略', () => {
  const assetFiles = [
    path.join(webRoot, 'index.html'),
    ...walkFiles(srcRoot, rel => /\.(?:ts|tsx|css|html)$/.test(rel) && !rel.includes('.test.')),
  ];

  it('禁止任何外网字体 CDN 引用', () => {
    const violations: string[] = [];
    for (const file of assetFiles) {
      const hits = findExternalFontCdns(readFileSync(file, 'utf8'));
      if (hits.length) violations.push(`${path.relative(webRoot, file)}: ${hits.join(', ')}`);
    }
    expect(violations).toEqual([]);
  });

  it('禁止 LANG-05 明令禁止的第四类描述性英文标签', () => {
    const tsxFiles = walkFiles(srcRoot, rel => rel.endsWith('.tsx') && !rel.includes('.test.'));
    const violations: string[] = [];
    for (const file of tsxFiles) {
      const hits = findBannedEnglishLabels(readFileSync(file, 'utf8'));
      if (hits.length) violations.push(`${path.relative(webRoot, file)}: ${hits.join(', ')}`);
    }
    expect(violations).toEqual([]);
  });

  it('策略检查本身能拦截违规样本', () => {
    expect(findExternalFontCdns('<link href="https://fonts.googleapis.com/css2?family=Inter" />')).toHaveLength(1);
    expect(findBannedEnglishLabels('<span>LOCAL MATERIAL PROJECTION</span>')).toEqual(['LOCAL MATERIAL PROJECTION']);
    expect(findBannedEnglishLabels('<span>未知</span>')).toEqual([]);
  });
});
