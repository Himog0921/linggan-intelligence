import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync, renameSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { runInNewContext } from 'node:vm';
import test from 'node:test';
import { changedPaths, selectSuites, suites } from './ci-select.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const selected = paths => suites.filter(suite => selectSuites(paths)[suite]);

test('ordinary documentation needs only preflight, including deletions', () => {
  assert.deepEqual(selected(['docs/README.md', 'docs/current-state.md', 'docs/plans/active/example.md', 'README.md']), []);
});

test('the L2 Skill package selects the AI proof that inspects it', () => {
  assert.deepEqual(selected(['docs/data-contracts/deep-content-research/skill/content-deep-research/SKILL.md']), ['ai']);
});

test('L2 calibration queries select the AI and browser proofs that execute them', () => {
  const chosen = selected(['scripts/sql/l2-calibration-usage.sql']);
  assert.ok(chosen.includes('ai') && chosen.includes('web'), chosen.join(','));
});

test('governance, delivery infrastructure and unknown paths select every proof', () => {
  for (const path of [
    'AGENTS.md', 'CLAUDE.md', 'codx.md', 'Cargo.toml', 'Cargo.lock', '.nvmrc',
    'rust-toolchain.toml', 'docs/governance/agent-collaboration.md', 'docs/agents/issue-tracker.md',
    '.github/workflows/delivery.yml', '.github/workflows/web-app.yml', '.github/workflows/web-real-chain.yml',
    'scripts/ci-preflight.sh', 'scripts/ci-select.test.mjs', 'scripts/check-project-governance.sh',
    'scripts/verify-ui-design-handbook.sh', 'scripts/verify-lids-alignment.py',
    'crates/new-domain/src/lib.rs', 'plugins/new-plugin/background.js', 'plugins/linggan-intelligence-browser/src/content/index.js', 'docs/new-runtime-input.json',
  ]) assert.deepEqual(selected([path]), suites, path);
  assert.deepEqual(selected([]), suites, 'empty or indeterminate scope must not silently skip everything');
});

test('existing domain proof coverage is retained and unions across files', () => {
  const cases = [
    ['apps/web/src/pages/collection/TasksPage.tsx', ['web']],
    ['apps/web/src/pages/topics/TopicsPage.tsx', ['web', 'web_real_chain', 'topic']],
    ['apps/web/src/styles/theme.css', ['web', 'topic']],
    ['apps/web/package-lock.json', ['ocr_recognition', 'web', 'web_real_chain', 'topic']],
    ['apps/web/test/e2e/topic-main.mjs', ['web', 'topic']],
    ['apps/api/src/local_web/topic_workspace.rs', ['ai', 'clippy', 'web', 'web_real_chain', 'topic']],
    ['apps/api/src/local_web/web_app_tests.rs', ['ai', 'clippy', 'web', 'web_real_chain', 'topic']],
    ['apps/api/src/local_web/ocr_recognition.rs', ['ai', 'clippy', 'ocr_recognition', 'web', 'web_real_chain']],
    ['apps/api/src/main.rs', ['clippy', 'web', 'web_real_chain']],
    ['apps/pi-adapter/src/index.ts', ['ai', 'ocr_recognition']],
    ['crates/intelligence/src/ai_foundation/executor/ocr_recognition.rs', ['ai', 'clippy', 'ocr_recognition']],
    ['crates/intelligence/src/content_workbench/source_usage.rs', ['ai', 'clippy', 'web', 'web_real_chain']],
    ['crates/intelligence/src/creation_assets/checks.rs', ['ai', 'clippy', 'web', 'web_real_chain']],
    ['crates/intelligence/tests/creation_assets_postgres.rs', ['ai', 'web', 'web_real_chain']],
    ['database/migrations/0181_creation_assets_s1a.sql', ['ai', 'web', 'web_real_chain']],
    ['database/migrations/0183_creation_experience_s1b.sql', ['ai', 'web', 'web_real_chain']],
    ['database/migrations/0184_creation_idea_boxes.sql', ['ai', 'web', 'web_real_chain']],
    ['apps/api/src/local_web/creation_assets_api.rs', ['ai', 'clippy', 'web', 'web_real_chain']],
    ['crates/intelligence/src/comment_study_run/submit.rs', ['ai', 'clippy', 'web', 'web_real_chain']],
    ['crates/storage-postgres/src/pool.rs', ['ai', 'clippy', 'web_real_chain']],
    ['crates/evidence/src/observation_record.rs', ['clippy', 'web_real_chain']],
    ['crates/evidence/src/ocr_adoption/selection.rs', ['clippy', 'material_reading']],
    ['crates/evidence/src/ocr_adoption_persistence.rs', ['clippy', 'material_reading', 'ocr_recognition']],
    ['crates/evidence/src/material_media_read.rs', ['clippy', 'material_reading', 'web', 'web_real_chain']],
    ['crates/evidence/src/research_dossier.rs', suites],
    ['database/migrations/0142_ocr_adoption.sql', ['ai', 'material_reading']],
    ['database/migrations/0168_dossier_ocr_cleanup.sql', suites],
    ['crates/evidence/src/ocr_source.rs', ['clippy', 'material_reading', 'ocr_recognition']],
    ['apps/worker/tests/ocr_cleanup_postgres.rs', ['ai', 'material_reading']],
    ['scripts/test-research-dossier-postgres.sh', ['ai', 'web', 'web_real_chain']],
    ['scripts/test-insights-postgres.sh', ['ai']],
    ['scripts/runtime/prepare-web.sh', ['ai', 'web', 'web_real_chain']],
    ['scripts/local-runtime.sh', ['ai', 'ocr_recognition']],
    ['docs/design/lids/tokens.md', ['web']],
    ['docs/design/changes/lids-component-change.json', ['web']],
  ];
  for (const [path, expected] of cases) assert.deepEqual(selected([path]), expected, path);
  assert.deepEqual(selected(['docs/README.md', 'apps/web/src/pages/topics/TopicsPage.tsx', 'crates/evidence/src/ocr_adoption.rs']), ['clippy', 'material_reading', 'web', 'web_real_chain', 'topic']);
});

