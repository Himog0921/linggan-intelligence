# Intelligence CLI 手册维护

[团队与权限中的 CLI 使用手册](https://intelligence.lingganboom.fun/cli) 是唯一的用户说明。它与管理员页使用同一个构建产物。命令行授权仍从本人发起的配对链接进入，分发手册时请使用不带片段的链接。

## 每次迭代 CLI 都要同步手册

1. 修改命令、技能、安装或权限规则时，在同一提交核对并更新 `apps/web/cli-guide/render.py` 中的操作步骤、预览与费用、问题排查、命令说明和技能对应关系。新增命令或技能必须补上中文说明。
2. 在仓库根目录执行 `python3 -B apps/web/cli-guide/sync.py --update`。脚本编译工作区的 lgi，读取版本、capabilities、每条命令的 --help 和已安装技能目录清单。将更新的 `apps/web/cli-guide/catalog.json` 一起提交。勿手改摘要值。
3. 执行 `python3 -B apps/web/cli-guide/sync.py --check`。此检查已纳入预检与网页构建。目录过期、缺少命令说明或技能映射都会阻止发布。
4. 验证团队手册和 /cli 的内容一致，检查手机版、复制、搜索、关键词预览和下载。配对链接不得自动提交。另行在隔离环境检查管理员授权与撤权。生产写入、外部采集与模型调用遵守项目授权要求。

手册内容和样式维护在 `apps/web/cli-guide`。网页构建时从版本化目录生成手册，交互脚本由 Vite 单独发布，遵守登录页的内容安全策略。不要另写安装说明页或提交真实研究样例。
