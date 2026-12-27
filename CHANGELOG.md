# CNshell 版本更新清单

本项目采用语义化版本号。GitHub 发布包使用独立的 Tauri updater 签名与更新通道；Developer ID、公证和 Authenticode 是可选的系统安装信任增强项，不决定版本号。

## 0.3.1

### 软件更新与代理

- 检查版本、下载和重试共用更新代理。默认读取代理环境变量和系统代理，也可单独选择本机 HTTP、SOCKS5 端口或直连，不影响 SSH 和 SFTP。
- 取消整包 120 秒时限。连接或读取超时后自动重试，GitHub 发布包可切换至官方 API。中断后重新检查并确认，可继续下载相同的更新包。
- 显示下载进度、速度、预计剩余时间与失败阶段。安装前验证 Tauri 签名，并再次检查工作区、文件修改和传输状态。

## 0.3.0

### 连接库、终端和文件管理

- 连接按分组展开，当前主机高亮显示。搜索可找到已折叠分组中的主机，双击只打开一个会话。
- 调整深浅主题、监控曲线和终端间距。新配置默认使用 15 px 字号、1.35 倍行高和方块光标，已有偏好继续生效。文件工具栏随窗口宽度调整。
- 切换远程桌面时保留 SSH 终端。修复旧目录的刷新结果覆盖当前列表、取消同名文件传输仍加入队列、外部编辑回传覆盖未保存草稿等问题。
- 更新前检查工作区保存结果、传输状态和未保存的修改。历史传输缺少连接标识时，重试前需要重新选择连接。

### 工作区、系统管理与长期运行优化

- 新增命名工作区、最近 5 个版本、目录与固定标签恢复，支持重开已关闭的标签。SSH 自动重连显示倒计时并支持取消。
- 传输队列支持批量暂停和继续。单文件 SFTP 重试时校验临时文件的完整前缀，内容匹配后续传。校验也会产生网络流量。SCP 仍从头传输。
- 工作区菜单新增多主机监控中心，展示 CPU 趋势、每核负载、内存、交换、磁盘和网络速率。支持在 Linux 主机查看 systemd 服务、日志、启停及自启状态。
- 文件面板支持分连接收藏、最近目录、跟随终端目录。内置编辑器可选保存前在远端备份，备份文件由用户管理。
- 设置增加本机日志用量和清理预览。限制监控并发与历史长度，暂停隐藏窗口的采集，分批显示传输记录，关闭标签后回收会话状态。

## 0.2.2

### 会话隔离、传输重试与系统监控

- 修复切换终端后智能命令草稿、历史和系统信息可能串到其他会话的问题。系统信息导出使用当前快照，读取失败可以重试。本地、Telnet 和串口不再显示远程系统信息入口。
- 工作区恢复、分屏和同步输入直接使用新建会话的标识。取消恢复时保留上次快照，读取失败时停止自动覆盖。重新连接失败时保留原终端和布局。
- 设置快捷键和退出流程检查未保存修改。更新前后检查编辑器、设置与传输状态，安装前保存工作区。
- 新传输记录保留连接标识。断线或重启后可在同一连接的新会话中确认重试。旧记录若缺少连接标识，需要重新选择文件。
- 监控在断线时停止轮询，采集失败显示过期状态并逐步延长重试间隔。SSH 通道响应与采集总耗时分别显示。
- 侧栏只获取 CPU 前五名。进程详情按需加载，支持全列表搜索、排序、分页，超过 5 MiB 时明确提示。

## 0.2.1

### 连接迁移与稳定性修复

- 连接导入增加预览与冲突处理，默认跳过同 ID 项。保留最近 10 份本机配置快照，不含凭据。
- 新版备份支持分组、跳板机、代理、RDP 设置及加密凭据，可读取 0.2.0 备份。新格式需使用 0.2.1 或更高版本导入。
- 加密同步跳过相同记录，阻止空包覆盖，导入后刷新连接库。缺少私钥时可以在目标设备补选。
- 远程文件读取失败时禁止写入，支持重试。MCP 切换客户端时隔离授权表单与延迟响应。
- 修复 exFAT 上 AppleDouble 文件导致的原生构建失败，改进 macOS 旧凭据迁移和批量写入。
- 更新开发和测试依赖，保留应用运行时依赖版本。

## 0.2.0（首个跨平台正式版）

### 修复

- macOS 凭据改为集中保存在一个 CNshell 钥匙串条目中；旧版逐连接条目在首次读取时安全迁移，完成后加密导出不再按连接数量反复弹出系统授权。
- 正式版 updater 优先使用 GitHub Release 上固定的 `release-channel/latest.json`，并保留仓库 raw 清单作为备用地址，修复部分 Windows 网络无法访问 `raw.githubusercontent.com` 时更新检查直接失败的问题；旧 Beta 通道同步发布同一份清单，允许已安装 Beta 升级到正式版。
- “打开手动下载页”直达最新正式版，并将网络连接错误转换为可操作的中文提示。

### 安全与兼容性

