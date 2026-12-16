# 浏览器插件的独立使用和工位联动

## 入口

- `src/popup/App.jsx` 根据活动页面显示可用操作，读取本机计数并打开数据面板。页面内的媒体选择框在弹窗关闭后继续工作。
- `src/content/index.js` 将手动操作映射到对应的平台控制器。小红书和抖音共用 `ButtonGroup.jsx`、`ActionDialog.jsx`、`collectionFields.js`、`MediaDownloadDialog.jsx` 及 `TaskControlBar.jsx`。搜索筛选和每次可采集的上限由平台决定。
- `src/dashboard/index.jsx` 是数据面板的 React 入口。`src/dashboard/App.jsx` 管理浏览、筛选、选择、下载和导出。`src/dashboard/utils.js` 分开定义表格列与导出列，调整页面列顺序时保留导出字段。
- `src/linggan/background.js` 是扩展后台，负责本机存储和工位任务。独立采集默认保存在浏览器。正式版手动采集留在本机，本机版可额外开启交付。已派发任务按服务端授权执行。

## 核验边界

抖音的评论区仅能证实已加载的评论。使用页面内容时保留作品与父评论标识，并把来源和范围写入记录。主页列表摘要不提供完整正文、原图或未观测到的互动数。状态栏区分失败、停止和正常结束。查看工位执行结果时还需核对服务端回执。

本机面板的删除与清空只作用于本机记录。回归测试在独立浏览器配置中进行，禁止用工作账号的历史数据做删除测试。
