use clap::{Parser, Subcommand};
use uuid::Uuid;
#[derive(Parser)]
#[command(
    name = "lgi",
    version,
    about = "灵感 Intelligence · 观察、采集与作品研究",
    subcommand_required = true
)]
pub struct Args {
    #[arg(long, global = true, help = "服务地址，也可设置 LGI_SERVER")]
    pub server: Option<String>,
    #[arg(long, global = true, help = "返回机器可读回执")]
    pub json: bool,
    #[arg(long, global = true, help = "唯一领域名或 UUID")]
    pub domain: Option<String>,
    #[command(subcommand)]
    pub cmd: Cmd,
}
#[derive(Subcommand)]
pub enum Cmd {
    /// 安装智能助手技能并通过浏览器登录
    Setup {
        #[arg(long)]
        skip_login: bool,
        #[arg(long)]
        no_open: bool,
    },
    /// 通过网页确认授权
    Login {
        #[arg(long)]
        no_open: bool,
    },
    /// 查看登录身份、默认领域与研究授权
    Whoami,
    /// 为当前账号设置默认领域
    Use { domain_name: String },
    /// 预览或采集单篇笔记
    Collect(Quick),
    /// 登记作者或关键词，不启动巡检
    Watch {
        #[arg(conflicts_with = "keyword", required_unless_present = "keyword")]
        creator: Option<String>,
        #[arg(short = 'k', long)]
        keyword: Option<String>,
        #[command(flatten)]
        mode: Apply,
    },
    /// 查看本领域最近一次单篇任务
    Result,

