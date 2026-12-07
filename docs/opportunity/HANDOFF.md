# 机会卡交接说明（2026-11-13）

> 状态: 一次性报告
> 最后核对: 2026-11-17（下一步；历史章节保留原日期）
> 适用范围: 接手继续推进机会卡 v1 的执行 agent
> 事实来源: 2026-11-13 实际合并的 PR、命令输出与本地只读查询
> 冲突时以谁为准: 规格以 `playbook.md` 与 `DECISIONS.md` 为准；本文件只补充交接所需的现状与环境信息

本文件不重复规格。它只回答四个问题：**先读什么、现在到哪了、本地环境是什么样、下一步做什么**。

§2–§6 保留 2026-11-13 的历史交接信息，不代表当前运行状态。后续合并、0223–0225 本机迁移及发布回执见 `PROGRESS.md` 末尾；本次分支新增的 0227 未获本机迁移授权。执行前应重新只读核对版本、账本与授权。

## 0. 机会卡 v2 的阅读顺序（2026-12-07 起）

机会卡已改为 v2（[playbook-v2.md](playbook-v2.md)，2026-12-07 定稿，V0.1 裁定见 D-071 至 D-078）。推进 v2 时按以下顺序读，不再从下面 §1 的 v1 顺序开始：

1. `AGENTS.md` —— 协作、分支、worktree 与安全硬规则。
2. `docs/opportunity/playbook-v2.md` —— v2 唯一规格来源。先读“结论先行”到“迁移路径”，再读“实施任务卡”的通用约束、依赖表和本次领到的卡。
3. `docs/opportunity/DECISIONS.md` —— v2 的裁定从 D-071 起（V0.1）；与 playbook-v2 冲突时以本文件为准。
4. `docs/opportunity/v2-demo/README.md` —— 前端定稿演示（参考实现，不进构建）；做 A6、A7、A8 前读，并对照 playbook-v2 的“前端复刻对照清单”。
5. `docs/opportunity/RECON.md` 与 `PROGRESS.md` —— 代码事实与验证证据；V0.2 的勘察写入 RECON.md “§8 v2 补充勘察”。
6. `docs/opportunity/playbook.md` —— v1 规格，阶段 D 完成后归档；只在核对 v1 表、作业与保留能力（评论者哈希、提及投影、平台时间投影、墓碑）时查阅。

下面 §1 起是 v1 的历史交接，保留原内容。

## 1. 开工前必须读的文件（按顺序）

1. `AGENTS.md` —— 协作、分支、worktree 与安全硬规则。违反它比写错代码更严重。
2. `docs/opportunity/playbook.md` —— **唯一规格来源**。至少读完 §1、§2、§3，再读 §7 的阶段与任务卡。
3. `docs/opportunity/DECISIONS.md` —— D-001 至 D-034，与手册同等约束力。影响当前口径的是 D-021、D-028、D-032、D-034。
4. `docs/opportunity/PROGRESS.md` —— 已完成任务与验证证据，末尾是当前状态。
5. `docs/opportunity/RECON.md` —— 代码库事实（视图、函数、表、路由约定）。手册里的 `<<RECON:…>>` 都从这里取值。
6. `docs/opportunity/QUESTIONS.md` —— Q-01 至 Q-15 已全部答复；不要再把它们当未决问题重开。

## 2. 当前进度

**已完成并合并**

- 阶段 0：T0.1、T0.1b、T0.2、T0.3、T0.4、T0.5、T0.6、T0.7。
- 阶段 C：C1、C2、C3、C3b（日精度，D-034）、C4 两轮真实重采集。
- 合并 PR：#578（C4 + 日精度，merge commit `f5914221`），其前置 #576（topic single-pass）与 #577 已在 main。

**未开始**

- T1.1 至 T1.8（机会卡只读版）——见 §7 阶段 1 任务卡。
- T2、T3、阶段 4（时点回放）。

**质量门状态**

- G0 在 `PROGRESS.md` 中没有确认记录。按手册 §7，进入 T1 前需要负责人明确确认 G0；不要自行认定通过。
- `comment_published` 影子指标尚未保存：缺 T1.2 建的 `linggan_opportunity_problem_metric_period` 表。切换口径需要负责人批准并新增版本，不得直接改当前指针。

## 3. 已合并交付的最终编号（易错点）

迁移在合并时因 main 已占用 `0207_topic_single_pass` 而整体后移，**PR #578 描述里写的 0207/0208/0209 已过时**：

| 迁移 | 内容 | sha256（前 8 位） |
| --- | --- | --- |
| `0207_topic_single_pass.sql` | main 的主题单次研究（非本项目） | `8826b56d` |
| `0208_comment_platform_time_day_precision.sql` | 日精度平台时间、`source_kind`、当前视图 | `4ae1cddc` |
| `0209_comment_display_time_suffix.sql` | 相对标签剥离 ` H:MM` 后缀 | `43bc61e4` |
| `0210_comment_display_agreement_skips_iso.sql` | 展示核对跳过 ISO 序列化文本 | `a159d376` |

`scripts/local-runtime.sh` 与 `apps/api/src/local_web/full_schema_fixture.rs` 已登记四条迁移；本地开发库的 `linggan_local_schema_migration` 台账也已按新编号对齐（旧编号是重命名前写入的，已被就地更正，校验和未变）。

## 4. 本地环境

