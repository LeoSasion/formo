# Windows 独立工作台与公开插件

[桌面回放](../../../../rust/formo_workbench/src/desktop_replay.rs) · [原始样本、程序摘要和失败记录](samples.txt) · [交付边界](../../../../docs/rust-standalone.md)

## 选中共享柱后移动原件

Windows 10 19045，Intel Core Ultra 9 285K。rustc 1.100.1，x86_64-pc-windows-gnu，release，standalone 与 qa-benchmark。实际运行后端 DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition，窗口请求尺寸 1500 × 880。七个 Rust WASM 模块已显式加载。回放只投递到测试进程。每次从同一个空白流程开始，用同一台机器和同一视角。系统有其他用户负载。

先建 400 × 600 × 2800 mm 的柱并转组件，再建 128 × 64 个共享摆放，间隔 4 m。全选 8193 件，从提交移动配方到工作台首次恢复就绪的输入帧计整次时间。包括命令、消息、快照、选区恢复与界面帧，不测屏幕实际扫描输出。只移动原柱 250 mm。每次计时后校验返回事件只更新该柱、位置正确、全部选中 ID 和顺序不变。撤销后验证原位。结束时单独撤销阵列、撤销原件，回到空白保存点。

| 代码 | 完整有效样本 | 最快一整次 |
| --- | --- | ---: |
| `ca940138` 原先为每件选中对象搜索对象表 | replay-14 的 0 至 5 | 485.386 ms |
| `56a069e9` 批量刷新时建立临时 ID 集合 | replay-15 的 0 至 5 | 461.028 ms |

整次节省 5.02%，保留，停止对这项功能的调优。未作均值或分段拼接。这个用例仍会有接近半秒的可见等待。其他模型规模、实体信息面板每帧的耗时、GPU 显示延迟和峰值内存没有从该数字推断。

### 验证中发现的问题

- replay-09 保留了同一个标签页，重开实际上激活已有项目。修正为明确关闭后再开，replay-10 验证新会话、原 ID 和空历史。
- replay-11 在推拉途中用配方旋转同一对象，旧手势继续保留。replay-12 的 120 阶段通过，验证查询不打断手势，写入后放弃过期的推拉和移动输入。
- replay-13 尝试在一个批次中建 8193 件，触发 8192 件上限。未产生时间样本。后续分两次创建，计时范围内仍只有一次平移。
- replay-16 打开 F3 搜索后，墙体确认仍在排队。修复后的 replay-17 通过，取消后再次绘墙及保存重开正常。两次专项功能回放均未启用大选区计时。
- 计时组的输入回放均完成。输出原始行保留在 samples.txt。独立环境下的客户机操作和菜单验证另见[阶段审查](../../../../docs/rust-stage-review.md)。

## 重放

关闭其他测试客户端，在仓库根目录的新 PowerShell 窗口运行。须安装 Windows GNU 工具链和 wasm32-unknown-unknown 编译目标。使用默认主机编译目标。生成的数据放在新目录中。测试完关闭该 PowerShell 窗口以结束本次环境设置。

```powershell
$ErrorActionPreference = 'Stop'
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PWD 'rust/formo_workbench/target' }
$names = 'formo_wall_tool','formo_inspector','formo_solids','formo_wall','formo_levels','formo_model_info','formo_survey'
$guests = foreach ($name in $names) { '-p'; $name }
cargo build --release --locked --manifest-path rust/Cargo.toml --target wasm32-unknown-unknown --target-dir $target @guests
if ($LASTEXITCODE) { throw 'Guest build' }
cargo build --release --locked --manifest-path rust/formo_workbench/Cargo.toml --target-dir $target --features 'standalone,qa-benchmark' --example desktop_replay
if ($LASTEXITCODE) { throw 'Desktop build' }
$modules = foreach ($name in $names) { (Resolve-Path -LiteralPath "$target/wasm32-unknown-unknown/release/$name.wasm").Path }
$dir = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ("formo-replay-" + [guid]::NewGuid()))
Copy-Item -LiteralPath "$target/release/examples/desktop_replay.exe" -Destination $dir.FullName
Set-Location -LiteralPath $dir.FullName
$env:Path = "$env:WINDIR\System32;$env:WINDIR"
Get-ChildItem Env: | Where-Object { $_.Name -match '^(PYTHON|PYO3|VIRTUAL_ENV|CONDA|QTDIR|QT_|FORMO_)' } | ForEach-Object { [Environment]::SetEnvironmentVariable($_.Name, $null, 'Process') }
$env:APPDATA = (New-Item -ItemType Directory -Path roaming).FullName
$env:LOCALAPPDATA = (New-Item -ItemType Directory -Path local).FullName
$env:FORMO_WORKBENCH_DATA_DIR = (New-Item -ItemType Directory -Path testdata).FullName
$env:FORMO_QA_SCREENSHOTS = $dir.FullName
$env:FORMO_QA_NATIVE_PLUGINS = '1'
$env:FORMO_QA_SELECTED = '1'
$env:FORMO_WASM_PLUGINS = $modules -join [IO.Path]::PathSeparator
$env:FORMO_WASM_ALLOW_MODELING = '1'
$run = Start-Process -FilePath "$PWD/desktop_replay.exe" -WorkingDirectory $dir.FullName -WindowStyle Hidden -Wait -PassThru -RedirectStandardError replay.log -RedirectStandardOutput out.log
Get-Content replay.log -Tail 10
Get-Content out.log
if ($run.ExitCode) { throw 'Replay failed' }
```

若只复测插件与模态确认，省去 `FORMO_QA_SELECTED` 这行。用上面实际生成的 `wall.fm` 做对照时，关闭回放窗口，回到有开发环境的仓库根目录。按 [API 测试说明](../../../../docs/formo-api.md) 设置原生 CLI 和墙体模块，将 `FORMO_STANDALONE_WALL_FM` 设为该文件的绝对路径。运行 `python -m pytest -q tests/test_formo_rust_tools.py::test_standalone_window_fm_matches_cli_and_mcp_after_reopen`。未指定文件时使用[解压包实际保存的墙体](../../../../tests/data/standalone/wall.fm)。
