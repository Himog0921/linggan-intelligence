#!/usr/bin/env node
// Executable architecture lint replacing prose rules from docs/agents/safety-invariants.md,
// docs/architecture/module-architecture.md, and apps/worker/Cargo.toml comments.
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

function parseCargoSectionDeps(tomlText, sectionName) {
  const deps = new Set();
  let currentSection = '';
  for (const rawLine of tomlText.split(/\r?\n/)) {
    const line = rawLine.replace(/#.*$/, '').trim();
    if (!line) continue;
    const header = line.match(/^\[([^\]]+)\]$/);
    if (header) {
      currentSection = header[1].trim();
      continue;
    }
    if (currentSection === sectionName) {
      const key = line.match(/^([A-Za-z0-9_-]+)(?:\.[A-Za-z0-9_-]+)?\s*=/);
      if (key) deps.add(key[1]);
    } else if (currentSection.startsWith(`${sectionName}.`)) {
      const sub = currentSection.slice(sectionName.length + 1).split('.')[0];
      if (sub) deps.add(sub);
    }
  }
  return deps;
}

const FORBIDDEN_DEPS = [
  {
    manifest: 'crates/domain/Cargo.toml',
    section: 'dependencies',
    forbidden: [
      'sqlx', 'axum', 'tokio', 'tower', 'tower-http',
      'linggan-storage-postgres', 'linggan-evidence', 'linggan-observation', 'linggan-intelligence',
    ],
    reason: 'crates/domain must stay pure domain logic without DB, web, async runtime, or sibling business crates',
  },
  {
    manifest: 'crates/contracts/Cargo.toml',
    section: 'dependencies',
    forbidden: [
      'sqlx', 'axum', 'tower', 'tower-http',
      'linggan-storage-postgres', 'linggan-evidence', 'linggan-observation', 'linggan-intelligence',
    ],
    reason: 'crates/contracts owns wire contracts and must not depend on storage, web, or business crates',
  },
  {
    manifest: 'crates/storage-postgres/Cargo.toml',
    section: 'dependencies',
    forbidden: [
      'axum', 'tower', 'tower-http',
      'linggan-evidence', 'linggan-observation', 'linggan-intelligence', 'linggan-api', 'linggan-worker',
    ],
    reason: 'crates/storage-postgres must not depend on business or web crates',
  },
  {
    manifest: 'apps/worker/Cargo.toml',
    section: 'dependencies',
    forbidden: ['sqlx'],
    reason: 'apps/worker must not add sqlx to production [dependencies]; SQL invariants live in domain crates',
  },
];

const CATCH_ALL_DIRS = new Set(['common', 'utils', 'helpers']);
// Post-ablation failure-mode lint: quota budgets must never fabricate remaining capacity or completion ratios.
const FORBIDDEN_QUOTA_REMAINDER_IDS = /\b(?:quota_remaining|remaining_quota|quota_completion_pct|quota_completion_ratio)\b/;

// WP-P2B / ARCH-01 ratchet baseline (origin/main c18b3f4f): 29 production files, 217 explicit
// sqlx::query / sqlx::query_as / sqlx::query_scalar calls (84 + 46 + 87).
// New production files in apps/api/src must not add direct SQL; lower limits as modules migrate.
export const API_DIRECT_SQL_BASELINE = Object.freeze({
  'apps/api/src/local_web.rs': 4,
  'apps/api/src/local_web/browser_station.rs': 1,
  'apps/api/src/local_web/browser_station/media.rs': 4,
  'apps/api/src/local_web/collection_control_rule_view.rs': 5,
  'apps/api/src/local_web/collection_control_surface_view.rs': 4,
  'apps/api/src/local_web/collection_management_api.rs': 8,
  'apps/api/src/local_web/collection_run_api.rs': 6,
  'apps/api/src/local_web/collection_run_api/keyword_runs.rs': 2,
  'apps/api/src/local_web/collection_shell_api.rs': 1,
  'apps/api/src/local_web/creation_members.rs': 7,
  'apps/api/src/local_web/creators.rs': 10,
  'apps/api/src/local_web/material_projection.rs': 2,
  'apps/api/src/local_web/note_jobs.rs': 10,
  'apps/api/src/local_web/note_jobs/scope.rs': 4,
  'apps/api/src/local_web/note_jobs/targets.rs': 5,
  'apps/api/src/local_web/note_jobs/worker.rs': 4,
  'apps/api/src/local_web/ops_api.rs': 3,
  'apps/api/src/local_web/ops_auth.rs': 25,
  'apps/api/src/local_web/ops_auth/access.rs': 8,
  'apps/api/src/local_web/ops_auth/administration.rs': 14,
  'apps/api/src/local_web/ops_auth/cli.rs': 8,
  'apps/api/src/local_web/ops_auth/offboarding.rs': 13,
  'apps/api/src/local_web/ops_imported_account_device.rs': 3,
  'apps/api/src/local_web/ops_imported_account_status.rs': 3,
  'apps/api/src/local_web/ops_native_api.rs': 35,
  'apps/api/src/local_web/ops_publication_operator_edit.rs': 7,
  'apps/api/src/local_web/ops_sync_api.rs': 14,
  'apps/api/src/local_web/research_dossier.rs': 5,
  'apps/api/src/local_web/topic_map.rs': 2,
});

