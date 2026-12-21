# SCAU Link

华南农业大学校园网 Windows 原生客户端（`0.16.2`）。桌面界面基于 Rust 与 [NSH 0.9.0](https://github.com/longbridge/nsh/releases/tag/v0.9.0) 原生窗口、托盘、单实例、弹簧动画与虚拟化列表构建；C++20 后端无 WinRT 依赖，负责校园网认证、凭据管理、账务查询与 Ed25519 签名更新。

[GitHub Releases](https://github.com/Hubujiu/SCAU-Link/releases) · [便携包说明](docs/desktop-package-README.txt) · [安装说明](docs/installer-README.txt)

**0.14.5 起使用当前发布签名密钥。** 0.14.4 及更早版本需先退出旧客户端并手动下载安装一次（安装到原目录即可保留账号与设置），之后可自动接收签名更新。

## 使用

安装到所需目录，在“账号”页保存校园网账号和密码，然后选择有线 802.1X、SCAUNET Web 或 SCAUNET_1x。三种连接方式共用账号；网卡和学校参数在本机生成，无须原锐捷、抓包或导入配置。有线需要已安装的 WinPcap/Npcap，无线使用 Windows WLAN/EAP；电脑须有可用的 IP/DNS 配置。

新增账号时可以先绑定校园网或统一门户。在账号卡片上快速双击左键或通过右键菜单选择“管理”，即可补绑另一项或修改已有凭据。两者可使用不同用户名与密码；密码默认隐藏，点击眼睛图标可查看。联网时会跳过仅绑定统一门户的卡片；校园网账号用于联网，统一门户账号选填，用于查询余额、套餐、在线设备数及暂停/恢复校园网。解除门户绑定会保留校园网账号。

右键点击账号卡片，选择“校园网”可查看服务状态。绿色开关表示运行中，红色表示已停止。点击开关会直接提交暂停或恢复请求，暂停可能中断该账号的网络连接。绑定统一门户时，点击“测试门户密码”可在按钮内查看测试结果，再次点击可重试。

支持多账号拖动排序并按顺序登录，明确的账号拒绝重试一次后尝试下一账号；环境错误和未知认证结果不会盲目换号。当前成功认证的账号显示“活跃中”。主页与账号页查询余额、周期费用与已知期限，并按余额与周期明确区分服务器返回到期日与本地估算“预计到期”。Web 已放行但无法核实账号时显示“账号未确认”。

开机自启默认关闭；开启后在当前 Windows 用户登录时立即触发，等待网卡及驱动就绪，按保存凭据与首选/备用方式连接。静默启动不创建主窗口、直接常驻托盘，关闭窗口收起到托盘并自动释放进程工作集内存，认证核心异常后自动恢复。

在「设置 → 定时重连」中可配置每日本地重连时间（默认关闭，预设 `06:00`）。电脑休眠错过时间后当天唤醒会补执行一次；完全退出后不执行。

安装向导支持其他盘符、中文及空格路径，默认按当前用户安装并携带应用本地 VC++ 运行库；安装不启动认证、不安装驱动、不强制结束正在运行的客户端，卸载保留用户凭据与设置。

## 更新

在设置页可检查、下载并安装更新；系统空闲后亦可自动检查和下载。兼容更新可保留现有连接，新界面下次启动生效；完整安装需先断开连接，由独立助手等待主进程退出后执行。

更新包来自本仓库 GitHub Releases，使用标准 Windows TLS、Ed25519 签名与 SHA-256 校验。

## 数据与验证范围

账号和两套密码分别保存在当前 Windows 用户的凭据管理器。`%LOCALAPPDATA%\ScauLink` 保存设置、账号随机标识及脱敏日志。密码不进入命令行、普通配置或日志。向学校自助服务发送凭据前校验学校证书 SHA-256 指纹，GitHub 更新使用标准证书验证。仓库、安装包和源码包均不包含私人抓包、配置、Cookie 或发布私钥。

当前 `0.16.2` Release 本机 CTest **34/34** 全部通过（涵盖协议、有线/无线认证、Portal、TLS 指纹、账务解析、双密码凭据、日志增量缓存、签名更新以及 NSH 界面 UI Automation 交互检查），隔离安装/升级/卸载测试 **29/29** 通过。校园网实网认证与自助服务操作待实网复测。

## 构建

需要 Windows 10/11 x64、Visual Studio 2022 Build Tools、Windows SDK、CMake、Git、Python 3.12+ 与 Rust 1.97+（`x86_64-pc-windows-msvc`）。首次构建由 Cargo 按 `src/nsh/Cargo.lock` 拉取依赖。

```powershell
.\scripts\build.ps1 -Configuration Release
```

脚本按 `third_party/openssl/provenance.json` 的 SHA-256 校验按需下载 OpenSSL 3.5.9 源码与便携 Perl，在 `build/deps/` 下以最小 TLS 1.2 + Ed25519 配置静态编译，不将大型依赖归档纳入 Git。GitHub Actions 在 Windows 2022 上编译并执行全量离线检查，不使用校园账号或发布私钥。

运行 `build/Release/SCAU-Link.exe` 时需保持 `scau-auth.exe`、`scau-update.exe` 与运行库 DLL 在同一目录。使用 `--demo`、`--demo-package`、`--demo-update` 或 `--demo-first-run` 可在本地演示界面而不会发起校园认证。

```powershell
python scripts/package_desktop.py --preview
python scripts/build_installer.py --preview
```

打包脚本会校验程序、运行库与验证记录摘要；对应源码随安装包放在 `docs/source.zip`，便携包放在 `source/`。

界面图标使用 [Kubai Icons](assets/kubai/LICENSE)，应用纯图形标志源文件为 [assets/app-icon.svg](assets/app-icon.svg)。已生成的 PNG、ICO 与托盘资源随源码提供，正常构建无需图像工具。许可为 GPL-3.0，第三方许可见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
