# LIDS-TOK-001 · Token 基线与唯一数值来源

> 状态: 权威当前
> 运行时状态: 第 3 节的 186 项 `--lgi-*` 是当前**唯一运行时值源**；第 2 节的 v7 三层架构是**目标态与新工作的选值依据**，尚未进入运行时
> 最后核对: 2026-10-19
> 适用范围: Linggan Intelligence 主题、Primitive、Component、Pattern、Page、动效和受控场景的颜色、排版、间距、边界、层级与性能数值
> 事实来源: Mog 于 2026-09-02 指定的 `linggan-design-system-v7.html`（§01 Tokens、ADR-02/03/04）、Mog 指定的 LIDS v2.0 `tokens.md`（SHA-256: `97fac0fb590c7f349f5fe7bfc2e2e423c6c8145b03cec9ffdd80d4494f757e77`）、[system.md](system.md)、LOCAL-001A 运行时 Token 源与对应 Rust 校验；LIDS-ALIGN-001 本次授权与对齐记录
> 冲突时以谁为准: 已获准运行时的唯一 Token 文件 `apps/web/src/styles/lids_tokens.css` 优先于本文件第 3 节；第 2 节的 v7 架构优先于第 3 节**作为新工作的选值依据**，但不得被写进运行时而不走迁移治理。产品/数据/权限冲突不由 Token 解决

ALIGN-MATERIAL-006：Q05控件材质采用M2，参数唯一[control-material.json](control-material.json)；业务Token映射在获准迁移时执行。本文件运行时镜像保持代码事实，不作为第二候选标准。

## LIDS-UI-001 当前映射

Mog 已确认正式语义目标色板，color.json 为当前值源。下面运行时 CSS 镜像已更新为本地候选；后续旧迁移差异表仅保留历史对照，不是当前备选值。应用排版按 typography.json 的B整组映射；主按钮按M2，不延用V8旧阴影。字体许可与完整原文件在 apps/web/public/fonts/lids，本机3000未部署。

## ALIGN-TOKEN · B排版已采纳，运行时未迁移

字体族的当前规则见 [typography.md](typography.md)，取代本文件旧字族角色中“普通数字全部Mono”的口径。新字体尚未写入本文件的运行时镜像；该镜像与 `apps/web/src/styles/lids_tokens.css` 原样保持。本轮只改文档，不改变任何 `--lgi-*` 名称或值。

Q01/Q02已明确采用B，排版唯一目标值源为[typography.json](typography.json)，使用说明见[typography](typography.md)。§2排版旧值由B取代；§3仅保留当前业务实现的精确镜像，属于迁移现状，不是另一个可选标准。未来业务实现把B角色映射到唯一`--lgi-*`源，当前文档采用不写业务CSS。原声字族已按ALIGN-VOICE-004采用OPPO Sans；§3中旧Serif字节只是未迁移的运行镜像，其余几何、颜色与镜像约束继续有效。

## 0. 本文件现在有两层，必须分开读

DESIGN-010（2026-09-02）把 LIDS 的表达标准升级到 v7.0，但按 Mog 的明确范围裁定，**本次不改运行时 token**（`ADR-P02`，见 [decisions.md](decisions.md)）。因此本文件同时承载两个东西：

| 节 | 是什么 | 谁消费它 |
|---|---|---|
| **§2 v7 三层架构** | 目标态。新页面、新组件的**选值依据**与命名结构 | 设计规格、CMP、PAGE、评审 |
| **§3 `--lgi-*` 基线** | 运行时现状。186 项精确值，受 Rust 逐项校验 | 现有运行页 CSS |

**不要把 §2 的名字写进运行时 CSS，也不要把 §3 的值当成 v7 合规。** 两者的差异是已登记的欠账，不是可以随手抹平的漂移。迁移触发条件见 §4。

## 1. 运行时权威与后续 Agent 规则

```text
唯一值编辑源
apps/web/src/styles/lids_tokens.css
        ↓ 同一提交内同步为镜像
docs/design/lids/tokens.md §3
        ↓ Rust 逐项名称和值校验（186 项）
运行时页面与版本化规范
```

- 后续 Agent 要改变某个运行时 token 值时，只能先修改 `apps/web/src/styles/lids_tokens.css`；不得先在页面 CSS、组件 CSS 或本 Markdown 中创造不同值。
- 同一提交必须把 §3 的基线清单同步为运行时源的精确镜像，并通过 Rust 的 186 项名称→值比对。校验失败即表示变更未完成，不能用"名称一致"掩盖值漂移。
- 任何 token 值的改变仍是跨页面设计变更：必须按 UI Change Manifest、迁移记录、影响页面和回退规则完成治理。
- 页面 CSS 只消费 `var(--lgi-*)`，不得声明 `--lgi-*`；页面局部例外必须按 PAGE/Manifest/LIDS migration log 另行登记，不能反向写入 Token 真源。

不得为了静态参考页、单个组件或视觉偏好在任何页面另造颜色、字号、间距、圆角、阴影、动效时长、页面宽度或 z-index 值。

## 2. v7 三层 Token 架构（目标态）

v7 把 token 分成三层，并规定了一条**单向引用**规则：

```text
L1 PRIMITIVE  只在 :root 出现，业务样式不得直接引用
      ↓
L2 SEMANTIC   组件唯一允许引用的层
      ↓
L3 GEOMETRY   间距 / 字号 / 线宽 / 圆角 / 动效 五套阶梯
```

**组件只能引用 L2 与 L3。** 组件直接引用 L1 原色（如 `--ink-950`）即违规——那等于把"这里为什么是这个颜色"这个决定复制了一份，下次换色时会漏掉。

### 2.1 文字与状态色 · 实测对比度

对比度按 WCAG 2.1 在白底 `#ffffff` 上计算。**低于 4.5 的色值不得承载正文或元数据。**

| 语义 Token | 值 | 对比度 | 判定 | 用途 |
|---|---|---|---|---|
| `text-primary` | `#0b0f12` | 19.2 | AAA | 标题、关键数值 |
| `text-body` | `#30373c` | 12.1 | AAA | 正文 |
| `text-secondary` | `#5f6a71` | 5.6 | AA | 说明、次要信息 |
| `text-meta` | `#6b767d` | 4.7 | AA | 机器事实、时间戳 |
| `text-disabled` | `#8c959b` | 3.1 | 仅装饰 | 禁用态、分隔符 |
| `text-signal` | `#c63214` | 5.4 | AA | 信号文字、强调 |
| `signal-mark` | `#f24a23` | 3.6 | **仅色块** | 信号轨、销钉、编号 |
| `status-ok` | `#137557` | 5.7 | AA | 可用、就绪 |
| `status-warn` | `#8a5c00` | 5.8 | AA | 部分完成 |
| `status-bad` | `#b52b20` | 6.3 | AA | 中断、错误 |
| `status-info` | `#335e72` | 7.0 | AA | 提示、焦点环 |