- 凭据仍只保存在 macOS Keychain；共享条目不包含导出口令，旧条目迁移后仍由系统钥匙串访问控制保护。
- 首次迁移尚未集中保存的旧凭据时，macOS 可能仍会对旧条目逐项授权一次；迁移完成后后续导出只访问共享条目。
- 加密备份格式、Argon2id + AES-256-GCM、Windows 凭据管理器导入和 updater minisign 公钥保持兼容。
- 前端单元测试 319/319、WebKit 端到端测试 24/24、Rust 测试 280/280 通过；ESLint、TypeScript、Rust Clippy、生产构建、格式检查和 npm 中等级依赖审计通过。
- 测试框架升级到已修复路径遍历问题的 Vitest 4.1.11，`npm audit --audit-level=moderate` 为 0 项漏洞。

## 0.2.0-beta.13（跨平台凭据备份修复版）

### 修复

- 修复 macOS 与 Windows 桌面 WebView 未可靠显示系统口令提示时，“导出含凭据的加密备份”仍继续提交空口令并报错的问题。
- 加密导出改为先在应用内设置至少 8 位口令并二次确认，校验通过后再选择保存位置；提供口令显隐控制、就地错误提示和处理中状态。
- 加密导入在选中备份后直接显示应用内口令表单，保留已选择的文件供错误口令重试，不再依赖系统 `prompt`。

### 安全与兼容性

- 含凭据备份继续使用 Argon2id 派生密钥与 AES-256-GCM 加密；口令不会保存或上传，错误口令不会写入部分连接。
- 备份格式保持不变，可在 macOS 导出后导入 Windows；密码与私钥口令在目标电脑写入其系统凭据库。
- 新增加密导出前置校验、无系统提示调用、Windows 路径导入和单次文件选择回归测试；既有加密备份往返与错误口令拒绝测试继续通过。

## 0.2.0-beta.12（工作区体验与自动化中心版）

### 新增

- 自动化从设置页拆分为独立中心，提供任务列表、步骤编辑、自然语言计划、时区、下次运行、持久运行记录、手动运行、Python 和录制四个子页。
- 终端新增 AI 辅助入口，支持携带选区或错误上下文、发送前脱敏预览和明确确认；AI 设置仅保留 Provider 管理。
- 主工作区新增终端优先、文件优先和监控优先布局，以及单面板放大；基础设置新增 90%、100%、110% 和 125% 全局界面缩放与即时预览。
- 文件管理器新增单行可编辑路径栏，将面包屑与完整路径输入合并，并区分根目录和真实远端用户主目录入口。

### 优化

- 连接编辑器按协议保存独立草稿，切换 SSH、RDP、Serial、本地 Shell 和 Telnet 时不再带入无关字段；精简首屏并增加固定操作区与“保存并连接”。
- 设置中心明确基础设置与各模块的独立保存范围，统一输入框、下拉框、复选框和表单间距，并为插件、MCP、团队、备份、同步和代理提供更清晰的首次配置引导。
- 传输队列增加状态计数、连接筛选、失败突出和可操作的中文错误说明；连接诊断、隧道、批量执行、快捷命令、通知规则、粘贴历史、帮助、关于和更新入口同步整理。
- 网络监控固定主接口并按会话和网卡保存历史；系统信息、进程、端口和连接列表补充采集时间、筛选、分页与高负载保护。
- 标题栏显示当前连接名称、协议和身份；移除重复的连接管理器和新建连接按钮，保留连接库切换与左侧新建入口。

### 无障碍与可靠性

- 深色与浅色主题的辅助文字在最不利语义背景上达到 WCAG AA 4.5:1，并加入源码变量和 WebKit 最终计算样式回归测试。
- 改进弹窗初始焦点、焦点返回、Escape/点击外部关闭及紧凑窗口布局；125% 缩放下主要弹窗仍保留固定操作区。
- 自动化运行结果写入 SQLite；端口与连接列表按 200 条分批渲染，避免一次创建最多 5000 行界面。

### 验证

- 前端单元测试 315/315、WebKit 端到端测试 24/24、Rust 测试 278/278、发布与 updater 定向测试 69/69 通过；ESLint、TypeScript、生产构建和 `git diff --check` 通过。
- AI、插件、MCP、团队、Relay、RDP 与 Serial 本地定向测试 71/71 通过；本地 SSH/SFTP 互操作 14/14 通过。
- 60 秒 SSH 稳定性测试完成 30 次操作，PTY 往返 0 ms，RSS 从 59,792 KiB 降至 59,760 KiB，峰值 59,824 KiB。
- GitHub Beta.11 在线清单与仓库 SHA-256 一致，macOS updater 归档已由 CNshell 内置 verifier 确认签名与 release 公钥匹配。

### 已知限制

- macOS 继续使用 ad-hoc 签名且没有 Developer ID/公证；Windows 没有 Authenticode。GitHub Releases 与 Tauri minisign 一键更新不受影响，但首次安装仍可能显示 Gatekeeper 或 SmartScreen 提示。
- Windows ARM64、Intel Mac、真实 RDP、实体串口、Mosh 漫游、WebDAV 双设备、生产 Relay 与完整辅助功能矩阵仍需对应设备或服务继续验收。

