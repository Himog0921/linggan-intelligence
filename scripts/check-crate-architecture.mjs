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
