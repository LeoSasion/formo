# Rust 开源技术复用目录

[迁移路线图](workbench-rust-migration.md) · [项目规则](../AGENTS.md) · [行为契约](../rust/RULES.md) · [已有计算入口](../benchmarks/results/workbench-rust-migration/kernel-map.md) · [关键调用与失败边界](rust-source-audit.md) · [实测证据](../benchmarks/results/reuse/README.md)

## 内置组件的边界和原始绘制面

M317 对照 Qt 的 PlaceGroupTool、core/triangulate.py 与原组件数据。直接 BuildMesh 会拒绝超出平面容差的多边形，统一从首点连线会穿过部分凹多边形。仅对内置资源中超差的面复用 facegeom::triangles、drawing_vector、triangulation::projected_triangles 和 earcut。analysis::intact 检查原环和内部边出现次数。沿直线回到首点的零面积扇尾只在原支承边上恢复分点。新对角线不得覆盖原边、其他面的分割或改变绕向。中心重定位用 precise_point，最终仍交给 BuildMesh。保留源文件和许可。无新依赖。

## 旧模型插入

M316 的[旧版插入读取](../rust/formo_core/src/model/document/legacy_insert.rs)复用 resource_zip 的原始成员名、文件头、长度与 CRC 校验，只按用途传入不同的字节上限。旧 Qt 的环直接存坐标，原生 BuildMesh 允许补边。为避免在读取时补出原件没有的边，先用 linework::key 精确索引已有端点，逐段核对外圈和洞边，再交给同一 Batch。朝向图片使用已有图像解码、PlaceFaceMeImage、贴图预算和视口绘制。插入仍走 prepare_model_insert 与 paste_geometry。无新压缩、几何或图片依赖。

## 场景序列与视频