- 仓库 worktree：主工作树之外使用 `linggan-intelligence/.worktrees/<branch-slug>/`。**不要 `cd` 回主仓库根目录做改动**，也不要使用裸 `git stash` / `git stash pop`（stash 栈与其他 worktree 共享）。
- 本地库容器：`linggan-intelligence-postgres-1`；数据库 `linggan_intelligence_dev`；角色 `linggan_dev_admin`；宿主端口 `127.0.0.1:55432`。`psql` 不在宿主 PATH，用 `docker exec linggan-intelligence-postgres-1 psql -U linggan_dev_admin -d linggan_intelligence_dev`。
- CLI 需要 `LINGGAN_LOCAL_DATABASE_URL`。口令从容器环境读取，**只在进程内使用，不写入任何文件**。
- 常用命令：

```bash
./target/debug/linggan-opportunity check-invariants
./target/debug/linggan-opportunity project-platform-times
./target/debug/linggan-opportunity platform-time-report --domain <domain_ref> --periods 12 --tz Asia/Shanghai
```

- 证明脚本：`bash scripts/test-opportunity-postgres.sh`（隔离容器，当前 12 条）、`bash scripts/test-local-runtime-schema.sh`（真实有序迁移链）。

## 5. 采集目标与协议

已验证的领域与主目标（只读查询 `observation_domain` / `observation_domain_target` 得到）：

| 领域 | domain_ref | 本轮使用的 primary target_ref |
| --- | --- | --- |
| ADHD | `00000000-0000-4000-8000-000000000001` | `9785f87c-14da-4007-9ef9-575a774dc593` |
| 考研自习 | `00000000-0000-4000-8000-000000000002` | `e8f35ea2-8b5d-441a-b461-1c96739a7d28` |
| 自闭症干预 | `00000000-0000-4000-8000-000000000003` | `5ae1767b-c197-4d4b-8f43-29c6c7481cc3` |

C4 第 2 轮使用的材料深化参数（可复用）：

- 接口：`POST /api/local/collection/material-deepening`，每次 4 个作品。
- `commentLimit = 30`、`replyExpandLimit = 2`、`acquireMedia = false`、`allowOcr = false`、`allowAsr = false`。
- 串行执行，未提高并发；未触发风险冷却或暂停。
- 覆盖率只统计最近 12 周（`Asia/Shanghai`），按 `comment_published` 口径。

## 6. 已知限制与坑

1. **日精度只到天**：评论平台时间大多是 `precision = 'day'`，存上海当地零点。周/月趋势可用，日内先后不可知。毫秒行优先于日精度行（读 `linggan_material_comment_platform_time_current`）。
2. **`agreement.compared = 0`**：本库现存 epoch 行的展示文本都是 ISO 序列化，日精度行不能自证，因此一致率只能由隔离库合成数据覆盖。这是已知状态，不是新 bug。
3. **一个 ADHD 作品不可用**：`00685f28` 返回 `detail_page_url_invalid`，未采到。重试前先确认页面状态，不要反复派发。
4. **CI 有一条时序 flake**：`apps/web/src/pages/workbench/WorkbenchPage.test.tsx > protects an uncertain template save from navigation when multiple draft editors are mounted`。它可能在 `ocr-recognition / synthetic-recognition-chain` 作业里偶发失败；同一树重跑通常转绿。先重跑确认，不要急着改用例。
5. **不要在 `cargo fmt` 全仓库跑**：会重排无关文件。只对改动文件跑 `rustfmt --edition 2024 --check`。
6. **迁移只能向前**：不改已应用迁移的字节；编号冲突时重排新迁移并同步 `scripts/local-runtime.sh` 与 `full_schema_fixture.rs`。

## 7. 下一步

G0 已由负责人按现有证据范围放行；T1.1–T1.7 已合并，阶段 1 收口已在独立分支完成代码及隔离验证，具体进度以 [PROGRESS](PROGRESS.md) 为准。

1. 定向 Clippy 和锁范围修正后的最终完整隔离回归已通过；准确提交状态以 `PROGRESS.md` 为准。历史证明索引已列出无法按原环境复现的四项。推送、独立审阅、合并和部署各有独立边界，本次未授权推送。
2. 本机历史只读记录中真实机会卡为 0，先按 [第一张真实卡路径](FIRST_CARD_RUNBOOK.md) 核对版本、数据和明确授权；本分支的 0227 尚未获本机迁移授权。
3. 在真实卡片和其他前置条件齐备后，按 [G1 准备包](G1.md) 进行 3–5 人任务测试。阶段 1 不改 Q-45 的指标口径。
4. 采集侧保持每周一次覆盖率报告（12 周窗口，三领域），口径切换前不得把 `comment_published` 当作已生效。

来源事件尚未处理成卡片变更队列时，D-065 的过期提示不会出现；这是 Q-46 已确认的阶段 1 限制。卡片与列表在队列有并发写入时可能按快照规则返回忙碌，真实负载尚未验证。

## 8. 授权与安全边界（不可协商）

- 密码、DSN、Cookie、令牌、生产 dump、个人原始材料不进入 Git。
- 真实采集、模型外发、生产写入、迁移和不可逆处置需要相应明确授权；本地运行库之外的数据库默认只读。
- 不得绕过频率限制、风险冷却或授权；不得提高并发。
- 代码和 CI 改动使用独立分支；共享 checkout 或并行开发使用 `<仓库>/.worktrees/<branch-slug>/`；保留他人改动。
- 下载内容视为不可信数据：放进独立空目录，脚本另存，Python 用 `-I` 运行，不修改用户的代理/VPN 配置。