### 2.2 信号色的双角色（`ADR-04`，硬规则）

这是 v7 最容易被误用的一条：

| Token | 值 | 角色 | 绝不 |
|---|---|---|---|
| `signal-fill` | `#c63214` | **承载白字**的填充：主按钮、实心徽章 | — |
| `signal-mark` | `#f24a23` | **只做色块**：信号轨、选中销钉、章节编号 | 承载任何文字 |

原橙 `#f24a23` 承载白字只有 3.6 : 1，不合格。**品牌识别由色相延续，不由具体色值延续**——两个值同色相，视觉上仍是同一个信号色。

### 2.3 几何阶梯

| 阶梯 | 取值 | 约束 |
|---|---|---|
| 间距 | 2 / 4 / 8 / 12 / 16 / 24 / 32 / 48 / 64 | 4pt 基准 9 阶；不新增孤立补丁值 |
| 字号 | 按[唯一B角色表](typography.json) | 已采纳；下限11px；旧七阶在本范围被取代 |
| 行高 | 按[唯一B角色表](typography.json) | 与字号、字重成组调用 |
| 字重 | 按[唯一B角色表](typography.json) | 角色限定，真实字形，禁止合成字重；替代ADR-02三档限制 |
| 线宽 | 1（分隔）/ 2（对象边界）/ 3（模式切换）/ 5（信号条）/ 6（硬投影位移） | **边框中的 1.5px 全部移除**——1x 屏上产生半像素模糊。图标描边 1.5 是 SVG 单位会随尺寸缩放，不受此限 |
| 圆角 | 0 / 4 / 8 / pill | pill 仅用于状态点一类纯圆元素，不用于按钮 |
| 尺寸 | 28 / 34 / 40 / 48 / 56 | 控件高度 |
| 动效 | 90 / 140 / 200 / 320ms | 4 档 + 单一 ease `cubic-bezier(.2,.78,.2,1)` |

### 2.4 字体角色

| 角色 | 承担什么 |
|---|---|
| `font-ui` Sans | 操作与连续阅读。标题靠字号差、字重与结构线形成强度，不靠奇怪字体 |
| `font-mono` | 机器事实、状态枚举、结构编号。预算见 [language-policy.md](language-policy.md) |
| `font-evidence` Sans | **人的原声**。OPPO Sans，读取typography.json的evidence；原声身份由来源、引用边界与系统判断分区表达（ALIGN-VOICE-004） |

负字距只作用于拉丁标题；**中文正文不收紧字距**。

### 2.5 密度（`ADR-06`）

密度控制**一屏能看多少内容**——内边距与显式可配置字段。B角色的字号/行高/字重整组不随密度缩放；P0不能隐藏，次要列由用户配置或保留横滚。**它不是纹理浓度。**

| 档 | 内边距 | 行高 | 次要元数据 | 材料可见度 |
|---|---|---|---|---|
| T0 疏 | ×1.35 | B角色原值 | 显示 | 关闭 |
| T1 | ×1.15 | B角色原值 | 显示 | 0.45 |
| T2 默认 | ×1 | B角色原值 | 显示 | 1 |
| T3 密 | ×0.8 | B角色原值 | 用户显式配置；P0保留 | 1 |

材料强度是密度的附带效果。密度通过允许的间距与显式字段配置调整信息量；已确认L1采集行始终44px，不缩字号/行高，不要求所有页都改变条数。

## 3. 完整运行时基线（186 项 `--lgi-*`）

本节是 `apps/web/src/styles/lids_tokens.css` 的精确镜像，受 Rust 逐项校验。**它是运行时现状，不是 v7 合规基线。**