test('insights changes retain the isolated PostgreSQL proof', () => {
  for (const path of [
    'crates/intelligence/src/insights/semantic.rs',
    'crates/intelligence/tests/material_time_postgres.rs',
    'database/migrations/0294_material_and_creation_sources.sql',
    'scripts/test-insights-postgres.sh',
    'scripts/check-insights-clippy.mjs',
    'scripts/check-insights-clippy.test.mjs',
  ]) assert.ok(selected([path]).includes('ai'), path);
  assert.match(
    readFileSync(join(root, '.github/workflows/ai-gen1-foundation.yml'), 'utf8'),
    /bash scripts\/test-insights-postgres\.sh/,
  );
  assert.match(
    readFileSync(join(root, '.github/workflows/ai-gen1-foundation.yml'), 'utf8'),
    /node scripts\/check-insights-clippy\.mjs[\s\S]*bash scripts\/test-insights-postgres\.sh/,
  );
});

test('every tracked workspace Rust src file, Cargo config, and Clippy script routes to the workspace Clippy gate', () => {
  const trackedRustSrc = execFileSync(
    'git',
    ['ls-files', '*/src/*.rs', '*/src/**/*.rs'],
    { cwd: root, encoding: 'utf8' },
  ).trim().split('\n').filter(Boolean);
  assert.ok(trackedRustSrc.length > 600, `expected >600 Rust src files, got ${trackedRustSrc.length}`);
  for (const file of trackedRustSrc) {
    assert.ok(selected([file]).includes('clippy'), `${file} must trigger workspace clippy gate`);
  }
  for (const file of [
    'apps/api/src/main.rs',
    'crates/evidence/src/material_admission.rs',
    'apps/cli/src/client.rs',
    'apps/api/Cargo.toml',
    'crates/evidence/Cargo.toml',
    'Cargo.toml',
    'Cargo.lock',
    'rust-toolchain.toml',
    'scripts/check-workspace-clippy.mjs',
    'scripts/check-workspace-clippy.test.mjs',
    'scripts/clippy-baseline.json',
  ]) {
    assert.ok(selected([file]).includes('clippy'), `${file} must trigger workspace clippy gate`);
  }
  const clippyWorkflow = readFileSync(join(root, '.github/workflows/workspace-clippy.yml'), 'utf8');
  assert.match(clippyWorkflow, /node --test scripts\/check-workspace-clippy\.test\.mjs/);
  assert.match(clippyWorkflow, /node scripts\/check-workspace-clippy\.mjs/);
});

