# 01  整体架构和接口

[返回总览](../README.md) · [功能模块](02-features.md) · [开发计划](03-roadmap.md)

## 1. 进程与部署边界

一个[飞牛原生 FPK](04-fnos.md) 在 NAS 上管理一对 panel 和 daemon。房间对应一个 Cluster，分片对应一个独立游戏进程。常用的 Master、Caves 只是默认目录名。业务模型允许一个主分片和零到多个从分片。

```mermaid
flowchart TB
  OS["飞牛应用中心 · cmd/main"] -->|生命周期| D
  OS -->|生命周期| P
  UI["飞牛桌面入口 · Vue 3"] --> GATE["fnOS 统一网关"]
  GATE -->|app.sock| P["panel · 身份检查、权限、请求校验"]
  P --> A[("panel.db<br/>用户、授权、访问审计")]
  P <-->|本机 Unix socket| D["daemon · Tokio<br/>任务编排、进程、日志、恢复"]
  D --> DB[("state.db<br/>房间、版本、操作、运行记录")]
  D --> F["配置与备份 · 专服安装副本"]
  D --> S["SteamCMD · 安装与下载"]
  D --> M["房间 A · 地面"]
  D --> C["房间 A · 洞穴"]
  D --> B["房间 B · 地面"]
  M <-->|分片通信| C
  G["游戏客户端"] -->|游戏端口| M
  G -->|游戏端口| C
```

- **panel** 内嵌前端，负责浏览器权限、请求校验和事件转发。不能直接写游戏目录。更新 panel 时 daemon 和 DST 保持运行。面板恢复后先读取快照，再按序号续订。
- **daemon** 独占游戏状态库和受管目录。检查本机调用者及允许的操作，保存操作者、任务和结果。长操作由 daemon 执行，浏览器关闭不取消已提交的备份或启动。
- **进程管理** 首选 Tokio 直接启动专服，持续排空标准输出和错误流，保留控制台输入并监听退出。阶段 0 验证无终端模式能否稳定执行控制台命令。若失败，先用独立的 screen 适配器保留原型能力。统一实现启动、探测、发预定义命令、停服和等待退出。
- **重启承诺** 首版只保证 panel 独立重启不影响游戏。飞牛应用中心停用或升级整个 FPK 时安排维护窗口，先关服再退出。重启后比对 PID、进程起始时间、可执行路径和分片参数。原管道无法重建时降为只读，提示维护重启。身份不明时禁止误杀和重复启动。若未来需要 daemon 热升级，再独立拆出分片监护进程。

## 2. 建议代码组织

```text
Cargo.toml                 Cargo Workspace
crates/
  panel/                   Axum、认证、REST、SSE、静态资源
  daemon/                  本机通信、进程监管、调度器、操作恢复
  domain/                  房间规则、状态聚合、版本及操作模型
  dst/                     专服目录、配置、日志解析、控制台协议
  storage/                 分库迁移、SQLx 查询、文件提交与备份
  protocol/                跨进程请求、事件、错误码、协议版本
web/                       Vue 3、TypeScript、Naive UI
tests/                     模拟专服、故障样本、端到端测试
packaging/fnos/            原生 FPK 元数据、向导、脚本、入口及打包检查
docs/                      设计、决策、验收证据
```

domain 不依赖 HTTP、SQL 或进程。SteamCMD、Workshop、运行时和备份先作为 daemon 内模块，按测试与复用需要再拆包。前端只依赖 HTTP 合同。使用 tracing 串联 request_id、operation_id、room_id、shard_id、run_id。

## 3. 数据和文件所有权

| 对象 | 关键内容 | 约束 |
|---|---|---|
| Room / Shard | 稳定 ID、目录键、显示名、主从角色、启用状态 | 显示名可改，目录键稳定。启用房间必须恰有一个主分片 |
| PortReservation | 主机、绑定地址、协议、端口、用途、归属 | 校验游戏、分片和 Steam 相关端口，覆盖通配地址冲突，启动前再检查实际占用 |
| ConfigRevision | 房间、父版本、内容摘要、期望版、已应用版 | 运行记录另外保存启动时使用的版本，区分待应用与待重启 |
| Installation / Runtime | 游戏构建号、安装副本、补丁版本及校验值 | 原版和补丁版独立。正在使用的安装不得原地更新 |
| ModSet | 来源、Workshop ID 或本地摘要、配置、目标分片 | 安装集合取并集，各分片独立启用。只声明可实际恢复的版本 |
| Operation / Step | 请求键、参数摘要、执行人、阶段、子任务结果、时间 | 同一作用域内重复键返回原任务，键相同但内容不同则拒绝 |
| Run / Observation | 进程身份、日志起点、退出原因、实际 VM、JIT、就绪证据 | 一次启动一条 Run，旧日志不能证明本轮已就绪 |
| Backup | 来源版本、文件清单、校验值、大小、验证状态 | 记录备份覆盖范围，区分已打包和已试恢复 |
| User / Grant / Audit | 用户、角色、房间范围、操作摘要与结果 | panel.db 只保存飞牛 UID 与业务权限映射，daemon 记录操作事实，按任务 ID 关联 |