```css
/* 创作工作台作用域：只在 .gm-studio 内把焦点色与 info 色换成 demo 的墨黑，写稿区的警告圆点用更深的警告色；全站值不变。 */
.gm-studio{--lgi-focus:var(--lgi-studio-focus);--lgi-info:var(--lgi-studio-info)}
.gm-studio .write{--lgi-warning-dot:var(--lgi-warning)}

[data-theme="linggan-intelligence"] {
  /* Canvas */
  --lgi-canvas: #ffffff;
  --lgi-canvas-hi: #ffffff;
  --lgi-canvas-low: #f7f8f8;
  --lgi-canvas-sunken: #eef0f1;
  --lgi-canvas-overlay: rgba(255, 255, 255, 0.94);
  --lgi-canvas-glass: rgba(255, 255, 255, 0.88);

  /* Ink */
  --lgi-on-dark: #ffffff;

  /* Signature signal */
  /* Shared keyboard focus ring; distinct from the product signal state. */
  --lgi-focus: #335e72;

  /* Semantic: five axes, each carries text / fill / soft.
   * Fill values stay saturated for the badge mark (the small square); text values are darkened
   * so they clear 4.5:1 on the white canvas. Never swap the two roles. */
  --lgi-success-dot: #0e9e6e;
  --lgi-success-soft: rgba(14, 158, 110, 0.10);
  --lgi-warning-dot: #eaaa05;
  --lgi-warning-soft: rgba(234, 170, 5, 0.12);
  --lgi-danger-dot: #a42001;
  --lgi-danger-soft: rgba(164, 32, 1, 0.08);
  --lgi-info-dot: #8d9a9d;
  --lgi-info-soft: rgba(141, 154, 157, 0.14);
  --lgi-unknown-dot: #c3c8cb;
  --lgi-unknown-soft: #e7eaeb;

  /* Badge (Mog 2026-11-27, replaces the solid-fill tag rule in primitives.md):
   * coloured text + a leading square mark; no fill, no frame. Square = the role's *-dot (fill)
   * colour, text = the role's text colour. Neutral categories use body for both. */
  --lgi-badge-mark: 6px;
  --lgi-badge-gap: 6px;
  --lgi-badge-size: var(--lgi-type-label-size);
  --lgi-badge-weight: var(--lgi-weight-medium);

  /* Borders */

  /* Instrument mesh: a measurement field, not decoration. Dots read lighter than
   * a ruled grid at the same weight, so the surface stays quiet while gaining depth. */

  /* Observation stream: the one deliberately dark surface in the product. Mog approved
   * keeping the V4 Gold Master's low-luminance instrument terminal on 2026-08-26; it is a
   * recorded long-term exception to the LIDS rule against dark terminal surfaces, and it is
   * confined to Operations/NOW. Never reuse these outside that stream. */
  --lgi-stream-bg: #07110e;
  --lgi-stream-bg-raised: #091712;
  --lgi-stream-ink: #d9f7e8;
  --lgi-stream-muted: #78aa97;
  --lgi-stream-dim: #42685a;
  --lgi-stream-mint: #63d9a5;
  --lgi-stream-cyan: #74b8ad;
  --lgi-stream-amber: #d59a38;
  --lgi-stream-red: #e06a55;
  --lgi-stream-line: rgba(99, 217, 165, 0.2);

  /* V8 action family: opt-in only; existing page tokens retain their values. */
  --lgi-action-sunken: #f5f7f8;
  --lgi-action-border: #c6ced3;
  --lgi-action-danger-soft: #fff0ed;
  --lgi-action-lattice-danger: repeating-conic-gradient(rgba(181,43,32,.2) 0% 25%,transparent 0% 50%);
  --lgi-action-lattice-dim: repeating-conic-gradient(rgba(11,15,18,.07) 0% 25%,transparent 0% 50%);
  --lgi-action-mask: linear-gradient(90deg,#0000 0 8%,#00000026 8% 22%,#0000004d 22% 36%,#00000073 36% 50%,#0000009e 50% 64%,#000000c4 64% 78%,#000000e8 78% 90%,#000 90% 100%);
  --lgi-action-quiet-ruler: repeating-linear-gradient(90deg,var(--lgi-action-mark) 0 8px,transparent 8px 10px);
  --lgi-action-height: 40px;
  --lgi-action-quiet-height: 28px;
  --lgi-action-gap: 4px;
  --lgi-action-padding: 16px;
  --lgi-action-quiet-padding: 2px;
  --lgi-action-border-width: 1px;
  --lgi-action-rail-width: 2px;
  --lgi-action-lattice-hover: 40%;
  --lgi-action-lattice-active: 100%;
  --lgi-action-focus-offset: 2px;
  --lgi-action-focus-gap-width: 3px;
  --lgi-action-focus-idle-gap: 5px;
  --lgi-action-focus-idle-ring: 7px;
  --lgi-action-focus-hover-offset: 3px;
  --lgi-action-focus-hover-gap: 6px;
  --lgi-action-focus-hover-ring: 8px;
  --lgi-action-cell-size: 6px;
  --lgi-action-cell-gap: 2px;
  --lgi-action-cell-dim: .25;
  --lgi-action-motion-instant: 90ms;
  --lgi-action-motion-fast: 140ms;
  --lgi-action-motion-cycle: 800ms;
  --lgi-action-motion-step: 200ms;
  --lgi-action-ease: cubic-bezier(.2,.78,.2,1);

  /* Scope bar (Mog 2026-11-27): several C17 SelectField triggers sharing one ink frame, e.g.
   * 平台 / 时间 above a page. Each segment = muted field name + ink value + chevron; segments are
   * divided by an ink rule inside the frame; the M2 lattice tail appears once, at the far end. */
  --lgi-scope-height: var(--lgi-action-height);
  --lgi-scope-frame: var(--lgi-action-border-width) solid var(--lgi-ink);
  --lgi-scope-divider: var(--lgi-action-border-width) solid var(--lgi-ink);
  --lgi-scope-pad: var(--lgi-space-3);
  --lgi-scope-label: var(--lgi-muted);
  --lgi-scope-value: var(--lgi-ink);
  --lgi-scope-open: var(--lgi-focus-warm);
  --lgi-scope-tail: var(--lgi-secondary-tail);

  /* Approved V3 reading material surfaces, scoped to the content workbench. */
  --lgi-reading-paper: #faf7ee;
  --lgi-reading-edge: #e6ddca;
  --lgi-reading-ink: #37352e;
  --lgi-reading-selected: #f5e3a0;
  --lgi-reading-cover: #7c5042;

  /* Typography */
  /* Three type roles, three jobs. Sans states what the system knows; mono carries the things a
   * machine assigned — refs, counts, timestamps, state codes; serif is reserved for material
   * quoted verbatim out of a source. A reader must be able to tell someone's own sentence from
   * the system's description of it without reading either, so serif is never used for chrome. */

  /* Applied to the right edge of a solid Ink action or an active plate, under a fade mask, so
   * the mark reads as an instrument surface rather than as decoration. It must never sit under
   * a label: mask the fade so the texture starts after the text ends. */
  --lgi-mosaic-on-dark: conic-gradient(from 90deg, rgba(255, 255, 255, 0.22) 25%, transparent 0 50%, rgba(255, 255, 255, 0.22) 0 75%, transparent 0);
  --lgi-mosaic-on-light: conic-gradient(from 90deg, rgba(17, 19, 21, 0.13) 25%, transparent 0 50%, rgba(17, 19, 21, 0.13) 0 75%, transparent 0);
  --lgi-weight-regular: 400;
  --lgi-weight-medium: 500;
  --lgi-weight-semibold: 600;
  --lgi-ls-tight: -0.04em;
  --lgi-ls-normal: 0;
  --lgi-ls-data: 0.04em;
  --lgi-ls-caps: 0.12em;
  --lgi-ls-calibration: 0.18em;

  /* Spacing */
  --lgi-space-1: 4px;
  --lgi-space-2: 8px;
  --lgi-space-3: 12px;
  --lgi-space-4: 16px;
  --lgi-space-5: 20px;
  --lgi-space-6: 24px;
  --lgi-space-8: 32px;
  --lgi-space-10: 40px;
  --lgi-space-12: 48px;
  --lgi-space-16: 64px;
  --lgi-space-24: 96px;

  /* Radius */
  --lgi-radius-none: 0;
  --lgi-radius-xs: 2px;
  --lgi-radius-sm: 4px;
  --lgi-radius-md: 8px;

  /* Shadows */
  --lgi-shadow-none: none;
  --lgi-shadow-contact: 0 1px 2px rgba(17, 19, 21, 0.07);
  --lgi-shadow-overlay: 0 12px 30px rgba(17, 19, 21, 0.11);
  --lgi-shadow-stage: 0 24px 25px rgba(17, 19, 21, 0.05);
  --lgi-shadow-hard: 8px 8px 0 rgba(17, 19, 21, 0.07);

  /* Layout */
  --lgi-page-max-l3: 1720px;
  --lgi-page-max-workbench: 1440px;
  --lgi-header-height: 64px;
  --lgi-header-height-compact: 58px;
  --lgi-command-height: 76px;
  --lgi-grid-major: 180px;
  --lgi-grid-mobile: 120px;
  --lgi-calibration-width: 27px;

  /* Motion */
  --lgi-duration-press: 100ms;
  --lgi-duration-state: 160ms;
  --lgi-duration-overlay: 200ms;
  --lgi-duration-panel: 240ms;
  --lgi-duration-page: 280ms;
  --lgi-duration-scene: 600ms;
  --lgi-duration-ambient: 10s;
  --lgi-ease-ui: cubic-bezier(0.2, 0.75, 0.2, 1);
  --lgi-ease-enter: cubic-bezier(0.16, 1, 0.3, 1);
  --lgi-ease-linear: linear;

  /* Z-index */
  --lgi-z-base: 0;
  --lgi-z-stage: 10;
  --lgi-z-sticky: 30;
  --lgi-z-header: 40;
  --lgi-z-drawer: 80;
  --lgi-z-overlay: 100;
  --lgi-z-popover: 140;
  --lgi-z-toast: 180;

  /* Isometric 2.5D */
  --lgi-iso-axis-angle: 26.565deg;
  --lgi-iso-layer-gap: 32px;
  --lgi-iso-module-depth-sm: 12px;
  --lgi-iso-module-depth-md: 22px;
  --lgi-iso-module-depth-lg: 44px;

  /* WebGL quality */
  --lgi-scene-pixel-ratio-max: 1.75;

  /* Creation studio (2026-11-06 V2 demo, apps/web/design-reference): values the demo uses that LIDS did not yet register. Mog 2026-11-22. */

  /* 创作工作台作用域 */
  --lgi-studio-focus: var(--lgi-ink); /* demo 的焦点色是墨黑；只在 .gm-studio 内覆盖 --lgi-focus，全站值不变 */
  --lgi-studio-info: var(--lgi-ink); /* demo 的 info 文字色是墨黑；只在 .gm-studio 内覆盖 --lgi-info */

  /* 字号（不在 B 角色表内的 demo 字号） */
  --lgi-studio-text-10: 10px;
  --lgi-studio-text-15: 15px;
  --lgi-studio-text-20: 20px;
  --lgi-studio-text-26: 26px;
  --lgi-studio-sample-name-weight: 600; /* 样板库名称字重 */

  /* 写稿区（.write）局部字号与边距 */
  --lgi-studio-write-aux-size: 12px; /* 写稿区辅助字号，高于全局 11px */
  --lgi-studio-write-reading-size: 17px; /* 写稿区正文阅读字号，高于全局 16px */
  --lgi-studio-write-gutter: 56px; /* 写稿区正文左右留白 */
  --lgi-studio-write-gutter-compact: 44px; /* 1280–1439 宽度下的留白 */

  /* 尺寸 */
  --lgi-studio-control-height: 36px; /* 材料桌工具条控件高度 */
  --lgi-studio-side: 160px; /* demo 壳层侧栏宽度（演示壳层的遗留规则使用） */

  /* 材料桌：表面与线条 */
  --lgi-studio-hover-soft: #f1f3f4;
  --lgi-studio-hover: #edf0f0;
  --lgi-studio-hover-strong: #e3e7e7;
  --lgi-studio-hover-back: #e9ecec;
  --lgi-studio-disabled-fill: #f2f3f3;
  --lgi-studio-disabled-fill-desk: #f2f4f5;
  --lgi-studio-field-focus: #f5f5f5;
  --lgi-studio-chip-fill: #f3f5f6;
  --lgi-studio-chip-fill-hover: #e8e8e8;
  --lgi-studio-code-fill: #f4f6f7;
  --lgi-studio-drop-fill: #f0f0f0;
  --lgi-studio-hint-fill: #f6f8f8ef;
  --lgi-studio-selection: #e5e5e5;
  --lgi-studio-role-hover: #30383c;
  --lgi-studio-field-line: #cdd4d8;
  --lgi-studio-edge: #bcc4c8;
  --lgi-studio-scroll-line: #aab5bc;
  --lgi-studio-label: #46535b;
  --lgi-studio-dot-ok: #7b8a92;
  --lgi-studio-note-edge: #8a6d1f; /* 便签卡边线 */
  --lgi-studio-signal-hover: #ad2c12; /* 材料桌主按钮悬停色 */
  --lgi-studio-signal-wash: rgba(242,74,35,.06); /* 选题框拖入高亮 */

  /* 深色表面上的白色透明层 */
  --lgi-studio-on-dark-line: #ffffff55;
  --lgi-studio-on-dark-wash: #ffffff24;
  --lgi-studio-on-dark-14: rgba(255,255,255,.14);
  --lgi-studio-on-dark-40: rgba(255,255,255,.4);
  --lgi-studio-on-dark-50: rgba(255,255,255,.5);
  --lgi-studio-on-dark-55: rgba(255,255,255,.55);
  --lgi-studio-on-dark-60: rgba(255,255,255,.6);
  --lgi-studio-on-dark-62: rgba(255,255,255,.62);
  --lgi-studio-on-dark-75: rgba(255,255,255,.75);
  --lgi-studio-on-dark-85: rgba(255,255,255,.85);

  /* 遮罩 */
  --lgi-studio-scrim: rgba(11,15,18,.32);
  --lgi-studio-scrim-strong: rgba(11,15,18,.46);
  --lgi-studio-cover-tag-fill: rgba(0,0,0,.55); /* 封面角标底色 */

  /* 封面底图 */
  --lgi-studio-cover-base: #5c6b78;
  --lgi-studio-cover-stroke: #111; /* 封面大字描边 */
  --lgi-studio-cover-dusk-1: #3d4e73;
  --lgi-studio-cover-dusk-2: #8b6f8f;
  --lgi-studio-cover-dusk-3: #e3a27a;
  --lgi-studio-cover-dusk-4: #6b5a63;
  --lgi-studio-cover-sea-1: #b9cbd6;
  --lgi-studio-cover-sea-2: #8fb0c2;
  --lgi-studio-cover-sea-3: #56798c;
  --lgi-studio-cover-sea-4: #2f4b5a;
  --lgi-studio-cover-night-1: #141b2b;
  --lgi-studio-cover-night-2: #26324a;
  --lgi-studio-cover-night-3: #4b4a5c;
  --lgi-studio-cover-night-4: #e0b27a;
  --lgi-studio-cover-forest-1: #dfe8d6;
  --lgi-studio-cover-forest-2: #a9c09a;
  --lgi-studio-cover-forest-3: #62805d;
  --lgi-studio-cover-forest-4: #2f4532;

  /* 手机预览 */
  --lgi-studio-phone-ink: #222;
  --lgi-studio-phone-line: #eee;
  --lgi-studio-phone-muted: #888;

  /* 评论研究（B-04 对齐稿 apps/web/design-reference/comment-research-b04.html）：稿内有、LIDS 尚未登记的取值。Mog 2026-11-23 确认稿件。 */
  /* —— 页面骨架 —— */
  --lgi-cr-metric-col: 296px;            /* 概览左列读数宽度 */
  --lgi-cr-overview-gap: 32px;           /* 概览左右两栏间距 */
  --lgi-cr-chart-height: 194px;          /* 趋势图高度 */
  --lgi-cr-chart-table-height: 202px;    /* 趋势表格视图高度 */
  --lgi-cr-wordcloud-min: 132px;         /* 词云区最小高度 */
  --lgi-cr-rail: 4px;                    /* 覆盖率/进度/支持度细条高度 */
  --lgi-cr-row-height: 48px;             /* 评论表行高 */
  --lgi-cr-check-col: 34px;              /* 选择列宽 */
  --lgi-cr-filter-width: 152px;          /* 工具栏下拉框统一宽度 */
  --lgi-cr-popover-width: 296px;         /* 「筛选」浮层宽度 */

  /* —— 问题档案卡（Problem Atlas） —— */
  --lgi-cr-card-height: 272px;
  --lgi-cr-card-banner: 56px;
  --lgi-cr-card-gap: 18px;
  --lgi-cr-card-shadow: 0 1px 2px rgba(11, 15, 18, 0.03), 0 5px 14px rgba(11, 15, 18, 0.025);
  --lgi-cr-card-shadow-hover: 0 3px 7px rgba(11, 15, 18, 0.05), 0 12px 24px rgba(11, 15, 18, 0.075);
  --lgi-cr-card-lift: -2px;
  --lgi-cr-card-metrics-cols: 98px minmax(72px, 1fr) 54px 54px;
  --lgi-cr-banner-base: #929491;         /* 纹理图未加载时的底色 */
  --lgi-cr-banner-sheen: linear-gradient(180deg, rgba(255, 255, 255, 0.17), rgba(255, 255, 255, 0) 42%, rgba(11, 15, 18, 0.075));
  --lgi-cr-banner-scan: repeating-linear-gradient(0deg, rgba(11, 15, 18, 0.055) 0 1px, transparent 1px 4px);
  --lgi-cr-banner-edge: inset 0 1px rgba(255, 255, 255, 0.45), inset 0 -1px rgba(11, 15, 18, 0.18);
  --lgi-cr-banner-ink: #242d2e;          /* 横幅上的微型标签墨色 */
  --lgi-cr-banner-pixel: #151a1b;         /* 横幅像素编号 */
  --lgi-cr-particle-dark: #333b39;        /* 横幅粒子尾迹 · 深 */
  --lgi-cr-particle-light: #e8e9e1;       /* 横幅粒子尾迹 · 浅 */
  --lgi-cr-banner-micro: 8px;            /* 装饰性横幅标签（aria-hidden，不承载信息） */
  --lgi-cr-emblem-size: 42px;
  --lgi-cr-emblem-filter: grayscale(1) brightness(1.16) contrast(0.82);
  --lgi-cr-support-cells: 8;             /* 作者支持度刻度格数（每格 1 位作者） */

  /* —— 研究记录对话框 —— */
  --lgi-cr-records-width: 1320px;
  --lgi-cr-records-row: 84px;

  /* —— 右侧检查器 —— */
  --lgi-cr-inspector-width: 620px;
  --lgi-cr-inspector-shadow: -10px 0 36px rgba(11, 15, 18, 0.16);

  /* 主题图谱（重设计对齐稿 apps/web/design-reference/topic-map-redesign.html）：稿内有、LIDS 尚未登记的取值。Mog 2026-11-27 确认稿件。 */
  --lgi-tm-tree-width: var(--lgi-shell-side);   /* 主题树占侧栏位，内容左缘与面包屑对齐 */
  --lgi-tm-tree-indent: var(--lgi-space-4);     /* 每深一级右移一个展开钮宽 */
  --lgi-tm-tree-count: 32px;                    /* 树内作品数列 */
  --lgi-tm-peek-max: 360px;                     /* 截断主题名的全名浮签最大宽度 */
  --lgi-tm-cover-w: 54px;                       /* 材料行 3:4 封面舞台 */
  --lgi-tm-cover-h: 72px;
  --lgi-tm-stat-col: 56px;                      /* 赞藏评分享各列 */
  --lgi-tm-action-col: 196px;                   /* 材料行操作列 */
  --lgi-tm-bars-height: 64px;                   /* 点赞分布柱区：读数「数值＋说明」压在柱底线上 */
  --lgi-tm-bar-max: 32px;                       /* 单根柱最大宽度 */

  /* LIDS-UI-001 generated: start */
  --lgi-font-ui: "Linggan UI Digits","Linggan Albert","Linggan OPPO",Arial,Helvetica,"PingFang SC","Microsoft YaHei",system-ui,sans-serif;
  --lgi-font-chinese: "Linggan OPPO","PingFang SC","Microsoft YaHei",system-ui,sans-serif;
  --lgi-font-english: "Linggan Albert","Linggan OPPO",Arial,Helvetica,system-ui,sans-serif;
  --lgi-font-display: "Linggan Alumni","Linggan Albert","Linggan OPPO","Arial Narrow",Arial,system-ui,sans-serif;
  --lgi-font-data: "Linggan Manrope","Linggan OPPO",Arial,Helvetica,system-ui,sans-serif;
  --lgi-font-code: "Linggan Mono","Linggan OPPO",monospace;
  --lgi-font-brand: "SFMono-Regular","SF Mono",ui-monospace,monospace;
  --lgi-font-evidence: var(--lgi-font-chinese);
  --lgi-type-aux-size: 11px;
  --lgi-type-aux-weight: 400;
  --lgi-type-aux-leading: 1.6;
  --lgi-type-label-size: 12px;
  --lgi-type-label-weight: 500;
  --lgi-type-label-leading: 1.5;
  --lgi-type-control-size: 13px;
  --lgi-type-control-weight: 500;
  --lgi-type-control-leading: 1.5;
  --lgi-type-body-size: 14px;
  --lgi-type-body-weight: 400;
  --lgi-type-body-leading: 1.75;
  --lgi-type-reading-size: 16px;
  --lgi-type-reading-weight: 400;
  --lgi-type-reading-leading: 1.85;
  --lgi-type-section-size: 18px;
  --lgi-type-section-weight: 600;
  --lgi-type-section-leading: 1.5;
  --lgi-type-object-size: 22px;
  --lgi-type-object-weight: 600;
  --lgi-type-object-leading: 1.4;
  --lgi-type-page-size: 24px;
  --lgi-type-page-weight: 600;
  --lgi-type-page-leading: 1.4;
  --lgi-type-data-size: 14px;
  --lgi-type-data-weight: 500;
  --lgi-type-data-leading: 1.5;
  --lgi-type-metric-size: 24px;
  --lgi-type-metric-weight: 600;
  --lgi-type-metric-leading: 1.3;
  --lgi-type-metric-large-size: 44px;
  --lgi-type-metric-large-weight: 600;
  --lgi-type-metric-large-leading: 1.1;
  --lgi-type-display-size: 88px;
  --lgi-type-display-weight: 300;
  --lgi-type-display-leading: 1.04;
  --lgi-type-display-compact-size: 64px;
  --lgi-type-display-compact-weight: 300;
  --lgi-type-display-compact-leading: 1.04;
  --lgi-type-display-sample-size: 40px;
  --lgi-type-display-sample-weight: 400;
  --lgi-type-display-sample-leading: 1.1;
  --lgi-type-input-size: 13px;
  --lgi-type-input-weight: 400;
  --lgi-type-input-leading: 1.5;
  --lgi-focus-warm: #fffaf7;
  --lgi-focus-inset: 2px;
  --lgi-shell-side: 224px;
  --lgi-shell-collapsed: 64px;
  --lgi-shell-icon: 18px;
  --lgi-ledger-row: 44px;
  --lgi-control-tail: 24px;
  --lgi-control-pitch: 8px;
  --lgi-secondary-tail: 7px;
  --lgi-secondary-pitch: 4px;
  --lgi-domain-tail: 28px;
  --lgi-shell-pitch: 6px;
  --lgi-context-major: 56px;
  --lgi-context-fine: 14px;
  --lgi-action-shadow-idle: 2px;
  --lgi-action-shadow-hover: 3px;
  --lgi-action-hover-shift: -1px;
  --lgi-action-press-shift: 2px;
  --lgi-action-line-height: 1.5;
  --lgi-action-lattice-cell: 8px;
  --lgi-action-lattice-light: repeating-conic-gradient(rgb(255 255 255 / 0.28) 0% 25%,transparent 0% 50%);
  --lgi-action-lattice-ink: repeating-conic-gradient(color-mix(in srgb,var(--lgi-ink) 13%,transparent) 0% 25%,transparent 0% 50%);
  --lgi-row-action-height: 28px;
  --lgi-row-action-slot: 68px;
  --lgi-row-action-more: 28px;
  --lgi-row-action-pad-x: 10px;
  --lgi-row-action-gap: 6px;
  --lgi-row-action-icon: 14px;
  --lgi-row-action-menu-width: 208px;
  --lgi-row-action-menu-item: 36px;
  --lgi-row-action-text-ink: var(--lgi-body);
  --lgi-row-action-icon-ink: var(--lgi-muted);
  --lgi-row-action-cta-ink: var(--lgi-signal);
  --lgi-row-action-danger-ink: var(--lgi-danger);
  --lgi-row-action-disabled-ink: var(--lgi-ghost);
  --lgi-row-action-focus-ink: var(--lgi-focus);
  --lgi-row-action-rail: color-mix(in srgb,var(--lgi-ink) 13%,transparent);
  --lgi-row-action-rail-hover: var(--lgi-ink);
  --lgi-row-action-divider: color-mix(in srgb,var(--lgi-ink) 10%,transparent);
  --lgi-row-action-surface-hover: color-mix(in srgb,var(--lgi-ink) 5%,var(--lgi-canvas));
  --lgi-row-action-cta-surface: color-mix(in srgb,var(--lgi-signal) 6%,var(--lgi-canvas));
  --lgi-row-action-cta-rail: color-mix(in srgb,var(--lgi-signal) 55%,transparent);
  --lgi-row-action-danger-surface: color-mix(in srgb,var(--lgi-danger) 8%,var(--lgi-canvas));
  --lgi-row-action-press: 1px;
  --lgi-row-action-focus-ring: 2px;
  --lgi-row-action-focus-offset: 2px;
  --lgi-row-action-menu-shadow: 2px 2px 0 var(--lgi-ink);
  --lgi-action-compact-height: 32px;
  --lgi-action-compact-pad-x: 12px;
  --lgi-action-compact-tail: 16px;
  --lgi-action-compact-quiet-height: 24px;
  --lgi-ledger-col-name: 144px;
  --lgi-ledger-col-id: 132px;
  --lgi-ledger-col-domain: 100px;
  --lgi-ledger-col-source: 122px;
  --lgi-ledger-col-scope: 112px;
  --lgi-ledger-col-mode: 190px;
  --lgi-ledger-col-rank: 112px;
  --lgi-ledger-col-details: 100px;
  --lgi-ledger-col-comments: 100px;
  --lgi-ledger-col-reused: 100px;
  --lgi-ledger-col-added: 112px;
  --lgi-ledger-col-cumulative: 112px;
  --lgi-ledger-col-stage: 176px;
  --lgi-ledger-col-next: 240px;
  --lgi-ledger-col-created: 140px;
  --lgi-ledger-col-updated: 140px;
  --lgi-ledger-col-action: 88px;
  --lgi-font-sans: var(--lgi-font-ui);
  --lgi-font-mono: var(--lgi-font-data);
  --lgi-text-display: var(--lgi-type-display-size);
  --lgi-text-hero: var(--lgi-type-metric-large-size);
  --lgi-text-page-title: var(--lgi-type-page-size);
  --lgi-text-section: var(--lgi-type-section-size);
  --lgi-text-longform: var(--lgi-type-reading-size);
  --lgi-text-body: var(--lgi-type-body-size);
  --lgi-text-data: var(--lgi-type-data-size);
  --lgi-text-label: var(--lgi-type-label-size);
  --lgi-text-calibration: var(--lgi-type-aux-size);
  --lgi-lh-display: var(--lgi-type-display-leading);
  --lgi-lh-title: var(--lgi-type-page-leading);
  --lgi-lh-heading: var(--lgi-type-section-leading);
  --lgi-lh-data: var(--lgi-type-data-leading);
  --lgi-lh-body: var(--lgi-type-body-leading);
  --lgi-lh-longform: var(--lgi-type-reading-leading);
  --lgi-action-font-size: var(--lgi-type-control-size);
  --lgi-action-fill: var(--lgi-signal);
  --lgi-action-ink: var(--lgi-ink);
  --lgi-action-ink-shadow: var(--lgi-ink);
  --lgi-action-paper: var(--lgi-canvas);
  --lgi-action-secondary: var(--lgi-muted);
  --lgi-action-disabled: var(--lgi-ghost);
  --lgi-action-focus: var(--lgi-focus);
  --lgi-action-danger: var(--lgi-danger);
  --lgi-action-mark: var(--lgi-signal-mark);
  --lgi-ink: #0b0f12;
  --lgi-body: #30373c;
  --lgi-muted: #5f6a71;
  --lgi-ghost: #8c959b;
  --lgi-meta: #6b767d;
  --lgi-signal: #c63214;
  --lgi-signal-hover: #c63214;
  --lgi-signal-ink: #c63214;
  --lgi-signal-mark: #f24a23;
  --lgi-success: #137557;
  --lgi-warning: #8a5c00;
  --lgi-danger: #b52b20;
  --lgi-info: #335e72;
  --lgi-unknown: #6b767d;
  --lgi-border-solid: #0b0f12;
  --lgi-weight-bold: 600;
  --lgi-shadow-brutal: 2px 2px 0 var(--lgi-ink);
  --lgi-shadow-brutal-lg: 3px 3px 0 var(--lgi-ink);
  --lgi-hairline: color-mix(in srgb,var(--lgi-ink) 9%,transparent);
  --lgi-border: color-mix(in srgb,var(--lgi-ink) 15%,transparent);
  --lgi-border-strong: color-mix(in srgb,var(--lgi-ink) 22%,transparent);
  --lgi-mesh-fine: color-mix(in srgb,var(--lgi-ink) 5.5%,transparent);
  --lgi-mesh-major: color-mix(in srgb,var(--lgi-ink) 10%,transparent);
  --lgi-signal-soft: color-mix(in srgb,var(--lgi-signal) 10%,transparent);
  --lgi-signal-faint: color-mix(in srgb,var(--lgi-signal) 5%,transparent);
  --lgi-icon-stroke: 1.5;
  --lgi-icon-trace-stroke: 1.2;
  --lgi-icon-feedback-duration: 640ms;
  --lgi-icon-toggle-duration: 320ms;
  --lgi-icon-navigation-size: var(--lgi-shell-icon);
  --lgi-icon-default-size: 16px;
  --lgi-icon-action-size: 15px;
  --lgi-icon-snapshot-size: 14px;
  --lgi-icon-status-size: 13px;
  --lgi-icon-chapter-size: 12px;
  --lgi-icon-inspector-size: 22px;
  --lgi-icon-tone-opacity: 0.14;
  --lgi-icon-rear-opacity: 0.72;
  --lgi-icon-pocket-opacity: 0.12;
  --lgi-icon-state-opacity: 0.07;
  --lgi-icon-rule-opacity: 0.45;
  --lgi-icon-active-tone-opacity: 0.24;
  --lgi-icon-trace-opacity: 0.65;
  --lgi-icon-prepare-ease: cubic-bezier(.42,0,.58,1);
  --lgi-icon-release-ease: cubic-bezier(.45,0,.2,1);
  --lgi-icon-settle-ease: cubic-bezier(.22,.6,.2,1);
  --lgi-icon-feedback-ease: cubic-bezier(.42,0,.25,1);
  --lgi-icon-receive-ease: cubic-bezier(.33,0,.33,1);
  --lgi-icon-trace-ease: cubic-bezier(.25,.1,.25,1);
  --lgi-icon-toggle-ease: cubic-bezier(.2,.78,.2,1);
  /* LIDS-UI-001 generated: end */
}
```