test('page-local UI changes avoid OCR and PostgreSQL proofs; shared and API changes retain them', () => {
  const cases = [
    ['apps/web/src/pages/settings/TeamSettingsPage.module.css', ['web']],
    ['apps/web/src/pages/settings/TeamSettingsPage.tsx', ['web']],
    ['apps/web/src/pages/settings/AiSettingsExperience.tsx', ['ocr_recognition', 'web', 'web_real_chain']],
    ['apps/web/src/pages/settings/aiSettingsModel.ts', ['ocr_recognition', 'web', 'web_real_chain']],
    ['apps/web/src/pages/corpus/evidence/ReadingPanel.tsx', ['ocr_recognition', 'web', 'web_real_chain']],
    ['apps/web/test/e2e/team-member-scroll.mjs', ['web']],
    ['apps/web/src/pages/settings/teamSettingsApi.ts', ['web', 'web_real_chain']],
    ['apps/web/src/pages/settings/CreativeBudget.tsx', ['web', 'web_real_chain']],
    ['apps/web/src/pages/workbench/draftChecks.ts', ['web', 'web_real_chain']],
    ['apps/web/src/app/AppShell.module.css', ['web']],
    ['apps/web/src/app/App.tsx', ['ocr_recognition', 'web', 'web_real_chain']],
    ['apps/web/src/main.tsx', ['web', 'web_real_chain']],
    ['apps/web/src/corpus/corpusShellApi.ts', ['web', 'web_real_chain']],
    ['apps/web/src/shared/api.ts', ['ocr_recognition', 'web', 'web_real_chain']],
    ['apps/web/src/pages/corpus/evidence/DossierSections.tsx', ['web', 'web_real_chain']],
    ['apps/web/src/pages/corpus/evidence/DossierUnderstanding.tsx', ['web', 'web_real_chain']],
    ['apps/web/src/pages/insights/InsightsDetail.tsx', ['web', 'web_real_chain']],
    ['apps/web/test/e2e/workbench-real-chain.mjs', ['web', 'web_real_chain']],
    ['apps/web/test/e2e/settings-real-chain.mjs', ['web', 'web_real_chain']],
    ['apps/web/test/e2e/ocr-recognition-real-chain.mjs', ['ocr_recognition', 'web']],
    ['apps/web/src/pages/corpus/evidence/OcrRecognition.module.css', ['web']],
    ['apps/web/src/pages/corpus/evidence/OcrRecognition.tsx', ['ocr_recognition', 'web']],
  ];
  for (const [path, expected] of cases) assert.deepEqual(selected([path]), expected, path);
  assert.deepEqual(selected(['apps/web/src/pages/settings/TeamSettingsPage.tsx', 'apps/api/src/main.rs']), ['clippy', 'web', 'web_real_chain']);
});

test('content understanding source, persistence and fixtures retain AI and browser coverage', () => {
  for (const path of [
    'crates/intelligence/src/content_understanding.rs',
    'crates/intelligence/src/content_understanding/schema.rs',
    'crates/intelligence/src/ai_foundation/content_understanding.rs',
    'crates/intelligence/src/ai_foundation/content_understanding/source.rs',
    'crates/intelligence/src/ai_foundation/executor/service/content_understanding.rs',
    'crates/intelligence/src/ai_foundation/executor/service/content_understanding_deep.rs',
    'crates/intelligence/tests/content_understanding_executor_postgres.rs',
    'crates/intelligence/tests/support/content_understanding_endpoint.rs',
    'database/migrations/0196_content_understanding.sql',
    'database/migrations/0198_content_understanding_deep.sql',
    'database/migrations/0199_content_understanding_model_deep.sql',
    'database/migrations/0224_content_understanding_deep_v2.sql',
  ]) {
    const result = selected([path]);
    for (const suite of ['ai', 'web', 'web_real_chain']) assert.ok(result.includes(suite), `${path}: ${suite}`);
  }
});