## 0.2.0-beta.11（传输、编辑器与系统信息可靠性版）

### 新增

- 系统信息重构为“概览、CPU 与内存、网络、磁盘、端口与连接”五个固定分类；新增内核名称、运行时间、负载、CPU 分项占用、内存/Swap 明细、网络累计流量和实时速率，并兼容 ARM Linux 的 `lscpu` 硬件信息。
- 远程文本编辑器提升为应用级宿主，支持按连接和路径恢复本机草稿、三方冲突处理，以及切换会话、关闭会话和退出应用时的未保存内容保护。
- 底部工具面板新增常驻按钮、终端右键菜单入口和 `⌘J`/`Ctrl+J` 快捷键；帮助页补充明确操作说明，重新打开时保留上次工具页。
- 新增真实 OpenSSH/SFTP 传输验收入口，覆盖四路并发、暂停/恢复/取消、冲突策略、失败重试和最终文件完整性。

### 修复

- 传输事件改由应用级监听，即使关闭或切换传输面板，进度、速度和最终状态仍持续同步；退出时会提示未完成任务。
- 修复下载冲突改名后数据库仍记录旧目标、SCP 长度校验误判、同名连接双击错配和并发传输目标冲突等问题。
- 修复编辑器切换工具页或会话后丢失内容、关闭期间保存竞态、外部编辑副本未回传以及草稿空间不足仍允许关闭的问题。
- 修复应用退出只销毁窗口却遗留后台进程的问题，统一由前端检查未保存编辑和后台传输后调用后端退出。
- 全局隐藏视觉滚动条，同时保留鼠标滚轮、触控板和键盘滚动能力，减少界面中的高亮滚动轨道。

### 验证

- 前端 64 个测试文件、272 项测试通过；Rust 监控模块 10 项测试通过，生产构建、ad-hoc 签名校验及 macOS ARM 云服务器实时系统信息验证通过。
- 完整传输验收覆盖 1 GiB 往返、10 万目录项、真实队列与 SHA-256 一致性；本轮发布不重复执行长时间 soak。

### 已知限制

- macOS 仍未配置 Developer ID 与公证；Windows 仍未配置 Authenticode。x64 保持 Beta，ARM64 保持 Preview。
- Windows ARM64、Intel Mac、不同 macOS 版本与完整弱网/辅助功能矩阵仍需对应外部环境继续验收。

## 0.2.0-beta.10（大屏面板字号适配版）

### 新增

- 监控栏和远端文件管理区新增独立字号调节控件（10–16px）；自动模式会结合显示器分辨率与系统 DPI，在低缩放 2K/4K 大屏上分别提高到 12/13px，避免与 Windows 系统缩放重复放大。
- 目录树、文件表格、磁盘详情和操作提示会同步缩放；手动字号按面板分别保存在本机，重启 CNshell 或切换连接后仍保留，点击“字”图标可恢复自动模式。

## 0.2.0-beta.9（Windows SSH 私钥兼容性修复版）

### 新增

- Windows 构建现在默认使用随应用打包的 OpenSSL SSH 后端，支持现代 OpenSSH 私钥格式与加密私钥。

### 修复

- Windows SSH 私钥认证统一改用随应用构建的 OpenSSL 后端，支持现代 OpenSSH、PEM、PKCS#8、Ed25519 与加密私钥，不再因 WinCNG 兼容性不足显示 `[Session(-1)] unknown error`。
- 私钥和 SSH Certificate 改为由 Rust 安全读取后从内存认证，支持 Windows 中文、空格及共享目录路径，并对空文件、超大文件、损坏格式、错误口令、服务端拒绝和连接中断给出可操作的中文提示。
- SSH Jump 桥接通道改为非阻塞泵送，避免多阶段公钥认证时读操作长期占用 libssh2 会话锁而导致认证超时。

### 安全维护

- 更新 Browserslist 及相关锁文件依赖，修复新披露的高危内存增长与原型写入漏洞，确保 npm audit 安全门禁通过。

### 验证

- 增加 Windows x64/ARM64 OpenSSL 后端构建门禁，以及中文路径、加密 Ed25519、错误口令、SSH Certificate 和 SSH Jump 私钥认证回归测试。

## 0.2.0-beta.8（设置中心与无障碍优化版）

### 新增

- 设置中心重组为基础设置、连接与安全、自动化与集成、团队与云端、关于与支持五个分类，降低普通用户查找常用选项的成本。
- 新增设置搜索与结果跳转、上下文帮助、基础默认值恢复、固定取消/保存栏和未保存更改保护。
- 高级设置模块支持折叠与按需加载；切换分类、展开模块和搜索跳转时保留尚未保存的草稿。

### 修复

- 修复 WebKit/VoiceOver 中切换设置分类后，重新激活的模块可能从辅助功能树消失的问题。
- 完善设置窗口的键盘焦点回绕、Escape 关闭、语义化分类、模块按钮和搜索结果焦点行为。

### 验收

- Windows 11 Build 26200、200% DPI 与 Narrator 已完成设置中心五分类、固定操作栏及搜索 `Mosh` 跳转验收。
- macOS VoiceOver 已完成五分类、全部设置模块、搜索跳转、上下文帮助、焦点回绕和 Escape 关闭验收。

