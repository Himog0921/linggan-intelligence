import { createHash } from 'node:crypto';
import { readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { describe, expect, it } from 'vitest';

// LIDS 约束：页面样式只能消费 --lgi-* Token，不写死颜色、字号、行高和间距。
// 边框与描边的线宽（1px/2px/3px）没有对应 Token，允许直接写。
// 测试在 apps/web 目录下运行（npm test / npm --prefix apps/web test）。
const sourceRoot = `${path.resolve(process.cwd(), 'src')}${path.sep}`;
const SIZED_PROPERTY =
  /^(margin|padding|gap|row-gap|column-gap|font|font-size|line-height|letter-spacing|inset|top|right|bottom|left|width|height|min-width|min-height|max-width|max-height|border-radius)(-[a-z-]+)?$/;
const LITERAL_LENGTH = /(?<![\w-])\d*\.?\d+(px|rem|em)\b/;
const COLOR_LITERAL = /#[0-9a-fA-F]{3,8}\b|\brgba?\(|\bhsla?\(/;
const L1_PRIMITIVE_REF = /var\(\s*(--(?:ink|paper|signal|canvas|slate|zinc|gray)-\d+)/g;
// main.tsx imports this canonical runtime source directly. A var() with an invented
// name is not compliant: its declaration can disappear and leave invisible UI.
const runtimeTokens = readFileSync(path.resolve(process.cwd(), 'src/styles/lids_tokens.css'), 'utf8');
const definedTokens = new Set([...runtimeTokens.matchAll(/(--lgi-[\w-]+)\s*:/g)].map(match => match[1]));

// Page stylesheets consume --lgi-* rather than declaring new ones (replaces docs/design/lids/tokens.md §1).
// Single documented compact-button tail override using an existing spacing token:
const ALLOWED_LGI_OVERRIDES = new Set(['Records.module.css:--lgi-control-tail']);

function forbiddenTokenDeclarations(file: string, css: string): string[] {
  const source = css.replace(/\/\*[\s\S]*?\*\//g, '');
  const base = path.basename(file);
  const bad: string[] = [];
  for (const match of source.matchAll(/(--lgi-[\w-]+)\s*:\s*([^;{}]+)(?=[;}])/g)) {
    const name = match[1] ?? '';
    const value = (match[2] ?? '').trim();
    if (!definedTokens.has(name)) {
      bad.push(`undeclared token ${name}: ${value}`);
    } else if (!ALLOWED_LGI_OVERRIDES.has(`${base}:${name}`) || !value.startsWith('var(--lgi-')) {
      bad.push(`redeclared token ${name}: ${value}`);
    }
  }
  return bad;
}

function l1PrimitiveReferences(css: string): string[] {
  const source = css.replace(/\/\*[\s\S]*?\*\//g, '');
  return [...new Set([...source.matchAll(L1_PRIMITIVE_REF)].map(match => match[1] ?? ''))].sort();
}

// Post-ablation failure-mode lint: shared CSS blocks using -webkit-line-clamp must also declare
// standard `line-clamp` and must not combine line-clamp with fixed `min-height`.
function sharedLineClampViolations(css: string): string[] {
  const source = css.replace(/\/\*[\s\S]*?\*\//g, '');
  const bad: string[] = [];
  for (const match of source.matchAll(/([^{}]+)\{([^{}]+)\}/g)) {
    const selector = (match[1] ?? '').trim();
    const body = match[2] ?? '';
    if (!/-webkit-line-clamp\s*:/.test(body) && !/(?<![a-z-])line-clamp\s*:/.test(body)) continue;
    if (!/(?<![a-z-])line-clamp\s*:/.test(body)) {
      bad.push(`${selector}: missing standard line-clamp alongside -webkit-line-clamp`);
    }
    if (/min-height\s*:/.test(body)) {
      bad.push(`${selector}: do not combine line-clamp with fixed min-height`);
    }
  }
  return bad;
}

function unknownTokenReferences(css: string): string[] {
  const source = css.replace(/\/\*[\s\S]*?\*\//g, '');
  return [...new Set([...source.matchAll(/var\(\s*(--lgi-[\w-]+)/g)]
    .map(match => match[1] ?? '').filter(token => !definedTokens.has(token)))].sort();
}

function moduleStylesheets(): string[] {
  return readdirSync(sourceRoot, { recursive: true, encoding: 'utf8' })
    .filter(file => file.endsWith('.module.css'))
    .map(file => path.join(sourceRoot, file));
}

function violationsIn(source: string): string[] {
  const css = source.replace(/\/\*[\s\S]*?\*\//g, '');
  const found: string[] = [];
  for (const declaration of css.matchAll(/([a-z-]+)\s*:\s*([^;{}]+)(?=[;}])/g)) {
    const property = declaration[1] ?? '';
    const value = declaration[2] ?? '';
    if (COLOR_LITERAL.test(value)) found.push(`${property}: ${value}`);
    if (SIZED_PROPERTY.test(property) && LITERAL_LENGTH.test(value)) found.push(`${property}: ${value}`);
  }
  return found;
}

const violations = (file: string) => violationsIn(readFileSync(file, 'utf8'));

describe('页面样式只用 LIDS Token', () => {
  const files = moduleStylesheets();

  it('至少检查到一个页面样式文件', () => {
    expect(files.length).toBeGreaterThan(0);
  });

  it.each(files)('%s', file => {
    if (path.basename(file) === 'CollectionSurface.module.css') {
      // Mog 2026-10-16: preserve the approved Collection UI exactly during migration.
      // Only the moved, frozen legacy sheet carries its existing geometry; new styles use tokens.
      expect(createHash('sha256').update(readFileSync(file)).digest('hex')).toBe('be9f3d360e6613d149fff2aedbb70dc301052470ef3724a39d5e3858a517f2c8');
      return;
    }
    if (path.basename(file) === 'Login.module.css') {
      // LOGIN-ANATOMY-001 approved local palette/geometry, preserved by H actual screenshot proof.
      expect(createHash('sha256').update(readFileSync(file)).digest('hex')).toBe('b6503ee8595bb62a766cd3033ad1ef8350d9e32924ddf1161d508d67722a7ebe');
      return;
    }
    if (path.basename(file) === 'ContextTexture.module.css') {
      // 2026-11-04: Mog approved the final dark Pattern Waves context bar. Its palette and geometry
      // reproduce the recorded React Bits studio export consumed by the GPU material
      // (see ContextTexture.README.md). Promoting the dark values into --lgi-* tokens needs its own
      // approved dark-material family first, so freeze the sheet until that decision is made.
      expect(createHash('sha256').update(readFileSync(file)).digest('hex')).toBe('738992b99c785b9cbe9eb88404d45021281caeb0333b270c771b2d2e167c9985');
      return;
    }
    expect(violations(file)).toEqual([]);
  });

  it.each(files)('所有 LIDS 引用均有运行时定义：%s', file => {
    expect(unknownTokenReferences(readFileSync(file, 'utf8'))).toEqual([]);
  });

  it.each(files)('页面样式不私自声明 --lgi-* 或直引 L1 原色：%s', file => {
    const source = readFileSync(file, 'utf8');
    expect(forbiddenTokenDeclarations(file, source)).toEqual([]);
    expect(l1PrimitiveReferences(source)).toEqual([]);
  });

  it('私自声明 --lgi-* 或直引 L1 原色必须失败', () => {
    expect(forbiddenTokenDeclarations('Demo.module.css', '.a { --lgi-custom: 1px; }')).toEqual([
      'undeclared token --lgi-custom: 1px',
    ]);
    expect(forbiddenTokenDeclarations('Demo.module.css', '.a { --lgi-ink: #000; }')).toEqual([
      'redeclared token --lgi-ink: #000',
    ]);
    expect(l1PrimitiveReferences('.a { color: var(--ink-950); }')).toEqual(['--ink-950']);
  });

  const sharedFiles = files.filter(file => file.includes(`${path.sep}shared${path.sep}`));
  it.each(sharedFiles)('共享组件多行截断必须含标准 line-clamp 且不设固定 min-height：%s', file => {
    expect(sharedLineClampViolations(readFileSync(file, 'utf8'))).toEqual([]);
  });

  it('多行截断缺少标准 line-clamp 或混用 min-height 必须失败', () => {
    expect(sharedLineClampViolations('.title { -webkit-line-clamp: 2; min-height: var(--lgi-space-8); }')).toEqual([
      '.title: missing standard line-clamp alongside -webkit-line-clamp',
      '.title: do not combine line-clamp with fixed min-height',
    ]);
    expect(sharedLineClampViolations('.title { -webkit-line-clamp: 2; line-clamp: 2; }')).toEqual([]);
  });

  it('未知 var() 反例必须失败，即使写有合法回退；注释与已定义引用不误报', () => {
    expect(unknownTokenReferences('.action { background: var(--lgi-unknown-reference-proof, var(--lgi-canvas)); }'))
      .toEqual(['--lgi-unknown-reference-proof']);
    expect(unknownTokenReferences('/* var(--lgi-unknown-reference-proof) */ .action { color: var(--lgi-ink); }'))
      .toEqual([]);
  });

  it('末项无分号与有分号的硬编码都必须失败', () => {
    expect(violationsIn('.a { height:248px }')).toEqual(['height: 248px ']);
    expect(violationsIn('.a { height:248px; }')).toEqual(['height: 248px']);
    expect(violationsIn('.a { height:calc(var(--lgi-space-1) * 62) }')).toEqual([]);
  });

  it('检查本身能识别违规写法', () => {
    const sample = path.join(sourceRoot, 'app', 'NotFoundPage.module.css');
    expect(violations(sample)).toEqual([]);
    expect(COLOR_LITERAL.test('#ef4f25')).toBe(true);
    expect(SIZED_PROPERTY.test('padding-left') && LITERAL_LENGTH.test('12px')).toBe(true);
    expect(LITERAL_LENGTH.test('var(--lgi-space-2)')).toBe(false);
  });
});
