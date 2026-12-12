# Qt 建模工具与 Rust 指针入口

按 `tools/*.py` 的具体工具类清点。表中以文件名省略扩展名，Rust 路径均相对 `rust/formo_workbench/src/`。这是源码入口对照，不能替代两端的逐项实机验收。

Qt 的 `views/icons.py` 定义图形和热点，`views/viewport/interaction.py` 按当前工具、修饰键和临时导航切换，`views/viewport/overlay.py` 负责视口反馈。`tools/base.py` 提供推断与锁平面的公共逻辑。Rust 在 `view_grid.rs` 选择当前视口工具，`tool_cursor.rs` 处理指针，`viewport.rs` 与 `viewport_*.rs` 绘制随鼠标变化的几何和标注。表中大写的工具名对应 `modeling_tools.rs` 中的 `Tool`。

| Qt 文件 | 鼠标交互重点 | Rust 入口 |
| --- | --- | --- |
| select | 点选、正反向框选、进入组 | Select |
| line、freehand | 铅笔尖对准落点，连续画线、拖画轨迹 | Line、Freehand |
| rectangle、rotated_rectangle | 对角矩形、定底边与旋转平面 | Rectangle、RotatedRectangle、viewport_dial |
| circle | 圆和正多边形的法向、中心与半径，Ctrl 辅助圆的圆心、象限、切点、交点 | Circle、Polygon、viewport_guide_circle |
| arc | 两点弧、三点弧、圆心弧、扇形分步预览 | TwoPointArc、Arc、CenterArc、Pie |
| change_axes | 定原点和轴方向 | ChangeAxes、viewport_axis |
| move、pushpull | 移动基点与目标、沿面法向推拉，复制或保留底面时加号 | Move、Extrude |
| rotate、protractor | 贴面量角盘、基准臂、角度捕捉和扫角 | Rotate、Protractor、viewport_dial |
| scale、scale_manager、flip | 包围盒控制柄、精确缩放、选镜像平面 | Scale、precise_scale、Flip |
| offset、fillet | 偏移轮廓、选边倒角和圆角 | Offset、Bevel、bevel |
| followme | 预选路径后点截面，或先点截面再循边，Alt 取面边界 | follow_me、viewport_follow_me |
| eraser、paint | 拖扫、隐藏、柔化与恢复边线，油漆桶按 Alt 切吸管 | Erase、Paint、viewport_eraser_tests |
| texture_position | 抓手、拖针、绿针旋转与缩放 | texture_position、viewport_texture_position、viewport_dial |
| tape、guide_point | 测距、辅助线、辅助点 | Tape、GuidePoint |
| dimension、text | 尺寸两端及偏移、文字引线定位 | annotations |
| section、section_box | 剖切平面、剖切盒面控制柄 | annotations、viewport_boxes |
| solid_tools | 外壳、并集、相减、修剪、相交、分割，按顺序拾取对象 | solid_tools、视口编号提示 |
| place_group、paste | 组件或剪贴板内容随定位点平移 | components、Paste。粘贴超过 6000 条边时仅抽样显示预览线 |
| image | 定首角、等比拉框、Shift 自由尺寸、输入尺寸 | 文件菜单 ImportImage、reference_image、viewport_material |
| north | 两点定正北方向、输入角度 | north、viewport_north |
| geopath | 节点连线、移动节点和闭合 | site_trace、viewport_geopath，限桌面端 |
| terrain | 网格、起伏、平台、边线投影、高程，从点或等高线生成 | terrain_sculpt、viewport_terrain，限桌面端 |
| walkthrough | 放置相机、环顾、行走、第一人称 | walkthrough、viewport_walkthrough，限桌面端 |
| photo_match | 拖动照片匹配控制点 | photo_match，限 Windows |

## 常用操作与验收要点

