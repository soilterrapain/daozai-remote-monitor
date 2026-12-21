# 远端监控 1.2.0 · Windows x64 预览版

[下载完整安装包](https://github.com/soilterrapain/daozai-remote-monitor/releases/download/v1.2.0-installer.1/remote-monitor-1.2.0-windows-x64-installer.1.zip) · [发布记录与 SHA-256](https://github.com/soilterrapain/daozai-remote-monitor/releases/tag/v1.2.0-installer.1) · [安装脚本和采集器源码](https://github.com/soilterrapain/daozai-remote-monitor/tree/v1.2.0-installer.1/bridge)

远端电脑需要 Windows OpenSSH、PowerShell 和已验证指纹的免密 SSH 登录。只在运行岛仔的电脑上安装配套程序。完整解压后，打开岛仔，双击 install.cmd，点「开始设置」。图解和指标预览见「使用指南.html」。

已从岛仔安装 1.2.0 时，可跳过第 1 步。ZIP 里的插件供手动安装。首次安装默认没有主机，请在第 3 步添加。

1. 如未安装插件，到「设置 → 插件 → 已安装 → 开发者工具 → 安装本地插件」，打开助手指定的 plugin.json，启用插件。
2. 在「已安装」的「远端监控」行点「授权数据源 → 选择并授权读取文件…」，只选 %APPDATA%\Daozai\compute-plugin-status.json。可选的助手仅在五分钟内代填空文件名，打开文件和授权由你确认。
3. 打开「设置 → 远端监控 → 监控主机 → 添加一行」，将 SSH 地址中的「未填写」替换为自己的 SSH 别名、用户名@电脑名或用户名@IP，点「保存设置」。可粘贴单条 ssh alex@lab-pc，不带参数。Tailscale 也填同一格，例如 alex@100.101.102.103，地址换成你自己的。

首次安装不添加本机。名称默认按列表编号，可自定义。使用上移、下移、删除和停用管理设备。只有非默认端口、指定私钥路径或主机密钥别名时，才需在页面末尾「SSH 高级设置」添加对应的 SSH 地址。变更或移除地址时也请同步清理对应高级设置。不要粘贴密码、私钥内容或含其他命令的输入。

日常双击桌面「岛仔（远端监控）」启动。首页每页 3 台，最多 20 台。点页码「选设备」跳到指定设备所在页。点「设备明细」查看每个 CPU 插槽和每张 NVIDIA 显卡，每页 6 项。温度缺失不代填。系统内存每台统计一次。

- 在岛仔的「远端监控」设置选指标。每一行选四个位置之一，改完点「保存设置」。默认 CPU 占用、GPU 占用和 GPU 温度两处都看，内存、显存仅首页，CPU 温度关闭。常驻需开启「在岛上常驻显示」，每 8 秒轮换下一组。主机选择「仅首页」时，该主机不会进入常驻。
- 断线后退出常驻，灰色「上次读数」满 120 秒隐藏，整份快照满 90 秒失效。采样默认每轮完成后等 15 秒，岛仔文件源画面每 60 秒刷新。
- 岛仔 0.6.74 使用兼容清单。助手按版本选择。旧版在授权前可能只显示宿主提示，请跟随安装助手。
- 安装器不会替换岛仔里已经安装的插件记录，不会自动签发授权。若使用较早版本，请先备份设备配置，勿并行启动两个采集器。卸载时先在岛仔移除插件，退出采集器后移除桌面快捷方式和安装目录。设备配置可另行保留。

## 数据与权限

插件只读授权的本地快照。配套采集器独立于插件沙箱，只有本插件启用、详情页开启、状态文件授权匹配后才按设备列表进行本机或 SSH 查询。设备保存在岛仔原生主机列表中。不要分享设备文件、快照、日志或个人配置。撤权或停用后，运行中的采集器下次检查会停止发起采集，进行中的查询可能稍后结束。

快照 schema 为 1，updated_at 是 Unix 秒数。hosts 每项含 name、local、detail、failed、issue、age、sample。issue 只给故障类别，不记录地址或 SSH 原始输出。单台读数有 cpu_load、gpu_load（百分数），cpu_temperature、gpu_temperature（摄氏度），memory_used、memory_total、gpu_memory_used、gpu_memory_total（MiB）。cpus 与 gpus 分别为可选的插槽和显卡数组，包含设备 index 和对应读数。不支持的值为 null。GPU 占用率和温度分别取最高值，显存只合计有完整信息的设备组。CPU 温度来自运行中的 Core Temp 或 LibreHardwareMonitor、OpenHardwareMonitor 提供的可靠 CPU 温度。

## 停用和撤销授权

在岛仔停用插件或撤销文件授权后，采集器停止发起新查询，进行中的查询可能稍后结束。退出岛仔约 20 秒后采集器退出，也可在任务管理器中结束 daozai-compute-collector.exe。要手动启动，请运行 daozai-compute-collector.exe --app "岛仔程序完整路径"。

升级前请先备份主机设置。旧版把密钥与端口保存在主机行里，新版将这些选项分开保存。升级前请记下特殊设置，按对应的 SSH 地址重新填写。不要公开自己的配置、私钥或快照。
