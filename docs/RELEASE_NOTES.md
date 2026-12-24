# CNshell v0.2.1

本次更新改进了跨电脑迁移、同步和远程文件编辑。已安装 v0.2.0 的用户可以在应用内检查更新。

## 换电脑前请先看这里

- 新版可读取 v0.2.0 的备份。**请先将两台电脑都升级到 v0.2.1 或更高版本**，再用新格式导出或同步。旧版无法读取新备份。
- 在“设置 → 连接与安全 → 连接库备份”选择“导出含凭据的加密备份”，可迁移连接、分组、跳板机、代理、RDP 设置和已保存的密码。请单独保管备份口令。
- 导入时先预览。遇到同 ID 连接，默认保留本机记录，也可以保留双方或确认覆盖。私钥和证书文件需要另行转移，RDP 目录映射需要重新授权。
- “历史快照”保留最近 10 份本机配置，可以预览恢复。快照无法找回被覆盖的密码。普通导出和快照中仍有备注、启动命令和环境变量，请妥善保管。

## 其他修复

- 本地目录和 WebDAV 同步跳过相同内容，阻止空连接库覆盖已有同步包。同步完成后刷新连接列表。
- macOS 旧钥匙串条目首次迁移时仍可能逐项询问。中途取消后，已完成的授权会保存下来。
- 远程文件读取失败时保留可复制的只读草稿。读取成功前不会写回远端。
- 切换 MCP 客户端时清空上一客户端的配置和授权草稿，忽略延迟返回的旧结果。
- 修复 exFAT 上的 macOS 元数据文件导致原生构建失败的问题。

## 下载选择

- macOS 13 或更高版本、Apple Silicon/Intel：`CNshell_0.2.1_universal.dmg`
- Windows 10 22H2（build 19045）或 Windows 11 x64：`CNshell_0.2.1_x64-setup.exe`
- Windows 11 ARM64：`CNshell_0.2.1_arm64-setup.exe`；该架构尚缺少原生设备验收

安装前必须从本 Release 下载 `SHA256SUMS.txt` 并核对 SHA-256。不要从第三方分发站、网盘或聊天附件安装 CNshell。

## 系统安全提示

macOS 包采用 ad-hoc 签名，没有 Developer ID 和 Apple 公证，Gatekeeper 会显示来源或开发者验证提示。确认下载来源和 SHA-256 后，可在 Finder 中对 CNshell 使用右键“打开”；不要执行 `xattr -cr`，也不要关闭 Gatekeeper。

Windows 安装包尚未做 Authenticode，SmartScreen 可能显示“未知发布者”或信誉提示。只有安装包来自本 Release 且 SHA-256 完全一致时才继续；不要关闭 SmartScreen、Defender 或全局降低系统安全设置。

Tauri updater 更新包使用独立 minisign 密钥签名，应用会校验 `.sig`；这项签名用于更新完整性，不能替代 Developer ID、Apple 公证或 Windows Authenticode。

如果当前 Windows 版是 `v0.2.0-beta.12`，且旧程序已因无法访问 `raw.githubusercontent.com` 而检查更新失败，需要从本 Release 手动下载对应架构的安装器覆盖安装一次。`v0.2.1` 启动后，后续更新即可使用新的主通道和备用通道。

## 希望重点验证

1. 在 macOS 选择“设置 → 连接与安全 → 连接库备份 → 导出含凭据的加密备份”。首次迁移旧凭据时允许系统完成旧条目授权，再次导出应不再按连接数量重复弹窗。
2. 将加密备份导入 Windows，确认使用同一备份口令即可解密，密码凭据写入 Windows 凭据管理器并能正常认证；错误口令不得写入部分连接。
3. 在 Windows 连续导入同一份同步包两次，确认第二次没有多余的连接和跳板机副本。
4. 在 90%、100%、110% 和 125% 界面缩放下检查口令表单与设置页，确认输入框、显隐按钮、错误提示及操作按钮没有遮挡或溢出，并可完全使用键盘操作。
5. 在五种协议间往返切换，确认各协议草稿独立，本地身份与系统默认值正确，固定保存区及“保存并连接”可用。
6. 检查文件路径栏、传输队列和自动化任务；切换深色、浅色与高对比主题，并回归 Windows 100%/125%/150%/200% DPI 与中文 IME；ARM64 仍为 Preview。

请使用 [真机反馈](https://github.com/YaphetS0903/CNShell/issues/new?template=release_report.yml) 提交结果。问题报告中不要包含密码、私钥、令牌、完整主机地址或未经检查的诊断文件。

## 可选的系统代码签名

GitHub Releases 与 Tauri updater 签名已经提供应用内一键更新，不依赖 Apple Developer Program。以后若取得 Developer ID 或 Windows 代码签名服务，可以启用仓库现有的 `Signed Cross-platform Release Candidate` 流程，改善 Gatekeeper 和 SmartScreen 首次安装体验；届时继续沿用同一 updater 公钥、版本清单、SHA-256 与源码附件门禁。