### 已知限制

- macOS 仍未配置 Developer ID 与公证；Windows 仍未配置 Authenticode。x64 保持 Beta，ARM64 保持 Preview。
- 当前读屏结论仅覆盖设置中心，不扩大为整个应用；Windows ARM64、Intel Mac、不同 macOS 版本、真实 RDP 与完整弱网等外部矩阵仍需对应环境继续验收。

## 0.2.0-beta.7（Windows 后台检测与终端交互修复版）

### 新增

- 终端工具栏新增文件面板入口；macOS 使用 `⌘J`、Windows 使用 `Ctrl+J` 显示或隐藏底部文件管理区。
- 终端右键菜单改为 CNshell 中文菜单，提供复制、粘贴、全选和清屏，并支持焦点管理与 `Esc` 关闭。

### 修复

- Windows 设置页和环境检测调用统一使用无控制台后台进程，避免连续弹出 `OpenConsole.exe` 或 Windows Terminal 黑色窗口。
- 修正原生“显示文件”菜单错误切换左侧连接库的问题，现在与终端工具栏和快捷键一致控制底部文件面板。

### 已知限制

- macOS 仍未配置 Developer ID 与公证；Windows 仍未配置 Authenticode。x64 保持 Beta，ARM64 保持 Preview。
- Windows ARM64、Intel Mac、不同 macOS 版本、完整 VoiceOver/Narrator、真实弱网与 RDP 设备矩阵仍需对应外部环境继续验收。

## 0.2.0-beta.6（连接与文件管理可靠性修复版）

### 新增

- 新增 SFTP 通道超时恢复、跨连接上传锁、目录树懒恢复、严格权限解析和窗口销毁失败恢复的自动化回归测试。

### 修复

- 修正 SSH Jump 与端口转发中 libssh2 超时单位错误，避免原本应为 20 秒的网络操作被误设为 20 毫秒。
- 为 SFTP 辅助连接排队、建连和普通网络调用增加有界超时；超时后会丢弃失效 transport 并重建通道，避免目录持续转圈或只能重启应用恢复。
- 文件树恢复时只自动加载根目录和当前活动路径，历史展开目录保持懒加载；切换快捷命令、终端或文件视图后不再回到初始位置，也不会产生批量后台请求。
- 上传目标锁加入连接 ID，不同服务器上的同名远端路径可并行传输；下载仍按本地目标防止冲突覆盖。
- 窗口销毁失败时恢复关闭按钮状态并显示错误，不再让红色关闭按钮永久失效。
- 文件权限只接受完整三位或四位八进制值，拒绝部分匹配及其他非法输入。

### 优化

- CodeMirror 语法包按远端文件类型动态加载并提供纯文本回退，降低编辑器首包体积与打开文件时的阻塞。
- 智能命令排序只归一化一次查询文本，减少候选列表计算开销。

### 已知限制

- macOS 仍未配置 Developer ID 与公证；Windows 仍未配置 Authenticode。x64 保持 Beta，ARM64 保持 Preview。
- Windows ARM64、Intel Mac、不同 macOS 版本、完整 VoiceOver/Narrator、真实弱网与 RDP 设备矩阵仍需对应外部环境继续验收。

## 0.2.0-beta.5（SFTP 与 MCP 稳定版）

### 新增

- 完成本机 MCP Server 首版：提供 13 个受控 SSH/SFTP Tools、4 个 Resources、2 个安全 Prompts、客户端/连接/远端根授权、短期会话、审批、取消、限流、脱敏审计与原生选择器本地文件授权。
- MCP 设置页显示版本、discovery 路径、受管 sidecar 路径与 SHA-256、客户端最后使用状态，并提供不接触远端凭据的 `--self-check` 安装自检命令。
- MCP 系统信息支持 `os`、`cpu`、`memory`、`load`、`disks`、`network` 六组严格字段筛选；请求完成或失败后显示只含客户端、工具、结果与耗时的提示，并在 5 秒后自动消失。
- macOS 与 Windows 文件面板支持把系统文件直接拖入当前远端目录；Windows x64/ARM64 安装包随包提供对应架构的静态 MCP sidecar。

### 修复

- 将命令/监控和 SFTP 分配到独立的辅助 SSH transport lane，避免 Exec Channel 结束后复用同一 libssh2 Session 导致 `libssh2_sftp_init` 卡住、文件夹持续转圈或超时变红。
- SFTP 目录读取增加有界超时与失效 transport 恢复；同一通道操作串行、不同通道互不阻塞，关闭连接后重新进入文件面板不再依赖重启应用恢复。
- MCP 精确命令规则继续限制为保守低风险完整命令；持久本地文件授权必须由用户单独勾选，未知、重复或过量的系统信息字段会被拒绝。
- 更新前端构建依赖并消除 moderate 及以上 npm audit 漏洞，同时保持 macOS、Windows x64 和 Windows ARM64 构建门禁通过。

### 已知限制

