# 远端监控 1.1.0

[下载 Windows 配套包](https://github.com/soilterrapain/daozai-remote-monitor/releases/tag/v1.1.0) · [采集器源码](https://github.com/soilterrapain/daozai-remote-monitor/tree/v1.1.0/bridge/source)

在岛仔里查看最多 20 台 Windows 主机。常驻位按列表顺序显示前三台允许常驻的主机。每台可选「详情与常驻」「仅详情」「停用」。

## 如何开始

1. 需要单独运行配套的 Windows x64 采集器 1.1。源码随配套包提供，位于 source 目录。仅安装集市插件无法采集。手动运行 daozai-compute-collector.exe --app "岛仔程序的完整路径"，或使用配套安装器生成的快捷方式。退出岛仔约 20 秒后采集器结束，也可在任务管理器结束同名进程。
2. 启用插件，在「授权数据源」选择 %APPDATA%\Daozai\compute-plugin-status.json。文件由采集器创建。添加主机时保留「本机」即可先看本机数据。修改后等待下一次刷新，岛仔每 60 秒刷新一次。
3. 远端需 Windows OpenSSH、PowerShell 和免交互登录。先在终端核对主机密钥并确认 SSH 登录正常。地址可填 SSH 别名或 用户@主机，端口 0 和「默认」沿用 SSH 配置。只填密钥路径，切勿粘贴密钥内容。Tailscale 解析需要本机已安装并登录客户端。

## 选择模式

| 模式 | 显示内容 |
|---|---|
| 综合 | CPU、GPU、GPU 温度、显存，内存可选 |
| CPU 与内存 | CPU、物理内存，跳过显卡查询 |
| GPU 与显存 | GPU、GPU 温度、显存 |
| 内存与显存 | 物理内存、显存 |
| 自定义 | 独立选择上述五项。只看内存时打开内存，关闭另外四项 |

C、G、T、M、V 分别表示 CPU 使用率、GPU 使用率、GPU 温度（℃）、物理内存和显存。两类容量在详情中显示百分比和已用/总量（GiB），常驻位只显示百分比数值。显卡取 nvidia-smi 返回的第一张卡。缺失项显示 --。黄色「上次读数」表示查询失败，满 120 秒的读数在刷新时隐藏。快照超过 90 秒未更新时撤下常驻读数。

## 数据与权限

插件只申请 source.read=file，读取用户授权的本机 UTF-8 JSON。schema 为 1，updated_at 为 Unix 秒，hosts 为数组。每项包含 name、local、detail、age（距上次成功的秒数）、failed、sample。sample 包含 cpu_load、gpu_load（百分数）、gpu_temperature（℃）和 memory_used、memory_total、gpu_memory_used、gpu_memory_total（MiB）。无读数用 null。invalid 表示设置错误。其他采集器可按这些字段输出，自行负责采集与更新。

配套采集器独立于插件沙箱，读取本机岛仔保存的本插件设置和授权记录，按配置调用系统工具或经 SSH 在指定主机执行查询。采样间隔为每轮完成后等待 10–60 秒，默认 15 秒。模式控制显示，部分模式仍会采集未显示的 CPU 或显卡指标。快照包含自定义主机名，请使用非敏感简称。请勿分享个人设置、日志或实测快照。停用或撤销授权后，运行中的采集器在下次检测时停止发起查询，已发出的查询可能仍在完成。

## 源码与构建

- plugins/personal.compute-monitor 包含岛仔插件，bridge/source 包含 Rust 采集器。
- Windows x64 安装 Rust MSVC 工具链及 C++ 构建工具后运行 `cargo build --locked --release --manifest-path bridge/source/Cargo.toml`。
- 将 bridge/source/target/release/daozai-compute-collector.exe 放到 bridge 目录，并将 plugins/personal.compute-monitor 复制为 bridge/plugin，再运行 bridge/install.cmd。也可直接使用 Release 中的完整包。
- 插件所用岛仔相关素材的原始许可见 plugins/personal.compute-monitor/LICENSE。集市与 Gitee 镜像获授权分发审核通过的版本。

![插件封面](plugins/personal.compute-monitor/cover.png)
