# 安装、升级与卸载

## 系统要求

- macOS 13 Ventura 或更高版本，支持 Apple Silicon 与 Intel universal DMG。
- Windows 10 22H2（build 19045）或 Windows 11，提供 x64 与 ARM64 NSIS；ARM64 尚缺少原生设备验收。
- SSH/SFTP/监控和 RDP 均不需要 Homebrew、WSL、MSYS2 或本机开发环境；对应架构的 FreeRDP 已包含在 CNshell 应用包中。

## 安装

macOS：

1. 从本仓库 GitHub Release 下载 `CNshell_<version>_universal.dmg` 和 `SHA256SUMS.txt`，先核对 SHA-256。
2. 打开 DMG，将 `CNshell.app` 拖到“应用程序”。
3. 当前正式版没有 Developer ID 和 Apple 公证。确认来源与哈希后，在 Finder 的“应用程序”中对 CNshell 使用右键“打开”，并仔细阅读 Gatekeeper 提示。
4. 创建 SSH 连接并通过可信渠道核对首次显示的 SHA-256 主机指纹。

当前正式版 DMG 使用 ad-hoc 签名，未获得 Apple 的开发者身份验证。不要执行 `xattr -cr`，不要关闭 Gatekeeper，也不要通过其他全局绕过方式运行来源不明的副本。

Windows：

1. x64 设备下载 `CNshell_<version>_x64-setup.exe`；Windows on ARM 下载 `CNshell_<version>_arm64-setup.exe`，后者在原生真机验收完成前标记为 Preview。
2. 从仓库 Release 同时下载 `SHA256SUMS.txt`，使用 PowerShell `Get-FileHash <安装包> -Algorithm SHA256` 核对结果。
3. 运行当前用户 NSIS 安装器。安装器创建开始菜单入口，不会在未明确选择时写桌面快捷方式；WebView2 缺失时使用随包 bootstrapper 安装。
4. 未做 Authenticode 的正式版可能显示 SmartScreen 信誉提示。只在哈希与本仓库 Release 一致时继续；不要关闭 SmartScreen 或全局降低系统安全设置。

Tauri updater 的 minisign 签名会验证更新包，但不能替代 Developer ID、Apple 公证或 Windows Authenticode。ARM64 包尚缺少原生设备验收，使用前请先保留重要数据备份。

## 升级

打开“设置 → 关于与支持 → 软件更新”，点击“检查更新”。查看目标版本和发布说明，确认后应用会下载、验签并安装。验签失败会保留当前版本。macOS 和 Windows 共用一份四平台更新清单，旧 Beta 通道也会同步正式版清单。

**v0.3.1 起可以单独选择更新代理。** 在“软件更新”里选择以下方式。更改后请重新检查更新。只在本机保存更新模式和端口，SSH、SFTP 与团队服务的代理配置均保持原样。

- **跟随系统** 默认使用进程的 HTTPS_PROXY 或 ALL_PROXY（含小写形式），再读取系统为 HTTPS 设置的代理或 SOCKS5 代理。没有适用代理时使用直连。系统例外规则可能使个别地址直连。仅有 PAC 脚本时，请手动选择本机端口。
- **本机 HTTP / SOCKS5** 请先启动代理软件，再输入对应的 127.0.0.1 监听端口。无需填写账号和密码。
- **直连** 更新器不使用上述代理。VPN 和 TUN 仍可在操作系统层接管流量。

下载不再要求整包在两分钟内传完。中断时会自动重试，最多尝试四次。官方 GitHub 下载失败后可改用 GitHub API 获取同一附件，仍使用选定的代理。暂停或失败后重新检查更新并确认，下载器会尝试续传。服务器不支持续传时会从头下载。更新包必须通过内置公钥验签才可安装。

旧客户端需要先升级一次才能使用这些功能。如果旧版能检查版本但无法下载，请使用能访问 GitHub 的浏览器下载对应安装包并核对 SHA-256，按下方步骤覆盖安装。

跨电脑迁移前请将两端都升级到 v0.2.1 或更高版本。新版可导入旧备份，旧版无法读取新版备份或同步包。“历史快照”只能恢复配置。若需迁移已保存的密码，请选择“导出含凭据的加密备份”，单独保管导出口令。

如果 Windows 上安装的是 `v0.2.0-beta.12`，且点击“检查更新”提示无法访问 `raw.githubusercontent.com`，旧版程序无法使用新增的 Release 备用通道。请从[正式版 Release](https://github.com/YaphetS0903/CNShell/releases/tag/v0.3.0)下载对应架构的 `v0.3.0` 安装器，核对 `SHA256SUMS.txt` 后直接覆盖安装一次；启动后确认“关于与支持”显示 `v0.3.0 / 稳定版`。之后的应用内更新会使用正式版主通道和备用通道。覆盖安装不会主动删除连接数据库或 Windows 凭据管理器中的凭据。

1. 退出 CNshell，确保传输队列没有运行中任务。
2. 备份重要连接；普通安全导出不含凭据，需要跨设备或跨平台携带凭据时使用加密导出。
3. macOS 打开新 DMG 并覆盖“应用程序”中的 App；Windows 运行同架构的新 NSIS 安装包完成当前用户覆盖升级。
4. 启动后确认版本和连接库；SQLite migration 会在升级前创建数据库备份，失败时不会删除原数据库。

应用数据与 macOS Keychain/Windows 凭据管理器中的凭据不存放在应用包内，因此覆盖应用不会主动清除它们。降级到更旧版本不受支持，降级前必须自行保存当前数据副本。

## 卸载

卸载程序默认不会删除连接数据库和系统凭据，以便覆盖升级或重装恢复。需要完整清理时，应先在 CNshell 内永久删除连接，再按平台移除剩余数据。

macOS：

1. 在 CNshell 连接库的“已删除项目”中永久删除所有连接，使应用先清理对应 Keychain 条目。
2. 退出 CNshell，并将“应用程序”中的 `CNshell.app` 移到废纸篓。
3. 如需删除本机配置和历史，在 Finder 的“前往文件夹”中打开 `~/Library/Application Support/com.cnshell.desktop`，确认不再需要数据库备份后删除该目录。
4. 打开“钥匙串访问”，搜索 `com.cnshell.desktop`，核对后删除仍遗留的 CNshell 条目。

Windows：

1. 在 CNshell 连接库的“已删除项目”中永久删除所有连接，使应用先清理对应 Windows 凭据管理器条目。
2. 打开“设置 → 应用 → 已安装的应用 → CNshell → 卸载”。普通卸载会删除程序、开始菜单项和受管 helper，但保留 `%APPDATA%\com.cnshell.desktop` 中的数据库与备份，方便重装恢复。
3. 如需完整清理，在确认不再需要备份后删除 `%APPDATA%\com.cnshell.desktop`。
4. 打开“凭据管理器 → Windows 凭据”，核对后删除仍遗留的 `com.cnshell.desktop` 相关条目。

卸载不会修改远端服务器、`authorized_keys` 或防火墙。端口转发和受管 FreeRDP sidecar 会随 CNshell 进程退出。

## 验收状态

上述步骤是正式操作说明。自动化会覆盖 Windows x64 静默安装、覆盖升级、卸载、数据保留和重装，ARM64 只做编译与包结构验证；Windows 10/11/ARM64 真机、无开发环境的 Ventura/Sonoma/Sequoia 与 Intel Mac 仍属于外部验收项，详见 `docs/ACCEPTANCE.md`。