test('page files with direct HTTP calls cannot silently enter the UI-only route', () => {
  const walk = directory => readdirSync(directory, { withFileTypes: true }).flatMap(entry => {
    const path = join(directory, entry.name);
    return entry.isDirectory() ? walk(path) : entry.isFile() ? [path] : [];
  });
  for (const file of walk(join(root, 'apps/web/src/pages'))) {
    if (!/\.tsx?$/.test(file) || /\.test\.tsx?$/.test(file)) continue;
    if (!/\b(?:fetch|requestJson)\s*\(/.test(readFileSync(file, 'utf8'))) continue;
    const path = file.slice(root.length).replaceAll('\\', '/');
    assert.ok(selected([path]).includes('web_real_chain'), `${path} makes direct HTTP calls`);
  }
});

test('every current browser script has an explicit proof or manual-only classification', () => {
  const realChain = [
    'insights-research-real-chain.mjs',
    'insights-topics-real-chain.mjs',
    'creators-real-chain.mjs', 'evidence-plugin-entry.mjs',
    'evidence-real-chain.mjs', 'login-react.mjs', 'offline-preview.mjs',
    'ops-publication-reads.mjs',
    'ops-real-chain.mjs', 'research-dossier-v2.mjs', 'settings-real-chain.mjs',
    'settings-trials-real-chain.mjs', 'topics-real-chain.mjs', 'workbench-real-chain.mjs',
    'login-lifecycle.mjs', 'shell-layout.mjs', 'topic-workspace-real-chain.mjs',
  ];
  const ocrAudit = ['ocr-recognition-real-chain.mjs'];
  const webVisual = ['insights-discovery.mjs', 'insights-research.mjs', 'insights-materials.mjs'];
  const manualOnly = [
    'insights-research-compat.mjs', // Requires a separately built P10 client and opt-in G1 fixture.
    'insights-live.mjs', // Requires an isolated database restore and opt-in local accounts.
    'ops-visual.mjs', 'ops-content-lens.mjs', 'ops-content-lens-adjudication.mjs', 'team-member-scroll.mjs',
    'topics-performance.mjs', 'topics-pixels.py', 'topics-visual.mjs',
  ];
  assert.deepEqual(readdirSync(join(root, 'apps/web/test/e2e')).sort(),
    [...realChain, ...ocrAudit, ...webVisual, ...manualOnly].sort(), 'new scripts need a deliberate CI route');
  for (const name of realChain) {
    assert.ok(selected([`apps/web/test/e2e/${name}`]).includes('web_real_chain'), name);
  }
  for (const name of webVisual) {
    assert.deepEqual(selected([`apps/web/test/e2e/${name}`]), ['web'], name);
  }
  for (const name of ocrAudit) {
    assert.ok(selected([`apps/web/test/e2e/${name}`]).includes('ocr_recognition'), name);
  }
});

test('the canonical dossier and reading schema exercise every current consumer', () => {
  for (const path of [
    'crates/evidence/src/research_dossier.rs',
    'crates/evidence/src/research_dossier/content/ocr.rs',
    'crates/evidence/src/material_reading.rs',
    'crates/evidence/src/material_reading/read.rs',
    'crates/evidence/src/dossier_input.rs',
    'crates/evidence/src/dossier_input/backfill.rs',
    'database/migrations/0146_research_dossier_v2.sql',
    'database/migrations/0147_comment_study_full_context.sql',
    'database/migrations/0148_dossier_consumer_contracts.sql',
  ]) assert.deepEqual(selected([path]), suites, path);
  assert.deepEqual(selected(['apps/worker/src/bin/research_dossier.rs']), ['ai', 'clippy', 'web', 'web_real_chain']);
  assert.deepEqual(selected(['crates/evidence/tests/dossier_input_postgres.rs']), ['web', 'web_real_chain']);
});

test('Git diff uses merge-base, includes deleted and renamed paths, and preserves unusual filenames', () => {
  const cwd = mkdtempSync(join(tmpdir(), 'linggan-ci-select-'));
  const git = (...args) => execFileSync('git', args, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
  try {
    git('init', '-q');
    git('config', 'user.email', 'ci-routing@example.invalid');
    git('config', 'user.name', 'CI routing fixture');
    writeFileSync(join(cwd, 'old name\nline.txt'), 'synthetic\n');
    writeFileSync(join(cwd, 'deleted.txt'), 'synthetic\n');
    git('add', '.');
    git('commit', '-qm', 'base');
    const base = git('rev-parse', 'HEAD');
    git('checkout', '-qb', 'delivery');
    renameSync(join(cwd, 'old name\nline.txt'), join(cwd, 'new name.txt'));
    rmSync(join(cwd, 'deleted.txt'));
    git('add', '-A');
    git('commit', '-qm', 'rename and delete');
    const head = git('rev-parse', 'HEAD');
    git('checkout', '-q', '--detach', base);
    writeFileSync(join(cwd, 'base-only.txt'), 'synthetic base advance\n');
    git('add', '.');
    git('commit', '-qm', 'base advances independently');
    const advancedBase = git('rev-parse', 'HEAD');
    git('checkout', '-q', '--detach', head);
    assert.deepEqual(changedPaths(advancedBase, cwd).sort(), ['deleted.txt', 'new name.txt', 'old name\nline.txt'].sort());
    assert.throws(() => changedPaths('missing-revision', cwd));
  } finally {
    rmSync(cwd, { recursive: true, force: true });
  }
});

const delivery = readFileSync(join(root, '.github/workflows/delivery.yml'), 'utf8');
const gate = delivery.split("node --input-type=module <<'JS'\n")[1]?.split('\n          JS')[0];
const jobs = { ai: 'ai', clippy: 'clippy', 'material-reading': 'material_reading', 'ocr-recognition': 'ocr_recognition', web: 'web', 'web-real-chain': 'web_real_chain', topic: 'topic', 'browser-plugin': 'browser_plugin' };
function gateResult(selectedSuites, mutate = () => {}) {
  const needs = { preflight: { result: 'success', outputs: {} } };
  for (const [job, suite] of Object.entries(jobs)) {
    const enabled = selectedSuites.includes(suite);
    needs.preflight.outputs[suite] = String(enabled);
    needs[job] = { result: enabled ? 'success' : 'skipped' };
  }
  mutate(needs);
  return spawnSync(process.execPath, ['--input-type=module', '-e', gate], {
    encoding: 'utf8', env: { ...process.env, DELIVERY_NEEDS: JSON.stringify(needs) },
  }).status;
}

test('the actual final gate rejects missing, failed, cancelled or skipped selected proofs', () => {
  assert.ok(gate, 'extract the gate script directly from the workflow');
  assert.equal(gateResult([]), 0, 'ordinary docs');
  assert.equal(gateResult(suites), 0, 'full verification');
  assert.equal(gateResult(['web', 'ocr_recognition']), 0, 'selected modules');
  for (const status of ['failure', 'cancelled', 'skipped']) {
    for (const job of Object.keys(jobs)) {
      assert.notEqual(gateResult(suites, needs => { needs[job].result = status; }), 0, `${job}: ${status}`);
    }
    assert.notEqual(gateResult(suites, needs => { needs.preflight.result = status; }), 0, `preflight ${status}`);
  }
  assert.notEqual(gateResult([], needs => { delete needs.preflight.outputs.web; }), 0);
  assert.notEqual(gateResult([], needs => { delete needs.preflight.outputs.web_real_chain; }), 0);
  assert.notEqual(gateResult([], needs => { needs.web.result = 'failure'; }), 0);
});

test('active workflows have a single PR entrypoint and all proofs depend on preflight', () => {
  const workflows = ['ai-gen1-foundation', 'workspace-clippy', 'material-reading', 'ocr-recognition', 'web-app', 'web-real-chain', 'topic-map-compact-ui', 'browser-plugin'];
  for (const workflow of workflows) {
    const source = readFileSync(join(root, `.github/workflows/${workflow}.yml`), 'utf8');
    assert.match(source, /on:\n  workflow_call:/);
    assert.doesNotMatch(source, /pull_request:\n|check-project-governance\.sh|verify-ui-design-handbook\.sh|git diff --check/);
    assert.ok(delivery.includes(`uses: ./.github/workflows/${workflow}.yml`));
  }
  for (const [job, output] of Object.entries(jobs)) {
    const needs = 'preflight';
    assert.ok(delivery.includes(`  ${job}:\n    needs: ${needs}\n    if: needs.preflight.outputs.${output} == 'true'`));
  }
  assert.match(delivery, /ready_for_review/);
  assert.doesNotMatch(delivery, /\.draft/);
  assert.match(delivery, /needs: \[preflight, ai, clippy, material-reading, ocr-recognition, web, web-real-chain, topic, browser-plugin\]/);
  assert.match(delivery, /if: always\(\)/);
});

test('metadata edits cannot cancel proof or overwrite its required gate; base retargets rerun it', () => {
  // Evaluate the actual workflow expressions, not a parallel implementation.
  const group = delivery.match(/^  group: \$\{\{ (.*) \}\}$/m)?.[1];
  const preflightIf = delivery.match(/  preflight:\n[^\n]+\n    if: (.*)/)?.[1];
  const gateBlock = delivery.split('\n  gate:\n')[1];
  const gateName = gateBlock.match(/    name: \$\{\{ (.*) \}\}/)?.[1];
  const gateIf = gateBlock.match(/    if: (.*)/)?.[1];
  for (const expression of [group, preflightIf, gateName, gateIf]) assert.ok(expression, 'workflow expression found');
  const evaluate = (expression, action, changes = {}) => runInNewContext(expression, {
    github: { event: { action, changes, pull_request: { number: 481 } }, run_id: 8123 },
    format: (template, value) => template.replace('{0}', String(value)),
    always: () => true,
  });
  for (const changes of [{ body: { from: 'old body' } }, { title: { from: 'old title' } }, {}]) {
    assert.equal(evaluate(group, 'edited', changes), 'delivery-metadata-8123');
    assert.equal(Boolean(evaluate(preflightIf, 'edited', changes)), false);
    assert.equal(Boolean(evaluate(gateIf, 'edited', changes)), false);
    assert.notEqual(evaluate(gateName, 'edited', changes), 'Delivery gate');
  }
  const events = [
    ['opened', {}], ['synchronize', {}], ['reopened', {}], ['ready_for_review', {}],
    ['edited', { base: { ref: { from: 'old-base' }, sha: { from: 'old-sha' } } }],
    ['edited', { base: { ref: { from: 'old-base' } }, body: { from: 'old body' } }],
  ];
  for (const [action, changes] of events) {
    assert.equal(evaluate(group, action, changes), 'delivery-481');
    assert.equal(Boolean(evaluate(preflightIf, action, changes)), true);
    assert.equal(Boolean(evaluate(gateIf, action, changes)), true);
    assert.equal(evaluate(gateName, action, changes), 'Delivery gate');
  }
});

test('preflight and every reusable proof check out the same PR event head', () => {
  const workflows = ['delivery', 'ai-gen1-foundation', 'workspace-clippy', 'material-reading', 'ocr-recognition', 'web-app', 'web-real-chain', 'topic-map-compact-ui', 'browser-plugin'];
  for (const workflow of workflows) {
    const source = readFileSync(join(root, `.github/workflows/${workflow}.yml`), 'utf8');
    const checkouts = source.match(/uses: actions\/checkout@/g) ?? [];
    const headRefs = source.match(/ref: \$\{\{ github\.event\.pull_request\.head\.sha \|\| github\.sha \}\}/g) ?? [];
    assert.ok(checkouts.length, `${workflow} has checkout`);
    assert.equal(checkouts.length, headRefs.length, `${workflow} checks out the event head SHA`);
  }
  assert.equal((delivery.match(/DELIVERY_BASE_SHA: \$\{\{ github\.event\.pull_request\.base\.sha \|\| github\.event\.before \}\}/g) ?? []).length, 2);
});

test('main push always runs the full suite without cancelling earlier main commits', () => {
  assert.ok(delivery.includes('push:\n    branches: [main]'));
  assert.ok(delivery.includes("github.event_name == 'push' && format('delivery-main-"));
  assert.ok(delivery.includes("cancel-in-progress: ${{ github.event_name == 'pull_request' }}"));
  assert.ok(delivery.includes('for suite in ai clippy material_reading ocr_recognition web web_real_chain topic browser_plugin'));
  for (const workflow of ['ai-gen1-foundation', 'web-real-chain']) {
    const source = readFileSync(join(root, `.github/workflows/${workflow}.yml`), 'utf8');
    assert.ok(source.includes('fail-fast: false'));
    assert.ok(source.includes('matrix:'));
  }
  assert.deepEqual(selected(['docs/README.md', 'docs/guide.md', 'README.md']), []);
});
test('Rust cache actions are commit-pinned and Cargo proof runners use the same cacheable target', () => {
  for (const wf of ['ai-gen1-foundation', 'workspace-clippy', 'ocr-recognition', 'material-reading', 'web-real-chain']) {
    const source = readFileSync(join(root, `.github/workflows/${wf}.yml`), 'utf8');
    assert.ok(source.includes('Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0'), wf);
    assert.ok(!source.includes('Swatinem/rust-cache@v2'));
  }
  const real = readFileSync(join(root, '.github/workflows/web-real-chain.yml'), 'utf8');
  assert.ok(real.includes('CARGO_TARGET_DIR: ${{ github.workspace }}/target'));
  assert.ok(real.includes('Repeated pinned pgvector image preparation is a no-op'));
  const web = readFileSync(join(root, '.github/workflows/web-app.yml'), 'utf8');
  assert.ok(web.includes('Second identical revision build:'));
});

test('isolated Rust proofs reject empty selections and preserve listing or execution failures', () => {
  const shell = String.raw`
    source "$1"
    cargo() {
      if [[ "$*" == *' --list' ]]; then
        case "$PROOF_FIXTURE" in
          empty) printf '0 tests, 0 benchmarks\n' ;;
          list_failure) return 43 ;;
          *) printf 'source_frozen: test\n\n1 test, 0 benchmarks\n' ;;
        esac
      else
        printf '%s\n' "$@"
        [[ "$PROOF_FIXTURE" != execution_failure ]] || return 37
      fi
    }
    cargo_proof -p synthetic --test canonical source_frozen --locked -- --ignored --exact --nocapture
  `;
  const invoke = mode => spawnSync('bash', ['-c', shell, 'proof-fixture', join(root, 'scripts/cargo-proof.sh')], {
    encoding: 'utf8', env: { ...process.env, PROOF_FIXTURE: mode },
  });
  const empty = invoke('empty');
  assert.equal(empty.status, 1); assert.equal(empty.stdout, '');
  assert.match(empty.stderr, /selected no tests/);
  assert.equal(invoke('list_failure').status, 43);
  assert.equal(invoke('execution_failure').status, 37);
  const successful = invoke('selected');
  assert.equal(successful.status, 0);
  assert.deepEqual(successful.stdout.trim().split('\n'), [
    'test', '-p', 'synthetic', '--test', 'canonical', 'source_frozen', '--locked', '--', '--ignored', '--exact', '--nocapture',
  ]);
});

test('Delivery executes current creator, saved-source and OCR proof targets without empty-test filters', () => {
  const runner = readFileSync(join(root, 'scripts/test-research-dossier-postgres.sh'), 'utf8');
  const readonly = runner.split('if [[ "${1:-}" == "--ai-readonly" ]]; then')[1]?.split('\n  fi')[0];
  assert.ok(readonly, 'inspect the actual Delivery mode');
  assert.match(readonly, /cargo_proof -p linggan-intelligence --test postgres --locked -- creator_discovery_input_postgres:: /);
  assert.match(readonly, /cargo_proof -p linggan-intelligence --lib topic_map_research::saved_source_postgres:: /);
  assert.match(readonly, /export CREATOR_PROOF_NODE=/);
  assert.match(runner, /source scripts\/cargo-proof\.sh/);
  assert.doesNotMatch(runner, /\bcargo test\b/, 'all filtered dossier proof calls guard against zero selected tests');
  const workflow = readFileSync(join(root, '.github/workflows/ai-gen1-foundation.yml'), 'utf8');
  assert.match(workflow, /test-research-dossier-postgres\.sh --ai-readonly/);
  const ocr = readFileSync(join(root, 'scripts/test-ocr-recognition-postgres.sh'), 'utf8');
  assert.match(ocr, /source .*scripts\/cargo-proof\.sh/);
  assert.match(ocr, /cargo_proof -p linggan-evidence --test postgres --locked -- material_reading_postgres:: --ignored/);
  const workflowReading=readFileSync(join(root,'.github/workflows/material-reading.yml'),'utf8');
  assert.match(workflowReading,/test-ocr-recognition-postgres\.sh --reading-only/);

});

test('Delivery exercises the current dossier browser, single dispatcher and retired write routes', () => {
  const runner = readFileSync(join(root, 'scripts/test-research-dossier-postgres.sh'), 'utf8');
  const service = runner.split('if [[ "${1:-}" == "--ai-service" ]]; then')[1]?.split('\n  fi')[0];
  assert.match(service, /cargo_proof -p linggan-intelligence --test postgres --locked -- content_understanding_executor_postgres:: --ignored --nocapture/);
  const browser = runner.split('if [[ "${1:-}" == "--dossier-ui" ]]; then')[1]?.split('\nfi')[0];
  assert.match(service, /ai_foundation::executor::queue::research_retirement_tests::legacy_research_queue_closes_every_old_input_and_leaves_insights_claimable -- --ignored --exact/);
  assert.match(browser, /cargo_proof -p linggan-api --bin linggan-api local_web::research_dossier_tests::browser::dossier_v2_browser_proof --locked -- --ignored --exact --nocapture/);
  assert.match(browser, /cargo_proof -p linggan-api --bin linggan-api local_web::research_browser_tests::legacy_research_writes_are_unroutable --locked -- --exact --nocapture/);
  assert.doesNotMatch(runner, /content_understanding_authorized_single_live_chain/);
  assert.match(readFileSync(join(root, '.github/workflows/ai-gen1-foundation.yml'), 'utf8'), /test-research-dossier-postgres\.sh --ai-service/);
  assert.match(readFileSync(join(root, '.github/workflows/web-real-chain.yml'), 'utf8'), /test-research-dossier-postgres\.sh --dossier-ui/);
});

test('current OCR runner selects every declared current execution test without legacy audit', () => {
 const runner=readFileSync(join(root,'scripts/test-ocr-recognition-postgres.sh'),'utf8');
 assert.match(runner,/cargo_proof -p linggan-worker --test worker --locked -- ocr_recognition_postgres:: --ignored/);
 assert.doesNotMatch(runner,/--test ocr_quality_audit|manual-adoption/);
 assert.match(readFileSync(join(root,'.github/workflows/ocr-recognition.yml'),'utf8'),/test-ocr-recognition-postgres\.sh --browser/);
});

test('topic retirement and historical Core consumption run topic and AI checks', () => {
  for (const path of [
    'database/migrations/0200_topic_research_automation.sql',
    'crates/intelligence/src/topic_map_research/core_source.rs',
    'crates/intelligence/src/ai_foundation/topic_research_automation.rs',
    'crates/intelligence/src/ai_foundation/executor/queue.rs',
    'crates/intelligence/src/ai_foundation/executor/research_retirement_tests.rs',
  ]) {
    const result = selected([path]);
    for (const suite of ['ai', 'topic']) assert.ok(result.includes(suite), `${path}: ${suite}`);
  }
});

test('deleting the former topic ordering SQL or fixture still requires topic and AI proofs', () => {
  for (const removed of [
    'crates/intelligence/src/ai_foundation/executor/topic_resolution_order.sql',
    'crates/intelligence/tests/support/topic_resolution_order.rs',
  ]) {
    const result = selected([removed]);
    assert.ok(result.includes('topic'), removed);
    assert.ok(result.includes('ai'), removed);
  }
});
