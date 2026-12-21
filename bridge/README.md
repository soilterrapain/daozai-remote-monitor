# Windows x64 配套程序

[1.2.0 预览版下载与校验](https://github.com/soilterrapain/daozai-remote-monitor/releases/tag/v1.2.0-installer.1) · [远端监控](https://github.com/soilterrapain/daozai-remote-monitor/tree/v1.2.0-installer.1)

从发布页下载完整 ZIP 并解压运行 install.cmd。Git 源码目录不含 EXE。安装包中的 install.cmd 在根目录，其余脚本和 source 目录位于 files 下。配套程序在岛仔脚本沙箱外运行。

## 构建和核验

在本目录执行以下命令。需 Windows x64、MSVC 工具链和 Rust。

```powershell
cargo build --release --locked --manifest-path source/Cargo.toml --target x86_64-pc-windows-msvc
cargo test --release --locked --manifest-path source/Cargo.toml --target x86_64-pc-windows-msvc
Get-FileHash -Algorithm SHA256 .\files\daozai-compute-collector.exe
```

最后一条命令在解压后的 ZIP 根目录执行。发布包的 EXE SHA-256 为 `c25ddb0805cca07c43747359c9a576fda1826299c13639eb94f600d93f3dd1ce`。为保留实际验证过的二进制，随包源码中的 Cargo 包版本仍为 1.1.0。请以此发布记录的源码提交和 SHA-256 区分构建。此 EXE 与旧包不同。未声明 PE 文件可逐字节重现。

## 权限和运行

启动方式为桌面「岛仔（远端监控）」或 `daozai-compute-collector.exe --app "岛仔程序完整路径"`。采集器读取当前用户的插件设置和授权记录，写入一份本地监控快照。仅配置的主机会发起查询。远端使用系统 OpenSSH，禁止交互认证，严格校验主机指纹。SSH 私钥路径可选，不要填写私钥内容。

首次安装助手可以在 5 分钟内，向岛仔前台的指定文件对话框填入插件清单或数据文件路径。仅填空白的文件名框，由用户点击打开。可取消勾选，改为复制路径。助手不会代为授权。停用、撤权与退出的操作见插件 README。
