# 首批性能与架构治理 PR 复审及合并建议

> 状态: 一次性报告
> 最后核对: 2026-12-24
> 适用范围: #780 文档与 #782–#786 五个实施 PR 的修订和验收
> 事实来源: [实施计划手册](../plans/active/perf-and-architecture-debt-remediation-2026-12-23.md)、下表所列提交及工作流、[复验摘录](perf-and-architecture-debt-first-batch-evidence-2026-12-24.txt)
> 冲突时以谁为准: 以相应提交的代码和可复现结果为准。修订后按新提交复验，表中结果仅描述复审时点。

2026-12-24 · 主干 `c18b3f4f` · macOS 本地复验 · Node 24.13.0 · Rust 1.95.0 · 隔离 PostgreSQL 16

**建议先合 #780。** 同版重启和连接池改动可分别完成验证，三项门禁都要先补反例。#780 的工作包编号与交付顺序已经分开，JIT 回退顺序已写清。#779 证据库直接引用独立专项结果。另行处理的四项数据库性能工作不在本次排期内。

截至 2026-12-24 15:58（北京时间），六项均未合并。#780 的结果对应发布本报告前的文档提交。

| PR | 复核提交 | Delivery | 建议 |
|---|---|---|---|
| [#780](https://github.com/Himog0921/linggan-intelligence/pull/780) | `03f89505` | [通过](https://github.com/Himog0921/linggan-intelligence/actions/runs/51532591324) | 可先合文档 |
| [#782](https://github.com/Himog0921/linggan-intelligence/pull/782) | `21c75448` | [通过](https://github.com/Himog0921/linggan-intelligence/actions/runs/51533712295) | 修复构建时间后合入 |
| [#783](https://github.com/Himog0921/linggan-intelligence/pull/783) | `e3cf126c` | [通过](https://github.com/Himog0921/linggan-intelligence/actions/runs/51534489715) | 补生产入口反例后合入 |
| [#784](https://github.com/Himog0921/linggan-intelligence/pull/784) | `7ef2a49e` | [进行中](https://github.com/Himog0921/linggan-intelligence/actions/runs/51538123931) | 先修主干测试并重跑完整证明 |
| [#785](https://github.com/Himog0921/linggan-intelligence/pull/785) | `61436c67` | [进行中](https://github.com/Himog0921/linggan-intelligence/actions/runs/51538398830) | 阻塞，保护历史迁移 |
| [#786](https://github.com/Himog0921/linggan-intelligence/pull/786) | `f095d9c2` | [Clippy 已失败](https://github.com/Himog0921/linggan-intelligence/actions/runs/51538708576) | 阻塞，修复 Linux 失败、覆盖与诊断归属 |

## Standards · 工程规范

按 [AGENTS.md 的 Domain Truthfulness](https://github.com/Himog0921/linggan-intelligence/blob/c18b3f4f/AGENTS.md#domain-truthfulness) 核对证据和身份字段，另标注维护建议。

1. **P1 · #785 的历史记录可以被同批改写。** [校验器](https://github.com/Himog0921/linggan-intelligence/blob/61436c67686a8a7491b10c9242e019cc30e2a24b/scripts/check-migration-manifest.mjs#L122-L145)只比较当前清单和工作树，[初始化命令](https://github.com/Himog0921/linggan-intelligence/blob/61436c67686a8a7491b10c9242e019cc30e2a24b/scripts/check-migration-manifest.mjs#L252-L265)能覆盖已有清单。在临时副本给 `0039_comment_research.sql` 追加一行注释，第一次检查按预期拒绝。执行 `node scripts/check-migration-manifest.mjs --write-initial-manifest` 后，完整预检通过了 72 项 Node 和 3 项 Python 测试。[旧库执行器](https://github.com/Himog0921/linggan-intelligence/blob/61436c67686a8a7491b10c9242e019cc30e2a24b/scripts/local-runtime.sh#L304-L317)仍会因历史摘要不同而拒绝继续。当前 295 项中有 50 项没有这两套夹具的独立字面摘要。该 PR 本身没有修改旧 SQL。
2. **P2 · #782 复用旧产物时改写构建时间。** [跳过构建分支](https://github.com/Himog0921/linggan-intelligence/blob/21c75448fbaf4878878ebac23a9e0052b19fcd0e/scripts/runtime/sync.sh#L193-L204)仍进入[身份文件写入](https://github.com/Himog0921/linggan-intelligence/blob/21c75448fbaf4878878ebac23a9e0052b19fcd0e/scripts/runtime/sync.sh#L242-L251)。实测 Cargo 调用为 0 次，构建清单记录 07:52:09 UTC，身份文件写成 07:52:12 UTC。版本号正确，现场排查会把重启时间当成构建时间。建议两条路径都读取已验证清单的 `builtAt`，继续刷新迁移头。补同版本连续两次启动的断言。
3. **P3 · #782 维护建议。** [七个构建目标和摘要处理](https://github.com/Himog0921/linggan-intelligence/blob/21c75448fbaf4878878ebac23a9e0052b19fcd0e/scripts/runtime/sync.sh#L120-L220)存在重复。后续用同一份目标列表驱动构建和校验，避免某个目标只更新一边。此项不阻塞合并。

#784 保留了时区、连接释放处理和原有局部 JIT 设置。没有发现这个改动引入新的失败。隔离验证的覆盖范围见下文。

## Spec · 手册验收缺口

以 [#780 实施手册](https://github.com/Himog0921/linggan-intelligence/blob/03f89505a203dc198b36e4e93117fcb6c70a6010/docs/plans/active/perf-and-architecture-debt-remediation-2026-12-23.md) 为验收依据。

1. **P1 · #785，WP-P2A 第 95–101 行。** “不得用刷新摘要掩盖已应用迁移被修改。” CI 应从合并基点取已登记 ID、顺序和摘要，初次引入清单时用基点执行器注册及 SQL 计算。初始化应拒绝覆盖已有清单。补“旧 SQL 和清单同时修改仍失败、合法新增通过”的反例。另将 API 夹具 `0001` 的 `include_str!` 注释掉，[解析器](https://github.com/Himog0921/linggan-intelligence/blob/61436c67686a8a7491b10c9242e019cc30e2a24b/scripts/check-migration-manifest.mjs#L31-L65)仍返回零错误，应排除注释，补回归测试。手册还要求“已完成 0299 的升级另测”。现有[分段证明](https://github.com/Himog0921/linggan-intelligence/blob/61436c67686a8a7491b10c9242e019cc30e2a24b/scripts/test-local-runtime-schema.sh#L158-L163)起点是 0298，需补以 0299 为初始台账头、仅追加 0300 并幂等复跑的合成库记录。保留同时缺 0299、0300 时拒绝启动的测试。
2. **P1 · #786，WP-P2C 第 131 行。** “对比变更前后的包、诊断码、文件和所在函数”。[Clippy 步骤](https://github.com/Himog0921/linggan-intelligence/blob/f095d9c2aada5a48661e83fe91d4f7c39cb1f0f0/.github/workflows/ai-gen1-foundation.yml#L67-L71)依赖 [Delivery 的 ai 路由](https://github.com/Himog0921/linggan-intelligence/blob/f095d9c2aada5a48661e83fe91d4f7c39cb1f0f0/.github/workflows/delivery.yml#L59-L62)。将已跟踪的 675 个 `apps/*/src` 和 `crates/*/src` 下 Rust 文件分别传给 `selectSuites([path])`，35 个路径单独修改时不会选中 ai，包括 API 的 `main.rs` 和 evidence 的 `material_admission.rs`。主干推送才全跑会错过合并前拦截。建议单独选择工作区 Clippy 并纳入 Delivery gate，覆盖 Rust 源码、Cargo 配置、工具链和检查脚本。用此前漏选的路径加入诊断，验证 PR 阶段必跑且失败，移除后通过。

   **远程 CI 已实际失败。** [Ubuntu 作业日志](https://github.com/Himog0921/linggan-intelligence/actions/runs/51538708576/job/159282316867)显示基线 319、实测 320、新增 1。额外一条为 [apps/cli/src/client.rs 第 181 行](https://github.com/Himog0921/linggan-intelligence/blob/f095d9c2aada5a48661e83fe91d4f7c39cb1f0f0/apps/cli/src/client.rs#L175-L184) 的 `clippy::needless_return`。主干已有该语句，编译条件为非 macOS，本地 macOS 不编译该分支。建议先把此处改为以 `Err(...)` 收尾的表达式，保留原错误语义，两端复跑。避免直接把全局上限抬到 320。

   [函数归属算法](https://github.com/Himog0921/linggan-intelligence/blob/f095d9c2aada5a48661e83fe91d4f7c39cb1f0f0/scripts/check-workspace-clippy.mjs#L21-L35)向上找最近的函数名。[第 204、210 行两个结构体](https://github.com/Himog0921/linggan-intelligence/blob/f095d9c2aada5a48661e83fe91d4f7c39cb1f0f0/apps/api/src/local_web/collection_control_rule_view.rs#L197-L213)被算进了第 200 行已经结束的函数。基线将三条 `dead_code` 合成一个键。按真实作用域归属，模块项独立计数，复核后重建基线并验证跨作用域增减不能抵消。
3. **P2 · #783，WP-P2B 第 125 行。** “新生产文件不得直接增加上述调用。” [模块发现](https://github.com/Himog0921/linggan-intelligence/blob/e3cf126cac85a24fc9edb8823727c06dcd97e3b0/scripts/check-crate-architecture.mjs#L221-L254)只从 main 和 lib 出发。用 `mod outer { pub mod child; }` 加载 `src/outer/child.rs`，或单独创建 `src/bin/new_tool.rs`，各放一处显式查询，两次都统计为 0 且无错误。普通 `mod child;` 对照能正确拒绝。补齐 Cargo 生产入口和内联模块目录，保留测试专用文件排除。当前计数与手册一致，29 个文件共 217 处，三类分别 84、46、87。迁出调用时同步下调对应文件上限。

### 两项尚待验收

- **#784 · WP-P1A 第 68–79 行。** 使用同一组隔离库测试，主干和 PR 各 6 通过、3 失败，失败名称与断言一致。[候选读取](https://github.com/Himog0921/linggan-intelligence/blob/7ef2a49efa78ccde9081be626a7a0b1651c01bdc/crates/intelligence/src/ai_foundation/topic_research_automation/candidates.sql#L42-L47)和[研究点读取](https://github.com/Himog0921/linggan-intelligence/blob/7ef2a49efa78ccde9081be626a7a0b1651c01bdc/crates/intelligence/src/ai_foundation/topic_research_automation/research_points_candidates.sql#L26-L35)要求 `primary`。仅把 [topic_tests.rs](https://github.com/Himog0921/linggan-intelligence/blob/7ef2a49efa78ccde9081be626a7a0b1651c01bdc/crates/intelligence/src/ai_foundation/content_understanding/topic_tests.rs) 第 323、447、990 行第二领域的正例由 `reference` 改为 `primary`，原断言全部保留，同组 9/9 通过。建议独立测试 PR 补正例和 `reference` 不入选的反例，再让 #784 同步主干，重跑完整 `bash scripts/test-topic-map-postgres.sh`。本次只复跑其中的失败组。Insights 完整脚本通过来自 PR 描述，本地未重复执行。
- **#782 · WP-P1C 第 55–62 行。** 模拟测试能证实跳过构建和失败回退。代表性环境的恢复用时仍未验收。计时从同版重启开始，直到监听、版本一致、`database.state=READY`、`readiness.state=ready` 和授权业务读取全部满足，目标小于 3 秒。升级停机另记。

## 合并顺序与复验

1. 先合文档 #780。#782 修时间字段、#784 的上游测试修复、三个门禁补漏可以并行。每项更新后按新提交复验。
2. #782 修复后可先合，实际恢复时间单列。#784 在完整证明通过后独立合入。#783 的两条反例均正确拒绝后可单独合入。
3. #785 先合，再让 #786 同步主干。两支对 `scripts/ci-preflight.sh` 第 20 行有实际冲突，保留迁移校验命令和两个新增测试文件。对最终提交再跑预检和远程 Delivery。
4. #786 生效后下一批先清 worker 的 8 条诊断，执行 `cargo clippy -p linggan-worker --bins --no-deps --offline --locked -- -D warnings`，并下调基线。#783 生效后再分批迁出 API SQL。首批门禁尚未能可靠拦截新增问题，暂缓大规模拆包。

每项修订请在对应 PR 留下新提交 SHA、反例修复前后的结果、完整验证命令与 CI 链接、未测项和回退步骤。#784 另附测试修复 PR 链接。#782 未实测时保留“真实恢复用时未验收”。

## 复验范围

- 在临时副本按各自合并基点检查差异并组合六项改动，手动保留冲突双方的测试。组合版预检 76 项 Node、3 项 Python 通过，运行时模拟 42/42 通过，工作区 Clippy 的基线与实测同为 319，新增 0。该结果只适用于临时组合版本。
- #784 的存储包测试通过。在隔离 PostgreSQL 实跑 `bash scripts/test-comment-study-read-performance-postgres.sh`，8 组共 33/33 通过，`catalog_calls=4`、`jit_functions=0`、`pool_default=on`，普通池、专用池和隔离 schema 默认关闭 JIT 的新增测试实际执行。
- [本地复验摘录](perf-and-architecture-debt-first-batch-evidence-2026-12-24.txt)保留失败用例、对照实验、路由漏选路径与测试输出。验证仅使用本地临时副本和隔离数据库，未访问生产库或部署机。

**两轴汇总**　Standards 共 3 项，最重要的是 #785 的历史摘要可被重写。Spec 共 3 组缺口，优先处理 #785 历史校验和 #786 合并前漏检，另有 #784、#782 两项验收待补。两轴有交叉。