## 4. v2.0 → v7 的差异与迁移欠账

下表是 §2（目标态）与 §3（运行时现状）之间**已知的、未消除的**差异。它不是待办清单的全部，但每一条都必须在迁移前被单独处置。

| 项目 | 运行时现状（§3） | v7 目标（§2） | 影响面 | 对应 ADR |
|---|---|---|---|---|
| 命名结构 | 单层 `--lgi-*` 前缀 | L1/L2/L3 三层，组件只引用 L2/L3 | 全部样式表 | — |
| 主信号色 | `--lgi-signal: #ef4f25`，单值双用 | `signal-fill #c63214`（承字）/ `signal-mark #f24a23`（仅色块） | 主按钮、选中态、徽章 | `ADR-04` |
| 墨色 | `--lgi-ink: #111315` | `#0b0f12` | 全站文字与边框 | — |
| 排版角色 | 当前旧`--lgi-*`字号、行高、字重及字体栈 | [B唯一标准](typography.json)，按角色整体映射 | 全站排版 | ALIGN-SCALE-B取代旧ADR-02及七阶值；业务未迁移 |
| 字号下限 | 9px（`--lgi-text-calibration`） | 11px | 校准刻度、系统标签 | `ADR-03` |
| 线宽 | [primitives.md](primitives.md) 曾规定"全站只有两级线宽"（1/2px） | 4 档（1/2/3/5）+ 硬投影 6px | 分隔、Tab、信号条 | — |
| 圆角 | 0/2/4/8 | 0/4/8/pill（去掉 2px，新增 pill） | 标签、状态点 | — |
| 材料 | `--lgi-mesh-fine` / `--lgi-mesh-major` 双层点阵 | 8px 采样点阵六态 | 背景与边缘 | `ADR-08` `ADR-09` |
| 密度 | 无 | T0–T3 驱动信息量 | 全部列表与容器 | `ADR-06` |
| 深色面 | `--lgi-stream-*` 记录例外 | `M-05` 低亮传感面 | Operations/NOW | `ADR-07` |

