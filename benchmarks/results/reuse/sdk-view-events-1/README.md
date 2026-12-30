# 活动视口的只读事件

Windows x86_64 GNU，Core Ultra 9 285K，rustc 1.100.1。运行 [Rust 宿主](../../../../rust/formo_plugin_host/tests/views.rs) 和真正的 [Model Info](../../../../rust/plugins/model_info/src/lib.rs) WASM，均为锁定依赖的 release。WASM SHA-256 为 `07DFE470F957B755F41DDD46222631356274CF85B0D5B3069228FDC3DB425A08`。

## 计时

新增能力，只报绝对成本。[原始记录](samples.jsonl)按执行次序保留 9 轮、每轮 3 个范围，未排除任何样本。各列分别取最快有效整次，单位 ms。不能拼接为一次端到端耗时。每轮加载模块一次，依次测相机、六主题、长标识六主题。相同的 `load_module_ns` 是这一轮共同的一次加载，最快 7.4789 ms。后两个范围可能受同轮预热影响。

| 范围 | 首次字段 JSON 字节 | 已加载模块后创建实例并投递首个快照 | 连续 60 次相机变化并验证输出 | 连续 60 次相同输入并判定跳过 |
|---|---:|---:|---:|---:|
| 仅相机 | 649 | 1.3739 | 4.7964 | 0.0099 |
| 六主题，选择两个 | 947 | 0.8087 | 6.0174 | 0.0191 |
| 六主题，10 万个选中，传 128 个 256 字节标识 | 34,096 | 0.6390 | 12.9250 | 0.8996 |

每组用一个新实例，首次快照后连续变更平移偏移。整批含宿主组包、授权和顺序校验、序列化、WASM 执行、反序列化、输出模式和结果核对。字段字节数仅指首次 `Fields`。16 MiB 为单个 WASM 线性内存硬上限。未测进程峰值、UI 刷新、网络、画面或输入延迟。控制台相邻两次启动至少间隔 50 ms。没有等价旧基线，不评估优化收益。

## 回放

[原生工作台测试](../../../../rust/formo_workbench/src/plugin_views.rs)通过 [工作台服务](../../../../tests/test_formo_model_observers.py)在临时文档上执行。使用 egui 离屏建模窗格，记录当次绘制的相机和有效画幅。改变选择后扣留一次回包，在下次检查前切换机位和环境。丢弃第 2 次通知，以第 3 次完整快照恢复。验证隐藏、换窗格、撤销订阅、换会话和卸载。没有新增模型修订或历史。未创建 GPU 设备或实际渲染图像。

## 复现

在仓库根目录使用同一 Cargo 输出目录。以下示例使用默认输出目录。

```powershell
cargo build --locked --release --manifest-path rust/Cargo.toml --target wasm32-unknown-unknown -p formo_model_info
$cargoTarget = (cargo metadata --locked --no-deps --format-version 1 --manifest-path rust/Cargo.toml | ConvertFrom-Json).target_directory
$env:FORMO_INFO_WASM = (Resolve-Path -LiteralPath "$cargoTarget/wasm32-unknown-unknown/release/formo_model_info.wasm").Path
cargo test --locked --release --manifest-path rust/Cargo.toml -p formo_plugin_host --test views -- --ignored --nocapture --test-threads=1
```

另按[插件文档](../../../../docs/formo-plugin-api.md)构建 CLI、桌面库测试程序和过渡宿主扩展。设置 `FORMO_CLI`、`FORMO_WORKBENCH_TESTS` 后运行 `python -m pytest -q tests/test_formo_model_observers.py`。