- macOS 仍未配置 Developer ID 与公证；Windows 仍未配置 Authenticode。x64 保持 Beta，ARM64 保持 Preview。
- Windows ARM64 原生运行、Windows 原生文件选择器人工端到端、Claude Code/Desktop 独立真实调用及完整辅助功能/弱网矩阵仍按验收文档标记为外部验证边界。

## 0.2.0-beta.4（Windows 桌面体验修复版）

### 新增

- 新增 Windows Beta.4 桌面启动与主题回归验证项，覆盖 GUI 子系统、原生标题栏、菜单行为和终端配色。
- 新增默认关闭的本机 MCP Server：支持 13 个受控 SSH/SFTP 工具、客户端/连接/目录授权、短期会话、逐次审批、脱敏审计和原生选择器本地文件 grant；随 macOS universal 与 Windows x64/ARM64 安装包分发 `cnshell-mcp`。

### 修复

- MCP 精确命令规则现在只接受保守低风险命令；中高风险命令不能通过界面或 Broker 保存为后续自动批准。
- 升级到此版本会撤销早期 MCP 预览版的精确命令规则，避免旧的宽松策略继续生效；符合当前低风险规则的命令可在下次审批时重新保存。
- Windows release 程序使用 GUI 子系统启动，不再额外弹出黑色控制台窗口。
- Windows 原生窗口标题统一为 `CNshell`，移除与浅色界面不协调的 macOS 风格菜单栏；原菜单快捷键改由 Windows 前端快捷键保留。
- Windows 浅色主题下默认终端跟随浅色配色，不再残留黑色背景。
- Windows 安装器门禁改用显式标准输出重定向验证 GUI 子系统程序，避免把没有控制台附着误判为启动失败。

### 已知限制

- macOS 仍未配置 Developer ID 与公证；Windows 仍未配置 Authenticode。x64 保持 Beta，ARM64 保持 Preview。
- Windows 真机体验仍需用户安装本版本后验证，当前开发环境无法直接运行 Windows。

## 0.2.0-beta.2（跨平台更新链路候选版）

### 新增

- 本版本不新增产品功能，范围严格限定为更新链路验证、Windows 启动可靠性修复与构建门禁增强。

### 修复

- Windows 在数据库 migration 前创建备份时，若随机临时文件名发生冲突会自动重试，避免可恢复冲突阻断应用启动。

### 调整

- Core CI 在 macOS 与 Windows x64 桌面 Rust 构建中启用 `clippy -D warnings`，防止新增警告进入发布分支。
- 清理 macOS 与 Windows 专属 Rust 代码的 Clippy 警告，保持三平台构建门禁一致。

### 已知限制

- 本版本用于验证从 `v0.2.0-beta.1` 到 `v0.2.0-beta.2` 的真实自动更新链路，没有新增真机能力声明。
- macOS 仍未配置 Developer ID 与公证；Windows 仍未配置 Authenticode。x64 保持 Beta，ARM64 保持 Preview。
- Windows、Intel Mac、不同 macOS/Linux、辅助功能、睡眠唤醒及真实弱网矩阵仍以验收文档中的外部边界为准。

## 0.2.0-beta.1（跨平台测试候选版）

### 新增

- 新增 Windows 10 22H2/Windows 11 客户端，使用原生标题栏、WebView2 和当前用户 NSIS 安装；同时生成 x64 Beta 与 ARM64 Preview。
- Windows 密码、私钥口令、代理密码、AI Key、WebDAV 密码和团队令牌接入 Windows Credential Manager；连接秘密与路径记录已在 Windows x64 CI 完成真实往返。
- Windows 本地 Shell 使用 ConPTY，依次选择 PowerShell 7、Windows PowerShell 和 cmd；自动化覆盖输入、resize、关闭与重开。
- Windows 文件路径支持盘符、UNC、Unicode、目录拖放/传输和外部编辑器；超出 Credential Manager blob 上限的合法长路径安全退回 profile 绝对路径。
- Windows 原生构建并随包分发 FreeRDP 3.28.0、Mosh 1.4.0 和 G-Kermit 2.01 x64/ARM64 sidecar，不依赖 Homebrew、WSL、MSYS2 或用户手动安装运行库。
- Windows RDP 新增 Win32 聚焦、隐藏、恢复、窗口位置联动和 Job Object 生命周期；连接参数与密码继续只通过 helper stdin 传递。
- Windows Mosh 使用 WinSock/ConPTY 适配官方客户端核心，并以真实加密 UDP 双向回环验证 x64 运行；对应源码、构建脚本、自测脚本和许可证随包分发。
- Windows G-Kermit 使用受限外部管道模式，x64 CI 完成两个 helper 的二进制互传；ARM64 通过 PE 架构门禁。
- Windows Hello 使用 Microsoft Platform Crypto Provider 的高保护 CNG 密钥封装加密同步口令；Windows X11 支持 VcXsrv/Xming TCP `DISPLAY`；OpenSSH Agent/Pageant 与 FIDO2 身份检测完成平台适配。
- GitHub Release 工作流可在同一 Draft Release 生成 macOS universal、Windows x64 和 Windows ARM64 安装包、四平台 updater 清单、SHA-256、许可证及对应源码附件。

### 调整

