#!/usr/bin/env node
// WP-P2C / ARCH-05: Workspace-wide production-target Clippy incremental ratchet gate.
// Compares observed (package, file, lint, fn_name) counts against scripts/clippy-baseline.json.
// Any new diagnostic or per-(package,file,lint,fn) increase fails; reductions elsewhere never offset new regressions.
import { spawn } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { isAbsolute, relative, resolve, sep } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath, pathToFileURL } from 'node:url';

const defaultRoot = resolve(fileURLToPath(new URL('..', import.meta.url)));

export function parsePackageName(packageId) {
  if (typeof packageId !== 'string' || !packageId) return 'unknown';
  const afterHash = packageId.includes('#') ? packageId.split('#').pop() : packageId;
  return afterHash.split('@')[0].split(' ')[0];
}

// Resolve enclosing Rust fn name for a 1-indexed line so moving lines within a file does not
// cause false positives while keeping diagnostics scoped to the exact enclosing function.
export function findEnclosingFunction(root, relPath, lineStart, fileCache = new Map()) {
  if (!relPath || !Number.isInteger(lineStart) || lineStart < 1) return '<module>';
  let lines = fileCache.get(relPath);
  if (lines === undefined) {
    const full = resolve(root, relPath);
    lines = existsSync(full) ? readFileSync(full, 'utf8').split(/\r?\n/) : null;
    fileCache.set(relPath, lines);
  }
  if (!lines) return '<module>';
  const fnRe = /^\s*(?:pub(?:\([^)]*\))?\s+)?(?:default\s+)?(?:const\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern\s+"[^"]*"\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\b/;
  for (let idx = Math.min(lineStart, lines.length) - 1; idx >= 0; idx--) {
    const m = lines[idx].match(fnRe);
    if (m) return m[1];
  }
  return '<module>';
}

export function extractDiagnostics(message, root, fileCache = new Map()) {
  if (message?.reason !== 'compiler-message') return [];
  const diag = message.message;
  if (!diag || !['warning', 'error'].includes(diag.level)) return [];
  const pkg = parsePackageName(message.package_id);
  const lint = diag.code?.code ?? diag.level;
  const primary = (diag.spans ?? []).filter(span => span.is_primary);
  if (!primary.length) {
    return [{ pkg, path: '<unknown>', line: 0, fn: '<module>', lint }];
  }
  const span = primary[0];
  const relPath = (isAbsolute(span.file_name) ? relative(root, span.file_name) : span.file_name)
    .split(sep)
    .join('/');
  const line = span.line_start ?? 0;
  const fn = findEnclosingFunction(root, relPath, line, fileCache);
  return [{ pkg, path: relPath, line, fn, lint }];
}

export function diagnosticKey(item) {
  return `${item.pkg}|${item.path}|${item.lint}|${item.fn}`;
}

export function aggregateDiagnostics(items) {
  const counts = {};
  for (const item of items) {
    const key = diagnosticKey(item);
    counts[key] = (counts[key] ?? 0) + 1;
  }
  const sorted = {};
  for (const key of Object.keys(counts).sort()) {
    sorted[key] = counts[key];
  }
  return sorted;
}

export function compareAgainstBaseline(items, baselineEntries) {
  const observed = aggregateDiagnostics(items);
  const regressions = [];
  const resolved = [];

  for (const [key, actual] of Object.entries(observed)) {
    const expected = baselineEntries[key] ?? 0;
    if (actual > expected) {
      const [pkg, file, lint, fn] = key.split('|');
      regressions.push({ pkg, file, lint, fn, expected, actual, delta: actual - expected });
    }
  }
  for (const [key, expected] of Object.entries(baselineEntries)) {
    const actual = observed[key] ?? 0;
    if (actual < expected) {
      const [pkg, file, lint, fn] = key.split('|');
      resolved.push({ pkg, file, lint, fn, expected, actual, delta: expected - actual });
    }
  }

  const baselineTotal = Object.values(baselineEntries).reduce((acc, v) => acc + v, 0);
  const observedTotal = Object.values(observed).reduce((acc, v) => acc + v, 0);
  return { observed, regressions, resolved, baselineTotal, observedTotal };
}

export async function run(options = {}) {
  const root = options.root ?? defaultRoot;
  const baselinePath = options.baselinePath ?? resolve(root, 'scripts/clippy-baseline.json');
  const writeBaseline = options.writeBaseline ?? process.argv.includes('--write-baseline');
  const offline = options.offline ?? process.argv.includes('--offline');
  const cargoArgs = [
    'clippy',
    '--workspace',
    '--lib',
    '--bins',
    ...(offline ? ['--offline'] : []),
    '--locked',
    '--message-format=json',
    '--',
    '-W',
    'clippy::too_many_lines',
  ];

  const child = spawn('cargo', cargoArgs, {
    cwd: root,
    env: process.env,
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  const completed = new Promise((resolveExit, reject) => {
    child.once('error', reject);
    child.once('close', resolveExit);
  });

  const fileCache = new Map();
  const items = [];
  for await (const line of createInterface({ input: child.stdout })) {
    let parsed;
    try { parsed = JSON.parse(line); } catch { continue; }
    items.push(...extractDiagnostics(parsed, root, fileCache));
  }
  const exit = await completed;
  if (exit !== 0) {
    console.error(`Workspace Clippy failed with cargo exit ${exit}`);
    return 1;
  }

  if (writeBaseline) {
    const entries = aggregateDiagnostics(items);
    const byPackage = {};
    let tooManyLines = 0;
    for (const item of items) {
      byPackage[item.pkg] = (byPackage[item.pkg] ?? 0) + 1;
      if (item.lint === 'clippy::too_many_lines') tooManyLines++;
    }
    const payload = {
      schemaVersion: 1,
      total: items.length,
      tooManyLines,
      byPackage: Object.fromEntries(Object.keys(byPackage).sort().map(k => [k, byPackage[k]])),
      entries,
    };
    writeFileSync(baselinePath, `${JSON.stringify(payload, null, 2)}\n`);
    console.error(`Wrote Clippy baseline: total=${items.length}, too_many_lines=${tooManyLines}, keys=${Object.keys(entries).length}`);
    return 0;
  }

  if (!existsSync(baselinePath)) {
    console.error(`Missing Clippy baseline: ${baselinePath}`);
    return 1;
  }
  const baseline = JSON.parse(readFileSync(baselinePath, 'utf8'));
  const report = compareAgainstBaseline(items, baseline.entries ?? {});
  console.error(
    `Workspace Clippy: baseline=${report.baselineTotal}; observed=${report.observedTotal}; regressions=${report.regressions.length}; resolved=${report.resolved.length}`,
  );
  for (const reg of report.regressions) {
    console.error(
      `REGRESSION [${reg.pkg}] ${reg.file} (${reg.fn}) ${reg.lint}: observed ${reg.actual} > baseline ${reg.expected}`,
    );
  }
  return report.regressions.length === 0 ? 0 : 1;
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  process.exitCode = await run();
}
