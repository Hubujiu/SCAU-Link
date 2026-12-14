SCAU Link {VERSION} · Windows x64 原生客户端

运行 SCAU-Link.exe，保持 scau-auth.exe、scau-update.exe 和运行库 DLL 在同一目录；三个程序一起更新。
界面基于 Rust 与 NSH 0.9.0 原生桌面框架构建，无浏览器/WebView 运行时；后端采用 C++20 实现认证、凭据管理、账务查询和签名更新。

首次在“账号”页添加校园网账号或统一门户账号，双击卡片或右键选择“管理”可修改和补绑凭据。
连接页支持有线 802.1X、无线 Web（SCAUNET）与无线 802.1X（SCAUNET_1x），三种方式共用已保存账号。
有线认证需要本机已安装 WinPcap/Npcap；无线认证使用 Windows WLAN/EAP，无需 Npcap。

支持多账号拖动排序、右键置顶/管理/校园网暂停恢复/删除，以及开机自启、静默启动、小窗模式与每日定时重连。
关闭窗口默认收起到系统托盘并自动释放窗口显存与工作集内存，点击托盘图标或再次启动即可恢复。
记录页支持搜索、状态与时间范围筛选、排序及虚拟化列表滚动，凭据不写入配置文件、日志或命令行。

配置与脱敏日志保存在 %LOCALAPPDATA%\ScauLink；账号名和密码保存在当前 Windows 用户的凭据管理器。
演示模式不发起校园认证、不读写正式凭据：SCAU-Link.exe --demo-package
许可为 GPL-3.0；对应源码和第三方许可见 source 目录与 THIRD_PARTY_NOTICES.md。