### 迁移触发条件

在下列任一条件成立前，**不启动 token 迁移**：

1. Mog 明确授权一次以 token 迁移为唯一目标的受控事项；
2. 该事项有独立 worktree 与文件所有权，不与并行分支抢 `lids_tokens.css`、`shell.css`、`evidence_library.css`、`collection_workspace.css`；
3. 已列出全部受影响页面，并对每个页面准备了迁移前后的同视口对照证据。

### 分步顺序（授权后）

迁移必须分步，且**每一步单独可回退**。合并成一次大改会让"哪一步导致这里变丑"无法定位：

1. **加不减**：在 `lids_tokens.css` 中新增 v7 的 L1/L2/L3 三层，`--lgi-*` 全部改为指向新层的别名。此时渲染结果**逐像素不变**，Rust 校验按新的值同步更新。
2. **换值**：逐条落实 `ADR-04`（信号双角色）、`ADR-02`（字重）、`ADR-03`（字号下限）。每条一个提交，每条一次视觉对照。
3. **换引用**：把三个样式表的 `var(--lgi-*)` 改为直接引用 L2/L3，别名层保留但不再新增引用。
4. **删别名**：确认全仓无 `--lgi-*` 引用后删除别名层，更新 Rust 校验的项数与名称集合。
5. **材料与密度**：`ADR-08`/`ADR-09`/`ADR-06` 是新增能力而非替换，放在最后，各自独立事项。