function stripCommentsAndOptionallyStrings(src, blankStrings) {
  let out = '';
  let i = 0;
  const n = src.length;
  while (i < n) {
    const ch = src[i];
    const next = src[i + 1];
    if (ch === '/' && next === '/') {
      while (i < n && src[i] !== '\n') { out += ' '; i++; }
      continue;
    }
    if (ch === '/' && next === '*') {
      let depth = 1;
      out += '  ';
      i += 2;
      while (i < n && depth > 0) {
        if (src[i] === '/' && src[i + 1] === '*') { depth++; out += '  '; i += 2; }
        else if (src[i] === '*' && src[i + 1] === '/') { depth--; out += '  '; i += 2; }
        else { out += src[i] === '\n' ? '\n' : ' '; i++; }
      }
      continue;
    }
    if ((ch === 'r' || (ch === 'b' && next === 'r')) && (ch === 'r' ? (next === '"' || next === '#') : (src[i + 2] === '"' || src[i + 2] === '#'))) {
      let j = ch === 'b' ? i + 2 : i + 1;
      let hashes = 0;
      while (j < n && src[j] === '#') { hashes++; j++; }
      if (src[j] === '"') {
        const start = i;
        i = j + 1;
        const end = '"' + '#'.repeat(hashes);
        while (i < n && !src.startsWith(end, i)) i++;
        if (i < n) i += end.length;
        out += blankStrings ? src.slice(start, i).replace(/[^\n]/g, ' ') : src.slice(start, i);
        continue;
      }
    }
    if (ch === '"' || (ch === 'b' && next === '"')) {
      const start = i;
      if (ch === 'b') i++;
      i++;
      while (i < n) {
        if (src[i] === '\\' && i + 1 < n) { i += 2; continue; }
        if (src[i] === '"') { i++; break; }
        i++;
      }
      out += blankStrings ? src.slice(start, i).replace(/[^\n]/g, ' ') : src.slice(start, i);
      continue;
    }
    if (ch === "'") {
      if (src[i + 1] === '\\') {
        const end = src.indexOf("'", i + 2);
        if (end !== -1 && end - i <= 8) {
          out += blankStrings ? ' '.repeat(end - i + 1) : src.slice(i, end + 1);
          i = end + 1;
          continue;
        }
      } else if (i + 2 < n && src[i + 2] === "'") {
        out += blankStrings ? '   ' : src.slice(i, i + 3);
        i += 3;
        continue;
      }
    }
    out += ch;
    i++;
  }
  return out;
}

// Removes brace-balanced or semicolon-terminated #[cfg(test)] items while preserving
// any production functions/items declared after a mid-file #[cfg(test)] mod block.
function stripCfgTestItems(src) {
  const clean = stripCommentsAndOptionallyStrings(src, true);
  let out = '';
  let i = 0;
  const n = clean.length;
  const cfgRe = /#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]/g;
  while (i < n) {
    cfgRe.lastIndex = i;
    const match = cfgRe.exec(clean);
    if (!match) { out += src.slice(i); break; }
    out += src.slice(i, match.index);
    let j = match.index + match[0].length;
    while (j < n) {
      while (j < n && /\s/.test(clean[j])) j++;
      if (clean[j] === '#' && clean[j + 1] === '[') {
        let depth = 1;
        j += 2;
        while (j < n && depth > 0) {
          if (clean[j] === '[') depth++;
          else if (clean[j] === ']') depth--;
          j++;
        }
        continue;
      }
      break;
    }
    let depth = 0;
    let sawBrace = false;
    while (j < n) {
      const ch = clean[j];
      if (ch === '{') { depth++; sawBrace = true; j++; continue; }
      if (ch === '}') {
        depth--;
        j++;
        if (sawBrace && depth === 0) break;
        continue;
      }
      if (ch === ';' && !sawBrace) { j++; break; }
      j++;
    }
    out += src.slice(match.index, j).replace(/[^\n]/g, ' ');
    i = j;
  }
  return out;
}

