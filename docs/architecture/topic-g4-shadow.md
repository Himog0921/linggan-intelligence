# Topic G4 旁路排序

> 状态: 权威当前
> 最后核对: 2026-12-12
> 适用范围: Topic G4 旁路索引、回执、运行和验证
> 事实来源: 旁路命令、服务代码、迁移 0285 与 PR #715
> 冲突时以谁为准: 当前代码和数据库约束

主题归属继续把原顺序的完整目录交给现有判读器。G4 读取已接纳的作者和评论归属窗口，为每条证据信号计算其在完整目录中的排名。排名用于对照和人工复核，正式归并由人工确认。当前结论与 36 条样本的证据见 [PR #715 §12.22](https://github.com/Himog0921/linggan-intelligence/blob/e0f91a04be4d0c8838261a76f8c7e9231f32accf/docs/plans/active/topic-assignment-split-001.md)。

## 无人值守运行

本地发布安装 `com.linggan-intelligence.topic-g4-shadow`。启用后的独立进程监听 PostgreSQL 的待处理通知。正式作者或评论归属结果写入、主题定义发布、主题绑定时，在同一事务更新对应领域的待处理代数。通知只唤醒处理进程，数据库中的代数保留待办。处理完成只确认先前读到的代数，期间新提交的工作仍待处理。进程启动和随后每小时复查一次漏项。暂时失败留待 15 分钟后重试。无人值守每轮最多处理 ADHD 的 4 个窗口，启动或发布继续使用既有扫描起点。初次安装默认禁用，发布保留已有启用状态。

macOS 上 G4 使用固定 WeMM 快照与 BF16，加载时直接将权重放到 MPS。启动条件包括正常内存压力、至少 55% 的可用比例和最多 2 GiB 已用交换空间。独立模型进程设有 6 GiB MPS 分配上限。运行中如果内存压力持续升高或新增 512 MiB 交换空间，当前模型进程退出，未完成项留在队列。上线前需要证明真实模型加载和文本排名均可在上述限制内完成。

同一台生产 Mac 上，独立 G4 不宜重复加载正式 AI 执行器已经驻留的 WeMM。生产候选可在正式执行器配置 `LINGGAN_G4_SHARED_DOMAIN`，沿用既有扫描起点并关闭独立 G4 服务。共享模式使用同一个 WeMM 实例、相同快照和精度。仅当正式任务和定义向量工作均空闲、系统内存压力正常时尝试处理；每轮最多一个窗口，每次借用最多编码一条。模型未加载或已被正式工作占用时保留待办。此模式默认关闭。可先单独启用 `LINGGAN_G4_SHARED_CANARY=1`：它只尝试从已驻留的模型编码一条合成文本，记录版本、向量维度和内存数据，验收阶段暂停实际 G4 队列处理。若同时配置共享领域及 `LINGGAN_G4_ACTIVATION_FILE`，验收通过后仍须等操作方验证主机额外内存、正式链路响应和迁移状态，并在受保护的运行目录建立启用文件，随后才开始处理队列。正式执行器在这一步无需重启。

旁路沿用正式服务的数据库和 `$LINGGAN_SUPPORT_DIR/media`。媒体根目录不可用时，本轮在写入前退出，下轮继续检查。部署排空期间会同时停掉旁路任务。日志位于 `$LINGGAN_SUPPORT_DIR/runtime-logs` 中的 `topic-g4-shadow.out.log` 和 `topic-g4-shadow.err.log`。

首次启用前先安装配置，再运行以下两条命令。若需切回早于旁路服务发布的版本，先用 `launchctl bootout "gui/$(id -u)/com.linggan-intelligence.topic-g4-shadow"` 停止此任务，再运行旧版安装器。

```bash
launchctl enable "gui/$(id -u)/com.linggan-intelligence.topic-g4-shadow"
launchctl bootstrap "gui/$(id -u)" "$HOME/Library/LaunchAgents/com.linggan-intelligence.topic-g4-shadow.plist"
```

## 手动验证

先在目标本地库应用常规迁移，再使用仓库的 WeMM 本地运行时。命令使用 `LINGGAN_LOCAL_DATABASE_URL`，连接限制为本机回环地址。默认读状态，不启动 WeMM。显式计算由选定的领域、全局和执行器开关控制，正常归属进程独立运行。

```bash
cargo build --locked -p linggan-worker --bin linggan-topic-g4-shadow
export LINGGAN_LOCAL_MEDIA_ROOT="${LINGGAN_SUPPORT_DIR:-$HOME/Library/Application Support/Linggan Intelligence}/media"
./target/debug/linggan-topic-g4-shadow --domain "$domain_ref"
./target/debug/linggan-topic-g4-shadow --domain "$domain_ref" --since 2026-12-12T00:00:00+08:00 --apply
./target/debug/linggan-topic-g4-shadow --domain "$domain_ref" --since 2026-12-12T00:00:00+08:00 --apply --watch
./target/debug/linggan-topic-g4-shadow --domain "$domain_ref" --receipt "$window_ref"
```

`--apply` 每轮补至多 4 项定义向量，信号编码也以 4 条为一批。随后按结果接纳时间处理至多 8 个窗口。可用 `--limit` 缩小窗口批量。手动持续模式在每轮后间隔一分钟，按 Ctrl-C 停止。时间范围建议写明 UTC 偏移，方便按同一时间点复跑。常规发布构建提供 `target/release/linggan-topic-g4-shadow`。

## 读数与故障定位

状态返回当前目录版本集合的指纹及缺向量数。每轮输出还记录旁路总耗时（毫秒）、写入量和新增回执的窗口 ID。窗口统计覆盖指定时间后按现行合批协议接纳的作者和评论归属结果。早于迁移 0276 的旧窗口没有现行派发记录，不在回放范围。已排名数量是归档计数，单条查询会重新检查目录和来源。排名回执包含精确主题和定义版本、余弦相似度以及已接纳主题的名次。缺少已接纳匹配时该名次为 `null`，相似度不可作为归属正确性的标签。

| 状态 | 含义 |
| --- | --- |
| `ranked` | 当前仍可查看完整的旁路排名 |
| `indexing` | 定义索引仍在补齐，完整排名待算 |
| `empty_catalog` | 当前领域没有合格定义 |
| `catalog_changed` | 当前目录与原窗口的版本集合有差异，原排名不可用 |
| `source_unavailable` / `source_changed` | 来源不可再用，或无法还原与派发时一致的信号 |
| `input_rejected` / `definition_input_rejected` | WeMM 拒绝信号或定义文本 |
| `encoder_unavailable` / `encoder_revision_mismatch` | 本地模型暂不可用，或版本与固定版本不符，待运行时恢复 |
| `not_observed` | 没有找到该领域、窗口和版本组合的回执 |

标题、定义正文和纳入条件生成定义向量，按定义 ID、模型 revision、编码版本和文本哈希复用。旁路只保存定义向量与排名回执。原始证据和信号向量不进入旁路表。目录缺项时等下轮补齐，暂时性编码失败保留待处理窗口。运行时明确拒绝信号会留下拒绝回执。停掉旁路进程即可暂停计算，已保存的回执继续受来源和目录检查约束。