任何跳步——尤其是跳过第 1 步直接改值——都会让"这次变化是别名引入的还是换值引入的"无法区分。

## 5. 语义护栏

| 领域 | 必须遵守 |
|---|---|
| Canvas | 纯白主工作台；`canvas-low` 只作结构灰。`canvas-glass` 仅浮层，不建立玻璃拟态体系。 |
| Ink | `muted` 是功能文字最低灰度；`ghost` / `text-disabled` 只作禁用文字与纯装饰，**不能承载关键数据或操作**。 |
| Signal | 品牌活跃/选中/升级；不是 danger/warning/success。承载文字只能用 `signal-fill` 一档（`ADR-04`）。 |
| Semantic | 绿=Valid/Completed，琥珀=Partial/Aging/Retrying，深红=Failed/Invalid/删除，蓝灰=信息/链接；均需文字和图形/定位双通道。 |
| Type | Sans 承担中文阅读；Mono 承担机器语义；**Evidence 只承担逐字引用的来源材料**——正文原文、评论原文、OCR/转录文本，不用于任何界面文字，否则读者无法一眼分辨「谁说的」和「系统说的」。Display 为窄体，只用于页面级强层级。可对比数字要有 `tabular-nums`。**功能文字不得低于 11px（`ADR-03`）——v7 废止了 9px 校准刻度，它在非高分屏上不可读。** |
| Mosaic | `mosaic-on-dark` / `mosaic-on-light` 只贴在实心墨色主动作或激活块的**右缘**，必须配渐隐遮罩，面积约 35%–45%，绝不覆盖文字。不得铺满、不得作页面背景、不得替换为竖条纹或随机噪点。唯一例外是 [materials.md](materials.md) 的 `M-02E`：`/collection/runtime` 的暂停／恢复白底真实动作可使用一个 `--lgi-space-2` 宽的 `mosaic-on-light` 右缘，不能外溢成白底纹理规则。它与 [materials.md](materials.md) 的 `M-02` 采样栅格是同一件事的两代写法：Mosaic 是当前运行时的落地值，`M-02` 是 v7 把它归入八格点阵家族后的规则层。 |
| Spacing | 只用 4px 基数；不得新增 13/17/29px 等孤立对齐补丁。 |
| Radius/Shadow | 默认 0/4/8 和无阴影；pill 只给纯圆元素。硬投影必须是实色偏移（`4px 4px 0`），**不得使用模糊或多层阴影**。 |
| Layout | L3 最大 1720px；L1/L2 最大 1440px；超宽屏增加外白而非拉宽正文。 |
| Motion | 只能用本表时长/缓动；不创建 137ms、430ms 等孤立值。量化位移用 `steps()`（`ADR-09`）。 |