function resolveModFile(baseDir, modName) {
  const candidates = [
    path.join(baseDir, `${modName}.rs`),
    path.join(baseDir, modName, 'mod.rs'),
  ];
  return candidates.find(candidate => existsSync(candidate)) ?? null;
}

function fileModuleBaseDir(file) {
  const dir = path.dirname(file);
  const base = path.basename(file, '.rs');
  return (base === 'main' || base === 'lib' || base === 'mod') ? dir : path.join(dir, base);
}

// Extracts external module declarations and include! targets while tracking inline module
// nesting (e.g. `mod outer { pub mod child; }` -> `<baseDir>/outer/child.rs`) and `#[path]`.
function discoverChildTargets(file, prodWithStrings) {
  const targets = [];
  const fileDir = path.dirname(file);
  const rootModDir = fileModuleBaseDir(file);

  for (const match of prodWithStrings.matchAll(/\binclude!\s*\(\s*"([^"]+)"\s*\)/g)) {
    const target = path.resolve(fileDir, match[1]);
    if (existsSync(target)) targets.push(target);
  }

  // Token-scan braces and `#[path = "..."]` + `mod <name> ;|{` while skipping string literals.
  const n = prodWithStrings.length;
  let i = 0;
  let depth = 0;
  const inlineStack = []; // { dir, openDepth }
  let pendingPathAttr = null; // { value, depth }

  const currentModDir = () => (inlineStack.length ? inlineStack[inlineStack.length - 1].dir : rootModDir);

  while (i < n) {
    const ch = prodWithStrings[i];

    // Skip raw/regular string literals so braces or `mod` inside strings do not confuse scope.
    if (
      (ch === 'r' && (prodWithStrings[i + 1] === '"' || prodWithStrings[i + 1] === '#'))
      || ((ch === 'b' || ch === 'c') && prodWithStrings[i + 1] === 'r' && (prodWithStrings[i + 2] === '"' || prodWithStrings[i + 2] === '#'))
    ) {
      if (ch === 'b' || ch === 'c') i++;
      i++;
      let hashes = 0;
      while (i < n && prodWithStrings[i] === '#') { hashes++; i++; }
      if (prodWithStrings[i] === '"') {
        i++;
        const closeSeq = `"${'#'.repeat(hashes)}`;
        const end = prodWithStrings.indexOf(closeSeq, i);
        i = end === -1 ? n : end + closeSeq.length;
        continue;
      }
      continue;
    }
    if (ch === '"' || ((ch === 'b' || ch === 'c') && prodWithStrings[i + 1] === '"')) {
      if (ch !== '"') i++;
      i++;
      while (i < n) {
        if (prodWithStrings[i] === '\\' && i + 1 < n) { i += 2; continue; }
        if (prodWithStrings[i] === '"') { i++; break; }
        i++;
      }
      continue;
    }
    if (ch === "'" && (prodWithStrings[i + 1] === '\\' || (i + 2 < n && prodWithStrings[i + 2] === "'"))) {
      i++;
      if (prodWithStrings[i] === '\\' && i + 1 < n) {
        i += 2;
        while (i < n && prodWithStrings[i] !== "'" && prodWithStrings[i] !== '\n') i++;
      } else {
        i++;
      }
      if (prodWithStrings[i] === "'") i++;
      continue;
    }

    // Capture #[path = "..."] attribute before a mod declaration.
    if (ch === '#' && prodWithStrings[i + 1] === '[') {
      const slice = prodWithStrings.slice(i);
      const pathMatch = slice.match(/^#\s*\[\s*path\s*=\s*"([^"]+)"\s*\]/);
      if (pathMatch) {
        pendingPathAttr = { value: pathMatch[1], depth };
        i += pathMatch[0].length;
        continue;
      }
    }

    if (ch === '{') {
      depth++;
      i++;
      continue;
    }
    if (ch === '}') {
      while (inlineStack.length && inlineStack[inlineStack.length - 1].openDepth === depth) {
        inlineStack.pop();
      }
      if (depth > 0) depth--;
      i++;
      continue;
    }

    // Match keyword `mod <ident> (; | {)` at identifier boundary.
    if (
      prodWithStrings.startsWith('mod', i)
      && (i === 0 || !/[A-Za-z0-9_]/.test(prodWithStrings[i - 1]))
      && (i + 3 >= n || !/[A-Za-z0-9_]/.test(prodWithStrings[i + 3]))
    ) {
      const rest = prodWithStrings.slice(i);
      const modMatch = rest.match(/^mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*([;{])/);
      if (modMatch) {
        const modName = modMatch[1];
        const term = modMatch[2];
        const pathAttr = (pendingPathAttr && pendingPathAttr.depth === depth) ? pendingPathAttr.value : null;
        pendingPathAttr = null;
        i += modMatch[0].length;
        const pathBaseDir = inlineStack.length ? inlineStack[inlineStack.length - 1].dir : fileDir;
        if (term === ';') {
          const target = pathAttr
            ? path.resolve(pathBaseDir, pathAttr)
            : resolveModFile(currentModDir(), modName);
          if (target && existsSync(target)) targets.push(target);
        } else {
          depth++;
          const nextDir = pathAttr
            ? path.resolve(pathBaseDir, pathAttr)
            : path.join(currentModDir(), modName);
          inlineStack.push({ dir: nextDir, openDepth: depth });
        }
        continue;
      }
    }

    // Clear stale #[path] if a semicolon closes an unrelated item.
    if (ch === ';' && pendingPathAttr && pendingPathAttr.depth === depth) {
      pendingPathAttr = null;
    }

    i++;
  }

  return targets;
}

function collectApiProdModuleFiles(root) {
  const entries = ['apps/api/src/main.rs', 'apps/api/src/lib.rs']
    .map(rel => path.join(root, rel))
    .filter(full => existsSync(full));

  // Cargo auto-discovers binary targets under apps/api/src/bin/*.rs and apps/api/src/bin/*/main.rs.
  const binDir = path.join(root, 'apps/api/src/bin');
  if (existsSync(binDir)) {
    for (const entry of readdirSync(binDir, { withFileTypes: true })) {
      if (entry.isFile() && entry.name.endsWith('.rs')) {
        entries.push(path.join(binDir, entry.name));
      } else if (entry.isDirectory()) {
        const binMain = path.join(binDir, entry.name, 'main.rs');
        if (existsSync(binMain)) entries.push(binMain);
      }
    }
  }

  const visited = new Set();
  const queue = [...entries];
  while (queue.length) {
    const file = queue.pop();
    if (visited.has(file) || !existsSync(file)) continue;
    visited.add(file);
    const prodWithStrings = stripCommentsAndOptionallyStrings(stripCfgTestItems(readFileSync(file, 'utf8')), false);
    for (const target of discoverChildTargets(file, prodWithStrings)) {
      queue.push(target);
    }
  }
  return [...visited].sort();
}

function countExplicitSqlxCalls(prodClean) {
  let query = 0;
  let queryAs = 0;
  let queryScalar = 0;
  for (const match of prodClean.matchAll(/\bsqlx::(query_scalar|query_as|query)\b/g)) {
    let j = match.index + match[0].length;
    while (j < prodClean.length && /\s/.test(prodClean[j])) j++;
    if (prodClean.startsWith('::', j)) {
      j += 2;
      while (j < prodClean.length && /\s/.test(prodClean[j])) j++;
      if (prodClean[j] === '<') {
        let depth = 1;
        j++;
        while (j < prodClean.length && depth > 0) {
          if (prodClean[j] === '<') depth++;
          else if (prodClean[j] === '>') depth--;
          j++;
        }
        while (j < prodClean.length && /\s/.test(prodClean[j])) j++;
      }
    }
    if (prodClean[j] === '(') {
      if (match[1] === 'query') query++;
      else if (match[1] === 'query_as') queryAs++;
      else queryScalar++;
    }
  }
  return { query, queryAs, queryScalar, total: query + queryAs + queryScalar };
}

export function countApiDirectSql(root) {
  const counts = {};
  let query = 0;
  let queryAs = 0;
  let queryScalar = 0;
  for (const file of collectApiProdModuleFiles(root)) {
    const prodClean = stripCommentsAndOptionallyStrings(stripCfgTestItems(readFileSync(file, 'utf8')), true);
    const c = countExplicitSqlxCalls(prodClean);
    if (c.total > 0) {
      const rel = path.relative(root, file).split(path.sep).join('/');
      counts[rel] = c;
      query += c.query;
      queryAs += c.queryAs;
      queryScalar += c.queryScalar;
    }
  }
  return { files: counts, query, queryAs, queryScalar, total: query + queryAs + queryScalar };
}

export function checkApiDirectSqlRatchet(root, baseline = API_DIRECT_SQL_BASELINE) {
  const errors = [];
  const summary = countApiDirectSql(root);
  for (const [rel, stats] of Object.entries(summary.files)) {
    if (!(rel in baseline)) {
      errors.push(
        `${rel}: new apps/api production file contains ${stats.total} direct sqlx::query* call(s); place SQL invariants in a domain crate`,
      );
      continue;
    }
    const ceiling = baseline[rel];
    if (stats.total > ceiling) {
      errors.push(
        `${rel}: direct sqlx::query* calls increased (${stats.total} > baseline ${ceiling}); do not add direct SQL in apps/api`,
      );
    }
  }
  const baselineTotal = Object.values(baseline).reduce((acc, v) => acc + v, 0);
  if (summary.total > baselineTotal) {
    errors.push(`apps/api/src: total direct sqlx::query* calls (${summary.total}) exceed baseline (${baselineTotal})`);
  }
  return errors;
}

function walkRustSources(baseDir, root) {
  if (!existsSync(baseDir)) return [];
  const hits = [];
  for (const entry of readdirSync(baseDir, { withFileTypes: true })) {
    const full = path.join(baseDir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === 'target' || entry.name === 'tests') continue;
      hits.push(...walkRustSources(full, root));
    } else if (entry.isFile() && entry.name.endsWith('.rs')) {
      hits.push(full);
    }
  }
  return hits;
}

function findCatchAllDirs(baseDir, root) {
  if (!existsSync(baseDir)) return [];
  const hits = [];
  for (const entry of readdirSync(baseDir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    if (entry.name === 'node_modules' || entry.name === 'target' || entry.name === '.git') continue;
    const full = path.join(baseDir, entry.name);
    if (CATCH_ALL_DIRS.has(entry.name)) {
      hits.push(path.relative(root, full).split(path.sep).join('/'));
    }
    hits.push(...findCatchAllDirs(full, root));
  }
  return hits;
}

export function checkCrateArchitecture(root) {
  const errors = [];

  for (const rule of FORBIDDEN_DEPS) {
    const manifestPath = path.join(root, rule.manifest);
    if (!existsSync(manifestPath)) {
      errors.push(`${rule.manifest}: missing expected manifest`);
      continue;
    }
    const deps = parseCargoSectionDeps(readFileSync(manifestPath, 'utf8'), rule.section);
    for (const bad of rule.forbidden) {
      if (deps.has(bad)) {
        errors.push(`${rule.manifest}: forbidden [${rule.section}] dependency '${bad}' (${rule.reason})`);
      }
    }
  }

  const workspaceCargo = path.join(root, 'Cargo.toml');
  if (existsSync(workspaceCargo)) {
    const text = readFileSync(workspaceCargo, 'utf8');
    if (!/unsafe_code\s*=\s*"forbid"/.test(text)) {
      errors.push('Cargo.toml: workspace must enforce unsafe_code = "forbid"');
    }
    if (!/too_many_lines\s*=\s*"deny"/.test(text)) {
      errors.push('Cargo.toml: workspace must enforce clippy too_many_lines = "deny"');
    }
  }

  for (const top of ['crates', 'apps']) {
    for (const dir of findCatchAllDirs(path.join(root, top), root)) {
      errors.push(`${dir}: unowned catch-all directory (common/utils/helpers) is forbidden`);
    }
  }

  for (const rsFile of walkRustSources(path.join(root, 'crates/contracts/src'), root)) {
    const text = readFileSync(rsFile, 'utf8');
    const prodCode = text.split('#[cfg(test)]')[0] ?? text;
    const stripped = prodCode.replace(/^\s*\/\/.*$/gm, '');
    const match = stripped.match(FORBIDDEN_QUOTA_REMAINDER_IDS);
    if (match) {
      const rel = path.relative(root, rsFile).split(path.sep).join('/');
      errors.push(`${rel}: forbidden fabricated quota field '${match[0]}' (quota budgets must never invent remaining counts or completion ratios)`);
    }
  }

  if (existsSync(path.join(root, 'apps/api/src/main.rs')) || existsSync(path.join(root, 'apps/api/src/lib.rs'))) {
    errors.push(...checkApiDirectSqlRatchet(root));
  }

  return errors;
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  const errors = checkCrateArchitecture(root);
  if (errors.length) {
    for (const error of errors) console.error(`crate-architecture error: ${error}`);
    process.exitCode = 1;
  } else {
    console.log('Crate architecture check passed');
  }
}
