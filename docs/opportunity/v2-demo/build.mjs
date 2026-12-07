// 机会卡 v2 演示的构建脚本：只作参考，不进仓库构建。
// 先在 apps/web 执行 npm ci，再在本目录运行 `node build.mjs`；Vite 与 React 插件取自 apps/web/node_modules。
// 产物在 dist/（Git 忽略，不提交）；字体直接引用 apps/web/public/fonts/lids/ 并随构建复制。
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = (p) => fileURLToPath(new URL(p, import.meta.url));
const webRoot = here('../../../apps/web/');
const modules = process.env.DEMO_NODE_MODULES ?? `${webRoot}node_modules/`;
const load = (name) => import(pathToFileURL(createRequire(modules).resolve(name)).href);
const { build } = await load('vite');
const { default: react } = await load('@vitejs/plugin-react');

await build({
  configFile: false, root: here('./'), base: './', logLevel: 'warn',
  build: { outDir: here('./dist/'), emptyOutDir: true, assetsDir: '', sourcemap: false },
  resolve: {
    // 演示源码不在 apps/web 下：@web 指向仓库前端源码，react 统一取 apps/web 的同一份。
    alias: [
      { find: '@web', replacement: `${webRoot}src` },
      { find: 'react', replacement: `${modules}react` },
      { find: 'react-dom', replacement: `${modules}react-dom` },
    ],
  },
  plugins: [
    react(),
    // 页头波纹用 WebGL，演示里换成静态条；真实页面沿用原 ContextTexture。
    { name: 'static-waves', enforce: 'pre', resolveId: (id) => (/patternWaves\/PatternWaves$/.test(id) ? here('./PatternWavesStatic.tsx') : null) },
  ],
});
