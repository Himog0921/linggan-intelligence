# 性能债、代码质量与架构债治理实施计划手册

> 状态: 活跃计划
> 最后核对: 2026-12-24
> 适用范围: #780 工程治理、运行稳定性、代码质量与 #779 证据库验收衔接
> 事实来源: [复核报告](../../audits/perf-and-architecture-debt-audit-2026-12-23.md)、[主干 c18b3f4f](https://github.com/Himog0921/linggan-intelligence/commit/c18b3f4f) 与仓库现行测试
> 冲突时以谁为准: 以执行时的主干、现行契约、实测结果和用户授权为准。基线变化要记录来源，不得放宽断言凑数。

**第一批可并行推进同版重启、连接池 JIT 默认值、迁移清单校验、API SQL 和 Clippy 增量检查。** 每项独立提交、验收、回退。保留原工作包编号方便追溯，编号不表示执行顺序。下列标准均为待实施的放行条件。#780 仅修订文档。

## 1. 工作边界与实施顺序

数据库存储余量、图谱冷热读取、评论查询优化和慢请求分段观测由**独立专项**负责。四项不进入本计划的排期、实现和验收。本计划对相关模块只运行既有回归测试。证据库沿用 [#779](https://github.com/Himog0921/linggan-intelligence/pull/779) 上线后专项的实施与数据，按第 2 节核对交付，不重复开展同一实验。

| 优先级 | 工作包 | 启动条件 | 完成标志 |
|---|---|---|---|
| P1 首批 | WP-P1C 同版重启、WP-P1A JIT | 各自记录现状，独立改动 | 同版免重复构建且业务就绪。新连接默认关闭 JIT，原局部保护仍有效 |
| P1 首批 | WP-P2A 迁移校验、WP-P2B SQL 检查、WP-P2C 增量检查 | 在实施基线生成可复核清单 | 现状可通过，故意引入的退化被拒，旧库升级路径不变 |
| P1 有样本后 | WP-P1B 压缩、证据库验收 | 有压缩前后同内容对照，或已有专项候选结果 | 分别核对传输成本和证据库可操作时间，独立放行 |
| P2 | WP-P1B 超时试验、WP-P2C 分包清理 | 有请求类型与耗时分布，或对应包已有增量检查 | 超时行为可解释、可撤回。已完成清理的包保持零诊断 |
| P2 | WP-P3A、WP-P3B、WP-P3C、WP-P4B | 相关契约已有回归样本，Rust 拆分前已有增量检查 | 路由与权限、事务、状态机、编辑状态不变，按包核对收益 |
| P3 按证据启动 | WP-P4A 拆包、WP-P4C 测试快照 | 已证明编译或夹具准备是主要成本 | 等价性和端到端收益均成立才保留新方案 |

依赖按具体改动判断。P2B 先于 P3B，P2A 先于 P4C。P2C 先交付增量检查，存量清理可随 P3A、P3B、P4B 完成。前端拆分无需等 Rust 历史诊断清零。同一模块若有并行专项，先核对最新提交和职责，避免反复搬迁。

### 共同验收规则

- 每个实施 PR 说明基线与候选 SHA、范围、测试环境、命令及结果、未测项、回退步骤。运行 `bash scripts/ci-preflight.sh origin/main` 和相关工作包的验证。预检只覆盖仓库规则，不能代替业务或 PostgreSQL 证明。
- Rust 使用仓库固定工具链，前端按 `.nvmrc` 和锁文件安装。离线命令要求依赖已缓存。数据库证明使用隔离库及合成数据，确认目标测试实际执行。标有 `#[ignore]` 的用例须由专项脚本或显式选择执行。
- 维持未知值、权限、证据来源、批次各层结果、历史时点和现有错误契约。任何越权、数据丢失、错误归属或状态转换差异均停止切换。按 [AGENTS.md](../../../AGENTS.md) 执行授权规则。文档合入不授权生产写入、部署、外部采集、模型调用或不可逆操作。
- 性能数据标明硬件、数据版本、缓存状态、负载及样本数。分开报告成功样本的 P50、P95、最大值，以及全部请求中的失败数、超时和 5xx。缺测标为未验证，保留原路径。功能验收与性能验收分别记录。

## 2. P1 · #779 证据库验收衔接

采用专项已有的同版本、同领域、同数据与同负载对照。12 月 24 日五次复访中位本机 3.17 秒、公网 6.59 秒，仅作历史参照。下表是候选放行目标。

| 维度 | 如何核对 | 通过条件 |
|---|---|---|
| 数据库与接口 | 默认列表取 50+1，核对本机选页与 `GET /api/local/work-resources` 的 `compact` 投影 | 选页 P50 ≤250 ms，接口 P50 ≤1 秒 |
| 浏览器操作 | 从触发导航到正确领域的首条真实作品可选。区分首访、刷新、切回、后退，冷启动另列 | 同版本热读本机 P50 ≤3 秒、P95 ≤5 秒，公网 P50 ≤4 秒、P95 ≤6.5 秒 |
| 样本和稳定性 | 同环境、同动作，交替比较新旧版本。候选热读每组至少 30 对，生产少量抽验单列 | 候选基准无超时、5xx 或功能差异。P50 或 P95 对比旧版同时恶化超过 10% 和 100 ms 即不通过 |
| 正确性 | 覆盖 0、1、49、50、51 条及多页，同分钟、缺详情、时间未知、筛选、撤回、跨域、历史游标和写入中翻页 | 同快照逐页身份、顺序、下一游标和可见字段一致，无漏项重复。覆盖原排序对照中 1,161 篇时间差异样本或提供等价夹具 |
| 详情和返回 | 打开底稿、媒体和回复链后返回，复核 [#781](https://github.com/Himog0921/linggan-intelligence/pull/781) | 保留根评论、实际回复对象、来源、时间原文、筛选和滚动位置 |

**交付与回退**　引用专项候选提交、样本表、正确性差异和 `bash scripts/test-corpus-performance-postgres.sh` 的运行记录。可直接复用相同提交和条件下的证明。只有逻辑读块下降、整页未提速，或材料不足时均保留旧默认读取。新路径出现排序、权限或证据差异时切回旧路径并复验同组样本。证据库的放行结论不阻塞无关的治理 PR。

## 3. 运行稳定性

### WP-P1C · 同版本重启复用构建产物　P1 · PERF-04

在 [sync.sh](../../../scripts/runtime/sync.sh) 锁内判断。沿用安装固定的完整 SHA，保留换版排空许可和迁移检查。仅当当前版本、目标版本、已成功构建的版本一致，且报告列明的 7 个目标产物均可执行并能对应本次构建时跳过 Cargo。现有身份文件只有部署版本，需在构建验证成功后记录对应版本与产物清单。缺项、版本不符、构建未完成或强制重建时走原构建流程。

前端继续调用 [prepare-web.sh](../../../scripts/runtime/prepare-web.sh) 现有短 SHA 校验，避免与完整 SHA 直接比较。保留 Pi 适配器检查、迁移状态和身份刷新。读不到台账不能记成“无待迁移”。[install.sh](../../../scripts/runtime/install.sh) 新版本首次构建的停机窗口另记。

**验收**　命令替身证明同版完整产物时 Cargo 调用为 0，换版、缺件、强制重建时触发构建，失败不启动错误版本。无换版许可仍拒绝切换，禁用的 worker 保持禁用。先运行以下测试。

```sh
mkdir -p artifacts/private/ai-gen1-pr1b
python3 -B -m unittest discover -s scripts/runtime/tests
```

在代表性环境记录同版重启开始至监听、版本一致、`database.state=READY`、`readiness.state=ready` 和一次授权业务读成功的各时间点。以最后一项满足为恢复，目标小于 3 秒。单独报告升级停机时长。只有模拟结果时标记真实恢复时间未验收。

**回退**　恢复原同步构建步骤，保留固定版本与排空校验，复验同一业务读取。

### WP-P1A · 连接池 JIT 默认值　P1 · PERF-01

仅在 [共享连接初始化](../../../crates/storage-postgres/src/pool.rs)设置 `jit=off`，保留时区、连接释放处理和现有 17 处事务局部设置。本包不改默认语句超时。普通池、专用池和隔离 schema 连接分别验证默认值。若建立数据库连接的新增测试被忽略，须将其接入隔离证明并提供实际运行结果。

**验收**　原评论性能用例仍在显式开启 JIT 的四条连接上观测到 4 次目录投影、0 个 JIT 函数，归还连接后仍为调用方指定的 `on`。图谱用例仍验证 JIT 和计划模式恢复。保留原断言，另测新建连接默认关闭。

```sh
cargo test -p linggan-storage-postgres --offline --locked
bash scripts/test-comment-study-read-performance-postgres.sh
bash scripts/test-topic-map-postgres.sh
bash scripts/test-insights-postgres.sh
```

**回退**　撤回本包的默认设置并重建连接池，复跑原行为测试。任何后续局部清理必须独立提交。若已清理，先恢复局部设置并确认行为测试通过，再撤回池默认值。

### WP-P1B · 分开验收压缩与超时　PERF-02、PERF-03

**压缩 P1**　按响应大小和访问量选洞察、运营、工作台的代表性 JSON。核查已有 8 处挂载，优先补实测未压缩的大响应，保留媒体、范围请求、流式导出和已编码响应的原行为。对同内容分别请求 gzip 与 identity，记录源站与公网编码、传输字节、解压字节、首字节和总耗时。

**放行与回退**　解压内容、状态、权限及缓存语义一致，协商正确，无二次压缩。每个选定样本有实测字节收益且请求耗时无明显退化。70% 只可作为事前选定的大 JSON 样本目标。失败时撤回新增挂载，恢复 #779 原有覆盖。运行 `cargo test -p linggan-api --offline --locked`，补协商、媒体和失败响应测试。

**超时 P2**　已有耗时分布支持时，仅在普通 API 读取中试验 30 秒语句上限，保留更短的事务设置。共享池、写请求、后台作业、导出和流式请求不统一套用该值。暂不启用全局 35 秒 HTTP 截止。缺少分布时保持原配置。

**放行与回退**　隔离环境覆盖单语句超时、多语句累计、获取连接等待、取消后复用、已有短上限和后台作业未受影响。检查错误码、事务结果、连接归还及下一请求。不得引导重复提交状态未知的写入。API 与存储包测试及对应 PostgreSQL 证明通过后才扩大适用范围。异常即撤销该类读取配置，复验原上限。

## 4. 增量检查与清理

### WP-P2A · 分段迁移清单校验　P1 · ARCH-03

先校验既有注册，保留[生产执行器](../../../scripts/local-runtime.sh)。清单分别描述完整迁移 ID、执行顺序、各测试夹具包含的 SQL 和各自登记的摘要。按文件计算 SHA-256，与已登记摘要及历史台账核对。不得用刷新摘要掩盖已应用迁移被修改。生成器后续只生成必要片段。

**验收**　以下条件需要同时满足。

1. 主干快照生产注册 295 份，API 和 material 分别嵌入 276、138 份，登记 245、70 条字面摘要。新迁移按实际用途更新。删除注册、重复注册、调换 0064 或 0065 的既定顺序、篡改已登记 SQL 均被拦截。保留单独追加 0254 的浏览器配对证明和 0104 前的历史夹具。
2. 新库和幂等复跑到目标台账头。保留 0107 前置准备。从 0298 之前升级的旧库先在 0298 停下，未放行时重复执行不清理旧对象。只有执行前台账头为 0298、完成对账且获单独授权后，才能用 `LINGGAN_INSIGHTS_M4=reconciled` 放行 0299 清理，再继续到 0300。该流程在合成旧库验证。
3. 对从旧版跨到 0300 的升级，提供经验证的 0298 中间版本或明确支持的分段路径。验证同时缺 0299、0300 时启动器拒绝启动，禁止放宽检查直接越过对账。已完成 0299 的升级另测。
4. 若改执行器，先同步更新 [schema 测试](../../../scripts/test-local-runtime-schema.sh) 的分段截取、[注册检查](../../../scripts/runtime/tests/test_ai_guard.py)和两个 Rust 摘要断言。现有代码依赖字面注册格式。

```sh
node --test scripts/check-repo-invariants.test.mjs
python3 -B -m unittest discover -s scripts/runtime/tests -p test_ai_guard.py -k MigrationRegistry
cargo test -p linggan-intelligence --offline --locked --test content_understanding_executor_postgres full_schema_fixtures_record_the_actual_deep_v2_migration_digest -- --exact
cargo test -p linggan-intelligence --offline --locked --test ops_ledger_import_postgres full_schema_fixtures_record_the_actual_ops_ledger_migration_digest -- --exact
bash scripts/test-local-runtime-schema.sh
bash scripts/test-local-runtime-schema.sh --content-understanding-upgrade
```

另在已配置 `LOCAL_001_PROOF_DATABASE_URL` 的一次性隔离库中执行配对测试，确认恰好运行 1 项。

```sh
LINGGAN_COLLECTION_UPGRADE_PHASE=governance cargo test -p linggan-api --bin linggan-api --offline --locked local_web::browser_station::tests::public_browser_devices_pair_race_deliver_and_replace -- --ignored --exact
```

**回退**　仅撤回校验器或生成片段，恢复原注册格式。不得反向修改历史迁移或生产台账。

### WP-P2B · 限制 API 新增直连 SQL　P1 · ARCH-01

在[架构检查](../../../scripts/check-crate-architecture.mjs)中使用[报告第 4.1 节](../../audits/perf-and-architecture-debt-audit-2026-12-23.md)逐文件清单。主干 29 个生产文件，`query`、`query_as`、`query_scalar` 分别为 84、46、87 处，共 217 处。只统计上述显式调用。显式保留测试模块之后的生产函数，排除仅由测试加载的文件。

**验收**　`node --test scripts/check-crate-architecture.test.mjs` 和 `node scripts/check-crate-architecture.mjs` 通过。加入新文件、旧文件超额、删一处在另一文件新增、模块中段含测试、仅测试引用文件等正反例。新生产文件不得直接增加上述调用。每次迁移同步下调对应上限。纯移动在同一 PR 证明来源、去向及总量无增加。

**回退**　有误报时保留上次可核查的清单和反例，单独修复识别逻辑，避免直接抬高全局上限。

### WP-P2C · 分包 Clippy 检查　P1 建基线，P2 清存量 · ARCH-05

用报告第 4.4 节命令采集工具链一致的生产诊断。当前 319 条，其中超长函数 161 条。对比变更前后的包、诊断码、文件和所在函数，新增诊断不能由其他文件的减少抵消。先在 CI 验证人为引入新诊断时失败，再清理 worker 8 条和 API 55 条，随后按模块处理 evidence、intelligence 各 128 条。

**分包放行**　以下为各包清理完成时的零诊断命令。治理期间分别报告现有诊断与新增诊断。worker、API 只有二进制目标。`--no-deps` 用于分包阶段，避免依赖包存量提前阻断。

```sh
cargo clippy -p linggan-worker --bins --no-deps --offline --locked -- -D warnings
cargo clippy -p linggan-api --bins --no-deps --offline --locked -- -D warnings
cargo clippy -p linggan-evidence --lib --no-deps --offline --locked -- -D warnings
cargo clippy -p linggan-intelligence --lib --no-deps --offline --locked -- -D warnings
```

6 条 `result_large_err` 优先评估传递小型状态码和错误原因，在 HTTP 边界生成原响应。逐个对照实际状态与 JSON，不统一装箱。超长函数按业务职责拆分，避免新增宽泛豁免。全仓清理后运行 `cargo clippy --workspace --lib --bins --offline --locked -- -D warnings`。继续保留 `node scripts/check-insights-clippy.mjs` 的全目标测试覆盖。

**回退**　按模块回退行为变化并重新生成可解释的差异，保留已通过的独立检查。不得修改工作区 `deny` 来消除报错。

## 5. 按职责重构

### WP-P3A · API 路由与状态拆分　P2 · ARCH-04

先记录真实方法、路径、访问范围和典型响应。分批提取健康状态、静态资源、错误转换、中间件和共享状态。保留顶层装配和守卫顺序。已有模块能承载的职责优先复用。

**验收与回退**　运行 `cargo test -p linggan-api --offline --locked`，覆盖动态注册、未登录、越权、正常、无库、旧前端产物及错误响应。方法、路径、权限、状态码和响应结构无意外差异。路由调用点数量和单文件行数只作参考。差异无法解释时回退对应模块。

### WP-P3B · 鉴权和台账 SQL 下沉　P2 · ARCH-01、ARCH-04

先确定事务和权限规则的唯一维护模块。按用例分别迁移鉴权组 68 处与 `ops_native_api` 35 处。HTTP 层保留 Cookie、Header、输入和状态码映射，跨表校验与写入的事务边界保持完整。避免先搬入大包再立即搬出。

**验收与回退**　运行 `cargo test -p linggan-api --offline --locked`、`bash scripts/test-ops-ledger-postgres.sh` 和变更涉及的鉴权隔离测试。证明会话撤销、成员权限、重复提交、写入失败回滚与响应等价。按当前快照全部迁移后预计剩 114 处，以实际清单为准。即使降至零，移除 sqlx 前还要检查 `Transaction`、`sqlx::Error` 等类型依赖。按用例恢复原实现及其清单，禁止双写。

### WP-P3C · 前端按需加载和局部容错　P2 · PERF-05、ARCH-04、ARCH-06

[engine.tsx](../../../apps/web/src/pages/topics/engine.tsx) 同步创建对话框工厂，还使用导出和分析函数。先将这些同步依赖与渲染分开，再按实际打开的弹窗延迟加载。总览与工作台按交互边界拆分。复用 [MaterialDeskLoadBoundary](../../../apps/web/src/app/PageLoadFailure.tsx) 已有的编辑保护语义，逐个覆盖高影响面板，遵守中文提示和 LIDS。只处理已确认失效的配置引用。

**验收与回退**　执行以下检查并注入加载失败、渲染失败和重试。未打开弹窗时不下载其专属实现，首屏所需 JS 总传输量下降，首个可操作时间不退化。首次打开、关闭、焦点恢复、草稿、滚动与错误隔离通过。单个 chunk 变小不足以放行。按弹窗恢复同步加载或撤回新边界，保留原编辑器保护。

```sh
npm --prefix apps/web run typecheck
npm --prefix apps/web run lint
npm --prefix apps/web run test
npm --prefix apps/web run lids:check
npm --prefix apps/web run build
```

### WP-P4B · evidence 状态机拆分　P2 · ARCH-04、ARCH-05

在采集控制、授权链、派发、租约中每次选择一个职责，保留现有事务、状态转换、重放和失败语义。先为改动处补行为测试，再分离读投影、决策和写入。

**验收与回退**　运行 `cargo test -p linggan-evidence --offline --locked`、`node scripts/check-state-machines.mjs` 和相关的 `bash scripts/test-collection-dispatch-sequence-postgres.sh`、`bash scripts/test-collection-single-run-postgres.sh`。正常路径、拒绝条件、租约过期和重复提交结果一致，目标模块诊断无新增。按职责回退，禁止通过修改状态枚举适配重构。

## 6. 需要收益证明的候选项

### WP-P4A · 拆包与占位包　P3 · ARCH-02

保留 `domain` 及其纯领域依赖约束，有真实共享规则再扩充。`observation` 先核对 workspace、依赖、脚本与文档，无消费者时再单独移除。大型包先选一个边界清晰的用例，记录相同工具链、缓存和改动下的增量编译与最终链接耗时。无需预先确定拆包数量。

**验收与回退**　`cargo metadata --offline --locked --format-version 1`、架构检查、相关测试通过，无新增依赖环。对同一代表性修改重复计时并提交前后数据。若构建收益不可复现且职责没有简化，保留原包结构。移除包时同步校正规则和锁文件。

### WP-P4C · 夹具快照评估　P3 · PERF-05

分别计量容器启动、建 schema、加载具体夹具、业务测试和新库全量复跑。只在夹具加载占主要耗时且 P2A 通过后试验快照。快照仅用于测试，由干净隔离库生成，并保留完整增量升级证明。

**验收与回退**　同一提交、相同夹具比较结构、约束、种子、摘要、台账、历史截面和业务结果，全量与快照路径差异为零，重复运行的测试总耗时有稳定改善。沿用 P2A 的新库、幂等和旧库升级测试。无收益或发现漂移即改回完整夹具，生产迁移历史保持不变。

## 7. 交付记录

每项提交填写一行。没有实际结果时使用“未验证”，避免将实施计划、模拟验证和线上验收混写。

| 工作包与提交 | 基线、环境与样本 | 正确性和失败情况 | 性能或诊断变化 | 验收结论与依据 | 回退版本与复验结果 |
|---|---|---|---|---|---|
| 待实施 | 未验证 | 未验证 | 未验证 | 未放行 | 未验证 |
