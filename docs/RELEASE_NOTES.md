# CNshell v0.3.0

本次正式版更新了连接库、终端和文件区，增加多主机监控、工作区历史和 SFTP 续传。已安装 v0.2.0 或 v0.2.1 的用户可以打开「设置 → 关于与支持 → 软件更新」检查更新。

## 主要变化

- **连接与终端**　连接按分组显示，当前主机高亮。搜索能找到折叠分组中的连接。切换到远程桌面再回来时，SSH 终端保留原来的输出。
- **工作区**　可以保存命名工作区、找回最近 5 个版本、恢复目录和固定标签。断线重连时会显示倒计时，可手动取消。
- **文件与传输**　支持按连接收藏目录、批量暂停和继续传输。单文件 SFTP 重试时会校验已传部分，匹配后续传。校验会产生网络流量，SCP 和文件夹仍从头开始。
- **监控与系统服务**　在「工作区布局 → 监控中心」查看多台主机的趋势。通过「系统信息 → 系统服务」查看 Linux systemd 服务与日志。变更服务前请核对主机和服务名称。
- **存储管理**　清理会话日志前可以预览范围。正在写入的日志会保留。

## 修复与升级提示

- 修复了取消同名文件传输仍创建任务、切换目录后旧请求覆盖列表、外部编辑回传覆盖本地草稿等问题。
- 保留已有终端偏好。新配置默认使用 15 px 字号、1.35 倍行高和方块光标。
- 更新前请保存编辑内容并确认传输已完成。旧任务缺少连接标识时，重试需要重新选择连接。换电脑时请使用加密备份迁移已保存的密码，私钥和证书文件需要另行转移。
- 若旧版 Windows 客户端无法访问更新地址，可核对校验值后手动覆盖安装一次。

## 下载安装

| 系统 | 安装包 |
| --- | --- |
| macOS 13 及以上，Apple Silicon 和 Intel | [CNshell_0.3.0_universal.dmg](https://github.com/YaphetS0903/CNShell/releases/download/v0.3.0/CNshell_0.3.0_universal.dmg) |
| Windows 10 22H2（build 19045）及以上，Windows 11 x64 | [CNshell_0.3.0_x64-setup.exe](https://github.com/YaphetS0903/CNShell/releases/download/v0.3.0/CNshell_0.3.0_x64-setup.exe) |
| Windows 11 ARM64 | [CNshell_0.3.0_arm64-setup.exe](https://github.com/YaphetS0903/CNShell/releases/download/v0.3.0/CNshell_0.3.0_arm64-setup.exe) |

请从本仓库的 Release 下载，并使用 [SHA256SUMS.txt](https://github.com/YaphetS0903/CNShell/releases/download/v0.3.0/SHA256SUMS.txt) 核对安装包。Windows ARM64 尚缺少原生设备验收。

## 系统安全提示

macOS 包使用 ad-hoc 签名，未使用 Developer ID，也未经过 Apple 公证。请核对来源和 SHA-256，不要关闭 Gatekeeper。

Windows 安装包未使用 Authenticode 签名，系统可能提示未知发布者。请核对来源和 SHA-256，不要关闭 SmartScreen 或 Defender。

应用内更新使用 Tauri minisign 签名校验更新包。这项校验不能替代 Developer ID、Apple 公证或 Windows Authenticode。

欢迎通过[真机反馈](https://github.com/YaphetS0903/CNShell/issues/new?template=release_report.yml)报告问题。遇到显示或输入问题时，请注明缩放比例（如 Windows 100%/125%/150%/200% DPI）和中文 IME。请勿附上密码、令牌、私钥或完整主机地址。
