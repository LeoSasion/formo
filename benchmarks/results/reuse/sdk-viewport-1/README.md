# 原位图像的离线验收

2026-12-17，Windows x64，Rust 1.100.1 GNU。使用原生桌面工作台的 egui 布局、相机和取景逻辑，模拟资源和合成标记图。未启动图形客户端，未申请 GPU，未发起外部图像请求。结果只验证坐标和状态契约。

[公开类型](../../../../rust/formo_api/src/viewport.rs) · [视口约定](../../../../docs/viewport-presentation.md) · [真实画框与标记](../../../../rust/formo_workbench/src/viewport_snapshot.rs) · [四分屏](../../../../rust/formo_workbench/src/view_grid.rs) · [资源与进度](../../../../rust/formo_plugin_host/tests/presentation.rs) · [测试输出](results.txt)

- 透视、正交、两点透视、照片匹配四种构图，100%、125%、150%、200% 缩放，每图检查四角附近和中心。前三种使用 1920 × 1080 有效区。照片匹配跑 1600 × 1200 和 2048 × 1536 两种图。共 100 个标记。全程保留实际画框、镜头偏移、窗格偏移和补边。
- 与 `Frame::screen` 对照，每轴最大连续坐标偏差 0.000115653 物理像素。保留中间坐标，最后按落屏像素中心取整，最大偏差 0.5。已在源图取整时，足够分辨率组的最大偏差为 0.445。低分辨率照片匹配组在 200% 缩放下达到 0.533245468，超过半像素。首轮 80 点测试因此失败，现保留该反例，另测完整精度的往返及目标端取整。源图损失无法靠映射消除。
- 四分屏各自使用实际绘制区域，任意两窗格不重叠。重新创建的同编号窗格不能沿用旧身份。相机回到原位也不恢复旧请求。裁剪只改变可见范围。
- 宿主测试覆盖补边、局部回填、乱序和重复进度、结束后迟到、跨插件和句柄代次、分配限额、尺寸溢出、无效区域、取消、隐藏、恢复、失效与释放。捕获权限不授予展示，已有结果不能作为干净捕获资源。实际底图、外部传输、颜色合成、硬件渲染与历史方案回看均未在本阶段实现。

```powershell
cargo test --locked --manifest-path rust/Cargo.toml -p formo_plugin_host --test presentation -- --test-threads=1
cargo test --locked --manifest-path rust/formo_workbench/Cargo.toml --lib viewport::snapshot -- --test-threads=1 --nocapture
cargo test --locked --manifest-path rust/formo_workbench/Cargo.toml --lib split_snapshots -- --test-threads=1
```
