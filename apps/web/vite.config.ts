import { execFileSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import react from '@vitejs/plugin-react';
import type { Plugin } from 'vite';
import { defineConfig } from 'vitest/config';

const webRoot = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(webRoot, '../..');
// LIDS Token 与共享外壳样式的唯一来源已归前端 styles 目录（DEC-0010 / WEB-REACT-001 §4.5）。
const sharedStyleRoot = path.join(repoRoot, 'apps/web/src/styles');

/** 本次构建对应的源码版本。本机运行链由 sync.sh 显式传入，与后端写进身份文件的是同一个值。 */
function buildRevision(): string {
  const fromRuntime = process.env.LINGGAN_WEB_BUILD_REVISION?.trim();
  if (fromRuntime) return fromRuntime;
  try {
    return execFileSync('git', ['rev-parse', '--short', 'HEAD'], { cwd: repoRoot, encoding: 'utf8' }).trim();
  } catch {
    return 'unknown';
  }
}

/** 产物里写一份 build-info.json，Axum 用它判断前端与后端是不是同一个版本。 */
function buildInfo(): Plugin {
  return {
    name: 'linggan-build-info',
    apply: 'build',
    generateBundle() {
      this.emitFile({
        type: 'asset',
        fileName: 'build-info.json',
        source: `${JSON.stringify({ revision: buildRevision(), builtAt: new Date().toISOString() })}\n`,
      });
    },
  };
}

// 同一个版本化的手册供团队页和外部分享使用。打包时只读取已校验的目录，不运行 CLI。
function cliHandbook(): Plugin {
  const folder = path.join(webRoot, 'cli-guide');
  return {
    name: 'linggan-cli-guide',
    resolveId(id) {
      if (id === 'virtual:cli-handbook') return '\0virtual:cli-handbook';
    },
    load(id) {
      if (id !== '\0virtual:cli-handbook') return;
      for (const input of ['render.py', 'art.svg', 'style.css', 'catalog.json', 'sync.py']) {
        this.addWatchFile(path.join(folder, input));
      }
      this.addWatchFile(path.join(repoRoot, 'apps/cli/skills/lgi-insights/analysis.md'));
      const guide = execFileSync('python3', ['-B', path.join(folder, 'render.py')], { encoding: 'utf8' });
      return 'export default ' + guide;
    },
  };
}

// 开发服务器默认不代理任何接口：3000 端口是正在运行的本机服务，误连会改到真实设置。
// 需要时显式设置 LINGGAN_WEB_DEV_API_ORIGIN（例如隔离测试库上起的候选服务）。
const devApiOrigin = process.env.LINGGAN_WEB_DEV_API_ORIGIN?.trim();

// This small transport module is already fetched by the app. Running its own
// script tag earlier reuses the browser module instance and keeps the CSP intact.
function earlyTopicRead(): Plugin {
  return {
    name: 'linggan-early-topic-read',
    apply: 'build',
    transformIndexHtml(_html, context) {
      const chunk = Object.values(context.bundle ?? {}).find(
        file => file.type === 'chunk' && file.name === 'topic-entry',
      );
      if (!chunk || chunk.type !== 'chunk' || chunk.imports.length) throw new Error('图谱启动模块须独立构建');
      return [{ tag: 'script', attrs: { type: 'module', crossorigin: true, src: '/ui-assets/' + chunk.fileName }, injectTo: 'head-prepend' }];
    },
  };
}

export default defineConfig({
  plugins: [react(), buildInfo(), cliHandbook(), earlyTopicRead()],
  base: '/ui-assets/',
  // Frozen legacy Collection geometry keeps the existing DOM classes during the React port.
  css: { modules: { globalModulePaths: [/CollectionSurface\.module\.css$/] } },
  build: {
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            { name: 'topic-entry', test: /\/src\/(?:shared\/(?:api|decode)|pages\/topics\/(?:topicEntry|startup)|app\/pages)\.ts$/ },
          ],
        },
      },
    },
    outDir: 'dist',
    assetsDir: '',
    emptyOutDir: true,
    sourcemap: false,
  },
  server: {
    fs: { allow: [webRoot, sharedStyleRoot] },
    ...(devApiOrigin ? { proxy: { '/api': { target: devApiOrigin }, '/ops/api': { target: devApiOrigin } } } : {}),
  },
  test: {
    pool: 'vmThreads',
    // The title warning test needs real exports, including missing classes.
    css: { include: [/WorkbenchPage\.module\.css$/] },
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    include: ['src/**/*.test.{ts,tsx}'],
    restoreMocks: true,
  },
});