M217–218。复用 `camera_timeline::frames`、`saved_render`、`CaptureTarget`、`png`、`image` 的 JPEG 编码以及 `tempfile` 的无覆盖提交。已有 MKV 客户端依赖文档服务，旧 Qt 编码器依赖 Qt Multimedia。现有依赖没有 Matroska 写入器。开发版只实现单路、逐帧可独立解码的 [Motion JPEG](https://www.matroska.org/technical/codec_specs.html#v_mjpeg)，按 [RFC 9559](https://www.rfc-editor.org/rfc/rfc9559.html) 写已知长度段、时间戳、关键帧和索引。文件通常比帧间压缩视频大。无音轨，透明背景用 PNG 序列。独立解码工具仅在验证目录使用，不增加运行时依赖。

## 局部旋转时联动相邻面

M215–216。沿用 `geometry::Orientation`、`edit::fold`、`linked::sweep`、`sculta_core::Bvh4` 和原有控制边检查。整圈包围盒不能分辨共点邻面，直线插值可能漏掉圆弧中段的碰撞。对局部旋转保留半径向量、切向量和有向转角。以二阶导数模长上界乘区间时长平方的八分之一界定圆弧偏离端点弦的距离，包围盒和区间分离检查均计入。三角形每个角都要在整个运动中与对边保持净距。无法证明时拒绝，保留原算法的递归和总量限制。未引入依赖。

## 移动顶点时折开相邻面

M213。复用 `explicit::plane`、`explicit::validate`、`edit::divide`、`linked::sweep` 和原有引用记录。显示三角形没有原面后继关系，也不一定沿移动点和固定边展开。按旧版 `_strip_triangles` 的顺序先连接连续的移动段和固定段，不能形成有效覆盖时使用原面三角剖分。只在请求和文件精度下都需要折线时切分，再用实际子面验证连续位移、舍入、开口控制和闭壳朝向。未引入依赖。

## 组编辑显示和坐标推断

M80 复用 formo_core 的 Drawing、Focus 已解析的实例范围、原有边索引与可见性检查。组外可见边只在坐标输入中参与参考点推断。隐藏时保留原始拾取源槽位，避免正在移动的选中元素指向其他实例，不生成对应绘图和吸附候选。面淡化复用已有顶点标志的高 8 位，避开原始面编号，边沿用已有淡化通道。沿用工作台偏好控件、serde 和本机原子写入，无新增依赖。

## 按图层着色

[原生视口](../rust/formo_workbench/src/viewport_native.rs)沿用 core/layers.py 的 12 色表，按图层名 UTF-8 字节的 CRC32 取色。内核现有 Layer 没有自定义色字段。工作台直接复用依赖树已有的 crc32fast 1.5（MIT 或 Apache-2.0），仅在启用时每层计算一次，不更改材质或拓扑。

## 独立连通片旋转

[局部旋转](../rust/formo_core/src/model/topology/linked.rs)复用 Orientation、sculta_core 的 Aabb 与 Vec3、原始选区展开、面环和存储精度校验。平移的线性扫掠不能证明旋转弧的净距，按每个顶点整圈轨迹在三个坐标轴上的振幅包围运动区间。与静止几何的包围盒相交时保守拒绝，可能挡住实际可行的小角度。未新增依赖。

## 贴图图片与投影

朝向相机的图片复用 [Tile 与 Reference](../rust/formo_core/src/model/textures.rs) 的像素、尺寸及刚性放置校验。原有固定平面不能按视口转向。沿用 [Frame 的视线与眼点](../rust/formo_workbench/src/viewport_image_trace.rs)，用 glam 计算竖直四角，显示、选择和框选共用。透明图支点按旧版 views/viewport/billboards.py 的底部 5% 可见带确定，用标准库 OnceLock 在不可变像素上缓存一次。直接读取 RGBA，无需额外的图像分析库或数值依赖。

[柔化边展开](../rust/formo_core/src/model/textures.rs)复用显式边界、邻面法向、sculta_core 向量和原生贴图校验。按切线、面内垂线与法向变换局部梯度，保持公共边两端的映射。已有投影只处理独立平面，不保留转角接缝。无需新增依赖。

[原生定位](../rust/formo_workbench/src/native_texture_position.rs)复用既有图钉交互、glam 向量与 formo_api 的正交放置。局部 UV 梯度在原始面平面内求逆，面环和法向来自原生拾取源。既有仿射映射足以描述移动、旋转、缩放和错切。黄钉的透视变形需要投影分母，暂不写入仿射格式。本轮没有新增依赖。

[旧版场景读取](../rust/formo_core/src/model/scenes/qt.rs)复用 serde 的严格字段校验、FM 镜头结构与 [JSON 等价校验](../rust/formo_core/src/jsondoc/proof.rs)。旧版场景没有稳定 ID，使用已有的 uuid v5 结合文档命名空间和原场景名生成。原始精度存于导入显示记录，渲染使用经核对的视口数值。无需第二份几何树或额外文件库。

[场景时间线](../rust/formo_core/src/camera_timeline.rs)复用原 [Python 适配层](../rust/formo_core/src/camera.rs)的帧归属、余数取整、最短转向和对数距离插值。原生工作台与 Python 适配层共用采样逻辑。保留适配层对异常和非标准输入的处理。播放复用场景缩略图的只读绘制与现有视口，未引入动画库或视频编解码器。

[水印导入](../rust/formo_workbench/src/appearance/watermark_native.rs)复用 image 0.25.10 的方向校正、解码限制和缩略图，启用 BMP、WebP（image-webp 0.2.5，MIT 或 Apache-2.0）。[内核](../rust/formo_core/src/model/watermarks.rs)复用 png 0.18.1 校验静态 RGBA8 数据和尺寸，复用 uuid v5 标记内容，相同键仍需比较实际数据。材质保存原始像素，水印沿用已有 GPU 合成器的 PNG 输入，保留独立透明通道。见[基础许可](../rust/THIRD_PARTY.txt)与[桌面补充](../rust/formo_workbench/THIRD_PARTY.txt)。

[材质库](../rust/formo_workbench/src/materials.rs)直接调用桌面锁文件已有的 image 0.25.10，启用 PNG 与 JPEG 解码，限制输入字节、解码尺寸和分配量。image 使用 MIT 或 Apache-2.0，JPEG 路径的 zune-core 0.5.4 和 zune-jpeg 0.5.15 使用 MIT、Apache-2.0 或 Zlib，许可文本见[桌面声明](../rust/formo_workbench/THIRD_PARTY.txt)。保留原生 GPU 纹理管线和 Qt 扩展原有的[平面投影轴](../rust/formo_core/src/texture_axes.rs)。[内核](../rust/formo_core/src/model/textures.rs)只接收有尺寸约束的 RGBA8 像素，不访问图片路径。文件体积大于压缩源图，换取离线重开与解码结果一致。

组内副本复用 [刚性放置](../rust/formo_core/src/model/geometry/orientation.rs)和[共边构建](../rust/formo_core/src/model/topology/join.rs)。按已有旋转和实际位移携带贴图梯度与偏移，逐个外环与孔环端点复验。跨平面涂装复用相同投影轴，从图块基向量恢复宽高和转角。无需引入图像重采样库。

## 测量与纵断面

项目定位复用 [datum.rs](../rust/formo_core/src/datum.rs) 的 WGS 84 椭球、固定分区投影及逆变换系数。原 Python 扩展和原生地形共用 [profile_stations.rs](../rust/formo_core/src/profile_stations.rs) 的里程插值。三角网使用既有地形构建和投影检查。当前支持有限范围的本地工程坐标和单行 UTF-8 点表，沿用 serde 共享不可变测量记录。未引入外部坐标库、地图服务或新的运行时依赖。

## 三角网地形

M292 对照旧版 core/terrain_build.py 的 peel_long_rim。已有三角剖分给出完整外包面，按全部边长过滤会误删内部对角线。复用现有有向边、平面距离和 check_plan。对测量点生成的三角网按反向边找邻面，从外缘逐层处理超长边。保留测点顺序，压缩新曲面上未用的顶点，入库前按实际存储坐标复核。仍限 2048 个合并测点，无新依赖。

[地形内核](../rust/formo_core/src/model/terrain.rs)与旧 Python 接口共用 [Bowyer–Watson 三角剖分](../rust/formo_core/src/terrain_triangulation.rs)、余弦权重和水平剖切。现有剖切只生成显示线，无法在网格中留下分割和引用。[平台与投影](../rust/formo_core/src/model/topology/edit/imprint.rs)复用拓扑边拆分、面属性继承、点在多边形内判定和有序历史，在三角面内插入端点并切分相交边。直接重剖整个点集可能改变无关分割。这里保留原始边、逐段核对投影连通性，并在存储前后检查平面覆盖。

网格起伏沿用三层余弦插值，使用有种子的本地数列，未追求 NumPy 逐样本一致。等高线建面沿用固定节点与红黑超松弛迭代，在原生网格上限内直接求解并检查收敛。没有新增依赖。

## 立体文字

Qt 的 QTextLayout 与 QPainterPath 依赖旧运行时。现有 ab_glyph 路径面向界面字形，不能直接提供整行字形簇和系统字体匹配。原生工作台用 [fontdb 0.23.0](https://github.com/RazrFalcon/fontdb)（MIT，启用 fs，关闭内存映射）读取系统和内置字体，用 [rustybuzz 0.20.1](https://github.com/harfbuzz/rustybuzz)（MIT）排版并通过其 ttf-parser 读取轮廓。沿用已锁定的 [kurbo 0.11.3](https://github.com/linebender/kurbo)（MIT 或 Apache-2.0）以 em 的 1/640 为容差折线化。字体查询与预览在后台运行。字体回退会分段，复杂混排、连字和可变字体不能保证逐字等同 Qt。

双向文字的阅读顺序先用 [unicode-bidi 0.3.18](https://github.com/servo/unicode-bidi)（MIT 或 Apache-2.0）在整行解析，再按字体切段交给 rustybuzz。仅从第一个字判断整段方向会颠倒同一字体内的希伯来文字或数字。沿用原文的字节位置绑定字形与子组，不手写方向规则。此项仅影响原生桌面文字排版。字体缺字和不同平台的轮廓差异仍需单独处理。

[内核成形](../rust/formo_core/src/model/text3d.rs)复用 i_overlay 的非零填充、原始面环检查、拓扑校验值、刚性放置和文档事务。每字字腔与分离笔画共用一个网格，保留旧版侧壁相邻法线点积大于 0.85 时柔化的规则。字体依赖仅用于原生工作台。版本及许可证见[桌面锁文件](../rust/formo_workbench/Cargo.lock)与[许可清单](../rust/formo_workbench/THIRD_PARTY.txt)。

## 引线文字

原生 X 沿用 formo_core 拾取源、原始有向环的面积向量和放置精度检查。扣洞使用原面内环，避免渲染三角形或裁剪片段改变读数。文字命中和显示共用 egui 字形布局，拖动复用视口射线和平面求交。FM 保留旧版 text_labels。没有新增字体库或几何依赖。立体字排版与轮廓见上节。

## 视口截面和剖切盒

M149 沿用 trace_plan、i_overlay 和 earcut 的闭环、洞与显示三角形。参照旧版 core/hlr.py closing_tags，以简化前的截线长度累计归属，等长时取字典序首层。原 hatch.rs 是 PyO3 纸面线裁剪接口。视口继续在既有切面三角形内按整周期投影图案，避免按放大倍数生成大量线段。未新增依赖。
M152 复用上述截面三角形、工作平面、按周期平移的纹理坐标和工作台长度解析。旧版 core/hatches.py 的标准规格、尺寸界限与水平和竖向灰缝可直接用于顺砖立面周期，无需新的几何或图案库。
M153 复用 model/terrain.rs 的二维凸包和现有截面三角形，按 6974d902 的 core/hatches.py fit_band 在凸包边方向比较包围矩形面积。每个截面输入已限制在 512 条截线。竖向切面只需投影范围。着色继续复用已有交叉线和错缝图案，无新增库。
M154 和 M155 复用已裁剪的截面、已有层样式与 GPU 顶点布局。双线间距由内核给出相对节距，视口在截面专用的空闲位量化两种间距。双线与砂浆采用单元内距离，沿用遮挡和选择规则。丁砖与侧砌复用同一墙厚算法，方向映射供核心与编辑器共用。未新增依赖。

M156 和 M157 沿用截面区域定向与图层事务。原来的单一砖长周期不能表示非模数砖的丁缝，改用独立的丁缝起点。复用截面顶点现有字段传排法、厚度、相位和节距比，不增加顶点步长。着色器按当前像素所在的砖皮求缝距，无需生成砖块或逐砖遍历。图案交替规则来自旧版 core/hatches.py，未新增依赖。

M140 复用 [SectionVolume](../rust/formo_core/src/model/document/section_view.rs) 的截面轮廓、已有裁剪及工作平面正交基。旧版 core/section.py 逐段求交会重复处理洞边界。原生版沿用已验证的填充三角形，通过现有顶点 UV 插值到 [viewport.wgsl](../rust/formo_workbench/src/viewport.wgsl)。按间距投影到两个正交方向，先减整数周期再转单精度。沿用已有模型裁剪和容量上限，无额外线段或依赖。


M138 复用 [剖切盒框](../rust/formo_workbench/src/viewport_boxes.rs)、Frame 的视线、Ray 的 axis_distance 和原始端点吸附。Bounds 的布尔射线查询无法给出命中的盒面。沿用 core/section.py 中 box_face_hit 的六面求交，限制在相机射线范围内。双向箭头拾取与绘制共用屏幕投影。临时裁剪复用 with_section_drawing、SectionEdit::Face 和已有显示容量约束，鼠标与预览在 10 毫米限位处使用同一存储坐标。未新增依赖。

M137 在 [cuts](../rust/formo_core/src/model/cuts.rs) 中复用 Orientation、pivoted 和 precise_point。原有 Offset 只改变法向位置。平移和旋转沿用原剖面记录、场景引用和显示容量校验。临时显示复用 checked_view，复用 frame.project_segment 的近远裁剪和透视拾取插值。侧视退化成线时，逐段绘制避免闭合线的接头越界。未新增依赖。

[截取显示三角形与线段](../rust/formo_core/src/section_clip.rs)从 hlr_section.rs 提取，Qt 的数组桥与原生工作台共用。原拓扑 section 查询提供有向截线和引用，不提供截后显示三角形。新[显示投影](../rust/formo_core/src/model/document/section_view.rs)按实例保留原面和边序号，取每个平面与未裁剪表面的交线，复用 contours::trace_plan、i_overlay 的奇偶填充和既有 earcut，最后用其余平面裁剪填充。开放、分叉或超出 512 交段的单面只显示截线。未增加依赖。

## 棱边与顶点倒角

[原有补片接口](../rust/formo_core/src/fillet.rs)依赖 PyO3 与 Qt 数值回调。已把不依赖坐标类型的[三角网格连接](../rust/formo_core/src/bevel_grid.rs)提取出来供两端共享。独立版[倒角](../rust/formo_core/src/model/topology/edit/bevel.rs)根据原始 SurfaceGraph 计算切点、截面和相邻边，复用有限线段和面环接触、显式网格、拓扑历史、linked 的 BVH4 与精度检查。预设数据和曲线分段依据 core/bevel_profiles.py。三角布尔不能直接保留原面、缩短边与尺寸关系，没有新增依赖。

## 路径跟随

旧 [sweep.rs](../rust/formo_core/src/sweep.rs) 依赖 PyO3 和 Qt 单精度回调，输出预览多边形，不能直接保存原始边、双面涂装和尺寸引用。独立版[路径解析](../rust/formo_core/src/model/document/follow_path.rs)用 PickSource 的原始边序和摆放，[跟随编辑](../rust/formo_core/src/model/topology/edit/follow.rs)沿用转角平分面，复用原始环、精度校验、SurfaceGraph、linked 的 BVH4 接触检查和拓扑历史。按同一组角点核对投影和落盘位置。没有新增依赖。

M135。沿用原路径斜接、环朝向和柔化规则构造分区壳体。单壳验证不能证明与未动面的间隙，所以在按原顶点接回的网格上用 linked::validate_shell 再检查一次。原始控制点或存储坐标不匹配就拒绝。未添加依赖。
M134。对共面分区的垂直单段扫掠，先检查路径起点、法向和所有邻面。约束通过后直接复用 SurfaceGraph、pull::prepare、pull::apply 与原控制点复核。斜接、折面或轴向不明时不套用这个等价关系。无新增依赖。
M133。路径弦与截面在非顶点相交需要在扫掠前保留真实切分。沿用 SnapLine::plane_crossing、Projection、split_at、精度检查和 TurnCircle，按原始有向弦接回两条临时尾边。新增部分只处理已知同心等半径垂直截面的交点归属、角度选择和引用关系，不引入通用布尔库。
M132。带编辑历史的圆面不能直接换成紧凑棱柱，原弧链也不允许首尾相同。复用 ArcPull 与共享扫掠校验，按原始有向圆周绑定底面和新面，复用 regular_profile 的棱柱核对所有存储顶点、端环、侧壁方向和柔化范围。只在已验证的圆柱上暂时取出工作副本的竖边标记，读回与提交均检查，开放弧规则保持。未新增依赖。
M131。原区域解组能复用开放弧，缺少完整闭合圆的身份映射。沿用 reunite、径向生成、显式历史和属性校验，只有同坐标系、同径向参数、原始有向边序、属性兼容的圆面和圆线才复用静止端。未引入依赖。
M130。径向轮廓只有带面的版本，普通有序弧不支持完整圆。沿用 subset、regular_profile、显式曲线身份与赤道的双向邻接校验，独立圆线的解析记录要求每条弦、端点、方向和标记与原定义一致。无需新增依赖。
M129。开放曲线的有序链不能表示闭合圆，原径向定义不能直接携带四个分区。复用 regular_profile、Frame、精确端点键、显式网格、TurnCircle 和 M128 赤道邻接校验。只新增完整直径的分区与按原始边序重用两个圆周的映射。读回时重建两个圆周并重新核对截面、分区与球壳邻接。无新依赖。

M128。原有平面合并不能证明圆面和旋转壳的完整共边。复用 SurfaceGraph、局部坐标变换、Radial、属性继承及既有尺寸迁移历史。补充圆面与闭合球壳的逐点和逐边检查，按同一规则复核文件读回，不增加依赖。

M127。沿用 M126 的轴线和角度、Radial 的起始缝、Orientation 旋转、显式壳体校验及拓扑后继。对球体单独证明对称的两条半圆链，在旋转半周时复用已有顶点，不生成第二层壳。保存时将原圆来源与现有显式网格及历史放在同一扩展中，无需重建第二套曲面或引入依赖。

M126。旧 Python 的 _revolution_rings 以轮廓近似识别圆，并直接裁去一侧。复用原生 Radial 的圆与多边形标记、Orientation 的刚性旋转、consume_edges 的后继映射和跟随工具的共边、精度、壳体及材质检查。[圆路径旋转](../rust/formo_core/src/model/topology/edit/follow/revolution.rs)逐段核对等角顺序、镜像和轴上顶点。无需新增依赖。

## 独立桌面保存与恢复

M124 至 M125。平行推拉的侧壁验证无法证明路径折点或闭路上每段弧的对应关系。沿用原 follow 扫掠、SurfaceGraph 的有向环和对边查询、linked 壳体校验以及 FM 曲线表，补充逐弧段的对应、方向和相邻接缝检查。不增加依赖。
M122 至 M123。原 filtered_roles 只能完整保留或去除整条弧，heal_curve 一次只能处理一对面。复用已有 SurfaceGraph、弧分区的有向环检查、双面属性检查与元素后继表，按实际使用关系验证连续区间并逐对合面。沿用原曲线编号分配及精确解组机制，不增加几何库、格式或脚本依赖。
M120 至 M121。复用 StrokeSight、有限线段求交、SurfaceGraph、原有面分割和扫掠检查。原单面支承无法表示跨界弧，补充按交点拆分路径、核对完整共面邻接与复用高精度交点。普通 L 和数值输入复用已有边界拾取和分割请求。未增加依赖。
M118 至 M119。继续使用 terrace 的原始邻接、分段立柱、扫掠和变高重排。单条直边的接触记录不能表达同一邻面共用多段弧。按闭环次序收集连续边段，复用整片支承证明，逐条安装侧壁，按现有 Relation 映射弧段，复用文档原曲线编号绑定。没有引入曲线拟合库或第二份网格实现。
M116 至 M117。复用 connectivity/strip 的有向四边形侧壁、translation、pull/sweep 和原有角点与面环验证。对圆角仅靠包围盒会误拒仍有净距的方洞。沿原角平分线取角点和全部离散弧点在精确和存储坐标下的最远投影，只有整段或整面所有点都越过支承平面并留足 0.1 毫米间距时才排除该候选。保留通用倒角的原有规则和最终网格验证，无新依赖。
M114 至 M115。复用 topology/join 的相交判定、edit::split_at 的有向拆边和面环更新、linked::validate_shell 的连续间距验证。普通拆边追加的新边无法直接表示连续弧段，在现有拆分映射上按源边重排，记录一对多后继及移位的原边，不新增几何依赖。
M111 至 M112 复用 topology/join 的接触及切分检查、lineage 的有序边映射、层级遍历和原有 FM 编号器。原有编号随定义顺序变化，外部几何库不能确定文件身份。用标准库有序映射和共享切片记录曲线归属，只交换变化的行，无新依赖。
M110 复用 topology/lineage 的独立成员句柄验证、现有圆角取样和裁切。普通组内没有新的圆角算法。原生保存复用 Projects::save 的完整文档写入和原有文件冲突检查。
M108 至 M109 沿用已有接触检测、拓扑历史、弧线编号、单位解析和 placement_fits。按绑定支承或静止弧安排候选顺序，在同一层分两次线性遍历，保留层内顺序。原先按对象建立顺序选取保留对象可能造成弧编号丢失。无需新依赖。
M107 在普通组内复用同一套显式弧链过滤、接触检查、精确解组、推拉和属性映射。原先仅从初始网格读取编号，无法表达已追加的阵列副本。现在逐份传入当前边表和压缩后的原始选区，不复制几何算法，不引入新依赖。
M105 至 M106 复用 subset::filter、显式网格构建、拓扑指纹、边表压缩及 join 中的接触检查。原来的逐边合面无法处理同一对面共用多段弧时的中间自接触环，改为按两个有向外环的连续区间一次消除完整分界。新副本按实际边映射生成独立编号，解组按同向端点、完整段数和属性核对既有分界。保留现有图层、引用及撤销事务，不引入几何库或新的本地格式。

M104 复用 SurfaceGraph 的 extension、side_walls 和既有局部推拉。普通有序弧链只校验单侧外圈或两个反向环，无法说明推拉后每个弧段的侧壁对应关系。新增检查沿四边形对边逐段匹配顶底弧编号、相对位置及边方向。沿用原扫掠、接触和存储精度检查，未引入新依赖。

M103 复用 Mesh 的 u8 边标记和原有环邻接验证。旧版只保存两个曲线编号，无法连续裁四角。沿用 Rust 标准库 HashMap 和 Arc 保存稀疏输入编号和共享定义映射，按已占用区间避让，避免按最大输入编号分配内存。未增加依赖或曲线计算内核。

M102 从已存弧链两端的真实邻接直边恢复旧角点。复用 formo_core 的 SnapLine::crossing、circular_end、tangent_path、整段可见性及有向分面，不新建推断求交器。局部坐标较大时，三点拟合可能无法识别 FM 中的小圆角。此时以存储端点的退距重建等角分段，按各坐标单精度舍入误差逐点比对，总误差限制为 0.05 毫米。只用于推断，不改变提交时的间距、材质、引用或相交验证。未新增依赖。

M101 复用 SurfaceGraph、倒角 Plan 与 rebuild::finish、check_clearance、StrokeSight 和末次绘制修订。通用倒角的插值与顶点处理不足以保证任意夹角下两条直边同时相切，也不分配独立曲线编号。tangent_path 在同一局部平面按两边等距取点，以半角平分线确定圆心，并显式保留切点。预览采样、半径换算、保留短边和裁切共享这一实现。已有内核承担精度、拓扑、归属和历史检查，未新增依赖。

M100 沿用现有 StrokeSight、有限线段与面求交、split_at、split_face 和 FM 拓扑变更链。直线分面按直弦划分洞的归属，不适用于跨越直弦两侧的弧。改用包含全部弧段的子环核对洞边，检查两个环的方向和有向共边。沿用原来的材质、UV 和尺寸更新，无新依赖。

M99 复用 formo_core 的 linework、explicit、topology/join、linked/sweep、两槽曲线编号、FM 读回和拓扑变更记录。原 tag_stroke 只适用于独立有序路径。混合线框补充有向区间和各中间顶点度数检查，保留直线、弧段顺序和端点身份。超过两个独立路径或会改动其他曲线编号时拒绝。没有引入新依赖。

M98 对照 formo_core 的 PickSource、WireMesh::stroke_segments、curve_tag.rs 和 sculta_core::math::Vec3。曲线标记可以来自自由线，不能直接当成圆。新增只读 arc_hint，在原始有序开曲线上用首、中、末点确定候选圆，复核每个采样点的平面、半径和转向。共顶点按同一实例内的原始边匹配。视口复用拾取索引、裁切、深度和 ArcChord。无新依赖，不放宽合并条件。

M97 对照 formo_core 的 geometry/stroke.rs、DrawCurve 和 document/redraw.rs。已有操作接受有序点，能核对文件精度与原曲线端点。输入半径和弦长需要保留方向与半圆边界，工作台复用原三点采样算法，改用双精度，按半弦长与半径的平方差有理化计算小弧弓高。半圆提示复用视口投影和遮挡检查。未新增内核曲线类型或依赖。

M166 的显式取景由活动窗格读取一次原选区，复用每个可见窗格的 fit_bounds 与 fit。M167 复用 M156–M157 的切面方向、整周期重定位和层填充着色。旧版透空花砌每个顺砖模数带半模数开孔，现有丁顺砖函数只能画砖缝。复用三种剩余排法编号传入平面、竖剖和宽面，按孔内相对坐标补交叉线。无需增加模型实体、顶点属性或依赖。
M168 复用墙带识别、现实尺寸、错缝立面、灰缝覆盖及旧版 core/hatches.py 的孔位规则。普通顺砖会按标称宽度排多列，不能表达横跨墙厚的单块。仅在拟合墙带时借用剖面已有的列数高位和长宽比通道传入类型、墙厚及模数，墙厚显示精度 0.025 mm。加气孔采用墙带起点为原点的连续坐标和 28 mm 点阵。每个像素最多检查最近四个格，缩远后省略小孔。沿用原顶点布局，不引入依赖或可拾取几何。
M169 沿用顺砖排法和原有墙厚、砖缝、拾取隔离。旧版三种砖的孔数取决于规格和切向。cuts.rs 复用砖尺寸校验，按原规则取整。剖面顶点复用既有通道传递孔数与灰缝比例，着色器对单格求轮廓，不按模型大小生成线段。双线砂浆裁掉超出砖体的孔线。无新依赖。
M170 复用 SurfaceGraph 的有向入射、Orientation 的精确坐标轴、validate_shell 的面线净距、Guard 的存储检查和 carry_positions 的正反面贴图验证。完整圆周包围盒无法验证与静止侧共边的转动。对共面或垂直的两个半平面，轴向距离 z、到轴距离 r 和 s 的两点间距平方为 z²+r²+s²−2rs cos θ。在 90° 或 180° 起始的至多四分之一转内，最小值在端点。两侧自身刚性不变，故对同一网格验证原图、请求终态及舍入至存储点的扫掠。仅在共边入射及坐标运算可验证时适用，不增加依赖。
M171 延续上述间距公式。以每一侧距离轴最远的点确定参考方向，计算所有点的最大角偏差，覆盖存储误差及凸包内的边、面和洞环。保留转角符号且终点不取模。排除同向后，点对距离在途中只能出现极大值，最小值在两端。仍需验证原图、精确终态及舍入扫掠。保持原有轴向和入射限制，无新增依赖。
M190–191。复用已有 FM 图层键、共享定义、稀疏边面属性、场景、文件大小检查与单文档历史。重命名在目标键为空的前提下做可逆替换。活动图层使用现有 ActivateLayer 和 glyphs.json 的两种铅笔。未新增依赖。

M187 核对 Rust 现有排序入口与 Qt 的 natural_key。未发现同时支持状态分组、固定首行、连续数字和原序同值的现成图层排序入口。使用标准库稳定排序和缓存键，ASCII 连续数字先比去前导零后的长度再比较数字，避免转整数溢出。非数字按 Unicode 小写比较，未完整复现 Python casefold 及非 ASCII 数字。只排序面板索引，沿用本地设置写入器。无新增依赖。

M186 用既有 SetLayerState 和文档事务提交图层隔离。工作台在当前项目记住开始时的显隐与最近 512 个相关历史状态编号，不复制几何或另建撤销栈。沿用图层列表的眼睛、锁和右键菜单。

M185 沿用图层状态、资源权限与批量命令。选择范围来自面板显示顺序，沿用现有行控件和工作台事件。色块只提供修改通道的字节值，内核从原图层取未改通道，避免界面取整影响文件。无新增依赖。

M184 复用模型资源变更、图层差异和删除授权。引用名称按文档顺序核对，撤销时同一事务恢复定义和图层，不新增文件接口或依赖。

M183 将原生立体文字的字形轮廓提取为共享入口，沿用 rustybuzz、kurbo、内置西文与中文字体。视口按原边相位重复轮廓，利用现有可见性查询处理遮挡，避免添加可拾取几何、扫描系统字体或新增依赖。LIN 继续沿用项目解析器，支持单个文字间隙，无法保留的旋转和外部形状显式跳过。

M182 复用现有颜色编辑器、图层可写性检查与 ModelEdge 的边线颜色通道。沿用 Qt 的内置线色表与自定义定义内颜色。FM 保留原始浮点分量，显示时才取整到 8 位。渲染复用选区、雾和编辑范围处理，无新增依赖。

M181 复用 formo_api 的线型序列校验、formo_core 的 PAT 文件解码、图层资源事务与工作台 gpu_records 的存储缓冲及纹理兼容路径。Qt 的 parse_lin 和 drawn_dashes 提供单位及合并规则。内置线型的四分之一毫米间隔编码无法表达任意小数及 32 段线型，因此每个自定义定义增加一行 32 个累计距离，边只引用该行。若间隙会在累计时消失则拒绝。未新增依赖。

M180 复用原生 ModelEdge 的屏幕线宽、遮挡和选区通道。core/layers.py 的十个内置线型都能以四分之一毫米精确表达，每条边携带三个区间及周期，间隙由片元着色器按透视校正后的边上位置判定。这样拾取、预览和跨面编辑仍使用一条原始边。每条边的绘制记录增加 8 字节。自定义 LIN 的长度精度和段数另计。无新增依赖。

M179 在 builtin.pat 中保留 400d6bda^ 的 line_families 和 to_pat 写出的 42 个内置线图案，109 组线。formo_core 只在导出时读入静态资源，追加项目线族，复用 PAT 解析器逐项核对后交给原子文件写入。避免在桌面运行时依赖 Qt 或 Python，保留项目中文名称和十进制精度。无新增依赖。

M178 复用 work_plane、剖切盒裁剪后的封口三角形、DrawingLimits 和视口 technical_lines。旧版 core/hatches.py 的 _family 生成包围盒内整段排线。原生剖面允许带孔并同时受平面和盒面裁剪，故沿各线族在最终三角形中求交，用同一原点和行号计算虚线相位。以每次绘图 200 万次的三角形、行和虚线段累计预算及剩余边数限制工作量。无需新依赖。

M176 沿用截面带拟合、已有填充三角形和 ray_triangle::intersect。对于中间有孔的构件，旧版 core/hlr.py 取外轮廓均值可能落在孔内。改用面积最大的填充三角形重心，在同一可见实例裁剪前的三角形上取法线正反向最近命中。仅在选用木材自动横切时计算，沿用 512 条截面弦的上限。深度只用于显示。无新增依赖。

M175 沿用 terrain::hull、截面带拟合、已有散点采样与原生着色器。按 400d6bda^ 的 core/hatches.py 分解每种图案。随机图案在三角形局部坐标之外还需要有符号的原始格号。复用顶点的空闲分量，避免沿整个模型生成矢量笔画。木节限定邻域，缩小时淡出细线。未增加依赖。

M174 沿用 M149 的工作平面、各剖面三角形的相位校正和现有着色器。旧版 core/hatches.py 的规则线族按整周期换算。胶合板、玻璃和防水层需要保留多行错位后的完整周期，不能在每行从头排线。无需新增纸面线段或依赖。

M173 复用既有 Frame、Pose、SurfaceGraph、缩放 Guard 和局部壳体校验。共享叶组件的倍率随实例保存，用正交列长度求逆并换算操作距离。仅靠旧的刚性转置会在非单位倍率下改变落点。沿用不可变网格的投影缓存，倍率参与键值，未新增依赖。

M172 复用 document/redraw.rs 的原始操作重算、document/array.rs 的 transition 及现有对象与成员接合。历史保留从原图到最终位置的变化，观察者只接收前次结果到本次结果的差异。接合后重输仅允许保留原主体及恢复先前并入的对象。沿用引用数量限制，无新依赖。

M163–M165 复用原始标注位移、Geometry::selection_bounds、PartSelection::bounds 和 edit::bounds_of。辅助圆采用视口绘制的相同平面基，按两个半径向量在每个坐标轴上的投影计算半宽。直辅助线只取定义点，尺寸计入线段和锚点，避免使用随相机变化的显示长度。取景和方块环绕只读视口快照，不修改几何。无新增依赖。

M162 沿用 M161 的步序，复用辅助对象、尺寸和引线的原始命令。混选位移从同一世界向量回算网格局部位移。洞边和分界保留有符号的轴向输入。由现有尺寸验证检查最终偏距，无需第二套端点跟随算法。无新增依赖。

M161 复用原有 Step、MeshHandle、hierarchy::resolve 和工作台的交互事务。多选移动的局部向量和整组的世界向量按各自原坐标系保存。与整件混选时从同一世界位移换算各网格的局部位移。重输与首次提交走同一个父组、接合和精度检查，避免把局部选区升为整件或重复实现移动。保留单一历史记录及逐次事件。无新增依赖。

M160 沿用 member_motion.rs 的父组权限、坐标转换、实例放置与精度校验。单个子件的整件放置只报告成员变化，所以从原命令和成员变更共同确认目标。重输提交前再核对完整影响范围，未改动共享定义的几何和通用命令权限。无新增依赖。

M159 复用 document/redraw.rs 的原图恢复、交互接合和历史更新，以及组件定义编辑的路径与实例检查。保存原命令里的方向、轴、中心与元素句柄，避免从已移动的坐标反推角度或重复计算一套拓扑。当前只在能证明同一编辑范围时允许重输，涉及多个操作的混选还需核对完整变更。无新增依赖。

M96 复用 formo_core 的 document/redraw.rs、Extrude、PullFace 和交互合并校验。推拉重输依赖原始面、保留底面模式和原接缝，不能对结果顶面简单追加差量。把独立平面拉伸的 placement_fits 调用收进 document/display.rs，首提和重输共用同一精度检查。无新依赖。

M177。检查 formo_core/src/units.rs、原生 measurement、UnitsSnapshot 和旧 core/units.py。格式化无法判断相除后是长度还是纯数。新增仅处理四则运算、符号和括号的数值框解析，复用单位系数、原精度校验和建模事务。单项上限 150 字节，递归深度上限 32，不执行脚本。不引入求值库。

M95 对照 formo_core/src/units.rs 的分数英寸显示和工作台 LengthFormat、UnitsSnapshot 与 measurement。显示函数只做舍入后的格式化，不能用于读取用户原始精度。原生数值入口补单项分数和带英尺英寸标记的长度，沿用 formo_api::Unit 系数、原有精度和事务校验。回显不再解析或舍入已提交值。没有新增依赖。

M94 复用 work_plane、sketch_rectangle_on_plane、rectangle_edit、Linework、ExtendPath、ClosePath 和绘图合并检查。历史仅补原平面、起点或带路径的原始面和折线句柄，重输时仍由同一事务引擎重新检查原图。保留共点、邻面与原对象编号。单一对象约束防止修改越界。没有新增依赖。

M93 重输半径和段数复用 RadialProfile、SketchMode::TwoPointArc、DrawCurve、PlaceMember 与文档 dispatch_with。与复制阵列的重新排布一样，在原图上验证接触、引用与存储。独立轮廓仍是同一对象，对外报告更新，撤销重做沿用整次绘制。工作台保留两点弧拾取参数，历史只记开曲线的两个端点或规则轮廓参数，不复制整张图。未新增依赖。

M92 圆、弧与旋转矩形共用 viewport_axis 的 projected_magnet、当前绘图轴和 visible_at。先排除平面外方向，再按屏幕偏差排序。第三点吸附会让弧退化或换向时保留原点选位置。复用 viewport_dial 刻度范围与 formo_core 原有的轮廓构造、辅助圆及事务，未新增依赖。

M91 卷尺复用 viewport_axis 的投影吸附、CursorProjection::nearest_on_segment 的透视插值和 Geometry::visible_at 的可见性检查。直接拾取 world_axes 提交给视口的线段，不另造无限长坐标轴。辅助线沿用 Step::AddGuide 和 formo_core 的 guides::make 处理单位、距离、精度和存储。未增加依赖。

M90 移动和直线共用 viewport_axis 的投影候选与视线到轴的距离。吸附角按各工具分别设置。只在未吸到精确点时用经过抓取点的平面，联动移动从原始精度的抓取点重建位移。继续使用 formo_core 原有的联动、复制、阵列和放置事务。未新增依赖。

M89 复用 SnapLine::crossing 求参考轴线与原直边交点。跨墙对齐沿墙面内垂直于等高线的方向调用 SnapLine::plane_crossing，与原面同一实例复核。方向锁复用 direction_point_with。新计算仅用于视口候选与引导线，分面、开洞和联动仍由原生文档事务处理。未增加依赖。

M88 复用 formo_core 的 SnapLine、原始边和面、已有的可见性与轴向投影。原有 crossing 只处理两条直线，缺少有界直线与支承面的交点。增加 plane_crossing，继续由同一个参数范围检查有限边，交点是否落在可见面上由工作台核对。悬停时间和临时标记留在 egui。未增加依赖。

M87 保留工作台原有 direction_point_with 与 typed_endpoint，复用 formo_core 的原边、方向与历史。按向下键只取得当前可见原边的世界方向，按住 Shift 复用上一帧吸附结果。两者均不保存指向模型的可编辑引用。复用 egui 0.33.3 的稳定控件标识，避免多窗格按指针重排导致首击丢失。未增加依赖。

M86 复用 formo_core 提供的原边坐标、绘图坐标系与现有 line 事务。屏幕容差依赖当前视口投影，固定尺寸、引线和画线共享 magnet_error。平行参考取可见边，垂直方向由工作面法向与参考边方向叉乘。保留平面内约束和原边界校验。未增加依赖。

M85 将鼠标附近的直边和直辅助线传给 formo_core 的 SnapLine。复用 topology/intersections.rs 的有限段检查和 linear.rs 的稳健方向判定。原先用于方向锁的 crossing 需要单位向量，无法直接使用普通边的首尾差。吸附只求一个世界坐标，不切分或合并。原生视口复用既有边候选、剖切区间、可见性和辅助对象排除列表。每帧候选按鼠标距离分别限 12 条边和 12 条直辅助线。引线与固定尺寸共用轴吸附。未增加依赖。

M84 复用 dimension_layout::frame 与 project_row、drawing_vector、DimensionLine 和现有鼠标射线。旧 dimension_offset 只算垂直偏距，不能区分投影与实际长度。内核 DimensionPull 只负责从拉动方向和跨度选择测量方式，预览与写入共用已有布局。M 沿显示的延长线滑动。固定点才使用视平面和轴吸附，绑定保持原始引用。未增加依赖。

M83 复用 fm_input::DimensionStyle、显示设置快照、DimensionLine::layout、LengthFormat 和原生渲染标注的文字与端点逻辑。独立标注样式由同一个显示事务保存，沿用 Arc 共享未改动的样式。文档单位同步标注时参与同一次撤销，不另建历史或更改几何。面板继续使用已有的下拉、数值输入和颜色控件。未增加依赖。

M82 沿用 formo_api::Unit::metres、工作台 UnitsSnapshot、LengthFormat、decimal_length 和 native::measurement。旧 Qt 的面积与体积选项在原生界面复用现有面积逻辑，立方英寸、立方英尺由同一长度因子换算，美制加仑沿用 core/units.py 常量。统一在 formo_api::DocumentUnits 检查支持的选项和精度。单位是输入与显示设置，不做几何转换。未增加依赖。

M81 的本机偏好沿用 serde、api::write_model、Projects 恢复调度与 ProjectStore 的会话占用。formo_core::model::Document 按原 VecDeque 中的整笔事务限制撤销深度，调用方不另存几何或重建历史。零上限允许历史随会话增长，阵列重排仅检查所请求数量范围内的最近事务。未引入新依赖。

Alpha 直接使用 [RustCrypto sha2 0.10.9](https://github.com/RustCrypto/hashes)（MIT 或 Apache-2.0）和 [BurntSushi same-file 1.0.6](https://github.com/BurntSushi/same-file)（Unlicense 或 MIT），见[实际锁文件](../rust/formo_workbench/Cargo.lock)和[许可补充](../rust/formo_workbench/THIRD_PARTY.txt)。[原生保存](../rust/formo_workbench/src/api/save_guard.rs)只保留打开字节的长度与 SHA-256，后台流式核对磁盘内容，用系统文件身份识别路径别名，复用临时文件和操作系统锁。无需第二套文档、原生 CAD 库或 Python。摘要用于检测内容变化，不证明发行者身份。

[保存测试](../rust/formo_workbench/src/api.rs)覆盖同长度异内容、锁定、另存、移走、无扩展名、备份和重复保存。[恢复测试](../rust/formo_workbench/src/project_store.rs)覆盖两个独立存储实例抢占、选择失效和释放。Windows 在替换前须关闭原目标句柄，短期锁由同目录临时文件持有。不能由此承诺任意网络盘、外部编辑器和异常断电下的并发写入安全。升级时重测文件锁和替换，重建许可记录。

## 新能力如何选型

先查 [formo_core](../rust/formo_core/src) 和本目录。找到合适实现后，固定提交和依赖，检查许可证、第三方来源及分发文件。用真实输入与边界反例核对结果、完整耗时和内存。选用时记录依赖、薄适配或局部复用的理由。只有现有方案存在具体差距才开发专用算法。每次采用或淘汰都更新条目和证据。

[阵列重排](../rust/formo_core/src/model/document/array.rs)复用原生文档的可逆事务、局部复制和自动共边检查。单纯按位置移动副本无法处理已焊接的轮廓。只暂存所确认区间的有效补丁和原始拾取，在同一文档中校验新排法。重排成功发布净变更，失败按原序恢复。无需新库。

[跨组复制组件](../rust/formo_core/src/model/document/assembly.rs)沿用装配命令的嵌入定义索引、FM 的深度优先顺序和既有的可逆补丁。原装配只在末尾新增顶层组，粘贴到较早的组可能改变首个嵌套引用。此时记录前后两个实例身份，转移不可变网格句柄并更新引用。复制和重排沿用同一条检查路径，不引入新库。

[施工辅助对象](../rust/formo_core/src/model/guides.rs)复用 geometry 的 direction 和 precise_point，以及 sculta_core 的三维向量。参考线沿当前视口投影绘制，虚线和推断复用 viewport 的 Guide。按原序撤销移除复用 document/slots 的可逆区间旋转。定北沿用工作台的方位角和 FM 六位小数约定。这些操作无需新增依赖。

纯色通道复用 [formo_core 的颜色换算](../rust/formo_core/src/paint.rs)，原生和过渡宿主共用半整数取偶规则。保留工程原始通道，只在色板和命令边界派生字节。文件内引用按名称展开，[回归](../rust/formo_core/tests/fm_attributes.rs)覆盖几何、共享与撤销，不引入第二个颜色库。

每个会话只有一个权威文档。工作台、插件、CLI 和 MCP 共享 [Rust 命令与事务](../rust/formo_core/src/model/mod.rs)。正式建模只走 `formo_core`，每个操作保留一条实现。临时探针、上游应用和性能对照不进入产品。优先传递受影响的对象、索引与数据切片，避免全量转换。

复杂角点沿用[共面分区](../rust/formo_core/src/model/topology/pull/partition.rs)、[有向邻接](../rust/formo_core/src/model/topology/connectivity.rs)、[边面拆分与来源](../rust/formo_core/src/model/topology/edit.rs)和[侧壁扫掠](../rust/formo_core/src/model/topology/pull/sweep.rs)。原相邻推拉只处理端点分离的接缝。通用布尔库依赖闭合外壳，不能推断开放分区里哪些原边、内墙和多面共边必须保留。先在同一张图中按底点恢复各高度的邻接，不把整件转换为实体。

独立组的绝对倍率复用[局部缩放](../rust/formo_core/src/model/geometry/scaling.rs)、刚性坐标变换和文档事务。原有叶对象缩放不处理子件间相对位置和跨成员的共点关系。[组缩放](../rust/formo_core/src/model/batch/scaling.rs)在原层级逐项检查变换和存储精度，仅保留受影响组的历史。无法沿成员局部轴表达的非等比变化会产生剪切，保留明确拒绝。未新增依赖。

局部缩放先复用 [摆放坐标系](../rust/formo_core/src/model/geometry/orientation.rs)、[原轮廓重建](../rust/formo_core/src/model/geometry/prism.rs)和[顶点编辑](../rust/formo_core/src/model/topology/edit.rs)。旧的 `resize_prism` 需要给出所有正交分割面的位置，覆盖不了斜放轮廓、折线和已开洞自由网格的固定点缩放。新增命令只描述局部倍率和固定点，仍由原图验证、来源链和历史处理。禁止用非刚性摆放隐去几何变化，不引入第二个网格库。沿用[有向体积累加](../rust/formo_core/src/skin/volume.rs)，按[共享边连通分量](../rust/formo_core/src/model/topology/connectivity.rs)独立检查闭壳方向。复用原生开洞、推拉及分界识别检查[落盘后的可编辑性](../rust/formo_core/src/model/topology/scaling.rs)。

[着色轮廓](formo-api.md#方向和局部涂装)继续用 [formo_core 的轮廓构造](../rust/formo_core/src/model/profile.rs)及 [FM 稀疏属性](../rust/formo_core/src/model/fm_input/attributes.rs)。矩形模板与有孔棱柱的面序不同。复用现成无向端点对和局部坐标反射，按已证明的原顶点索引转移边的涂装。参照[推拉](../tools/pushpull.py)和[自动翻面](../core/mesh.py)的双面语义，避免再次三角化或按邻近位置猜材质。

[已有构件编组](formo-api.md#编组和解组已有构件)和移除共用[按原位置可逆移动](../rust/formo_core/src/model/document/slots.rs)。沿用 `Pose::child`、摆放精度校验、嵌套命中、尺寸证明与 FM 读写。组名和父级改变有项目特有的权限和引用约束，未引入额外场景树。父组涂装参照[原有整组解开行为](../core/history.py)，只传给没有自身材质的子件。

[原生选区移除](formo-api.md#按明确选区移除构件)沿用同一份 `Document`、原有补丁、事件及逆操作。仅保存被移除的记录和位置。外部场景或几何库没有 FM 定义顺序、组件引用、插件记录及图层权限这些约束，未引入额外依赖。[完整提交计时](../benchmarks/results/reuse/sdk-native-removal-1/README.md)核对了去掉重复 FM 编码后的文件一致性。

[改墙与调整正交棱柱](../rust/formo_core/src/model/geometry/prism.rs)复用既有轮廓、拉伸和材质逻辑。只调整局部坐标平面，重建后逐项比对边、面和孔环顺序。重新做布尔裁切可能改变这些顺序，破坏原构件的边面属性和尺寸锚点。[跨入口用例](../tests/test_formo_model_prism.py)覆盖窗、门、实墙、镜像和多孔楼板，无新增依赖。

[公开 Rust SDK](formo-plugin-api.md#公开-sdk-的验收顺序)服务于[独立桌面里程碑](rust-standalone.md)。桌面直接链接关闭 Python 特性的同一内核，复用已有工作台、视口、命令与文件原子发布。直接复用已有 wasmi、serde 与 schemars。独立工作台、CLI 和 MCP 使用同一个插件宿主和[七个可选模块](standalone-plugins.txt)，[实测](../benchmarks/results/reuse/sdk-native-desktop-1/README.md)包含原生文档手势、确认与文件往返。Sculta 语言层只参考批处理与诊断设计。保留 JSON 数据协议，取消语言解释器计划。第三方可自行选用 Rust crate、临时结构和经授权的外部求解器。只有正式写入使用共享内核的校验和事务。

[插件数据升级](formo-api.md#版本化记录与依赖)复用现有 [FM 记录](../rust/formo_core/src/model/data.rs)、[资源依赖与文档事务](../rust/formo_core/src/model/batch/records.rs)及 serde。wasmi 只执行插件的受限转换，记录、版本和依赖的最终校验由同一内核负责。[回滚与进程中断](../tests/test_formo_record_versions.py)和[七入口计时](../benchmarks/results/reuse/sdk-records-1/README.md)已覆盖首个插件。未增加独立数据库或脚本迁移器。

**状态按具体功能记录。** 候选表示尚待核查。已审计表示已追踪源码、许可和失败边界。已实测须能复现本地运行并指出未通过项。已接入须有正式调用入口及对应验收。某项通过不代表整个库可替代 FORMO。

[边材质与焊接](../benchmarks/results/reuse/sdk-welded-paint-1/README.md)复用 [formo_core 的逐点映射、格点和距离判据](../rust/formo_core/src/weld.rs)。新读取器保留稀疏行号，旧二进制块仅在实存边上验证无歧义的端点。通用最近邻查询无法证明同一坐标在不同构建时刻所指的顶点，未引入第二个空间索引库。

[带漆边的大文件](../benchmarks/results/reuse/sdk-painted-fm-1/README.md)复用 [formo_core 原生 FM 解析器](../rust/formo_core/src/jsondoc.rs)的网格块和材质识别。原生宿主读取值的字节范围，过渡工作台按块取回稀疏原始行。沿用现有通用 JSON 读取器处理不支持的输入，避免另建文件解析器。原生可编辑子集及交付指纹保持原约束。

[边面属性](formo-api.md#原始边和面属性)复用 `formo_core` 的[有序拓扑与来源链](../rust/formo_core/src/model/topology/lineage.rs)、[原生 FM 解析](../rust/formo_core/src/model/fm_input/attributes.rs)、工作台延迟网格和原有材质事务。复用 [FMG1](../rust/formo_plugin_api/src/mesh_packet.rs) 的几何传输，稀疏属性进入消息头。只需要[定义属性表](../benchmarks/results/reuse/sdk-property-reads-1/README.md)时，同一投影过程释放点和面环，复用原有的边标记、稀疏行和句柄校验。通用网格库没有本项目的双面材质引用、图层权限和实例编辑范围，保留这些校验在内核中。未增加第三方依赖。测量覆盖 64 个摆放共享 513 条属性，暂不另设属性二进制格式。见[原始记录](../benchmarks/results/reuse/sdk-attributes-1/README.md)。

[原生尺寸编辑](../rust/formo_core/src/model/dimensions.rs)沿用 DimensionLine 的投影、geometry::precise_point 和 sculta_core 的 Vec3 运算。预览和提交共用位移计算，双端绑定时从位移中扣除沿测量线的分量。删除借用 document/slots 的区间还原，保留原行顺序和绑定。旋转文字的拾取使用绘制时的 egui 字形和中心。没有新增依赖。

[工作台尺寸端点](formo-api.md#保留尺寸端点)复用内核[拓扑来源](../rust/formo_core/src/model/topology/lineage.rs)、原有棱柱顺序验证、[顶点持有关系](../core/dimension.py)和文档命名空间。文件地址由适配层按现有有向边保存。第三方几何库无法判断两个重合摆放中哪一个持有标注，保留文档自己的身份与历史。未引入新依赖。见[回归与实测](../benchmarks/results/reuse/sdk-anchors-1/README.md)。

[间接依赖](formo-api.md#读取摆放的间接依赖)复用现有的分层路径、定义归属迁移和提交日志。读取时去重依赖键，提交时保留原有变化集，避免另建一套会随重做和分离失效的全局反向索引。工作台通知复用锁定的 ureq 和当前串行回环服务。最多 16 个待唤醒连接，等待期间继续接收建模请求。未增加外部服务或依赖。见[源码、实测和未采用方案](../benchmarks/results/reuse/sdk-dependencies-1/README.md)。

[组件增量事件](formo-api.md#按组件定义追踪变化)复用提交前已核验的写入集、分离前后的归属以及装配规划收集的定义键。全局重扫无法还原上一步的归属，也会重复访问未改动的几何。[批量几何特征](formo-api.md#批量几何特征)复用 [Sculta 提取器](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/features.rs#L1320)和已有摆放投影、方向变换、完整性与来源检查。单件接口仅返回平面数量，不提供区域量测。上游面积阈值和排序会截断结果，拟合区域也没有可直接编辑的原面身份。插件应按需要重新拾取和核验拓扑。已接入公开 Inspector。缓存按朝向保留局部报告，中心与引用按摆放生成，参见[首次查询、重复读取和改高后重读的实测](../benchmarks/results/reuse/sdk-definitions-1/README.md)。

[原边、构造线和面求交](formo-api.md#原边构造线和面求交)已接入。既有[捕捉和拆边](../core/topology.py#L255)在[已编译的捕捉实现](../rust/formo_core/src/snap.rs#L217)上使用 Qt 长度和相对容差，平行不返回交点。[交面编辑](../core/intersect.py)通过[投影区间裁切](../rust/formo_core/src/intersect.rs)只取有长度的交线。两者不能直接提供共线段、孤立相切点和共面区域。[Sculta 线段最近点](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L248)是私有距离函数，不保存重叠区间。[求交实现](../rust/formo_core/src/model/topology/intersections.rs)复用原始网格、[有向剖面事件](../rust/formo_core/src/model/topology/sections.rs)、区间交集与局部投影。采用 [GeoRust robust 1.2.0](https://github.com/georust/robust/blob/654f34cb8cdb3ae21bf59ef3472f92652942cd74/src/lib.rs#L77) 的自适应方向判据，并将已用的 [i_overlay 9.1.0](https://github.com/iShape-Rust/iOverlay/blob/117637e3a65804973da2bfd7c59f42773f4dcc0d/iOverlay/src/core/overlay.rs#L425) 用于共面面积。方向判定与输出坐标的舍入精度分开说明，避免用吸附容差强行合并近邻。两者分别已通过 [10 项](../benchmarks/results/reuse/sdk-intersections-1/robusttest.txt)和[585 项](../benchmarks/results/reuse/sdk-intersections-1/iOverlayA.txt)上游发行版测试。[七路径复测](../benchmarks/results/reuse/sdk-intersections-1/README.md)采用相邻边复用端点方向的实现，保留逐块范围筛选的失败对照。

[逐件点与实体关系](formo-api.md#点与实体的关系)已接入。[Sculta 的立体角判据](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L357)限制在上游 crate 内，只返回二值结果。按 GPL-3.0-or-later 保留来源与修改说明，局部适配到 [FORMO 已有面索引](../rust/formo_core/src/model/analysis/picking.rs)，复用[最近点和原面命中](../rust/formo_core/src/model/analysis/picking/nearest.rs)以及同一份 [Sculta 完整性检查](../rust/formo_core/src/model/analysis.rs)。补充边界容差、无法判定原因和摆放路径，避免每点重建三角片或仅凭包围盒判定内部。对已核实的直棱柱，完整三维立体角会重复处理上下相同的轮廓。[直棱柱分支](../rust/formo_core/src/model/analysis/picking/containment/prism.rs)以[原轮廓校验](../rust/formo_core/src/model/profile.rs)及[半开射线规则](../rust/formo_core/src/planar.rs)在原始分段上作等价降维，严格核对两端和每块侧壁，无需依赖圆柱标签。用 Sculta 包围盒预排带外点。[实测](../benchmarks/results/reuse/sdk-containment-1/README.md)末轮 2.23%，停止本项调优。

[任意平面剖切与局部邻接](formo-api.md#任意平面剖切与局部邻接)已接入。[Sculta 的水平截面](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L798)继续用于封闭实体水平量测，返回的量值缺少原边和面引用。针对开放面、孤边与孔环，复用 [FORMO 原始拓扑](../rust/formo_core/src/model/topology.rs)、[面平面与环](../rust/formo_core/src/model/explicit.rs)、[既有裁剪交点](../rust/formo_core/src/segment.rs)和从 Solid Inspector 提取的[有向遍历](../rust/formo_api/src/topology.rs)。按原始边求交，保留切点和共面来源，避免从剖分三角形拼回边界或另建场景。无新增外部依赖。

[组件拓扑编辑](formo-api.md#编辑单个实例或整份定义)直接复用 [`formo_core` 既有的组件计数与替换](../rust/formo_core/src/model/batch/definition.rs)、单件分离、[来源追踪](../rust/formo_core/src/model/topology/lineage.rs)和现有 FM 网格原型。Sculta 共享几何可供对照，无法单独表达本项目在摆放重新归属、混合嵌套和撤销后的来源约束。保留当前模型和一次提交。见[实测](../benchmarks/results/reuse/sdk-components-1/README.md)。

独立拾取与捕捉提供器沿用 [wasmi 工具会话](../rust/formo_plugin_host/src/tool.rs)、[相机投影](../rust/formo_workbench/src/viewport.rs)与既有命中距离规则。`formo_core` 的射线和边点查询用于实际模型。已通过 [PointerProvider](../rust/formo_plugin_api/src/provider.rs) 接入[测量网格示例](../rust/plugins/survey/src/lib.rs)。当前限桌面工具显式授权的指针采样，支持范围见[提供器契约](formo-plugin-api.md#独立拾取与捕捉提供器)。外部提供器只产生候选，宿主负责裁剪、选取和授权。避免向插件复制显示几何或内核的模型索引。

[重复面和内墙](../benchmarks/results/reuse/sdk-internal-1/README.md)需要原始边界、外环与孔洞身份，以及去重前后的引用次数。Sculta 的投影网格可给出整体流形与体积信息，无法还原原始孔环和重复面次序。[共享实现](../rust/formo_core/src/skin.rs)统一比较原始环的顶点身份与连接次序。STEP 的起点标准化需要保留绕向，无法直接复用来识别反向副本或重复顶点。[检查器](../plugins/solid_inspector.py)已经用同一内核判断可修复的副本。判定只产生候选，不自动修改开放或非流形几何。[inspect_skin](formo-api.md#按原始边界诊断面与边)复用现有 `MeshTopology::visit_edges`、实例解析与工作台的隔断标记。正式插件不再重复构建边索引。朝向对齐算法仍需完整邻接图。[诊断复查](../benchmarks/results/reuse/sdk-skin-2/README.md)与空间投影共用容量控制实现，分开计算预算。原生文档仅保留弱引用与诊断，不复制网格。

[原边分类和连通分量](../benchmarks/results/reuse/sdk-inspector-edges-2/README.md)复用原有并查集及内核的带向边遍历，工作台保留原相邻面列表语义。隔墙对壳体边计数和方向连通的作用不同，三角化后的流形统计无法还原输入对象或末尾孤边，未增加依赖。

[执行中的取消](formo-plugin-api.md#执行中的取消)复用 wasmi 2.0.6 的 `TypedFunc::call_resumable` 和原有宿主取消信号。未给来宾增加导入或回调线程。[测试](../rust/formo_plugin_host/src/fuel.rs)对照一次执行的冷、热燃料，覆盖大函数首次翻译和额度边界。升级 wasmi 时重验入口翻译错误与正常暂停的区别，防止重放已部分执行的操作。见[真实 Model Info 对照](../benchmarks/results/reuse/sdk-callbacks-1/README.md)。

文档生命周期沿用[工作台的项目切换与确认关闭](../rust/formo_workbench/src/projects.rs)、现有 wasmi 通知协议、订阅数量限制和取消机制。旧模型日志没有窗格绑定，视图帧也不能确认文档关闭。用[独立授权的桌面订阅](../rust/formo_plugin_host/src/lifecycle.rs)传递文档绑定的开始和结束，只携带当前文档的身份与修订。[真实插件及回放](../benchmarks/results/reuse/sdk-lifecycle-1/README.md)核对旧插件收不到新文档数据，关闭也不加入建模历史。

模型观察沿用 [formo_core 事务记录](../rust/formo_core/src/model/journal.rs)、共享的 `Arc<Changes>` 与撤销重做回执。沿用修订游标检测缺口，在同一份记录上实现[过滤与异步通知](formo-api.md#观察器投递与恢复)。[Model Info 模块](../rust/plugins/model_info/src/lib.rs)使用原有 wasmi、serde 和 schemars，后台队列由 Rust 标准库限长。各阶段按 [SDK 验收清单](formo-sdk-acceptance.md)确认，不另设事件数据库、消息代理或第二套撤销栈。高频视图事件独立于正式事务。

多命中与最近表面继续用 [FORMO 面来源与局部剖分](../rust/formo_core/src/model/analysis/picking.rs)和已有 [Sculta Bvh4](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/bvh4.rs#L450)。公开的最近距离遍历可以直连。上游 [Ericson 点到三角形函数](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L106)仅限库内调用，`clearance` 需要两份曲面，不能代替点查询。选用 GPL-3.0-or-later 下的局部适配，保留出处、稳定决胜和原面索引。复用 [射线谓词](../rust/formo_core/src/ray_triangle.rs)、[拓扑来源](../rust/formo_core/src/model/topology/lineage.rs)与共享摆放缓存，无需第二份空间树。[首次命中](../benchmarks/results/reuse/sdk-ray-handles-1/README.md)沿用最近交点的距离裁剪，原面引用和多命中共用路径表及定义印记。按[对照实测](../benchmarks/results/reuse/sdk-spatial-1/README.md)采用[按文档限量复用](../rust/formo_core/src/model/analysis/reuse.rs)。保留初次投影成本、工作台逐项校验和较慢场景的记录。

视口原位图像复用[工作台已有相机和画框](../rust/formo_workbench/src/viewport.rs)、[多窗格](../rust/formo_workbench/src/view_grid.rs)和现有 glam。公开类型只传矩阵、布局和资源引用，避免暴露设备或复制图像。已有 Blender 居中适配与重新取景无法保证构图，记录实际帧并[离线验证映射](../benchmarks/results/reuse/sdk-viewport-1/README.md)。[持续视口会话](../rust/formo_plugin_host/src/stream.rs)复用单帧校验、场景版本与标准库取消信号。各视角无需传回模型，详见[离线证据](../benchmarks/results/reuse/sdk-stream-1/README.md)。未引入图像服务或新渲染依赖。

### 有序折线与朝向

[自由开窗](formo-api.md#在实体侧面分区和开窗)复用内核的边界配对、拉伸侧壁、顶点移动、属性继承与来源链。[局部校验](../rust/formo_core/src/model/topology/opening.rs)限定原始环和对面一一对应。连续开窗沿用已有每面 32 孔上限，按实际顶点和反向环找对侧，避免同序假设。壁龛复用已有侧壁生成和面属性顺移。续推只改动四个底面顶点，打通时复用底面环，不保存独立的窗参数。原生视口拾取沿用已有面索引，接缝候选由[内核双精度射线判定](../rust/formo_core/src/ray_triangle.rs)复核，锁定、组件与可编辑几何使用同一遮挡规则。现有三角布尔仍不能证明正背面属性、尺寸锚点和原始分割边会随重建保留，故本操作不经中间三角网。桌面复用既有拾取索引，插件复用 [BoundaryPoint](../rust/formo_api/src/topology.rs) 和有范围的批量捕捉，无新依赖。见[对照测试](../tests/test_formo_model_free_window.py)。

[连续墙圈验收](rust-standalone.md#同一圈墙连续编辑)优先复用原始面环的[平面、投影与建图](../rust/formo_core/src/model/explicit.rs)、[相交和包含判定](../rust/formo_core/src/planar.rs)、[有向边拆分](../rust/formo_core/src/model/topology/edit.rs)、[共边和拉伸](../rust/formo_core/src/model/topology/pull.rs)与[来源映射](../rust/formo_core/src/model/topology/lineage.rs)。已有整件计数无法表示转角处的不同推拉方向或三面共边的墙脚。已复用[有向边访问](../rust/formo_core/src/model/topology/connectivity.rs)查找侧壁和背面。[扫过范围检查](../rust/formo_core/src/model/topology/volume.rs)复用 Sculta 的 `Aabb`、`Vec3` 和现有 `intervals::common`，用有限边段和实际面环复核接触。旧拾取射线会将零方向替换成很小的非零量，不适合判定恰好贴边的有限段。常规封闭体布尔排除了这一合法输入，三角化重建也不保留原始的分割边和全部属性。[触边分区](../rust/formo_core/src/model/topology/opening/contact.rs)沿用原边的全邻环拆分、共用轮廓截断及属性和索引映射。沿用[原有并查集](../rust/formo_core/src/skin/incidence.rs)，每份局部拓扑只在需要找背面时建立一次连通索引，避免每个候选重新展开高邻接边。没有新增布尔库或第二份持久几何。

已有分点的接合继续复用 `split_at` 对全部邻环的更新以及原始边来源。原有 `Span` 只能在一条边中插入两个新点，无法表达重用分点、前后两面分段不同以及接合后仍归地面所有的中段。只在原环上识别连续同向直线段，沿用既有拆边和截断。若原分点将成为无任何边引用的孤点则拒绝推穿。整模布尔和重新三角化无法保留这些分点或准确还原其归属，不另引库。

[外边分割](formo-api.md#按外边位置分割面)复用 [formo_core 拆边、分面和孔归属](../rust/formo_core/src/model/topology/edit.rs)与原拓扑来源链。接口共用 [BoundaryPoint](../rust/formo_api/src/topology.rs) 批量捕捉，桌面校验实际可见的目标。现有多边形布尔运算能输出区域，缺少拆边对所有相邻环的同步更新和原始面边引用关系。这里保留原生局部编辑，新增落盘精度及边界相切检查，无新依赖。见[两孔楼板对照](../tests/test_formo_model_cut_face.py)。

同一对象有多个面时，孤边或相邻面可能先命中同一顶点。原先直接沿用捕捉返回的边，无法证明该边在哪个外环上。工作台沿用已有的面拾取索引筛选可见原面。桌面和插件共用 [BoundaryPair](../rust/formo_api/src/topology/division.rs)，用同一版本两处命中的[有向邻接](../rust/formo_core/src/model/topology/connectivity.rs)确定共同外环及端点方向。沿用 `cut_face` 的原图校验和一次提交，避免读回整件网格或以剖分三角形的序号代替原面。没有新增依赖。

[三击选择与联动移动](rust-standalone.md#共用点和边)共用 [`connected_vertices`](../rust/formo_core/src/model/topology/linked.rs)。沿用 [`Components`](../rust/formo_core/src/skin/incidence.rs) 处理原始边的两端，并连接同一面的外环和孔环。显示三角形可能含有内部对角线，位置重合也不足以证明两点相连，因此拾取和提交都按各自快照的原始拓扑求连通部分。无新增依赖。

圆和正多边形沿用 `Orientation::on_plane`、`profile::build`、`WireMesh::prism` 和原有圆柱的曲线编号规则。Qt 宿主的 `curve_tag.rs` 依赖已有网格，不能记录独立平面轮廓的半径、首点和柔化模式。原生 `Radial` 补齐这部分来源信息，重开仍核对完整几何。未新增依赖。

自由线和弧线沿用工作台的 `FreehandStroke`、`arc_points` 和 `SketchMode`。半圈直接使用带符号的输入角度，避免从单精度终点反算出相反方向。分段曲线沿用 `explicit::plane`、`linework::build`、`profile::build` 和 `WireMesh::edge_roles`。新增校验限制连续原边、闭合或扇形两条直边，避免重开时仅按位置猜测曲线。

[局部复制、封组和删除](formo-api.md#选中边面的提取封组与移除)沿用 `formo_core` 的有向面环、`consume_edges`、`compact`、`merge_faces`、属性表和来源跟踪。按原始拓扑提取所有孔边，封组时保留邻面需要的支承边。首副本贴边后沿用 `local_wire` 的首次使用顺序核对原件，避免把新增面一起阵列。旋转矩形和精确缩放分别沿用 `WorkPlane` 和 `Scale`。未引入新依赖。

[交互接边](rust-standalone.md#共用点和边)复用内核的有限线段求交、面环相交检查、`split_at` 拆边、属性传递和拓扑来源记录。[接边操作](../rust/formo_core/src/model/topology/join.rs)保留原有分割线和开放面，按摆放变换核对接触，随原操作一次提交。封闭体布尔无法保留这些独立边界和原始引用。对无法确认的重叠或属性冲突拒绝提交。无新增依赖。

分界线与同一份拓扑内的孤边可能在面内相交或共线。仅检查目标面环无法发现重边和未连接的交点。优先复用原边[有限段求交](../rust/formo_core/src/model/topology/intersections/linear.rs)、[拆边与属性转移](../rust/formo_core/src/model/topology/edit.rs)、有向面环与来源追踪。显式建图保留输入连接，交互画线只在本次分界线上请求融合。避开把已有自由边和开放面全部转换为封闭实体，也不从显示三角形重建邻接。

跨分割线的直笔沿用原有[邻接索引](../rust/formo_core/src/model/topology/connectivity.rs)、[有向面积与交点插值](../rust/formo_core/src/model/topology/intersections/linear.rs)、[逐面分割](../rust/formo_core/src/model/topology/edit.rs)和[孤边接合](../rust/formo_core/src/model/topology/edit/crossings.rs)。单面操作不能独自确定下一面的边界，也无法保证重复拆边后仍引用原来的面。只补相邻面的次序、共同支承平面和共享交点核验。视口复用面拾取树和[有限线段裁剪](../rust/formo_core/src/model/topology/intersections/stroke.rs)检查整笔可见性。只测各段中点会漏掉接缝上的窄遮挡。实际接合仍在原始面环上进行。避免重新三角化后丢掉旧边和涂装，无新依赖。

闭合轮廓分区延续[已有偏移](../rust/formo_core/src/model/topology/offset.rs)的内外环归属。优先复用[原面投影](../rust/formo_core/src/model/explicit.rs)、[轮廓校验](../rust/formo_core/src/model/profile.rs)和[共边区域推拉](../rust/formo_core/src/model/topology/pull.rs)。现有矩形识别只表达两对对角坐标，不能描述斜面凹轮廓。显式建图无法单独记录新老面的对应，也不应替用户自动决定归属。只补原面内部的分区和校验，保留原有实体开洞与触边规则。

[连续画线](formo-api.md#连续画线与闭合成面)复用 [formo_core 有序线组](../rust/formo_core/src/model/geometry.rs)、[显式网格校验](../rust/formo_core/src/model/explicit.rs)及[拓扑来源](../rust/formo_core/src/model/topology/lineage.rs)。首点、边序、焊接容差和观察点决定的新面朝向影响后续推拉与稳定引用。直接使用布尔结果或三角网难以保留这些条件。既有 Newell 法向与 Qt 数值顺序提取到[共用实现](../rust/formo_core/src/drawing_vector.rs)，过渡宿主只转换点与返回顺序。单独的显式面复用[区域推拉](../rust/formo_core/src/model/topology/pull.rs)及原侧壁着色。无新增依赖。[实测和局限](rust-stage-review.md#连续画线和单面推拉)。

### 单面偏移与墙带

[原工具](../tools/offset.py#L520)内偏为正，外偏为负。偏移墙带和房间地面共用边。原有[轮廓运算](../core/offset.py#L96)在尖角截断斜接，保留共线分割。现有视口的凸轮廓预览只在显示坐标工作。正式命令应沿用[原始网格](../rust/formo_core/src/model/topology.rs)、[点边面与孔校验](../rust/formo_core/src/model/explicit.rs)和拆面来源，不为两个区域另建两个独立构件。

用已锁定的 `i_overlay 9.1.0` 编译对照 8×6 米矩形、分段矩形、L 形、宽 0.38/0.4 米窄条、锐角三角形和直角等腰三角形。正反各 200 毫米，`OutlineOffset::outline_as::<i64>` 的正负号与 FORMO 相反。矩形内缩为 7.6×5.6 米，窄条缩空。L 形内外轮廓可用。两个保留共线点选项同时打开仍丢失原第 3 米处分割，外偏时还会带出接缝顶点。锐角外偏可能生成截短斜接，与原工具的平截不同。

决定直接复用该库构造平面偏移区域。只接受能确认的单区域，校核方向与拓扑。共线原点沿边法线平移，只有在新轮廓上能唯一定位才插回。超出原工具斜接范围、多区域、坍缩和孔洞相交明确拒绝。现有孔、原始有向边、分割点及全部涂装仍由统一拓扑保管。

[本轮接入](../rust/formo_core/src/model/topology/offset.rs)关闭默认 5° 小转角平截，清除构造出的共线冗余点后恢复用户分割，逐段核对有向平行支撑线。8 m 宽、屋脊仅抬高 100 mm 的五边形外偏 200 mm，库的原始输出从 8 点变为 9 点，清理后保留 5 条用户边和正确交点。另一个六边形原可因短倒角消失和浅凹角增加一段而恰好仍是 6 点，现明确拒绝。偏移和推拉共用存储后离面误差检查。[回归用例](../rust/formo_core/tests/offset.rs)覆盖大坐标斜面、浅角、孔洞与共线分割。

## 已有与优先审计组

2026-12-16 对九个项目固定提交。表中“已实测”包含已完成相应能力的源码及许可审阅，详细取舍按功能记录在[源码审计](rust-source-audit.md)中。未引入的上游应用和工具只用于隔离验证。按[清单](../benchmarks/results/reuse/inventory)核对分包依赖及许可，更新时先复测发生变化的路径。

| 功能 | 归属、版本与上游 | 许可 | 关键入口 | 状态、依赖与决策 |
|---|---|---|---|---|
| 摆放隐藏与锁定 | FORMO [组编辑](../rust/formo_core/src/model/batch/edits.rs)与[工作台历史](../core/history.py) | 本仓 GPL-3.0-or-later | [接口](formo-api.md#隐藏与锁定单个摆放) · [实测](../benchmarks/results/reuse/README.md#对象的隐藏和锁定) | 已接入。复用按摆放 ID 的事务、权限和文件字段，沿用 HideCommand、LockCommand 的对象和选择语义。宿主有共享网格和独立图层保护，不需额外场景库。 |
| 已有构件改高 | FORMO [有序边识别](../rust/formo_core/src/model/prism.rs)、[几何](../rust/formo_core/src/model/geometry.rs)、Sculta 与 meshbrep（下列固定版本） | 沿用各自许可和归属 | [模型命令](formo-api.md#改变已有构件的高度) · [回归](../tests/test_formo_model_height.py) | 已接入。复用文件识别、已有孔环剖分、meshbrep 圆柱来源及 Sculta 完整性检查。只读计算可复用，独立构件仍可单独编辑。任意面或带局部修饰的实体未接入。 |
| 新文件写出 | [Stebalien/tempfile](https://github.com/Stebalien/tempfile/tree/5c8fa12eb584931b4f1bccfde87eb72fbfa7dc61) `3.27.0` | Steven Allen，MIT 或 Apache-2.0，见[随包声明](../rust/THIRD_PARTY.txt) | [Rust 写出](../rust/formo_cli/src/output.rs) · [保存验证](../tests/test_formo_native_save.py) | 已接入。复用桌面已有的 Rust 库及系统文件操作，使用同目录临时文件和 [persist_noclobber](https://docs.rs/tempfile/3.27.0/tempfile/struct.NamedTempFile.html#method.persist_noclobber) 发布，不允许替换已有文件。平台的断电保证和临时文件残留风险需分别核验。[实测](../benchmarks/results/reuse/README.md#无界面-mcp-保存) |
| 批量射线拾取 | [Sculta BVH4](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/bvh4.rs#L549) · FORMO 已有[面剖分](../rust/formo_core/src/triangulation.rs)和[射线判定](../rust/formo_core/src/ray_triangle.rs) | 沿用下方 Sculta 和本仓许可 | [建模查询](../rust/formo_core/src/model/analysis/picking.rs) · [实测](../benchmarks/results/reuse/README.md#批量射线拾取) | 已接入。复用已有依赖做候选筛选。最终相交沿用双精度判定，命中按源面和摆放顺序归并。索引仅在批内按共享定义与朝向复用。升级检查平行分量、截断、接缝、镜像和带孔面来源 |
| 可移植资源包 | [zip-rs/zip2](https://github.com/zip-rs/zip2/tree/14ded2960736eac53da02675114679892cf686b3) [9.9.0](https://docs.rs/crate/zip/9.9.0) | Mathijs van de Nes，[MIT](https://raw.githubusercontent.com/zip-rs/zip2/14ded2960736eac53da02675114679892cf686b3/LICENSE)。依赖归属和许可见[随附声明](../rust/THIRD_PARTY.txt) | [内存 ZIP](../rust/formo_core/src/model/resource_zip.rs) · [同一文档库](../rust/formo_core/src/model/resources.rs) · [回归](../tests/test_formo_model_bundles.py) | 已接入。禁用默认特性，使用 flate2 1.1.11 和 [zlib-rs 0.6.10](https://docs.rs/crate/zlib-rs/0.6.10) 的纯 Rust Deflate。复用压缩、重名、重叠、局部头和校验读取。只接受有界的 v1 清单，未采用文件系统提取。升级核查按原名查索引后解压、损坏包、现有提供器和事务。 |
| 原生文档材质表 | [indexmap-rs/indexmap](https://github.com/indexmap-rs/indexmap) `2.15.0` | MIT 或 Apache-2.0，见[发布公告](../rust/THIRD_PARTY.txt) | [文档](../rust/formo_core/src/model/document.rs) · [FM 读](../rust/formo_core/src/model/fm_input.rs)和[写](../rust/formo_core/src/model/fm.rs) | 已接入。沿用 CLI 已锁定的纯 Rust crate、`hashbrown`、`equivalent`。一个有序表同时负责名称查找、分页、追加、撤销截断和文件顺序，避免给每个摆放扫描全部材质。升级复核重复名称拒绝、历史分支和原始文件逐字节对照 |
| 本机工作台传输 | [algesten/ureq](https://github.com/algesten/ureq) `2.12.1` | MIT 或 Apache-2.0 | [Rust 宿主](../rust/formo_cli/src/workbench.rs) · [桌面](../rust/formo_workbench/src/api.rs) | 已接入。复用现有 Rust HTTP 客户端，关闭默认特性。绑定入口仅接受指定回环端点，不跟随重定向。升级核对超时、代理、数据上限和断开连接 |
| 带孔轮廓和直棱柱 | [Sculta 曲线模块](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/curves.rs#L393) · 本仓现有几何 | 见下方 Sculta 记录与本仓 GPL | [profile.rs](../rust/formo_core/src/model/profile.rs) · [实测](../benchmarks/results/reuse/README.md#带孔轮廓和楼板) | 已实测。8 个样本体积符合预期，端盖三角化不满足可编辑面和环要求。正式路径复用本仓焊接、轮廓谓词、Earcut、圆柱端盖与侧壁构造、索引传输。只对不完整水平投影另选轴并复核所有边界 |
| 面与孔洞剖分 | [Mapbox Earcut](https://github.com/mapbox/earcut) · [许可版本](https://github.com/mapbox/earcut/blob/5fe0c616e296afd6bf31709fef5ecaf02328a701/LICENSE) | ISC | [现有 Rust 实现](../rust/formo_core/src/earcut.rs) · [回归](../tests/test_earcut_rust.py) | 已接入。纯 Rust，沿用项目原有移植，三角片只用于计算，环顺序影响纹理与拾取。原始移植的上游提交未记录。发布公告按许可文件的 Git blob 校验 |
| 子元素引用与局部变更 | [uuid](https://github.com/uuid-rs/uuid) 1.29.3 v5，沿用下行依赖 | 同下 | [来源映射](../rust/formo_core/src/model/topology/lineage.rs) · [编辑](../rust/formo_core/src/model/topology/edit.rs) · [方向修复](../rust/plugins/solids/src/align.rs) | 已接入。复用已有文件身份、坐标存储精度、`linework` 点序、平面检查、显式网格和事务。Cadr 的历史依赖自己的拓扑，Sculta 检查整体实体，均不能直接给出 FORMO 原始有孔面及孤边的序号对应关系。插件用已有有向边遍历从指定面传播一致方向，允许开放分量，不替代内核实体判定。摘要为版本比对，不能证明数据来源可信 |
| IFC 稳定标识 | [uuid](https://github.com/uuid-rs/uuid) 1.29.3 v5 与 [sha1_smol](https://github.com/mitsuhiko/sha1-smol) 1.0.1 | MIT 或 Apache-2.0，后者 BSD-3-Clause，[声明与作者](../rust/THIRD_PARTY.txt) | [内核](../rust/formo_core/src/ifc_ids.rs) · [宿主语义键](../core/ifc_identity.py) · [实测](../benchmarks/results/reuse/README.md#ifc-稳定对象标识) | 已接入。纯 Rust 生成规定的 UUIDv5，保持 IFC 字母表和历史 JSON 键。文档指纹仍按原有摘要规则计算。升级复测跨文件标识、错误输入和独立读取器 |
| 插件声明与结果校验 | [jsonschema 0.66.1](https://docs.rs/jsonschema/0.66.1/jsonschema/) · [固定源码](https://github.com/Stranger6667/jsonschema/tree/0399b89fe0145d6be90492f513d6319b44d479bf/crates/jsonschema) | MIT，Dmitry Dygalo。纯 Rust，关闭默认功能 | [原生插件宿主](../rust/formo_plugin_host/src/schema.rs) · [ABI v3](formo-plugin-api.md#协议版本与执行类型) | 已接入。[五模块首个预览](../benchmarks/results/reuse/sdk-protocol-2/README.md)增加 2.0809 ms。校验对象结构、本地引用和数组上下限，注册时编译一次。关闭文件和网络解析，限制正则表达式。清单生成仍复用 schemars。升级时复查启动开销、离线解析、非法输入和写入前结果检查。依赖归属见[许可清单](../rust/THIRD_PARTY.txt) |
| 插件拓扑批量传输 | [postcard 1.1.3](https://docs.rs/postcard/1.1.3/postcard/) · [源码](https://github.com/jamesmunns/postcard/tree/718aa6a6850456017c19eeff67303c633f875736/source/postcard) | MIT 或 Apache-2.0，Anthony James Munns | `formo_plugin_api` | 已接入。只在宿主向 WASM 返回拓扑时使用 [FMG1](../rust/formo_plugin_api/src/mesh_packet.rs) 和 serde。外部协议及文件格式不变。768 段圆柱的[完整回调](../benchmarks/results/reuse/sdk-transfer-3/README.md)最快从 6.9811 降到 2.5368 ms。禁用默认功能，启用 use-std。随锁文件记录 cobs 和 embedded-io 许可。升级须复核坐标位、字段顺序、截断、尺寸和燃料 |
| Rust 插件执行 | [wasmi-labs/wasmi](https://github.com/wasmi-labs/wasmi) `2.0.6` | MIT 或 Apache-2.0 | [宿主](../rust/formo_plugin_host/src/lib.rs) · [契约](formo-plugin-api.md) | 已接入。桌面、CLI、MCP 共用注册表和 Rust 解释器，每次调用使用新实例，限制内存与指令预算。开启 `auto-dispatch`，用真实 WASM 回归调试构建。无文件或网络导入。升级需重测资源预算、权限与 ABI |
| 方向和共面关系 | [GeoRust/robust](https://github.com/georust/robust) `1.2.0` | Spade 和 GeoRust 开发者，MIT 或 Apache-2.0，保留 [MIT 声明](../rust/THIRD_PARTY.txt) | [linear.rs](../rust/formo_core/src/model/topology/intersections/linear.rs) | 已接入。纯 Rust，无运行依赖。复用 `orient2d` 和 `orient3d`。升级须复核斜穿角点、单位比例、近乎平行与共面孔洞。判据针对实际输入值，不能还原存储前的坐标 |
| 平面轮廓叠加 | [iShape-Rust/iOverlay](https://github.com/iShape-Rust/iOverlay) `i_overlay 9.1.0` | MIT 或 Apache-2.0，见锁定包 | [visible.rs](../rust/formo_core/src/visible.rs) · [锁文件](../rust/formo_core/Cargo.lock) | 已接入。保留可见面原有填充规则。[共面求交](../rust/formo_core/src/model/topology/intersections/area.rs)在两个宿主使用 i64 局部网格和奇偶填充，升级复验精度与洞环 |
| 空间、特征、检查和预览 | [wrong-nebula/sculta](https://github.com/wrong-nebula/sculta/tree/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b) 0.4.8-dev `bdf85539` | GPL-3.0-or-later | [spatial.rs](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs) · [计算内核](../rust/formo_core/src/model) | 已接入。纯 Rust 的 sculta-core 用于检查、特征、间距、截面、选面和 CPU 预览。单对查询与[批量净距检查](formo-api.md#批量净距检查)共用同一 `spatial::clearance`，保留薄重叠限制。[PolyMesh::scale](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/mesh.rs#L1562) 用于[镜像摆放](formo-api.md#镜像摆放)的临时分析投影，连同角点属性恢复向外绕向。保留 FORMO 文档、布尔及原始分段。开发版锁提交，升级复核近似和来源 |
| 拓扑、推拉、捕捉、布尔重建 | [sawhorse3d/sawhorse](https://github.com/sawhorse3d/sawhorse) 0.1.0-alpha.7 [`33e84f58`](https://github.com/sawhorse3d/sawhorse/tree/33e84f58dfd69d9b4b906111655eebeba2a13e3e) | MIT 或 Apache-2.0 | [上游](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/kernel/src/boolean.rs) · [FORMO](../core/mesh.py) | 已实测。纯 Rust 内核依赖 Manifold 0.16.0。借鉴用户分割线与重建策略。保留 FORMO 自由几何，复用既有角点键和面来源。[有序轮廓恢复](../rust/formo_core/src/contours.rs)已按当前模型的首点、孔环、重合点和不规则面专门适配，[实测](../benchmarks/results/reuse/README.md#布尔后的有序轮廓恢复)未引入第二套拓扑与推断数据 |
| 实体工具的平面截取 | 复用上文 i_overlay、FORMO 原始面环与 SurfaceGraph | 同既有依赖 | [实体运算](../rust/formo_core/src/model/topology/solids.rs) | 独立版不依赖 Python。已有平面交集只能给出交线或重合面，无法判断实体内部。按有向壳在支承面两侧的截面保留原始面来源，沿用有孔环叠加和整壳检查。限封闭平面壳，拒绝无法保留的曲线和贴图。下行候选尚未通过全部来源检查，不引入新依赖。 |
| 实体布尔与来源 | [larsbrubaker/manifold-rust](https://github.com/larsbrubaker/manifold-rust) 0.19.8 [`0ea2b7f5`](https://github.com/larsbrubaker/manifold-rust/tree/0ea2b7f52391e499447c3e26a41c5d830b50eed2) | Apache-2.0 | [上游](https://github.com/larsbrubaker/manifold-rust/blob/0ea2b7f52391e499447c3e26a41c5d830b50eed2/src/types_meshgl.rs) · [FORMO](../core/solids.py) | 已实测。纯 Rust，源码需同级 clipper2-rust。对照 0.16.0 和 0.19.8。完整操作及来源尚未同时达标，保留现用 C++ Manifold。manifold-csg 另属 C++ 绑定 |
| SKP | [iamahsanmehmood/openskp](https://github.com/iamahsanmehmood/openskp) 1.9.0 [`2ab050e6`](https://github.com/iamahsanmehmood/openskp/tree/2ab050e6bd2f4c4f47e34554c716ea161d722f57) | MIT | [上游](https://github.com/iamahsanmehmood/openskp/blob/2ab050e6bd2f4c4f47e34554c716ea161d722f57/packages/rust/src/lib.rs) · [FORMO](../formats/openskp_compat.py) | 已实测。Rust 包无运行依赖。已验证读取，已有文档重写丢失孤边和场景，标签有差异。保留固定的 [Python 1.4.0](../requirements.txt) 及修复用例 |
| 命令与插件 | [tangency-labs/solidcraft](https://github.com/tangency-labs/solidcraft) 0.65.0 [`e6ac67a3`](https://github.com/tangency-labs/solidcraft/tree/e6ac67a307d64e61ff51151fa52d86aae4bb387c) | MIT 或 Apache-2.0，品牌另计 | [上游](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/craft-plugin/wit/plugin.wit) · [FORMO](../rust/formo_plugin_api/src/lib.rs) | 已实测。参考批次、权限和 WIT。Rust 工作区含 SolidCore、Wasmtime 与 vendor，不引入其宿主、字体和美术。沿用轻量 WASM 宿主 |
| 房间、墙与楼层 | [IPedrax/BIMCraft](https://github.com/IPedrax/BIMCraft) 1.0.0-pre.1 [`59b9c9b6`](https://github.com/IPedrax/BIMCraft/tree/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1) | MIT 或 Apache-2.0，分包复核 | [上游](https://github.com/IPedrax/BIMCraft/blob/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1/crates/core/src/rooms.rs) · [FORMO](../scripts/formo_workbench.py) | 已实测。借鉴分层边界与局部重算。保留 FORMO 楼层、房间和 IFC 数据，避免重建第二份模型。默认含 LAZ，另核对 NOTICE 中的 RVT 来源 |
| 非流形、历史、约束和隐藏线 | [ml-rust/cadr](https://github.com/ml-rust/cadr) 0.6.5 [`1f5587dc`](https://github.com/ml-rust/cadr/tree/1f5587dcdc16818e7a1b23b121c8b5034360e71a) | Apache-2.0 | [上游](https://github.com/ml-rust/cadr/blob/1f5587dcdc16818e7a1b23b121c8b5034360e71a/crates/cadr-brep/src/history/mod.rs) · [FORMO](../rust/formo_core/src/hlr_section.rs) | 已实测。参考径向边、变更历史及歧义处理。整套 Rust 拓扑和 numr 仍需适配，保留现有几何 |
| 曲面重建和 STEP | [neoscad/meshbrep](https://github.com/neoscad/meshbrep) 0.4.0 [`27cfbf86`](https://github.com/neoscad/meshbrep/tree/27cfbf86d9b1b862ec5ca0f88438f7bbd2e06208) | MIT 或 Apache-2.0 | [上游](https://github.com/neoscad/meshbrep/blob/27cfbf86d9b1b862ec5ca0f88438f7bbd2e06208/src/lib.rs) · [FORMO](../rust/formo_core/src/solid_mesh.rs) | 已接入。Rust 加 libm。用 [STEP 适配](../rust/formo_core/src/model/step.rs) 交付平面和可核实的解析圆柱。[坐标轴直角旋转](../rust/formo_core/src/model/geometry/orientation.rs)复用 [Transform::rotate](https://github.com/neoscad/meshbrep/blob/27cfbf86d9b1b862ec5ca0f88438f7bbd2e06208/src/primitives.rs#L42)，镜像单独保留绕向，手性正确后重建解析曲面。升级核对 48 种朝向的符号、原型不变及[独立读回](../benchmarks/results/reuse/axis-step.tsv)。OCCT 仅作外部回读 |
| DWG 与 DXF | [hakanaktt/acadrust](https://github.com/hakanaktt/acadrust) 0.6.9 [`c8a735f9`](https://github.com/hakanaktt/acadrust/tree/c8a735f96c6e27c13cb0a7860d3364f8298fa100) | MPL-2.0，含 ACadSharp 的 MIT 通知 | [上游](https://github.com/hakanaktt/acadrust/blob/c8a735f96c6e27c13cb0a7860d3364f8298fa100/src/io/dwg) · [FORMO](../formats/dwg_bridge.py) | 已实测。Rust 读写。未知对象与回读差异阻止替换。后续可评估诊断入口，保留 LibreDWG、ezdxf 与现有几何映射，复核 ACadSharp 通知 |

[自由边与三维折线](formo-api.md#自由边与三维折线)已接入。复用 FORMO 的 [WireMesh](../rust/formo_core/src/model/geometry.rs)、[焊点网格](../rust/formo_core/src/weld_cell.rs)和 FM 端点编码。轮廓与线组共用存储精度检查。Sculta 的面投影不能单独表达孤边及其顺序，故将索引保留在原网格，检查时直接提供孤边数。无需引入第二份场景或按交点重建拓扑。见[构造与验证](../rust/formo_core/src/model/linework.rs)和[跨入口对照](../benchmarks/results/reuse/README.md#自由边和轴网)。

[改变整个组件定义的高度](formo-api.md#改变整个组件定义的高度)直接复用 [直棱柱校验](../rust/formo_core/src/model/prism.rs)、[有序网格](../rust/formo_core/src/model/geometry.rs)、共享定义分离与现有可写性检查。[定义事务](../rust/formo_core/src/model/batch/definition.rs)用同一套 `Mesh::set_height` 更新局部几何，按最终定义交付一次。沿用 Arc 写时复制，保留实际孔环和曲线，不增加场景或外部依赖。

[选集汇总](formo-api.md#汇总选中构件)复用 [FORMO 原始计数和摆放](../rust/formo_core/src/model/geometry.rs)及[已有 Sculta 完整性检查](../rust/formo_core/src/model/analysis.rs)。原始面、孔和自由边的数量来自模型，投影仅用于表面积及可用体积。[汇总层](../rust/formo_core/src/model/batch/summary.rs)按摆放计入，在同一步按定义和朝向复用检查。沿用已锁定的依赖与许可证。模型涂装报告和此查询的面积口径有别，不能互相替换。

[模型信息](../benchmarks/results/reuse/README.md#工作台与绑定-mcp-的模型信息)已接入 [formo_core 统计归约](../rust/formo_core/src/takeoff.rs)，复用 [Newell 面几何](../rust/formo_core/src/facegeom.rs)、[边界与校准向量](../rust/formo_core/src/python.rs)及 [BIM 测量](../core/bim.py)。原始外环的三角形估算、涂装有效面、孔洞净面积、层级继承和 Qt 单精度位置都属于现有口径。Sculta 的拓扑面积适合实体检查，不能直接替代涂装表。无新增生产依赖。

[原始边与顶点捕捉](formo-api.md#捕捉原始边和顶点)复用 [FORMO 双精度线段参数](../rust/formo_core/src/segment.rs)与[公开边表](../rust/formo_core/src/model/edges.rs)。[Sculta 四叉包围盒树](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/bvh4.rs#L286)用于保守筛选，精确距离与等距顺序由 [formo_core](../rust/formo_core/src/model/snap.rs) 判断。沿用当前锁定的 GPL-3.0-or-later 依赖。Sawhorse 的 [closest_on_segment](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/inference/src/infer.rs#L824)针对射线，已有视口捕捉按像素判断，均不能直接给出原始边的三维点距。[实测与独立穷举核对](../benchmarks/results/reuse/README.md#捕捉原始边和顶点)

[按页读取有向边](formo-api.md#按页读取边)已接入。原生与工作台复用[首次出现顺序编号](../rust/formo_core/src/index_order.rs)，从原网格和受检的延迟数组读取端点与邻接。三角投影会加入孔面辅助边且缺少孤边，不能满足这项查询。仅在[统一内核](../rust/formo_core/src/model/edges.rs)计算摆放和弦长。见[复测结果](../benchmarks/results/reuse/README.md#按页读取有向边)。

[线框成面](formo-api.md#线框成面)已复用本仓 [trace_plan](../rust/formo_core/src/contours.rs) 和[带孔轮廓内核](../rust/formo_core/src/model/profile.rs)。前者按拓扑追踪各环，后者复核包含、相交、孔和剖分。复用原组与原边，避免引入另一个拓扑模型。[直接传递索引的候选](../benchmarks/results/reuse/README.md#既有线框成面和拉伸)未降低完整事务耗时，保留首版。

[嵌套摆放](formo-api.md#读取嵌套组和世界坐标)复用 [组的父子关系与坐标合成约定](../core/group.py)、`jsondoc::mesh_blocks` 的原型读取和 [formo_core 的朝向及位置运算](../rust/formo_core/src/model/geometry.rs)。[层级查询](../rust/formo_core/src/model/hierarchy.rs)从原生文档或当前工作台文档沿路径借用已有记录，坐标逐级按工作台精度处理。Sculta 的共享原型和事务检查点作为设计参照。FORMO 的空容器、独立子件 ID 和现有文件引用由原文档管理，不再建第二份场景。见[五入口测试](../benchmarks/results/reuse/README.md#按层读取嵌套摆放)。

[跨层共享定义](formo-api.md#顶层和嵌套组件共用定义)继续使用 [formo_core 的原型与分离历史](../rust/formo_core/src/model/document.rs)和 [FM 读写](../rust/formo_core/src/model/fm_input.rs)。文件的首个网格持有者和第一个可操作的顶层实例可以不同。两者复用同一份不可变几何，分离时记录顶层引用的转交。按文件遍历顺序只写一份原型，不能仅凭外形相同归并。参见[真实工作台文件与校验](../benchmarks/results/reuse/README.md#跨层共享组件的文件读写)。

[按需获取命令参数](formo-api.md#按需查询操作与插件参数)直接使用 [formo_api](../rust/formo_api/src/discovery.rs) 的 schemars 定义和 [formo_plugin_host](../rust/formo_plugin_host/src/lib.rs) 的已登记插件。上游 CLI 与 MCP 的发现方式可借鉴，无须再维护操作清单、插件注册表或解释器。只缓存静态类型，权限和插件始终按当前会话生成。[跨入口验证与实测](../benchmarks/results/reuse/README.md#按需查询操作与插件参数)。

[创建嵌套组](formo-api.md#从组件创建嵌套组)复用 [Positions 阵列生成与精度检查](../rust/formo_core/src/model/placements.rs)、[既有的共享定义与历史](../rust/formo_core/src/model/document/assembly.rs)、[工作台组与子件的归属](../core/group.py)。[Rust 楼层插件](../rust/plugins/levels/src/lib.rs)只描述每层参数和要调用的命令。没有引入插件场景或重复生成网格。见[按层布置与历史对照](../tests/test_formo_model_place_assembly.py)。

[子件定位与检查](formo-api.md#按路径检查楼层和子件)沿用 [层级解析](../rust/formo_core/src/model/hierarchy.rs)、[共享定义交接与只读寻址](../rust/formo_core/src/model/batch/member.rs)及现有 Sculta 分析、原边、捕捉和受控 STEP 写出。解析只返回当前节点与世界变换。顶层实例分离后重新确定共享来源，子件不进入写索引。沿用 `schemars` 的模式值生成 WASM 清单，避免同一份参数模式再序列化。见[原始对照与成本](../benchmarks/results/reuse/README.md#按路径检查楼层和子件)。

[按楼层或整栋预览](formo-api.md#预览整栋或单层)直接复用 Sculta 的 `PolyMesh::append_mesh` 与 `render_view_png_bytes`。由 [formo_core](../rust/formo_core/src/model/analysis.rs) 计算各来源的精确朝向和偏移，按需组装有额度限制的临时几何。显式选件与整栋共用一套投影、相机和图片返回值。避免持有第二份场景。核对[七个视角](../tests/test_formo_model_assembly_preview.py)和[实际开销](../benchmarks/results/reuse/README.md#整栋与楼层的图片预览)。

[整栋与楼层汇总](formo-api.md#汇总整栋或单层)沿用 [整组量测遍历](../rust/formo_core/src/model/hierarchy.rs)、[按来源与朝向分析](../rust/formo_core/src/model/analysis.rs)和[工程量归并](../rust/formo_core/src/model/batch/summary.rs)。每件沿用当前世界坐标，不把几何复制成一个新网格。相同来源和朝向只算一次拓扑，逐件用一个字节记录加法顺序。容器自身的网格独立计入。已有的工作台 BIM 分项、涂装和 CSV 继续由完整报告提供。[性能与对照](../benchmarks/results/reuse/README.md#汇总整栋或单层)。

[嵌套变换和空间选择](formo-api.md#量测和移动整栋)共用 [`geometry::placed` 与计数归并](../rust/formo_core/src/model/geometry.rs)，按层合成摆放。对照工作台 [`placement_points`](../core/group.py) 的逐点极值，逐个验证隐藏或锁定的子件。轴置换与镜像可用局部范围直接得出极值，无须构造合并网格。过渡 Qt 宿主仍拒绝非轴向的摆放，未加入第二套几何库。[工作台整栋移动与旋转](../benchmarks/results/reuse/README.md#工作台移动与旋转整栋)也通过 `edit_objects` 更新顶层矩阵，省去图层命令前后的两次全树扫描。

[斜向摆放](rust-stage-review.md#斜向摆放与继续绘制)直接复用已审核的 meshbrep `Transform::rotate` 和 sculta-core `Vec3`。[方向合成](../rust/formo_core/src/model/geometry/orientation.rs)保留正交轴、镜像和局部残角。[范围](../rust/formo_core/src/model/geometry/bounds.rs)直接投影不可变定义中的实际顶点，紧凑方盒才取八角。通用矩阵库无法替代 FM 版本、尺寸引用、原型共享和逐层舍入的验证。这部分继续由 formo_core 承接，无新依赖。

[工作平面矩形](formo-api.md#在任意工作平面画矩形)沿用下述 Sculta 的 `ortho_ref_dir` 投影参考轴、原有矩形原型和刚性摆放。上游在几乎平行时会自行改选方向。为保护用户键入尺寸的朝向，显式退化参考轴先在 [Orientation](../rust/formo_core/src/model/geometry/orientation.rs) 拒绝。默认投影 X，长度小于 0.1 时按工作台原有规则选 Y。两个分支用同一法向和双精度阈值做预览、约束和提交。没有新增几何依赖。

[任意方向旋转](formo-api.md#绕任意方向旋转)复用 sculta-core 的 [ortho_ref_dir](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/analytic.rs#L99) 和内核的稳健方向归一化。meshbrep 自身接收三轴角度，先把旋转轴变到局部 Z，组合三个三阶矩阵即可继续使用同一角度路径。没有变换或拷贝整份网格。[对照](../rust/formo_core/tests/rotation/direction.rs)覆盖方向正负、极端倍率、主轴精确性和保存重开。

[显式网格](../rust/formo_core/src/model/explicit.rs)复用现有线框的顶点首次出现顺序、焊接校验、轮廓自交和孔洞检查、Earcut、FM 端点与工作台延迟计划。任意平面只在校验和带孔面分析时投影。未采用闭合实体转换来构建编辑网格，该转换无法保证孤边、非流形邻接和分割边的语义。见[构建契约](formo-api.md#显式批量构建)。

[边面属性](formo-api.md#原始边和面属性)沿用 `formo_core` 的显式图、历史和按几何身份复用的投影索引。属性行、句柄与履历按版本独立更新，几何未变化时复用点、边、环和分析结果。真实拓扑变化仍重建和验证。见[连续编辑、拾取和进程内存](../benchmarks/results/reuse/sdk-attribute-edits-2/README.md)。

## 共同的验收边界

- 自由几何允许孤边、开口、非流形及用户分割线。封闭实体另查方向、孔洞、体积、薄体、大坐标和共面。BIM 构件另查宿主、楼层、分类和交付数据。
- 记录精度、单位、稳定引用、面来源、材质、图层、父子实例、文件往返、失败整批回滚和单次撤销重做。语义改变或有损降级不能计成加速。
- 相同构建、工作量、条件和次数取最快有效整次样本。分别测核心、装配、命令和端到端。各阶段最低值不可相加。新增能力报绝对成本。依照 [AGENTS.md](../AGENTS.md#performance-optimization)，同一功能末次有效优化节省低于 15% 即换项。正确性修复与验证独立完成。

## 按需复核的候选

下列为选型线索，尚未按优先组标准验收。引入前需补全提交、许可、依赖、实际调用和成本。

| 功能 | 上游 | 需要验证的差距 |
|---|---|---|
| 几何一致性 | [springcraft-ai/brep-conformance](https://github.com/springcraft-ai/brep-conformance) | 复用几何测试契约与适配器，按自由几何、实体、构件分别验收 |
| 布尔与基准 | [komietty/boolmesh](https://github.com/komietty/boolmesh)、[zmerlynn/manifold-csg](https://github.com/zmerlynn/manifold-csg) | 后者为 C++ Manifold 绑定，单列编译与跨语言成本 |
| SKP 交叉核验 | [hew3d/skpwright](https://github.com/hew3d/skpwright)、[dutchman-cad/skp](https://github.com/dutchman-cad/skp) | 区分经典、VFF、材质、场景、标注和写入能力 |
| DXF | [ixmilia/dxf-rs](https://github.com/ixmilia/dxf-rs) | 复核单位、布局、文字及未知记录的保留 |
| IFC 和工程量 | [LTplus-AG/ifc-lite](https://github.com/LTplus-AG/ifc-lite)、[ml-rust/ifcr](https://github.com/ml-rust/ifcr)、[ml-rust/aecr](https://github.com/ml-rust/aecr) | 分别核对 FORMO 自有 IFC 导出、工程量与 IfcOpenShell 的 EXPRESS 交付校验 |
| 草图与约束 | [neoscad/sketch-solver](https://github.com/neoscad/sketch-solver)、[akiselev/solverang](https://github.com/akiselev/solverang)、[muni-works/vcad](https://github.com/muni-works/vcad) | 欠约束与冲突诊断、增量求解、重放一致性 |
| 制图与 PDF | [draconitic-labs/gnomon](https://github.com/draconitic-labs/gnomon)、[LaurenzV/krilla](https://github.com/LaurenzV/krilla)、[J-F-Liu/lopdf](https://github.com/J-F-Liu/lopdf) | 比例、字体、矢量图纸、中文文字与图层 |
| 空间查询和稳健谓词 | [dimforge/parry](https://github.com/dimforge/parry)、[georust/rstar](https://github.com/georust/rstar) | 实际索引维护成本、距离、近退化结果 |
| 轮廓、曲线和三角网 | [jbuckmccready/cavalier_contours](https://github.com/jbuckmccready/cavalier_contours)、[Stoeoef/spade](https://github.com/Stoeoef/spade)、[mattatz/curvo](https://github.com/mattatz/curvo)、[Arinko-inc/geo-straight-skeleton](https://github.com/Arinko-inc/geo-straight-skeleton) | 圆弧、孔洞、偏移、曲面和屋面 |
| 隐式与地理坐标 | [mkeeter/fidget](https://github.com/mkeeter/fidget)、[3liz/proj4rs](https://github.com/3liz/proj4rs) | 单位与大坐标，避免以网格误差代替解析误差 |
| 建模内核参考 | [ricosjp/truck](https://github.com/ricosjp/truck)、[virtualritz/monstertruck](https://github.com/virtualritz/monstertruck)、[tangency-labs/solidcore](https://github.com/tangency-labs/solidcore)、[OpenGeometry-io/OpenGeometry](https://github.com/OpenGeometry-io/OpenGeometry)、[springcraft-ai/springrep](https://github.com/springcraft-ai/springrep)、[timschmidt/csgrs](https://github.com/timschmidt/csgrs)、[Open-Physical-Systems/Chamfera](https://github.com/Open-Physical-Systems/Chamfera)、[netrondev/cadrs](https://github.com/netrondev/cadrs) | 核对拓扑、容差、来源与编辑生命周期，避免第二套场景 |
| 应用与原生绑定 | [KittyCAD/modeling-app](https://github.com/KittyCAD/modeling-app)、[bschwind/opencascade-rs](https://github.com/bschwind/opencascade-rs) | 应用交互分工，后者为 C++ 绑定 |
| 历史参考 | [hannobraun/fornjot](https://github.com/hannobraun/fornjot)、[CADmium-Co/CADmium](https://github.com/CADmium-Co/CADmium) | 归档项目只用于设计追溯 |

### 共面分割后的局部推拉

[九格斜板](../examples/model/inclined-grid.json)中心的四条边分属不同相邻面。旧的完整孔环配对无法表达这种连接。新增的[分区检查](../rust/formo_core/src/model/topology/pull/partition.rs)沿用原始 `SurfaceGraph` 和 `EdgeUse`，按共边追踪交点。共边以外的部分复用 `Projection::off2`、`planar::segments_meet` 与 `volume::contains` 判相交、距离和包含。重开时复用[沿侧壁找到原边](../rust/formo_core/src/model/topology/connectivity/strip.rs)与平移检查，生成顶面、侧壁和颜色共用[原推拉](../rust/formo_core/src/model/topology/pull.rs)。无需转封闭实体或新增依赖。保留合法三面共边，重叠支承、孤立共点仍拒绝，后续[共墙验收](rust-stage-review.md#相邻高低分区)增加相邻推拉。[阶段检查](rust-stage-review.md#分割后局部推拉)分别记录内核、实际入口和发行结果。

[分界平移](../rust/formo_core/src/model/topology/seam.rs)继续用有向边邻接、洞边的支承线位移、平面投影、环自交、`formo_core` 的有限线段和存储精度校验。原来只配对贯通孔两侧的边，无法表达同一平面上的普通交点。增加的部分是沿直分界找唯一延续，并验证每条被牵动的支承段。[扫掠](../rust/formo_core/src/model/topology/seam/sweep.rs)仅在支承有偏转时使用现有 Sculta `Bvh4` 索引移动区域，不建立第二份全模。单个投影或包围盒不能确认实际接触。未新增依赖。见[反例和跨入口检查](rust-stage-review.md#连续分界移边)。

[相邻推拉](../rust/formo_core/src/model/topology/pull/terrace.rs)复用 `SurfaceGraph` 的有向环、`translation`、共面扇区、分区支承、`Splits` 和 `divide`。既有四边墙遍历不能直接通过低台阶带来的第五个点。仅从已证明的共棱位置补充[侧壁遍历](../rust/formo_core/src/model/topology/pull/terrace/restore.rs)，用同一精度规则核对产生和重开的顶点。推拉与移边共用有限段高度裁剪，继续用 Sculta 的向量和包围盒。保留开放底面、合法三面接缝和拆分来源。整模布尔需要先补成封闭体，无法直接表达这些输入。未引入新依赖。

[等高接合](rust-stage-review.md#相邻分区等高连接)仍走同一分区推拉。复用已有顶边、端点、有限扫掠和落盘校验。[从等高分开](../rust/formo_core/src/model/topology/pull/terrace/level.rs)只更新所选顶面和相邻侧壁，继续用原拆墙方法和正反面涂装规则。没有单独焊接全网格或引入新依赖。

[多条独立接缝](rust-stage-review.md#多条独立接缝)沿用接平、分段、侧壁重接和有限扫掠。原两格遍历无法判断同一侧壁两端各有一个中间点的情形。改为从[每条有向共边](../rust/formo_core/src/model/topology/pull/terrace/ridge.rs)沿顶环和支承环分别核对两端，在一次事务内接合。只恢复本次相邻的分区和确需验证的远端接缝。没有按格数分派或引入其他内核。

[多面共角](rust-stage-review.md#多条接缝共用角点)继续使用 `SurfaceGraph`、`Projection`、有向环遍历、`split_at`、`divide`、侧壁和来源映射。只有两端的度数无法辨认多面共边，也无法保护静止顶点，故补[完整入射核对](../rust/formo_core/src/model/topology/pull/terrace/fan.rs)及[分段重接](../rust/formo_core/src/model/topology/pull/terrace/level.rs)。局部邻接证明只在同一张只读网格和原支承平面复用。没有新增依赖，保留原始开放面、非流形接触和人工分割。[实测记录](../benchmarks/results/formo-core-snapshots/shared-corner.tsv)含 64、128、256 个扇区。

### 从原有交点继续分割

[跨交点检查](../rust/formo_core/src/model/topology/edit/span/junction.rs)沿用 [SurfaceGraph](../rust/formo_core/src/model/topology/connectivity.rs) 中的有向边、每点度数和反向相邻面。分区推拉和画线共用外环转角。向量侧别调用[原投影方向判定](../rust/formo_core/src/model/topology/intersections/linear.rs)中的 `robust::orient2d`。不重建平面边图，不按显示网格猜测邻接。单有点坐标无法判定缝隙和重复覆盖，因此按实际绕行及直线两侧验证连续性。精度前后的交接、孔、孤边和引用仍走原来的画线流程。暂不穿过折角、反角扇区或同点的其他线网。

### 多分区连续推拉的复用取舍

早期 `pull::partition` 将整网格限定为两个面，新增第二个内轮廓会使两块面一起失去推拉。采用 [原始有向邻接](../rust/formo_core/src/model/topology/connectivity.rs) 与完整反向共环识别当前面的每个邻居，沿用显式面环、原坐标、[局部推拉](../rust/formo_core/src/model/topology/pull.rs)、共边墙带、正反面属性和既有来源映射。视口读取同一资格判断，提交时再按距离核实扫过区域。检查复用 [面与包围盒](../rust/formo_core/src/model/topology/volume.rs)、Sculta 的 `Aabb`、`Vec3` 和现有平面包含、有限线段距离。保留孔洞和凹口的净空。对方向、未接合交线或近距离关系无法证明安全的编辑先拒绝。整模布尔不能保持局部稳定引用，三角形外壳也不能替代合法孤边和三面共边。本项无需新增依赖。

### 轮廓推到相对平面

[原有窗口](../rust/formo_core/src/model/topology/opening.rs)可处理正交矩形、贴边贯通和深度调整。独立轮廓能直接在斜面上拉起或下压，但任意内环遇到对面会作为障碍拒绝。继续用同一 `pull_face` 判断目标，沿用原面环和拓扑连通分量、局部精度与净空检查、[平面包含](../rust/formo_core/src/model/profile.rs)、[侧壁生成](../rust/formo_core/src/model/geometry.rs)以及原有移除内面、属性继承和来源记录。需要证明目标面反向平行、距离吻合、开口完全在其有效区域内。按原始拓扑核验可保留孔环和已有面内分割。整体布尔和重新拟合三角汤会丢失编辑边、颜色与原始引用，故不引入第二套几何。

贯通提示也在同一内核按当前面查询。沿用 `read_leaf` 的局部图、网格句柄、图层检查与预算。矩形和贴边情况复用已有控件，其他内环复用接触检查和方向判据。只在首击查询，传递目标面和深度。视口不重建对面拓扑，插件不必下载整份网格。

### 联动移动和原线框成面

[移动已有点、边、面](../rust/formo_core/src/model/topology/linked.rs)直接按 `SurfaceGraph` 与 `move_vertices` 的有序顶点更新。复用 [Sculta BVH4](../rust/formo_core/src/model/topology/linked/sweep.rs)查找可能进入扫掠范围的原面与孤边，并沿用 [Earcut 和边界核对](../rust/formo_core/src/model/profile.rs)。通用静态相交查询无法区分允许的共点、共边和编辑过程临时翻折。只对可能接触的组合做有界的连续分离检查，三角片仅供验证，不写回图。共用[朝向、闭壳及操作控件验证](../rust/formo_core/src/model/topology/scaling.rs)。

[闭合边线](formo-api.md#闭合边线成面)复用 [`trace_plan`](../rust/formo_core/src/contours.rs)、已有局部投影、方向规则和[显式面校验](../rust/formo_core/src/model/explicit.rs)。保持点边身份，省去用外部实体布尔重建临时壳体的转换。未引入新依赖。

### 沿现有侧壁继续推拉

上一次位移在当前网格中已有对应点和侧壁。[正交洞口](../rust/formo_core/src/model/topology/opening.rs)会沿四边形找到对边，既有检查还要求轴向矩形和特定的背面。[局部推拉](../rust/formo_core/src/model/topology/pull.rs)只识别自由环或共面接缝，无法继续编辑一般顶面。将有向四边形的对边遍历放回 [SurfaceGraph](../rust/formo_core/src/model/topology/connectivity.rs)，以同一支承孔环、现有侧壁、`MeshTopology::visit_edges` 已统计的动点边数与存储精度识别可续推表面。复用 `pull_face` 与 `pull_target`。在支承环上检查总扫掠量，另校验从当前坐标开始的本次位移。保留动点、侧壁、属性与来源，无需维护上一步的工具状态或生成重叠棱柱。

### 同时移动两侧的轮廓边

[偏移](../rust/formo_core/src/model/topology/offset.rs)借助 iOverlay 计算一整个环的等距线，并校验分点与原始边序。本次只移动选中的一段，要求每一个端点沿自己的原邻边移动、两侧共用同一组原始侧壁并保留引用。完整孔环复用侧壁遍历、支承面法向、逐轴位移校验及扫掠接触判据，正交与斜面共用算法。贴到墙脚的开放边界继续校验原始支承条带和地面分点。工作台从内核获得每个端点的预览方向。正式变更复用 `move_opening_edge`、`move_vertices`、精度检查与拓扑历史。