    /// 只读检查身份、服务、工位、媒体和本机研究环境
    Doctor {
        /// 默认检查采集，research 检查助手研究环境
        #[arg(long="for", default_value="collect", value_parser=["targets","collect","research"])]
        intent: String,
    },
    /// 查看本机命令与影响范围
    Capabilities {
        #[arg(long)]
        command: Option<String>,
    },
    /// 登录、查看身份或退出
    #[command(subcommand)]
    Auth(Auth),
    /// 查看领域
    #[command(subcommand)]
    Domains(Domains),
    /// 运行状态
    #[command(subcommand)]
    System(System),
    /// 观察目标
    #[command(subcommand)]
    Targets(Targets),
    /// 单独管理目标的巡检规则
    #[command(subcommand)]
    Patrol(Patrol),
    /// 按领域采集关键词并核对本人批次，长期建档仅管理员可用
    #[command(subcommand)]
    Keywords(Keywords),
    /// 使用当前智能助手和项目提示词研究一篇或多篇已入库笔记
    #[command(subcommand)]
    Research(Research),
    /// 查询洞察的每日发现、研究进展与原文证据
    #[command(subcommand)]
    Discovery(Discovery),
    /// 检查正式站版本和升级方式，不安装
    Update,
    /// 读取历史内容理解回执和研究报告
    #[command(subcommand)]
    Batch(Batch),
    /// 从助手研究或历史 L1 提取跨篇证据，核对需求聚类、内容机会和选题
    #[command(subcommand)]
    Insights(Insights),
    /// 采集或读取指定笔记
    #[command(subcommand)]
    Works(Works),
    /// 作品内容理解
    #[command(subcommand)]
    L1(L1),
    /// 查询或接续研究任务
    #[command(subcommand)]
    Jobs(Jobs),
    /// 搜索作品标题和评论
    Search {
        query: String,
        #[arg(long = "type", default_value = "works,comments")]
        kinds: String,
        #[command(flatten)]
        page: Page,
    },
    /// 查询评论原声
    #[command(subcommand)]
    Comments(Comments),
    /// 发布台账
    #[command(subcommand)]
    Ops(Ops),
}
#[derive(clap::Args)]
pub struct Quick {
    #[arg(conflicts_with_all=["stdin","clipboard"],required_unless_present_any=["stdin","clipboard"])]
    pub link: Option<String>,
    #[arg(long, conflicts_with = "clipboard")]
    pub stdin: bool,
    #[arg(long)]
    pub clipboard: bool,
    #[arg(long)]
    pub add_author: bool,
    #[command(flatten)]
    pub submit: Submit,
}
#[derive(clap::Args)]
pub struct Apply {
    #[arg(long, help = "执行已授权的动作")]
    pub apply: bool,
    #[arg(long, conflicts_with = "apply", help = "仅预览（默认）")]
    pub dry_run: bool,
    #[arg(long)]
    /// 重试时沿用原请求编号
    pub request_id: Option<Uuid>,
}
#[derive(clap::Args)]
pub struct Submit {
    #[command(flatten)]
    pub mode: Apply,
    #[arg(long, requires = "apply")]
    /// 等待任务完成，超时不会取消任务
    pub wait: bool,
    #[arg(long, default_value = "15m")]
    pub timeout: String,
}
#[derive(clap::Args)]
pub struct Page {
    #[arg(long,default_value_t=20,value_parser=clap::value_parser!(i64).range(1..=100))]
    pub limit: i64,
    #[arg(long)]
    pub cursor: Option<String>,
}
#[derive(Subcommand)]
pub enum Auth {
    Login {
        /// 兼容旧版终端密码登录
        #[arg(long)]
        password: bool,
        #[arg(long)]
        no_open: bool,
        #[arg(long)]
        email: Option<String>,
        #[arg(long)]
        password_stdin: bool,
    },
    Status,
    Logout,
}
#[derive(Subcommand)]
pub enum Domains {
    List,
}
#[derive(Subcommand)]
pub enum System {
    Status,
}
#[derive(Subcommand)]
pub enum Targets {
    Add {
        #[arg(long, conflicts_with = "keyword", required_unless_present = "keyword")]
        /// 作者 ID、主页链接或作者分享文案
        creator: Option<String>,
        #[arg(long)]
        /// 长期观察的关键词，不会开启巡检
        keyword: Option<String>,
        #[command(flatten)]
        mode: Apply,
    },
    List,
    Show {
        target: Uuid,
    },
}
#[derive(Subcommand)]
pub enum Patrol {
    List {
        target: Uuid,
    },
    Enable {
        target: Uuid,
        #[arg(long, default_value = "24h")]
        every: String,
        #[arg(long)]
        ranking: Option<String>,
        #[command(flatten)]
        mode: Apply,
    },
    Pause {
        target: Uuid,
        #[arg(long)]
        rule: Uuid,
        #[command(flatten)]
        mode: Apply,
    },
    Resume {
        target: Uuid,
        #[arg(long)]
        rule: Uuid,
        #[command(flatten)]
        mode: Apply,
    },
}
#[derive(Subcommand)]
pub enum Keywords {
    /// 按一个临时关键词采一批，不登记目标或开启巡检
    Collect {
        keyword: String,
        #[arg(long, value_parser=clap::value_parser!(u16).range(1..=200))]
        limit: u16,
        #[arg(long, default_value="comprehensive", value_parser=["comprehensive","latest","most-liked","most-collected","most-commented"])]
        sort: String,
        #[arg(long, default_value="none", value_parser=["none","sample-30","all-public"])]
        comments: String,
        #[command(flatten)]
        mode: Apply,
    },
    /// 为已登记的关键词建立历史档案，或只补缺口
    Archive {
        target: Uuid,
        #[arg(long)]
        gaps: bool,
        #[command(flatten)]
        mode: Apply,
    },
    /// 按请求编号查回单次任务，仅管理员可用 --archive 查历史建档
    Receipt {
        request: Uuid,
        #[arg(long)]
        archive: bool,
    },
    /// 查回采集任务状态
    Status { run: Uuid },
    /// 分页读取本次作品与缺口
    Works {
        run: Uuid,
        #[arg(long, default_value_t=1, value_parser=clap::value_parser!(u32).range(1..=1000000))]
        page: u32,
    },
}
#[derive(Subcommand)]
pub enum Works {
    /// 按证据库口径检索，包含没有评论的作品（管理员）
    Find {
        query: String,
        #[arg(long)]
        cursor: Option<String>,
    },
    /// 读取作者、发布时间和互动数据（研究员限本人批次作品）
    Metadata {
        work: Uuid,
        #[arg(long)]
        as_of: Option<String>,
    },
    /// 仅采集一篇，可从标准输入接收手机分享文案
    Collect {
        #[arg(conflicts_with_all=["stdin","work"],required_unless_present_any=["stdin","work"])]
        /// 一条完整笔记链接或含分享短链的文字
        link: Option<String>,
        #[arg(long, conflicts_with = "work")]
        /// 从标准输入读取分享原文
        stdin: bool,
        #[arg(long)]
        /// 已入库的作品编号
        work: Option<Uuid>,
        #[arg(long)]
        /// 核对后登记作者，不自动开启巡检
        add_author: bool,
        #[arg(long)]
        /// 要求本轮重新采集详情
        refresh: bool,
        #[command(flatten)]
        submit: Submit,
    },
    List {
        #[command(flatten)]
        page: Page,
    },
    Show {
        /// 已入库的作品编号
        work: Uuid,
    },
    Dossier {
        /// 已入库的作品编号
        work: Uuid,
        #[arg(long,value_parser=["json","markdown"],default_value="json")]
        format: String,
    },
}
#[derive(Subcommand)]
pub enum L1 {
    Show {
        /// 已入库的作品编号
        work: Uuid,
        #[arg(long)]
        request: Option<Uuid>,
    },
}
#[derive(Subcommand)]
pub enum Jobs {
    List {
        #[arg(long, default_value_t = 10)]
        limit: u32,
    },
    Show {
        #[arg(required_unless_present = "request_id", conflicts_with = "request_id")]
        job: Option<Uuid>,
        #[arg(long)]
        /// 重试时沿用原请求编号
        request_id: Option<Uuid>,
    },
    Wait {
        job: Uuid,
        #[arg(long, default_value = "15m")]
        timeout: String,
    },
    Resume {
        job: Uuid,
        #[arg(long)]
        /// 从标准输入读取分享原文
        stdin: bool,
        #[command(flatten)]
        submit: Submit,
    },
}
#[derive(Subcommand)]
pub enum Comments {
    Search {
        query: String,
        #[arg(long)]
        /// 已入库的作品编号
        work: Option<Uuid>,
        #[arg(long)]
        min_likes: Option<u32>,
        #[arg(long,value_parser=["likes","recent"])]
        sort: Option<String>,
        #[command(flatten)]
        page: Page,
    },
}
#[derive(Subcommand)]
pub enum Ops {
    Publications {
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: Option<String>,
        #[arg(long, default_value_t = 1)]
        page: u32,
    },
}