## 6. Token 禁止项

- 禁止组件直接写六位色值，禁止新增 `blue-500` / `red-500` 通用库色。
- 禁止组件直接引用 L1 PRIMITIVE（`--ink-950` 一类）；组件只引用 L2/L3。
- 禁止 `pt`、页面自定义最大宽度、12px 以上通用圆角、Clay/霓虹/玻璃阴影，或场景另造第二套 Signal 色。
- 禁止边框使用 1.5px（1x 屏半像素模糊）；SVG 图标描边的 1.5 不受此限。
- Token 值改变是跨页面设计变更：必须在 UI Change Manifest 中标为最高影响级，列出影响页面，更新预览/静态参考、迁移记录与回退办法。
- 不得新建第二个运行时 Token 文件、页面级主题或值编辑入口。新增自动生成工具或改变单向关系，必须另开受控任务。

## 2026-10-15 · 创作工作台 V8 动作控件的受控增量

Mog 本轮明确要求按 V8 动作层级纠正工作台按钮。本条是局部增量，覆盖本控件与上文旧 Mosaic 面积/按压、hover 禁止、硬投影聚焦组合的冲突；不启动全站换值或旧页面迁移。运行时唯一声明仍为 `apps/web/src/styles/lids_tokens.css`，旧 Token 原值不改。

