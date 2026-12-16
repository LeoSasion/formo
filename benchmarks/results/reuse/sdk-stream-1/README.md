# 持续视口与相机同步的离线验收

Windows x86_64 GNU，rustc 1.100.1。使用 egui 实际建模窗格的绘制数据、内存中的标记图和模拟生产者。测试未启动图形后端、专业渲染器或 AI 服务。[记录](offline.txt)保留回放输出和开发中发现的重复帧错误分类。各次运行时间只作测试记录，不计算实时帧率。

## 已验证

- [96 次构图与画质请求](../../../../rust/formo_workbench/src/viewport_stream_tests.rs)共用一个会话。调用工作台真实的旋转、平移与缩放逻辑。切换 16∶9 和 4∶3 画框、透视、正交、两点透视、水平偏移和 100%、125%、150%、200% 像素比例。交互帧为 640×360 或 640×480，静止帧为 1920×1080 或 1920×1440。同一视图从交互切到静止时延续帧序。每次 5 个标记，共 480 个。相对原视口投影，连续坐标每轴最大误差 0.000123736 物理像素，最终显示最大误差 0.499877930。每帧确认相机和拾取射线不变。一次场景快照指令、95 次复用指令，无模型载荷。
- [宿主](../../../../rust/formo_plugin_host/tests/presentation/stream.rs)模拟任务延迟和连续 1,024 次机位变化。上一任务不释放时拒绝追加，等待期间仅保留最新视图并返回基础模型。恢复后只取新视角。过时图像不能在相同构图重新绑定。测试暂停、关闭、重开、授权代次改变、任务意外中断、重复帧、乱序、终态、视口替换、生产者与方案隔离。总字节限制包含正在显示与正在接收的两幅图。用引用计数检查换帧及关闭后的释放。
- 模拟摆放移动、改色、共享定义、灯光、贴图、环境、可见性、剖切和日照变化。未确认的中间修订、错误授权和缺口触发授权范围内的快照。只测试计划与校验，未实现面向渲染器的场景解析、传输或实际缓存。
- [桌面回放](../../../../rust/formo_workbench/src/plugin_events.rs)通过[工作台服务](../../../../tests/test_formo_model_observers.py)创建真实文档与两个物件。[模拟图像来源](../../../../rust/formo_workbench/src/plugin_views.rs)先后占用同一窗格，拒绝此前的帧，原模型射线回执相同，撤销、重做后命中一致。事务日志仍只有创建、撤销、重做三项。两个模拟来源只用于离线投递，不是两个已经接入的渲染插件。
- 已有[单帧验证](../sdk-viewport-1/README.md)继续验证低分辨率过早取整的误差、局部回填、裁剪和四分屏。早期连续模式回归在重复帧同时复用句柄时先报资源错误。现统一先验身份、帧序，再验资源。两种错误均拒收。

## 复测

在仓库根目录逐条运行。最后一条依赖[桌面与 WASM 测试环境](../sdk-view-events-1/README.md)。

```powershell
cargo test --locked --manifest-path rust/Cargo.toml -p formo_plugin_host --test presentation -- --test-threads=1 --nocapture
cargo test --locked --manifest-path rust/formo_workbench/Cargo.toml --lib viewport::snapshot:: -- --test-threads=1 --nocapture
cargo test --locked --manifest-path rust/formo_workbench/Cargo.toml --lib split_snapshots -- --test-threads=1
python -m pytest -q tests/test_formo_model_observers.py tests/test_formo_model_rays.py
```

完整的[持续会话契约与后续实机验收](../../../../docs/viewport-presentation.md#持续视口会话)区分原位显示、场景访问、捕获、联网及模型写入。
