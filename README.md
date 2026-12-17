# 饥荒联机版开服管理

面向飞牛 fnOS x86_64 的非官方开服面板。使用 Rust、Vue 3 与 TypeScript，直接从飞牛管理员桌面进入，无需 Docker。

新建房间默认每 3 小时备份一次，保留最近 24 份定时备份。升级保留已有房间的计划。可在[存档管理](docs/Backups.md)中调整计划、锁定重要备份、校验文件并查看空间占用。

可在[大厅查询](docs/Lobby.md)按名称搜索 Steam 公开房间。房间卡片的「查大厅」会自动带入房间名。玩家只读链接默认关闭，开启后在可信局域网内使用 HTTP TCP 18977，玩家无需飞牛账号即可查询。

## 用法

1. 在飞牛应用中心手动安装自行构建的 FPK。测试包没有可信签名，请核对源码和构建环境。
2. 从「安装与更新」安装 [SteamCMD](docs/SteamCMD.md) 和 [饥荒联机版专服](docs/Game.md)。
3. [获取 Klei 服务器令牌](docs/Rooms.md#如何获取服务器令牌)，新建房间并配置地面和洞穴。建议先设置房间密码，备份存档后再更新。
4. 在运行概览启动房间，查看[玩家、日志和房间状态](docs/Rooms.md)。加密房间的直连指令包含密码，只发给受邀玩家。请通过 HTTPS 管理。

可在[模组管理](docs/Mods.md)中搜索、下载和批量更新 Steam 创意工坊模组，每个房间的地面和洞穴共用模组与参数。可在[配置预览](docs/Rooms.md#管理世界预设)中将两个世界的改动保存为预设，供其他房间使用。

从[网络优化](docs/Mods.md#网络设置与诊断)检测 Steam 物品详情和关键词 API，管理自动选路、DNS 来源、代理及定时检查。名称搜索和排行需要 Steam Web API Key，按 ID 查询和下载无需密钥。

在[性能中心](docs/Performance.md)查看地面与洞穴的 CPU、内存、模拟速度、实体数量及玩家人数。遇到缺失读数时，可展开各世界的「采样诊断」。

## 从源码构建

在 Linux x86_64 上准备 Rust stable、musl-tools（含 musl-gcc）、make、Node.js 22.12 或更新版本、npm、Python 3.11 和飞牛 fnpack。确保 fnpack 在 PATH 中，或设置 FNPACK 指向其路径。构建脚本联网下载并校验所需的 Debian 运行库。

~~~sh
rustup target add x86_64-unknown-linux-musl
npm --prefix frontend ci
python3 scripts/build.py
python3 scripts/verify.py dist/dstpanel.fpk
~~~

前端改动请参阅[设计规范](docs/Design.md)。在干净源码目录执行以下检查，无需安装 fnpack。模组库测试需要 Node.js 22.18 或更新版本。持续集成使用 Node.js 24，在 Git 导出的源码包中执行同一组检查。

~~~sh
npm --prefix frontend ci
npm --prefix frontend run build
node tests/steam-ui.mjs
node tests/performance.mjs
node tests/mod-library.mjs
cargo test --workspace --locked --target x86_64-unknown-linux-musl -- --test-threads=1
~~~

## 组件与致谢

- 参数解析使用 [mlua](https://github.com/mlua-rs/mlua) 和内置的 Lua 5.1。编译时需要可为 Linux musl 目标生成代码的 C 编译器。
- 房间可选原版 Lua、JIT2 或 [StarveJIT](https://github.com/f1sherb0y/StarveJIT)。StarveJIT 由 f1sherb0y 开发。两种加速引擎独立安装、更新，按房间互斥加载。
- 可选的 [DontStarveLuaJIT2](https://github.com/fesily/DontStarveLuaJIT2) 由 fesil 开发，详见[配置和兼容性说明](docs/LuaJIT.md)。使用「璇儿」时可选择 StarveJIT 或原版 Lua。面板仅对 JIT2 保留该模组的冲突检查。
- 感谢 [DMP](https://github.com/miracleEverywhere/dst-management-platform-api) 和 [DMP-Web](https://github.com/miracleEverywhere/dst-management-platform-web) 提供功能设计参考。
- 仓库采用独立的应用和分类图标，不含游戏美术、专服、SteamCMD、LuaJIT 二进制或任何个人房间数据。世界设置表由 scripts/world_options.py 从本地游戏文件提取配置项。第三方软件与游戏内容的权利归各自权利人。

自研代码采用 [MIT 许可](LICENSE)。维护者 关东 · [问题反馈](https://github.com/xbwsh/fnos-dst-panel/issues)