#[derive(Subcommand)]
pub enum Batch {
    /// 从作品编号、采集任务或关键词计划生成本地预览，不调用模型
    Plan(BatchPlan),
    /// 查询原回执并更新本地进度，不会提交新任务
    Status {
        plan: std::path::PathBuf,
        #[arg(long)]
        wait: bool,
        #[arg(long, default_value = "15m")]
        timeout: String,
    },
    /// 按原研究编号读取结果，可导出 Excel，不会发起研究
    Report {
        plan: std::path::PathBuf,
        #[arg(long)]
        out: Option<std::path::PathBuf>,
    },
}

#[derive(clap::Args)]
#[command(group(clap::ArgGroup::new("source").required(true).args(["batch","work","run"])))]
pub struct BatchPlan {
    /// 已完成的关键词计划文件
    #[arg(long)]
    pub batch: Option<std::path::PathBuf>,
    /// 采集任务编号，可重复
    #[arg(long)]
    pub run: Vec<Uuid>,
    /// 已入库作品编号，可重复
    #[arg(long)]
    pub work: Vec<Uuid>,
    /// 按输入顺序，或按收藏、点赞、评论数降序。未知指标不参排
    #[arg(long,default_value="input",value_parser=["input","collects","likes","comments"])]
    pub sort: String,
    /// 跨词去重后的总篇数上限
    #[arg(long,value_parser=clap::value_parser!(u32).range(1..))]
    pub top: Option<u32>,
    #[arg(long)]
    pub out: std::path::PathBuf,
}

