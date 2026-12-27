# CNshell v0.3.1

本次修复了部分网络下可以检查版本，却无法下载更新包的问题。打开「设置 → 关于与支持 → 软件更新」即可选择更新代理。

- 默认跟随系统代理。也可以指定本机 HTTP 或 SOCKS5 端口，或选择直连。更新代理只用于软件更新。
- 取消两分钟的整包下载时限，连接或读取超时会自动重试。GitHub 发布包支持切换到官方 API。
- 下载时可以查看速度和预计剩余时间。暂停或中断后重新检查并确认，可继续下载相同更新包。
- 下载、准备和安装失败分别提示。安装前仍会核对签名、检查未保存的工作和传输任务。

**从旧版升级**　上述改进安装后生效。如果旧客户端无法下载，请通过浏览器下载下方对应的安装包，核对 SHA-256 后退出 CNshell 并覆盖安装。请先保存编辑内容并确认传输已完成。

## 下载安装

| 系统 | 安装包 |
| --- | --- |
| macOS 13 及以上，Apple Silicon 和 Intel | [CNshell_0.3.1_universal.dmg](https://github.com/YaphetS0903/CNShell/releases/download/v0.3.1/CNshell_0.3.1_universal.dmg) |
| Windows 10 22H2（build 19045）及以上，Windows 11 x64 | [CNshell_0.3.1_x64-setup.exe](https://github.com/YaphetS0903/CNShell/releases/download/v0.3.1/CNshell_0.3.1_x64-setup.exe) |
| Windows 11 ARM64 | [CNshell_0.3.1_arm64-setup.exe](https://github.com/YaphetS0903/CNShell/releases/download/v0.3.1/CNshell_0.3.1_arm64-setup.exe) |

请从本仓库的 Release 下载，并使用 [SHA256SUMS.txt](https://github.com/YaphetS0903/CNShell/releases/download/v0.3.1/SHA256SUMS.txt) 核对安装包。Windows ARM64 尚缺少原生设备验收。

## 系统安全提示

macOS 包使用 ad-hoc 签名，未使用 Developer ID，也未经过 Apple 公证。请核对来源和 SHA-256，不要关闭 Gatekeeper。

Windows 安装包未使用 Authenticode 签名，系统可能提示未知发布者。请核对来源和 SHA-256，不要关闭 SmartScreen 或 Defender。

应用内更新使用 Tauri minisign 签名校验更新包。这项校验不能替代 Developer ID、Apple 公证或 Windows Authenticode。

欢迎通过[真机反馈](https://github.com/YaphetS0903/CNShell/issues/new?template=release_report.yml)报告问题。遇到显示或输入问题时，请注明缩放比例（如 Windows 100%/125%/150%/200% DPI）和中文 IME。请勿附上密码、令牌、私钥或完整主机地址。