- Windows 安装器拒绝低于 build 19045 的系统，创建开始菜单入口且不在干净账户默认创建桌面快捷方式。
- 跨平台导入保留路径失效的连接，并在使用私钥、SSH Certificate 或 RDP 映射目录时明确要求编辑连接后重新选择。
- 预发布版本由发布 workflow 自动标记为 GitHub prerelease；当前公开的 `v0.1.1` macOS 候选版不会被覆盖。

### 修复

- 修复 Windows Mosh 构建缓存重复应用 `read`/`write` 源码补丁，导致 `cnshell_cnshell_read`/`write` 编译失败。
- 修复 PowerShell 把 Mosh 加密 UDP 自测写入 stderr 的正常状态行误判为构建异常；自测现在分别校验 stdout、stderr 与真实退出码。
- 修复 Windows 上传、拖放、目录下载和传输列表错误使用完整 `C:\\...` 本地路径作为远端文件名。

### 已知限制

- Windows 10/11 x64、Windows 11 ARM64、真实 Windows RDP、Windows Hello、实体 FIDO2、VcXsrv/Xming、实体串口、中文 IME、DPI、高对比、Narrator、睡眠唤醒和真实网络切换仍需对应真机验收；ARM64 保持 Preview。
- Windows Beta 尚未配置 Authenticode；当前预发布已配置独立 Tauri updater 签名、HTTPS Beta endpoint、SHA-256 和 SmartScreen 说明，但 updater minisign 不能替代 Authenticode。
- macOS Developer ID、公证与正式 updater 仍需要 Apple Developer Program 会员和发行凭据。

## 0.1.1（测试候选版）

### 新增

- 补充 Mosh 终端尺寸回归验证：窗口 ResizeObserver 会在 fit 后把新列/行发送给同一 Mosh 会话，并在终端卸载时释放 observer；交付物测试会阻止验收文档把该项错误回退为待验。
- 新增只读外部验收预检：统一检查 Developer ID/公证/updater、系统架构、XQuartz、FIDO2、实体串口及 RDP/Mosh/WebDAV/Relay 环境是否就绪；报告不输出敏感值，可原子保存为权限 `0600` 的 Markdown，并明确区分前置条件与人工真机通过。
- 设置中的“反馈与诊断”可打开预填运行环境的错误报告、功能建议和当前 Release。
- 错误报告只预填 CNshell 版本、macOS 版本和运行架构，不读取或附带连接资料。
- 脱敏诊断导出成功后可直接在 Finder 中显示文件；诊断文件仍由用户检查并主动选择是否上传。
- 新增原生本地 Shell、受管 Telnet 和 Serial 串口连接；Serial 支持设备枚举、波特率、数据位、校验位、停止位、流控、DTR/RTS、独占打开及同路径拔出重连。
- Serial 文件面板新增内置 Xmodem 128/1K、Checksum/CRC 与 Ymodem Batch，支持系统文件授权、实时进度、取消、同名改名和失败临时文件清理。
- Serial 文件面板新增内置 G-Kermit 2.01 批量传输；helper 为 macOS 13+ universal binary，随包提供 GPL-2.0 与固定哈希的完整对应源码。
- Zmodem 已接管 SSH 原始协议流并支持安全的多文件上传、下载、冲突处理、取消和断线恢复；Mosh 已作为受管内置客户端接入现有终端工作区。
- 新增 SSH Certificate、X11 转发、FIDO2 Agent 身份筛选和 Touch ID 同步密钥保险库。
- 新增受控 Python 自动化、结构化操作录制、运行时定时任务以及原生 WebDAV 加密同步。
- 定时任务新增每日、每周和 IANA 时区配置；DST 回拨不会重复执行同一墙上时间，调度游标先持久化再启动远端任务，并由后端拒绝伪造历史和过期的一次性计划。
- AI 辅助支持隐私预览、脱敏、BYOK 兼容接口与本地 Ollama。
- WebDAV 与 AI 响应改为有累计上限的流式读取，响应头返回后仍可取消；WebDAV 细分并覆盖并发冲突、配额不足和服务端失败。
- SSH Certificate 在发网前校验非空 principals 必须精确包含目标用户名。
- 插件支持用户导入的 Ed25519 发布者根、manifest 与 WASM 联合签名验证、权限重新确认、撤销、摘要失效和审计；可信插件可在无 WASI 且带内存/栈/燃料限制的 Wasmi 沙箱中运行。
- 插件新增有界宿主 ABI：限额日志、用户本次选择的脱敏连接元数据、当前终端明确选中的文本，以及两分钟单次使用的 `connectionTest` 凭据代理；插件不能读取 Keychain、实时终端缓冲或诊断正文。
- 插件网络、目录和终端输入适配器现已开放：网络按 manifest 精确域名执行用户指定 HTTPS GET，目录通过安全 Bookmark 限制只读清单/文件，终端输入以最多 4 KB 的单次确认请求呈现；任何未确认输入都不会写入会话。
- 团队版新增工作区、Owner/Admin/Operator/Viewer 最小权限矩阵、成员生命周期、密钥 epoch 和最多 4,096 条的不含终端正文审计；支持 relay 在线账号、邀请和服务端权威目录同步。
- Owner/Admin 可原子导出不含连接与秘密的组织目录；密钥 epoch 轮换后，当时已授权且仍活动的设备仍可打开历史分享。
- 团队设备身份使用 Keychain 内 X25519/Ed25519 私钥；连接分享采用随机 AES-256-GCM 内容密钥、每设备 X25519+HKDF 密钥封装和发送设备签名，支持预览后导入、设备撤销和密文篡改拒绝。
- 多人终端新增端到端加密协议与在线协作中心：活动成员/设备校验、默认只读、10–300 秒单持有者控制租约；指定设备邀请通过 X25519/HKDF/AES-GCM 封装房间密钥，输入/输出帧由发送设备签名并端到端加密。客户端按房间维护 WebSocket、串行加密队列、服务端游标重连、成员/租约快照和 512 帧/4 MiB 有界观看历史，并支持主持、邀请、观看、控制移交和离开清理。
- 新增独立团队 relay 服务端基础：Argon2id 账号、短期 opaque token、Ed25519 设备 challenge、在线工作区邀请、服务端 RBAC/epoch/撤销、只转发签名密文的 WebSocket 房间、有界补帧、元数据审计和 Owner 永久删除；Docker/Compose 与双账号双设备 loopback 集成测试已纳入门禁。
- 团队设置已接入 relay 账号注册/登录、Keychain 短期会话、Ed25519 设备自动刷新、工作区发布、在线邀请接受、成员/设备/epoch 同步、服务端角色变更和设备撤销；终端工具栏已开放多人房间观看/控制入口。
- 团队 relay 新增数据库感知的 `/ready`、WebSocket 优雅停机、默认强制 `age` 的一致性备份、安全恢复脚本、本地恢复演练及部署/监控/事故 runbook；明文备份只允许显式测试开关。
- 团队 relay 新增低基数 Prometheus `/metrics` 和客户端 chunked 响应累计上限；新增固定发布者公钥、`sigsum-verify v0.13.1` 与官方生产策略的 `age` release 验证入口。Sigsum 验证后的 v1.3.1 本机演练覆盖正确/错误 identity 与私钥权限拒绝，生产异地恢复仍待部署环境。
- 团队 relay 新增 GitHub Ubuntu 24.04 Docker/Compose 真运行门禁，验证非 root、只读根文件系统、tmpfs、持久卷、loopback 端口、健康/指标和 SIGTERM 退出；Rust 与 Debian 基础镜像固定到已运行的 manifest digest。
- 团队 relay 新增生产邮箱验证：TLS SMTP 投递一小时一次性令牌，数据库只保存域分离哈希，验证前不签发账号会话，令牌单次使用且重发每分钟原子限流；客户端支持验证和重发，非 loopback 服务漏配 SMTP 会拒绝启动。
- 团队 relay 新增固定 digest 的生产 Compose：非 root NGINX 提供 TLS/WSS、严格 Host、认证/注册/IP 限速、WebSocket 连接限制和脱敏日志；Prometheus、NGINX exporter 与 Alertmanager 保持私网并提供 6 条告警规则。GitHub Linux smoke 验证真实 HTTPS 路由、429、公共运维端点隐藏、秘密不进入代理日志和内部指标抓取。