#[derive(Subcommand)]
pub enum Insights {
    /// 按研究计划只读取卡。已有 batch report --json 回执可加 --from-report 离线处理
    Prepare {
        source: std::path::PathBuf,
        #[arg(long)]
        from_report: bool,
        /// 保存给 lgi-insights 使用的证据材料 JSON
        #[arg(long)]
        out: std::path::PathBuf,
    },
    /// 本地核对 lgi-insights 归纳稿，按独立作品数汇总，可导出 Excel
    Build {
        sample: std::path::PathBuf,
        #[arg(long)]
        analysis: std::path::PathBuf,
        /// 最多推荐几条选题，不影响需求与机会清单
        #[arg(long,value_parser=clap::value_parser!(u32).range(1..))]
        top: Option<u32>,
        #[arg(long)]
        out: Option<std::path::PathBuf>,
    },
}

#[derive(Subcommand)]
pub enum Research {
    /// 离线查看项目提示词及助手交付格式
    Prompt {
        #[arg(long, default_value="l1", value_parser=["l1","tasks","comments","signals"])]
        method: String,
    },
    /// 读取获授权的材料，单篇或批量生成本地研究包，默认复用有效历史 L1
    Prepare {
        #[command(flatten)]
        selection: BatchPlan,
        #[arg(long, default_value="l1", value_parser=["l1","tasks","comments","signals"])]
        method: String,
        /// 跳过历史卡，按本次材料重新交给当前助手
        #[arg(long)]
        fresh: bool,
        /// 每篇最多读取的评论条数，仅评论类任务使用
        #[arg(long, default_value_t=20, value_parser=clap::value_parser!(u32).range(1..=100))]
        comment_limit: u32,
        /// 按同账号、领域、方法及材料版本复用本机报告
        #[arg(long, conflicts_with = "fresh")]
        reuse: Option<std::path::PathBuf>,
    },
    /// 核对材料包和已有答卷，列出尚未完成的作品
    Status {
        packet: std::path::PathBuf,
        #[arg(long)]
        answers: Option<std::path::PathBuf>,
    },
    /// 验证当前助手提交的原文引用，保存本机研究报告和可选的 Excel
    Finish {
        packet: std::path::PathBuf,
        #[arg(long)]
        answers: Option<std::path::PathBuf>,
        #[arg(long)]
        out: std::path::PathBuf,
        #[arg(long)]
        excel: Option<std::path::PathBuf>,
    },
}
#[derive(Subcommand)]
pub enum Discovery {
    /// 在指定领域筛选外部作品，可按互动或发布时间排序
    List {
        #[command(flatten)]
        page: Page,
        #[arg(long)]
        query: Option<String>,
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: Option<String>,
        #[arg(long,value_parser=["available","observation_only","missing","stale","restricted"])]
        state: Option<String>,
        #[arg(long,default_value="event",value_parser=["event","published","collect_count","like_count","comment_count"])]
        sort: String,
    },
    /// 读取洞察研究卡、材料缺口和进度，使用发现列表的 profile_ref
    Brief {
        profile: Uuid,
        #[arg(long)]
        evaluation: Option<Uuid>,
    },
    /// 按卡片版本查看某条证据
    Evidence {
        profile: Uuid,
        evidence: Uuid,
        #[arg(long)]
        revision: String,
    },
}
