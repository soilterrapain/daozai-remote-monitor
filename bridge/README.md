# Windows x64 配套包

解压到独立目录，运行 install.cmd 并选择 daozai.exe。安装器复制到 %LOCALAPPDATA%\DaozaiRemoteMonitor，创建桌面「岛仔（远端监控）」快捷方式，不改开机启动项。缺少 VCRUNTIME140.dll 时安装微软官方 Visual C++ x64 运行库。

已从集市安装同版本插件时，直接使用新快捷方式并授权文件。本地试装时，先在岛仔开发者工具选择安装本地插件，打开 %LOCALAPPDATA%\DaozaiRemoteMonitor\plugin\plugin.json。其余操作见 plugin/README.md。

旧版升级前备份本机插件设置，退出旧采集器。新旧版本共用插件 ID、状态文件和进程互斥锁，不能同时运行。需要同步更换插件和采集器，旧快捷方式可能仍指向旧程序。手动启动示例（PowerShell，在解压目录执行）

    .\daozai-compute-collector.exe --app "D:\Apps\Daozai\daozai.exe"

退出岛仔，或通过任务管理器结束采集器。卸载时在岛仔中卸载插件，移除本包创建的快捷方式和安装目录。设置及快照可能包含隐私，按需在本机清理。

源码位于 source，Windows Rust MSVC 环境中执行 cargo build --release --locked --manifest-path source/Cargo.toml。采集器依赖岛仔本地记录格式，岛仔升级后如无法读取设置，请核对插件授权和记录格式。