### 调整

- CI 与签名发布工作流固定所有外部 Actions 的 commit SHA；经 Dependabot 审查更新至 checkout 7.0.0、setup-node 7.0.0 和 upload-artifact 7.0.1，并固定 Node 20.20.2 与 Rust 1.96.0。工作流 token 仅只读仓库内容且 checkout 不持久化凭据；使用 minimal Rust profile 的任务显式安装 Clippy；发布凭据会在 Artifact 上传前清理，构建或清理失败均不会上传候选产物。
- 移除连接筛选栏中依赖浏览器提示框、在桌面端没有有效反馈的“新建文件夹”快捷按钮；已有文件夹及分组操作不受影响。

## 0.1.0（候选版）

### 新增

- 智能命令栏：历史/快捷命令/远端路径模糊补全、安全参数模板和执行预览。
- 会话日志、逐行时间戳、正则高亮/触发器、系统通知、最低对比度和增强光标。
- 多主机批量命令与同步输入、任意嵌套终端拆分、Copy Mode、跨标签搜索和粘贴安全预览。
- CodeMirror 6 远端编辑器、三方冲突 Diff、外部应用编辑回传、进程管理和 Ping/Traceroute/Socket 诊断。
- OpenSSH config 导入、Ed25519 密钥生成/部署，以及逐连接 SSH Agent 转发。
- SFTP 不可用时复用已验证 SSH 会话的 SCP 降级；协议依赖探测会明确显示 Zmodem、Mosh 和 X11 的可用边界。
- 受限自动化任务编排：命令、匹配、条件和文件传输，支持预览、逐步日志、取消、超时及失败重试。
- 用户自有 iCloud Drive/WebDAV/Git 本地目录的 AES-256-GCM 加密同步，分别控制主机、私钥路径和 Keychain 凭据，并保留冲突副本。