- 选中一个组后按 `Q`，在墙面、屋顶和空白处移动。量角盘应通过光标落点，随平面转向，随模型缩放时仍能读清刻度。单击定中心，也可从中心按下并拖出自定义轴。确定基准臂后，靠近圆盘按 15° 捕捉，移到远处细调，吸附到实际几何时以几何为准。按 `Ctrl` 切换旋转副本，复制时显示橙色加号。
- 首点之前按 `→`、`←`、`↑` 分别锁定法向 X、Y、Z，再按一次解除。`↓` 取当前参考方向，按住 `Shift` 临时保持朝向。自定义轴覆盖先前锁定，状态栏同步清除锁面提示。
- 按 `Shift+H` 使用量角器，按 `Ctrl` 切换生成辅助线和仅测角。旋转矩形定好底边后，第二个量角盘应转到与底边垂直的平面。
- 矩形工具轻按 `Ctrl` 切换中心和角点，指定对角时按住 `Shift` 画正方形。两点弧用 `A`，圆心弧用 `Shift+O`，倒角用 `Shift+F`。
- 按 `W` 路径跟随，在组内可预选路径后点截面，也可先点截面再沿边移动。按 `Alt` 取面的边界。按 `Shift+N` 定北，观察罗盘和吸附标签的间距。
- 操作中临时环绕或平移，放开后应恢复当前工具。移到分隔条、导航立方体或打开菜单时，检查指针是否让位给控件。按 `Esc` 取消后检查几何预览是否清除。

## 2026-12-12 双端复测

以 Qt 工具源码、按键分发和测试为行为参照。Windows 使用 egui 输入事件和 GPU 截图，Web 使用 Edge 的键鼠事件、画布截图及 CSS 光标热点。使用 Courtyard Pavilion 的测试副本，带工具构件的副本额外放置两个相交实体、一条双段路径、一个截面、一块带纹理的面和地形。两端分开运行，未覆盖原文件。

| 检查动作 | 预期与实测 |
| --- | --- |
| 屋顶边两端点测距，再点边标注 | 两者均为 10,700 mm。按 X 放置引线后直接打字，Ctrl+Enter 提交 |
| 按 Shift 拖矩形，按 ↓ 后松开 Shift，输入 800 | 两边均为 800 mm。旋转矩形可以两段分别按 Shift 固定方向、输入长度 |
| 墙面按 Ctrl 绘辅助圆，再切 L | 能吸附圆心和象限，锁红轴可落到另一侧交点。切线、双圆与错层用例另有 Rust 测试 |
| 指针静止时按 Ctrl 或 Alt | 复制、测角和取色图标即时更新。Web 的自动复查入口为 qa/workbench/release.cjs |
| 移动复制、旋转取消、推拉保留底面 | 一次性加号消失，取消时清除预览。持续按住 Ctrl 完成移动也不会自动开启下一次复制 |
| 组内橡皮擦 | Shift 隐藏、Ctrl 柔化、Ctrl+Shift 恢复。按下时锁定整笔模式，拖动中释放修饰键不影响本笔 |
| 选取缩放基点再输入 X 倍率 | 基点为 (−1, −8, 2)，倍率为 (1.2, 1, 1)。拖动侧边控制柄也能非等比缩放 |
| 依次点相交实体 | 外壳、并集、相减、修剪、相交、分割均提交并撤销。连续运算时禁用标记避开编号 |
| 先选路径再选截面，或先选截面再手动循边 | 均扫过两段路径并生成相同面数。按住 Alt 取面边界后可取消 |
| 拖动绿针、放手再按 Enter | 吸附 30°，抓手回到松开状态，退出纹理定位 |
| L 中键拖动，再用 Shift 加中键拖动 | 分别临时环绕和平移，松开恢复直线工具 |

Web 将 Ctrl+数字留给浏览器标签页，标准视图通过命令搜索或导航立方体切换。桌面端额外检查了地理路径绘制和擦除、地形工具、纵断面、观察点、环视、行走、第一人称与照片匹配。

## 仍有差异的入口

- Web 未编译地理路径、地形、漫游和照片匹配。桌面端的地形面板将从点或等高线生成做成选集命令，未复刻 Qt 的生成后继续键入参数重建。
- 参考图接入的是放置、显示、图层显隐、沿图片所在平面描线和未锁定图片的四边吸附。Rust 的普通网格拾取不会选中独立参考图，尚无对应的图片专用编辑入口。
- 环绕、平移、缩放、窗口缩放在 Qt 的视口交互层处理，Rust 对应 Orbit、Pan、Zoom、ZoomWindow。图纸工作区的选择、视图、尺寸、基线、文字、平移和缩放由 `sheets.rs` 单独处理，不属于上述建模工具表。