飞牛应用目录由生命周期脚本从环境变量解析后传入 Rust。数据库放应用私有目录，两个服务分别写自己的库。两个进程使用同一应用身份，模块分工不构成操作系统级隔离。

```text
$TRIM_PKGVAR/panel/         panel.db、业务授权与审计
$TRIM_PKGTMP/run/           Unix socket、PID 文件，启动时校验并重建
$TRIM_PKGVAR/state/         state.db、配置历史、操作记录
$TRIM_PKGVAR/installs/<id>/ 游戏安装、副本和运行时
$TRIM_PKGVAR/rooms/<room>/  Cluster、分片配置、存档、日志
$TRIM_PKGVAR/mods/          Workshop 缓存、本地测试快照
$TRIM_PKGVAR/staging/       受控暂存区，替换前核对目标文件系统
授权共享目录/exports/        用户可见的备份，另做独立副本
```

房间令牌按受限文件管理，写入专服必需的位置。API 只给配置状态。默认导出排除令牌、会话和管理凭据，异机恢复提示重新绑定。SQLite 记录管理意图，专服实际存档保留在文件系统。发现外部编辑先展示差异，禁止静默覆盖。

## 4. 命令、状态与失败恢复

```mermaid
sequenceDiagram
  participant U as 服主
  participant P as 面板
  participant D as 守护进程
  participant M as 地面
  participant C as 洞穴
  U->>P: 启动房间，携带请求键
  P->>D: 校验身份后提交操作
  D->>D: 持久化操作和目标配置版本
  D-->>P: 操作 ID
  P-->>U: 202 已受理
  D->>D: 检查端口、目录、令牌、Mod 和运行时
  D->>M: 启动主分片
  M-->>D: 本轮主分片可接受连接
  D->>C: 启动从分片
  C-->>D: 退出，记录错误与日志位置
  D-->>P: 部分成功，地面就绪，洞穴失败
  P-->>U: 提供洞穴日志和单独重试入口
```

- 分片状态依次为已停止、启动中、就绪、停止中、已停止。分支包括启动超时、异常退出、无法确认。就绪证据由实服样本校准，主分片接受从分片连接的条件与玩家可进服条件分别验证。
- 房间只聚合启用分片。全部就绪为运行中，部分就绪为部分运行。全部停止且符合目标为已停止。其余显示进行中、异常或未知，另列失败分片。单独展示任务结果，避免失败记录随状态刷新丢失。
- 同一房间串行。跨房间操作按安装 ID、房间 ID、分片 ID 的固定次序申请锁。冲突时排队或返回冲突原因。数据库事务只覆盖短写入，不跨越下载和等待进程退出。
- 停服先通知玩家，从分片到主分片依次请求正常关闭。等待实际退出，超时提示人工处理。强制结束独立授权并核验目标身份。主分片重启前展示受影响的洞穴。
- daemon 重启先恢复任务记录并检查实际副作用。已完成步骤不重复执行。恢复中断时优先保留旧目录并停止后续覆盖。不可判定的操作进入待核对，禁止盲重试。

## 5. HTTP 与事件合同草案

统一前缀 /api/v1。路径中的 ID 由服务端解析到允许的资源，浏览器不能传任意文件路径或 Shell 命令。

| 方法与路径 | 用途 | 关键约定 |
|---|---|---|
| GET /rooms、GET /rooms/{id}/shards | 快照 | 含观测时间、状态原因、事件序号 |
| POST /rooms/{id}/actions、POST /shards/{id}/actions | start、stop、restart | 传 Idempotency-Key，受理后返回 202 和 operationId |
| GET /operations/{id}、GET /events | 查询、订阅 | 任务阶段和分片结果，SSE 断线后可重新获取快照 |
| GET /shards/{id}/logs/stream | 增量日志 | 游标包括运行 ID、文件代次和偏移。轮换、截断或积压时通知重置 |
| POST /rooms、POST /rooms/{id}/config/preview | 新建、预览 | 校验端口和配置，返回脱敏差异 |
| POST /rooms/{id}/revisions/{rev}/apply | 应用配置 | 校验基线版本，冲突返回 409，列出需重启分片 |
| POST /rooms/{id}/backups、POST /backups/{id}/restore | 离线备份与恢复 | 恢复前预览目标并再次确认 |
| GET /installations、POST /rooms/{id}/runtime/validate | 安装与补丁检测 | 明确区分已安装、已加载、已开启编译和未知 |

本机协议启动时协商版本，无法兼容时阻止写操作。SSE 每个订阅者使用有界缓冲，慢客户端不能阻塞游戏输出。权限按房间过滤到事件、历史记录和日志。面板与 daemon 失联时保留最后观测时间，界面标记离线，禁止用旧状态执行控制操作。
