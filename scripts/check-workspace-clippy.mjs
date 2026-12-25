#!/usr/bin/env node
// WP-P2C / ARCH-05: Workspace-wide production-target Clippy incremental ratchet gate.
// Compares observed (package, file, lint, scope) counts against scripts/clippy-baseline.json.
// Any new diagnostic or per-(package,file,lint,scope) increase fails; reductions elsewhere never offset new regressions.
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

// Strips comments and string/char literals while preserving exact line breaks so brace depth
// and item declarations reflect actual Rust syntax on every 1-indexed line.
function stripRustNoisePreserveLines(src) {
  let out = '';
  let i = 0;
  const n = src.length;
  while (i < n) {
    const ch = src[i];
    const next = src[i + 1];

    if (ch === '/' && next === '/') {
      out += '  ';
      i += 2;
      while (i < n && src[i] !== '\n') { out += ' '; i++; }
      continue;
    }

    if (ch === '/' && next === '*') {
      out += '  ';
      i += 2;
      let depth = 1;
      while (i < n && depth > 0) {
        if (src[i] === '/' && src[i + 1] === '*') { depth++; out += '  '; i += 2; }
        else if (src[i] === '*' && src[i + 1] === '/') { depth--; out += '  '; i += 2; }
        else { out += src[i] === '\n' ? '\n' : ' '; i++; }
      }
      continue;
    }

    if (
      (ch === 'r' && (next === '"' || next === '#'))
      || ((ch === 'b' || ch === 'c') && next === 'r' && (src[i + 2] === '"' || src[i + 2] === '#'))
    ) {
      const start = i;
      if (ch === 'b' || ch === 'c') i++;
      i++; // 'r'
      let hashes = 0;
      while (i < n && src[i] === '#') { hashes++; i++; }
      if (src[i] === '"') {
        i++;
        const closeSeq = `"${'#'.repeat(hashes)}`;
        const end = src.indexOf(closeSeq, i);
        const stop = end === -1 ? n : end + closeSeq.length;
        for (let k = start; k < stop; k++) out += src[k] === '\n' ? '\n' : ' ';
        i = stop;
        continue;
      }
      out += src.slice(start, i);
      continue;
    }

    if (ch === '"' || ((ch === 'b' || ch === 'c') && next === '"')) {
      const start = i;
      if (ch !== '"') i++;
      i++;
      while (i < n) {
        if (src[i] === '\\' && i + 1 < n) { i += 2; continue; }
        if (src[i] === '"') { i++; break; }
        i++;
      }
      for (let k = start; k < i; k++) out += src[k] === '\n' ? '\n' : ' ';
      continue;
    }

    if (ch === "'" && (next === '\\' || (i + 2 < n && src[i + 2] === "'"))) {
      const start = i;
      i++;
      if (src[i] === '\\' && i + 1 < n) {
        i += 2;
        while (i < n && src[i] !== "'" && src[i] !== '\n') i++;
      } else {
        i++;
      }
      if (src[i] === "'") i++;
      for (let k = start; k < i; k++) out += src[k] === '\n' ? '\n' : ' ';
      continue;
    }

    out += ch;
    i++;
  }
  return out;
}

const FN_DECL_RE = /\bfn\s+([A-Za-z_][A-Za-z0-9_]*)\b/;
const ITEM_DECL_RE = /\b(struct|enum|trait|const|static|type)\s+([A-Za-z_][A-Za-z0-9_]*)\b/;

// Builds a per-line scope table using real brace boundaries so diagnostics inside a closed
// function's trailing siblings (e.g., module-level structs/items) are never misattributed to
// an earlier function.
export function computeLineScopes(src) {
  const clean = stripRustNoisePreserveLines(src);
  const lines = clean.split(/\r?\n/);
  const scopes = new Array(lines.length).fill('<module>');
  let depth = 0;
  // Active block-scoped items: { key, kind, openDepth }
  const stack = [];
  // Multi-line declaration awaiting '{' or ';'
  let pending = null;

  const currentScopeKey = () => {
    for (let s = stack.length - 1; s >= 0; s--) {
      if (stack[s].kind === 'fn') return stack[s].key;
    }
    for (let s = stack.length - 1; s >= 0; s--) {
      if (stack[s].kind !== 'fn') return stack[s].key;
    }
    return '<module>';
  };

  for (let idx = 0; idx < lines.length; idx++) {
    const line = lines[idx];
    const inFn = stack.some(entry => entry.kind === 'fn');

    // Only recognize item headers when not already inside a function body (except nested fns).
    let lineDecl = null;
    const fnMatch = line.match(FN_DECL_RE);
    if (fnMatch) {
      lineDecl = { kind: 'fn', key: fnMatch[1] };
    } else if (!inFn) {
      const itemMatch = line.match(ITEM_DECL_RE);
      if (itemMatch) {
        lineDecl = { kind: itemMatch[1], key: `${itemMatch[1]}:${itemMatch[2]}` };
      }
    }

    if (lineDecl) {
      pending = lineDecl;
    }

    // Determine scope for this line before closing braces at the end of the line drop it.
    if (pending) {
      scopes[idx] = pending.key;
    } else {
      scopes[idx] = currentScopeKey();
    }

    // Advance brace state across this line.
    for (let c = 0; c < line.length; c++) {
      const ch = line[c];
      if (ch === '{') {
        depth++;
        if (pending && (pending.kind === 'fn' || pending.kind === 'struct' || pending.kind === 'enum' || pending.kind === 'trait')) {
          stack.push({ kind: pending.kind, key: pending.key, openDepth: depth });
          pending = null;
        }
      } else if (ch === '}') {
        while (stack.length && stack[stack.length - 1].openDepth === depth) {
          stack.pop();
        }
        if (depth > 0) depth--;
      } else if (ch === ';' && pending && !stack.some(e => e.openDepth === depth && e.key === pending.key)) {
        pending = null;
      }
    }
  }

  return scopes;
}

export function findEnclosingFunction(root, relPath, lineStart, fileCache = new Map()) {
  if (!relPath || !Number.isInteger(lineStart) || lineStart < 1) return '<module>';
  let scopes = fileCache.get(relPath);
  if (scopes === undefined) {
    const full = resolve(root, relPath);
    scopes = existsSync(full) ? computeLineScopes(readFileSync(full, 'utf8')) : null;
    fileCache.set(relPath, scopes);
  }
  if (!scopes || lineStart > scopes.length) return '<module>';
  return scopes[lineStart - 1] ?? '<module>';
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
