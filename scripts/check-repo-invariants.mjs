#!/usr/bin/env node
// Executable repository invariant checks replacing prose rules from AGENTS.md,
// docs/agents/domain.md, docs/agents/safety-invariants.md, and
// plugins/linggan-intelligence-browser/AGENTS.md.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, statSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const SECRET_PATTERNS = [
  { name: 'private key block', regex: /-----BEGIN (?:RSA |EC |OPENSSH |DSA )?PRIVATE KEY-----/ },
  { name: 'OpenAI/Anthropic-style secret key', regex: /\bsk-(?:proj-|ant-)?[A-Za-z0-9_-]{24,}\b/ },
  { name: 'GitHub PAT', regex: /\bgh[pousr]_[A-Za-z0-9]{30,}\b/ },
  { name: 'AWS access key', regex: /\bAKIA[0-9A-Z]{16}\b/ },
  {
    name: 'non-local PostgreSQL DSN with credentials',
    regex: /postgres(?:ql)?:\/\/[^:\s/]+:[^@\s/]+@(?!(?:127\.0\.0\.1|localhost|postgres|db|host\.docker\.internal|example\.com)(?::|\/|\s|$))[A-Za-z0-9.-]+/i,
  },
];

const FORBIDDEN_PLUGIN_PERMISSIONS = [
  'cookies',
  'downloads',
  'declarativeNetRequest',
  'declarativeNetRequestWithHostAccess',
  'notifications',
];

const RETIRED_PLUGIN_DIRS = [
  'plugins/linggan-intelligence-browser/src/background',
  'plugins/linggan-intelligence-browser/src/workbench',
  'plugins/linggan-intelligence-browser/src/sync',
];

export function checkSecretContent(relativePath, content) {
  const hits = [];
  for (const pattern of SECRET_PATTERNS) {
    if (pattern.regex.test(content)) {
      hits.push(`${relativePath}: potential secret detected (${pattern.name})`);
    }
  }
  return hits;
}

export function checkRepoInvariants(root, trackedFiles = null) {
  const errors = [];

  // 1. Single domain-context layout (replaces docs/agents/domain.md prose).
  if (existsSync(path.join(root, 'CONTEXT.md'))) {
    errors.push('CONTEXT.md: root CONTEXT.md is forbidden; use repo domain contracts instead');
  }
  if (existsSync(path.join(root, 'docs/adr'))) {
    errors.push('docs/adr: parallel docs/adr/ directory is forbidden; ADRs live in docs/decisions/');
  }

  // 2. Tracked file hygiene: no Prisma re-introduction, no .env/dumps/secrets in Git.
  const files = trackedFiles ?? execFileSync('git', ['ls-files', '-z'], { cwd: root, encoding: 'utf8' })
    .split('\0')
    .filter(Boolean);

  for (const rel of files) {
    if (rel.startsWith('references/')) continue;
    const base = path.basename(rel);
    if (rel.endsWith('.prisma') || /(?:^|\/)prisma\//.test(rel)) {
      errors.push(`${rel}: legacy Prisma schema/directory is forbidden outside references/`);
    }
    if (base === '.env' || (/^\.env\./.test(base) && base !== '.env.example')) {
      errors.push(`${rel}: environment secret file must never be tracked in Git`);
    }
    if (/\.(?:dump|sql\.gz|pgdump|bak)$/i.test(base)) {
      errors.push(`${rel}: database dump/backup file must never be tracked in Git`);
    }
    // Scan text files up to 512 KB for leaked credentials (skip test fixtures for this checker itself).
    if (rel === 'scripts/check-repo-invariants.test.mjs') continue;
    const full = path.join(root, rel);
    if (!existsSync(full)) continue;
    const stat = statSync(full);
    if (!stat.isFile() || stat.size > 512 * 1024) continue;
    if (/\.(?:png|jpe?g|webp|gif|ico|woff2?|ttf|zip|pdf|mp4|webm|svg)$/i.test(rel)) continue;
    const text = readFileSync(full, 'utf8');
    errors.push(...checkSecretContent(rel, text));
  }

  // 3. Browser plugin static isolation invariants (replaces plugins/linggan-intelligence-browser/AGENTS.md).
  const pluginRoot = path.join(root, 'plugins/linggan-intelligence-browser');
  if (existsSync(pluginRoot)) {
    for (const dir of RETIRED_PLUGIN_DIRS) {
      if (existsSync(path.join(root, dir))) {
        errors.push(`${dir}: retired workbench control-plane directory must not be restored`);
      }
    }
    const manifestPath = path.join(pluginRoot, 'manifest.json');
    if (existsSync(manifestPath)) {
      const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
      if (manifest.name !== 'Linggan Intelligence Browser') {
        errors.push('plugins/linggan-intelligence-browser/manifest.json: unexpected package name');
      }
      if ((manifest.host_permissions || []).some(h => /lingganboom\.fun/i.test(h))) {
        errors.push('plugins/linggan-intelligence-browser/manifest.json: old workbench host lingganboom.fun is forbidden');
      }
      for (const perm of FORBIDDEN_PLUGIN_PERMISSIONS) {
        if ((manifest.permissions || []).includes(perm)) {
          errors.push(`plugins/linggan-intelligence-browser/manifest.json: forbidden legacy permission '${perm}'`);
        }
      }
    }
    const webpackPath = path.join(pluginRoot, 'webpack.config.cjs');
    if (existsSync(webpackPath)) {
      const webpack = readFileSync(webpackPath, 'utf8');
      if (!webpack.includes("background: './src/linggan/background.js'")) {
        errors.push("plugins/linggan-intelligence-browser/webpack.config.cjs: active service-worker entry must remain './src/linggan/background.js'");
      }
    }
  }

  return errors;
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  const errors = checkRepoInvariants(root);
  if (errors.length) {
    for (const error of errors) console.error(`repo-invariant error: ${error}`);
    process.exitCode = 1;
  } else {
    console.log('Repository invariants check passed');
  }
}
