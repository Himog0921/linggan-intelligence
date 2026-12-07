# 机会卡 v2 前端演示（参考实现）

> 状态: 草案
> 最后核对: 2026-12-07
> 适用范围: 机会卡 v2 首页与详情页的前端定稿演示（版本 1796623632-b50b），供实施任务卡 A6、A7、A8 复刻
> 事实来源: 交接包 linggan-opportunity-v2；规格见 [playbook-v2.md](../playbook-v2.md) 的“前端应该呈现什么”与“前端复刻对照清单”
> 冲突时以谁为准: [playbook-v2.md](../playbook-v2.md) 与 LIDS；本目录只作视觉与交互参照，不是需求来源

这是机会卡 v2 首页和详情页的定稿演示。它直接使用仓库现有组件（AppShell、ActionButton、SelectField、InlineNotice、EmptyState、ModalDialog 等）和 `--lgi-*` Token 搭建，页面增量样式只在 `OpportunityV2.module.css` 里。实施任务卡 A6、A7、A8 按它 1:1 复刻。

## 文件

| 文件 | 内容 | 复刻时 |
|---|---|---|
| `OpportunityV2.tsx` | 首页、紧凑卡片、详情页、纠正与判错对话框、动作状态 | 拆成首页、详情、对话框组件；reducer 换成命令接口回执 |
| `OpportunityV2.module.css` | 页面增量样式，只用现有 Token | 原样迁移，类名见对照清单 |
| `data.ts` | 示例数据、统一排序规则、“为什么选它”的事实 | 删除，由读接口替换；排序在服务端 |
| `main.tsx`、`typography.css` | 演示入口与字体声明 | 删除 |
| `PatternWavesStatic.tsx` | 页头波纹的静态替身 | 删除，用原 ContextTexture |
| `build.mjs`、`index.html` | 独立构建；`index.html` 是页面外壳，构建时复制到 `dist/` | 删除 |

## 本地构建

1. 在 `apps/web` 执行 `npm ci`。
2. 在本目录执行 `node build.mjs`（用 `apps/web/node_modules` 里的 Vite 与 React 插件），产物在 `dist/`（Git 忽略，不提交）。字体直接引用 `apps/web/public/fonts/lids/`，随构建复制。
3. 用任意静态服务器打开 `dist/index.html`（模块脚本不能从 `file://` 加载）。地址里的 `#o1` 到 `#o11` 打开对应详情页。

2026-12-07 落库时按以上步骤在 main@cc6ca44 上构建通过，1440px 首页与 `#o1` 详情页渲染无控制台错误。演示源码直接用仓库现有组件，组件接口没有不匹配；但按 `apps/web/tsconfig.json` 的 `noUncheckedIndexedAccess` 类型检查有十余处“可能为 undefined”报错（集中在示例数据与数组下标），复刻进 `apps/web` 时要一并处理。

## 演示专用，复刻时不要带进去

- 底部“演示控制”条（切换空态、自动保护、数据更新中）。
- 用 `#编号` 做的页内跳转；真实页面沿用 `?problem=`。
- 列表上方的“示例列出 N 条”。
- 中文字体回退：演示没有打包 OPPO Sans。
