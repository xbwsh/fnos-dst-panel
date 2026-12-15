# 04  飞牛原生 FPK 设计

[返回总览](../README.md) · [架构](01-architecture.md) · [交付计划](03-roadmap.md)

## 1. 安装体验

首要产物为一个面向飞牛 fnOS 的原生 .fpk。服主在应用中心手动安装，从桌面打开中文面板。安装包包含 Rust 可执行文件、前端和生命周期脚本。游戏文件由应用内的独立任务准备，安装向导不阻塞等待游戏或 Mod 下载。暂不要求 Docker、SSH、系统级 Rust、Node.js 或用户自己配置 screen。

先按 x86_64 NAS 规划。应用包架构标记拟用 platform=x86，启动前再确认 64 位环境。实际设备架构、fnOS 版本、可执行挂载、SteamCMD 的 32 位运行库需求及 Klei 专服依赖均需真机核验。Rust 二进制能启动不能证明游戏能启动。若仅缺 SteamCMD 能力，保留导入已有合法专服副本和诊断入口。未经验证不声明 ARM 支持。

## 2. 包目录草案

```text
packaging/fnos/
  manifest                    应用 ID、显示名、版本、平台、入口、端口、维护者
  ICON.PNG / ICON_256.PNG     应用中心图标
  config/
    privilege                 专用应用身份
    resource                  共享目录与资源声明
  wizard/
    install / config          后续可选的数据位置和开机策略
    upgrade / uninstall       维护提示、备份确认、数据去留
  cmd/
    main                      start、stop、status
    install_init / install_callback
    config_init / config_callback
    upgrade_init / upgrade_callback
    uninstall_init / uninstall_callback
  app/
    bin/panel                 内嵌管理网页
    bin/daemon                专服管理与诊断
    ui/config                 飞牛桌面入口
    ui/images/                桌面图标
    licenses/                 随包组件许可说明
```

目录是打包工作树示意。采用 fnpack 当前模板生成后再填内容。应用 ID 在首个长期使用的包发布前确定并保持稳定。source 拟为 thirdparty。desktop_applaunchname 与 ui/config 的入口 ID 对齐。管理入口接入[飞牛统一网关](https://developer.fnnas.com/docs/core-concepts/gateway-registration/)，使用 /app/dstpanel 和 app.sock，不配置独立端口。

## 3. 向导和文件管理器

| 用户动作 | 设计 |
|---|---|
| 安装 | 确认应用安装空间。默认不自动开服。安装完成后允许进入诊断页 |
| 用户身份 | 由飞牛统一登录，管理接口核验网关 UID 和管理员角色。无需面板口令 |
| 配置 | 只改应用内部选项。涉及停服时提前提示维护窗口 |
| 文件导入 | 通过授权目录 inbox 投递存档或 Mod，检查后复制到私有区。保留来源文件，拒绝覆盖原开发目录 |
| 备份导出 | 在 exports 提供脱敏包、校验文件和版本清单。导出路径在飞牛文件管理器可见，提醒另存独立副本 |
| 排障 | 显示应用版本、守护进程、游戏构建、目录可写性、磁盘、端口、补丁状态。生成去令牌和密码的诊断包 |

建议用 config/privilege 的 package 身份运行。脚本只调用固定应用程序，配置通过受限文件传递，避免凭据出现在进程参数。共享目录授权限于导入导出。默认不扫描整台 NAS，不要求特权容器或 Docker socket。需验证同一应用身份下游戏与控制数据的可访问性，首版只面向可信服主及可信 Mod，不承诺多租户隔离。

使用 TRIM_APPDEST 放程序和 UI，TRIM_PKGETC 放应用配置，TRIM_PKGVAR 放持久化运行数据，TRIM_PKGTMP 放可重建临时文件。详细目录见[架构第 3 节](01-architecture.md)。不写死 /vol1。共享目录通过 config/resource 和真机实际授权解析。包升级不得把游戏重新安装到程序目录。

## 4. 应用生命周期

| 飞牛操作 | 处理顺序 | 检查点 |
|---|---|---|
| 安装 | 检查架构、空间和配置 → 创建私有目录 → 初始化数据库 → 核对网关注册 | 无网络时仍能进入面板。重复执行不影响飞牛账号和存档 |
| start | 验证 PID 和 socket → 启动 daemon → 等待本机握手 → 启动 panel → 恢复允许自启的房间 | 连续调用只产生一组服务。异常退出的房间先标记待检查 |
| status | 检查两个服务身份和响应，不启动下载或游戏 | 所有房间已停也可显示应用运行中。游戏异常在面板单独报告 |
| stop | 禁止新写任务 → 等待关键文件操作到安全点 → 通知玩家 → 先洞穴后地面正常停服 → 关闭服务 | 停止预算需实测。超时保留诊断；无法确保优雅关闭时提前要求在面板完成维护 |
| 升级 | 进入维护 → 备份两库、配置和存档 → 安装新程序 → 迁移并验证 → 恢复原运行集合 | fnOS 可能在升级脚本前先停应用，停服意图须提前持久化。迁移失败则停留在维护状态，按匹配版本恢复程序和数据 |
| 卸载 | 提示导出并验证备份 → 关服 → 依用户选择处理应用数据 | 提供保留数据的推荐流程。绝不依赖卸载后私有目录仍存在。禁止删除用户导入原件和外部备份 |
| 重装 | 识别可用的历史数据或导入独立备份 → 校验版本 → 重新绑定令牌 → 试启动 | 先做副本，验证旧档可进服和地洞互通后再切换 |

必须将“自动启动应用”和“自动启动房间”分开。应用中心停止的是整个应用，关闭浏览器不会关服。意外断电后先检查未完成写入、备份与进程归属，再决定是否允许自启。

## 5. 网络与发布

管理网页复用飞牛访问域名与端口。游戏、分片和 Steam 相关端口由房间配置生成清单，列明协议、用途、绑定地址和冲突对象。内部通信端口只供本机分片使用。面板校验通过后仍要做真实玩家入服测试。飞牛远程访问网页和外网玩家可连接游戏分开验收。默认不修改路由器或暴露管理端口。

构建流水线建议为前端类型检查与构建 → Rust 测试及发行构建 → 检查动态依赖、脚本权限和换行 → 用 fnpack build 生成包 → 在测试 NAS 手动安装、升级、卸载与重装 → 生成 SHA-256、兼容矩阵和变更记录。开发测试包与正式签名包分离，签名材料不入库。应用中心公开上架另行评估。

## 6. 参考依据与待核对项

官方开发站本次未能直接读取。以下为指向原始页面的中文文档镜像，实际开发前用目标系统和官方 fnpack 模板复核。

- [应用框架与生命周期](https://github.com/ckcoding/fnnas-docs/blob/main/docs/core-concepts/framework.md) 和 [路径环境变量](https://github.com/ckcoding/fnnas-docs/blob/main/docs/core-concepts/environment-variables.md) 用于核对目录和脚本。
- [Manifest](https://github.com/ckcoding/fnnas-docs/blob/main/docs/core-concepts/manifest.md) 用于核对架构、桌面入口、端口与系统版本。
- [权限](https://github.com/ckcoding/fnnas-docs/blob/main/docs/core-concepts/privilege.md) 和 [资源](https://github.com/ckcoding/fnnas-docs/blob/main/docs/core-concepts/resource.md) 用于核对应用用户和共享目录。
- [fnpack](https://github.com/ckcoding/fnnas-docs/blob/main/docs/cli/fnpack.md) 用于核对构建和签名流程。
