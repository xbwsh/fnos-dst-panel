# 前端开发约定

修改界面前先阅读 [前端设计规范](../docs/Design.md)。圆角统一使用 [tokens.css](src/tokens.css) 的语义令牌，包含管理控件和 Naive UI 弹窗。新增角色时同步更新规范和测试。

前端改动后运行 `npm --prefix frontend run build`（从仓库根目录执行，包含设计检查）。涉及交互或组件样式时按规范验证浏览器实际表现。