- SSH 密码、私钥、SSH Agent、严格主机指纹、SOCKS5、HTTP CONNECT 与 SSH 跳板连接。
- 多标签 xterm 终端、会话拆分、搜索、历史、快捷命令、自动重连与 SSH/TCP keepalive。
- SFTP 虚拟列表、文件操作、原子文本保存、后台上传下载、暂停、取消、重试和冲突策略。
- SFTP 左侧远端目录树支持按需展开、折叠和逐级导航。
- SFTP 文件右键菜单补齐下载、上传到目录、新建文件/文件夹；新建文件使用排他创建避免覆盖。
- 文件夹可按需打包上传或下载，支持覆盖、自动重命名、取消及临时归档清理。
- Linux CPU、内存、Swap、进程、网络、延迟、磁盘监控及系统信息导出；网络上下行与延迟显示最近 5 分钟折线趋势。
- 终端偏好支持字体、字号、行高、回滚行数、光标与四套配色；可全局设置或按连接覆盖，已打开终端实时生效，并支持快捷键缩放。
- RDP 随应用内置 universal SDL FreeRDP 客户端与完整第三方许可，不再要求用户安装 Homebrew 或 XQuartz。
- 本地连接库、文件夹、软删除、加密备份、脱敏诊断、Transport Pool 和类型生成 IPC。
- 嵌套连接文件夹支持展开、拖放和连接菜单直接移动。
- 内置 FreeRDP sidecar 的凭据隔离、受管生命周期和会话标签。
- universal macOS 13+ App/DMG、浅色/深色/高对比主题、键盘操作及基础 VoiceOver 语义。
- 手动安全更新入口；候选版不请求网络，正式配置下展示版本和说明并仅在确认后下载安装。

### 安全与可靠性

- 正式发布工作流新增 Developer ID `.p12` 临时 Keychain 导入、精确身份校验和失败后清理；FreeRDP、Mosh 与 G-Kermit 统一从固定源码重建并使用 Hardened Runtime/时间戳签名，App 包新增按需 RDP 麦克风用途说明；签名 universal 归档可生成同时覆盖 Apple Silicon/Intel 的 HTTPS updater `latest.json`。
- 正式 updater 门禁不再只检查 `.sig` 文件存在：刚构建的 CNshell 会使用与客户端相同的 Base64/minisign 规则验证归档、签名和 release 公钥匹配，并拒绝篡改归档、错误公钥与不安全 endpoint。
- 数据库迁移保持增量兼容，旧版本可在更新回滚后忽略未知的更高 migration 并继续读取原有数据；所有已知 migration checksum 仍严格校验，迁移前备份继续保留。
- 凭据与私钥 security-scoped Bookmark 保存于 macOS Keychain。
- 下载与远端保存使用临时文件和原子替换，避免半成品覆盖正式目标。
- RDP 密码仅通过 Helper stdin 传递，不进入参数或环境变量。
- 修复内置 FreeRDP 静态构建缺少 NTLM 所需 MD4/RC4，以及仅显示 `exit status: 147` 的问题；连接参数与密码统一经 stdin 传递，并将握手、登录和账户错误转换为可操作提示。
- SSH 认证和诊断阻塞具有恢复超时，网络断开使用有限退避重连。
- 修复关闭会话并闲置后再次连接可能复用已被服务器回收的 Transport、最终报 `Session(-43)`；终端连接改为始终新建独占 Transport，后台共享 Transport 增加闲置淘汰。
- Keychain 访问改为串行，避免终端、监控和 SFTP 并发触发重复系统授权；后台用户取消不再反复弹错。
- 错误通知默认 5 秒自动关闭；磁盘监控增加总量、已用与剩余空间明细。
- 修复从文件面板切换到快捷命令后再返回时，远端路径和目录树展开状态重置为根目录；浏览状态现在按 SSH 会话独立保留，目录内容返回时仍会重新读取。
- 磁盘监控不再只显示前 5 个挂载点；监控详情改为独立滚动区域，窗口高度不足时仍可查看完整磁盘列表。
- 修复监控采集命令出现在远端 `ps` 结果时，其命令行内的分隔标记被误识别，导致网络与磁盘数据持续显示不可用。

### 已知限制

- Developer ID、公证和正式 updater 仍需发行凭据与正式 HTTPS 服务。
- RDP 当前采用受管独立 FreeRDP 窗口深度联动；真实 Windows 画面、输入法、剪贴板和重连矩阵仍待可用主机验收。
- Debian、Rocky、Alpine，多版本/Intel Mac，完整弱网、VoiceOver 和干净 Mac 安装矩阵尚未完成。
- X11 已完成协议与本地转发代码，但本机缺少 XQuartz 图形端到端证据；FIDO2、Touch ID 和 Serial 仍缺对应实体硬件的完整人工验收。
- 团队终端加密协议、relay 服务端、客户端账号/工作区同步、邮箱验证、房间观看控制入口、备份/恢复及生产代理/监控配置已完成；正式域名证书、真实 SMTP/Alertmanager 投递、生产 `age` identity 的异地恢复和跨设备真机会话仍未完成。X/Ymodem/Kermit 的实体串口及第三方设备互操作待补。