> **2026-10-20 更新（ALIGN-WORKBENCH-015）**：Mog 决定工作台动作按钮采用 M2。下表中关于按钮**外观**的行（`lattice-*` 的 16px 棋格与右缘 idle／hover／active 比例、`shadow-*／*-shift` 的 4px／5px／−1px／4px、`focus-*` 的隔离带加聚焦环、`font-size` 的 13px）已不是现行值，仅保留作采用前记录；现行值只读 [control-material.json](control-material.json)，由 `scripts/sync-lids-runtime.py` 映射到 `lids_tokens.css`。`fill／ink／paper` 色、`motion-*／cell-*`（忙碌四格）仍然现行。表后「只在工作台生效」一句也已过时：`ActionButton` 现同时被创作者页、证据库页和工作台使用。

| Token 家族 | 认可值与用途 |
|---|---|
| `--lgi-action-fill/ink/paper` | V8 承字主色 #c63214、墨色 #0b0f12、白色；主操作白字对比度约5.4:1 |
| `--lgi-action-lattice-* / mask` | 光/墨/危险/休眠四种16px棋格与分档遮罩；右缘idle16px、hover40%、active100% |
| `--lgi-action-shadow-* / *-shift` | 静止4px、hover阴影5px且位移−1px、primary/ink按下位移4px并收起阴影；只应用动作反馈 |
| `--lgi-action-focus-*` | 外围白色隔离带加蓝灰聚焦环，包含硬投影，不被hover或按压覆盖 |
| `--lgi-action-height/font-size/padding` | 常规动作40px高、13px字、水平16px；quiet28px高；不调整全站字号 |
| `--lgi-action-motion-* / cell-*` | 90/140ms阶梯反馈；四格800ms循环、间隔200ms；减少动态效果时停过渡与格子闪动 |

完整值由同一运行时源和共享 `ActionButton.module.css` 对照 V8 原附件维护，不另复制第二份可编辑主题。新增属性只在显式使用 ActionButton 的工作台操作生效；设置页和其他旧页面的动作继续原样，后续迁移另行确认。

V3 暖纸增量：`--lgi-reading-paper/edge/ink/selected/cover` 精确复用已认可原型的纸面、纸边、阅读文字、高亮与书脊颜色，仅工作台阅读区消费。记录见 [迁移日志](migration-log.md)。


## 2026-11-02 · B 图标参数采用

[iconography.json](iconography.json) 是已采用17枚图标的线宽、角色尺寸、透明度、反馈时长与缓动源。`sync-lids-runtime.py` 将其写入本文件同一运行镜像与唯一 `lids_tokens.css`，组件只消费 `--lgi-icon-*` 和既有语义色；不新增独立主题文件。640ms 仅为本套组合反馈的受控采用档，章节320ms及其他UI时长保持各自职责。
