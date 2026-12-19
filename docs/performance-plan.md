# Performance plan — native-modeller fluidity

*Written 2026-08-25, after the piscina.igz marathon. Owner benchmark
(Marco): "the reference native modeller feels ~2× smoother overall" on the same laptop
(Radeon 780M, Wayland). Goal: close that gap on real project scenes
(200–400k faces) — not on synthetic million-face torture tests.*

## The scoreboard (baseline, measured 2026-08-25)

| Metric | Today | Target |
|---|---|---|
| Paint, clean piscina (283k faces) | 4–22 ms | ≤ 16 ms sustained (60 fps) |
| Paint, 5 hedges (1.2M faces) | 37–40 ms | ≤ 20 ms (instancing + culling) |
| Hover latency (pick+snap, big model) | 25–40 ms | ≤ 10 ms |
| Wheel-zoom gesture start (re-pick) | 25 ms | ≤ 5 ms |
| Cold start to first full paint | ~11 s | ≤ 2 s perceived (progressive) |
| Tile upload hitch during zoom | ~100 ms | none ≥ 33 ms |
| Idle CPU | 0 % ✓ | 0 % (keep watching the 149 % ghost) |

`INGETRAZO_PERF=1` is the measuring stick; every phase lands with its
numbers in the commit message, like the marathon did.

## Why the native modeller feels 2× (honest diagnosis)

1. **Input→photon latency, not raw fps.** Our paints already hit 60 fps
   on clean scenes. What a native modeller does better is the path from gesture
   to frame: their event handling, picking and snapping are native; ours
   cross Python on every mouse move (25–40 ms of hover work before the
   paint even starts). Latency, not throughput, is most of the "2×".
2. **They draw less.** No frustum culling here yet: every chunk is
   submitted every frame even when the camera is inside the house.
3. **Fixed per-frame overhead**: the FBO+blit (forced by the Wayland
   depth bug) plus the QPainter overlay pass cost a few ms that native
   apps don't pay.
4. **Instance geometry is world-baked**: 5 instances of a 230k-face
   hedge = 5× vertex data uploaded and drawn. A native modeller draws one
   definition N times.

## Principles

- **Measure first.** No optimization lands without a before/after from
  the perf log. Phase 0 exists so we stop guessing.
- **Draw less before drawing faster.** Culling and instancing beat any
  library swap.
- **The engine moves to Rust, piece by piece** (decided 2026-11-11, after
  the SVG export of a villa took 13 minutes in Python + NumPy). Each piece
  is a kernel in `rust/formo_core` behind the same Python interface,
  checked against reference geometry and undo/redo behavior. The verified
  implementation replaces the old one, and FORMO requires the Rust engine.
  By 0.6.5 no code
  of our own depends on NumPy; ezdxf and openskp keep it for now.
- **The Python app stays Python.** Windows, dialogs, tools and the
  document model are where the velocity (solo dev + AI pair) comes from;
  what moves is the geometry that takes seconds, measured first.

## Phases

### P0 — Frame telemetry (the microscope) — DONE 2026-08-25 (`4a9de47`)
GL timer queries + per-pass timings (faces / edges / silhouettes /
overlay / blit) and an input-to-paint latency stamp, behind a perf HUD
toggle. The perf log gains `frame gl=..ms ovl=..ms py=..ms lat=..ms`.
*Gate: we can name the top 3 costs of any janky frame in one look.*

### P1 — Frustum culling per chunk (draw less) — DONE 2026-08-25 (`4a9de47`)
Every chunk/instance already has (or can cheaply cache) a bbox; cull
against the view frustum before submitting, vectorized over all bboxes
at once (one NumPy pass, ~µs for hundreds of chunks). Also cull the
pick index the same way for hover rays.
*Gate: camera inside the casita → paint cost drops to the visible
subset; orbiting a corner of a big scene never submits the far side.*

### P2 — GPU instancing for components (the hedge killer) — slice 1 LANDED 2026-08-25 (instanced draw all modes + sections; validated live with 5 copies. Remaining: drop baked per-instance pick arrays via ray transform)
Replace world-baked instance chunks with ONE proto VBO + per-instance
matrices via `glDrawArraysInstanced` + `glVertexAttribDivisor`
(GL 3.3 core ✓). Wins: N hedges cost 1× vertex memory and 1 draw; the
instance chunk build (7.3 s cold for 230k) happens once per PROTO;
Move/Rotate of instances updates a 64-byte matrix, not arrays.
*Gate: 5 hedges paint ≈ 1 hedge + ε; cold start no longer rebuilds
per-instance.*

### P3 — Input latency (the feel) — core LANDED 2026-08-25 (ray-pick chunk prefilter: model 41→1.8 ms, sky 34→0.03 ms; budgeted-hover gate shrinks with it. Deferred: FBO depth-readback for the wheel (superseded — pick is ≤2 ms now), overlay dirty-flag)
- Budgeted hover: hard 10 ms budget — pick against the P1-culled index,
  defer the expensive snap refinements to the trailing-edge timer.
- Wheel focus: depth-readback under the cursor (1 px from the existing
  FBO) instead of the 25 ms CPU ray-pick on gesture start.
- Overlay pass on a dirty flag (skip QPainter entirely on pure camera
  frames with no labels in view).
*Gate: hover ≤ 10 ms on piscina; zoom gesture start indistinguishable
from mid-burst.*

### P4 — Async the stalls — LANDED 2026-08-25 (disk chunk cache: hedge 8.5→0.47 s, scene chunks ~7-8→~1.5 s warm; tile uploads paced 6→2/frame. Remaining: the .igz parse itself (~8 s) is now the cold-open floor)
- Tile/texture uploads staged through PBOs or split across frames
  (≤ 2 ms of upload per frame) — kills the 100 ms zoom hitch.
- Progressive cold start: paint what is chunked, build remaining group
  chunks in a background pass between frames (NumPy releases the GIL
  for the heavy slices) — the app is interactive in ~2 s, the hedge
  pops in when ready.
*Gate: no frame ≥ 33 ms during tile churn; time-to-interactive ≤ 2 s.*

### P5 — Native leaf kernels (only where P0 still complains)
Ranked candidates, each a drop-in behind an existing function:
1. **Triangulation**: swap `core/triangulate.py`'s Python earcut port
   for the official C++ `mapbox_earcut` wheel (pip, all platforms, no
   toolchain) — keep ours as fallback and for the hole-splitting
   preprocessing. Cheapest native win available.
2. **Ray/pick BVH**: a small Rust (PyO3/maturin) or pybind11 module for
   triangle BVH build + query. Only if P1+P3 leave picking on top.
3. **Weld/topology bulk ops**: same criterion.
Watch-list, not plan: free-threaded Python 3.14 (chunk builds across
cores once PySide6 supports it cleanly), Qt RHI.

## What we deliberately do NOT do

- **No big-bang rewrite.** The engine goes to Rust one measured kernel at
  a time, each one landing on its own with its parity test — never a
  branch that rewrites everything and lands months later.
- **No renderer/library swap** (VTK, Qt Quick 3D, ModernGL, wgpu,
  game engines): our draw-call count is already low — the overhead they
  would remove is not where the time goes, and each drags its own
  interaction model that fights the push/pull feel.
- **No LOD/impostor system yet**: culling + instancing must land first;
  billboard impostors for distant vegetation are a later, separate
  conversation (the usual push/pull modellers don't have them either — it
  would be a leapfrog, not parity).

## First P0 findings (2026-08-25, live piscina session)

Slow frames (25–29 ms) are dominated by the **edges pass** (19–22 ms:
271k-face wireframe lines + silhouettes) — a P3-adjacent target.
Gesture latency measured at 30–70 ms. Culling live: 12–25k tris
dropped while orbiting; paints 5–12 ms.

## Order and sizing

P0 is half a session. P1 and P3 are a session each and pay the most
"feel" per line. P2 is the big one (touches chunks, picks, move/rotate
paths) — a full session with the regression suite as the net. P4 rides
wherever the telemetry points. P5 only on evidence.

## 方墨全产品优化基线

按[现行规则](../AGENTS.md#performance-optimization)，每个功能只看最近一次有效优化。固定输入、环境和重复次数，用各组最快有效整次耗时计算 `100 × (上一验收版耗时 − 本轮验收版耗时) / 上一验收版耗时`。基线必须为正。行为一致且不慢的版本予以保留，候选被拒绝记零，无效计时重测。节省低于 15% 立即转下一项。例如 100 ms 降至 85 ms 为 15%，可以继续。再降至 75 ms 为 11.76%，保留 75 ms 版本并换项。正确性修复及迁移验收独立完成。

### 历史记录

下文保留各次实验当时使用的统计量、停止条件和决策，后续不沿用旧规则。

以 `bd18a346` 为起点，在 Windows 上用 fast-anything 0.9.0 跑实际模型。Arco Yanque 的 CPU 负载涵盖 IGZ 打开与保存、OBJ/STL 导出、俯视与轴测出图、三角化、朝向和面求交。Courtyard Pavilion 加测了 12 次推拉和 15 条交线的提交。文件读写和视口绘制分别计时。

Arco 的完整面求交、OBJ 导出和隐藏线出图是当前代表模型上的主要 CPU 开销。组件世界网格在多个流程中出现。两个原型分别减少 Qt 坐标访问、复用 Rust 的空网格焊接，Arco 的 STL 和 OBJ 改善约 1–5%，隐藏线收益低于 1%，小模型结果有波动。生产路径保留原实现。

### STL 批量写入

逐三角形的二进制记录改由 Rust 成批生成。保留三角形次序、Qt 法向计算、选定单位、浮点范围检查和 STL 记录布局。对于向量算术配置未经识别的 Qt 构建，由 Qt 提供法向量，Rust 写入相同的记录格式。

同一场景中三种实现交替采样 19 轮。计时从 STL 导出入口开始，到文件写入结束。五种单位的输出在每个模型上与起点逐字节一致。

| 模型 | 三角面 | 原版中位数 | Rust 中位数 | 耗时下降 | P95 |
|---|---:|---:|---:|---:|---:|
| Arco Yanque | 26,876 | 439.64 ms | 329.20 ms | 25.1% | 519.75 → 404.02 ms |
| Pileta Fuente Yanque | 77,080 | 1,112.69 ms | 835.82 ms | 24.9% | 1,181.13 → 891.64 ms |
| Courtyard Pavilion | 420 | 5.19 ms | 3.86 ms | 25.7% | 6.95 → 5.09 ms |

同一 Rust 写入器使用 Qt 提供的法向量时，三个模型的中位数分别为 363.93、974.49 和 4.29 ms。

### Windows 硬件视口基线

上下文回报 `NVIDIA RTX PRO 6000 Blackwell Workstation Edition` 与 `OpenGL 3.3.0 NVIDIA 591.86`。模型打开后的实际视口为 841 × 594。用真实 Qt 事件覆盖旋转、平移、滚轮、悬停和点击，并用移动命令与撤销核对编辑入口。旋转绘制采样 60 次，计时包括 GL 提交和 `glFinish`。悬停表列只计算拾取与吸附处理时间。

| 模型 | 旋转绘制中位数 | 选择悬停中位数 | 画线悬停中位数 | 画线悬停 P95 |
|---|---:|---:|---:|---:|
| Arco Yanque | 1.31 ms | 1.32 ms | 7.81 ms | 15.16 ms |
| Courtyard Pavilion | 0.75 ms | 0.72 ms | 1.99 ms | 4.38 ms |

后续优先复测画线吸附及求交。前者在视口剖析中进入 `InferenceEngine.snap` 与 `compute_snap`；后者在 CPU 剖析中累计 73,794 次面配对测试。求交基线在不同进程中出现了 22,720 与 22,725 条结果，后续 A/B 需在同一个场景实例上固定选择及输入顺序，并比较线段和提交后的拓扑。

### 面求交成批裁剪

以 `5cb14534` 为起点。包围盒索引的候选对按原行序交给 Rust，在同一批中计算两平面的交线，裁剪外环和孔洞并返回线段。每条线段沿用原来的相切与最短长度阈值。向量算术未经识别的 Qt 构建，由 Qt 提供交线的世界坐标和投影，同样由 Rust 裁剪。fast-anything 复剖析 4 次 Arco 求交，世界空间多边形准备累计 1.71 s，求交计算与去重阶段累计 0.79 s。

三个模型各交替测 17 轮。计时覆盖「与选择项求交」的几何计算和去重。每个模型的旧版、Rust 版和 Qt 供数路径逐字节比对，线段和端点顺序一致。

| 模型 | 比对的线段数 | 原版中位数 | Rust 中位数 | 耗时下降 | P95 |
|---|---:|---:|---:|---:|---:|
| Arco Yanque | 22,717 | 743.69 ms | 316.98 ms | 57.4% | 813.92 → 387.54 ms |
| Pileta Fuente Yanque | 11,613 | 1,992.48 ms | 773.05 ms | 61.2% | 2,075.27 → 799.20 ms |
| Courtyard Pavilion | 482 | 14.64 ms | 7.89 ms | 46.1% | 15.15 → 9.24 ms |

另用模型行序固定选择顺序，在新进程中交替复测 13 轮。Arco 从 751.99 降到 273.18 ms，Pileta 从 2,082.40 降到 712.20 ms，Courtyard 从 15.12 降到 7.92 ms。每组原版和新版的线段字节一致。

另核对 Courtyard 的「与模型求交」、随机倾斜板与孔洞、接近平行的面，以及跨组的 32 条交线实际提交。最后一组的线段、提交后的边顺序、拓扑与属性一致，撤销恢复原有对象，重做复现同一结果。包含边提交的中位数约 20 ms，主要耗时仍在拓扑更新。

### 画线吸附复用固定网格的 Rust 遮挡索引

Arco 的 fast-anything 剖析中，480 次画线悬停发出了 3,448 次射线命中查询。当前 Windows 构建未能为 NumPy 的矩阵乘法找到覆盖全部样本的逐位模式，拾取射线仍走原路径。试验在一次吸附内缓存查面与遮挡请求，Arco 的完整悬停计算仅改善 2.7%，小模型波动，保留原先缓存策略。

扩大现有 Rust 遮挡索引的覆盖面。没有延迟加载实例的普通模型也可在批量遮挡时为固定网格建立索引，后续单射线可复用。判定临界时沿用原精度路径。采用同一 `RTX PRO 6000` 和同一视口轨迹，进入实际悬停处理函数，计时截止到函数返回。每条轨迹 80 个位置，首次和复测分别为 13 轮和 9 轮。吸附结果、提示、引导线与旧版一致。

| 模型与状态 | 首次中位数 | 复测中位数 |
|---|---:|---:|
| Arco，落下第一点前 | 7.64 → 6.34 ms（下降 16.9%） | 7.22 → 6.53 ms（下降 9.7%） |
| Arco，画线中 | 8.31 → 6.72 ms（下降 19.1%） | 10.86 → 9.18 ms（下降 15.5%） |
| Courtyard，落下第一点前 | 1.63 → 1.60 ms | 1.80 → 1.83 ms |
| Courtyard，画线中 | 2.08 → 1.93 ms | 2.36 → 2.25 ms |

Arco 首次构建额外花费 2.89–3.45 ms。331,124 面 City-L 的普通网格压力测试给出 736,672 条拾取三角形，在悬停线程中直接建索引需要 80.23 ms，因此为普通网格新增的同步建索引限制为最多 65,536 条拾取三角形，更大的索引可在已建好时复用。启用限制后，City-L 两个状态均核对吸附结果，悬停期间新建次数为零。落点前中位数从 7.24 ms 到 7.18 ms，画线中从 10.83 ms 到 10.96 ms。

### IGZ 保存的拓扑与孔洞筛选

以 `4bd6d1fc` 为起点。Rust 按原顺序建立延迟网格的边、环和边面关联，并按顶点首次出现顺序生成文件索引。焊接用单元块的占用掩码判定邻居，按原顺序重放相邻点。几何块组装和暂存合并了内存复制，JSON 继续沿用标准库的严格编码。

City-L 首次保存时有 5,068 个多孔面进入原来的筛选，孔洞计算本身累计约 65 ms，此外还要逐孔创建 Qt 向量。Rust 根据原有面积算法和轴对齐包围盒先排除确定无包含关系的面，保留倾斜、跨平面和可能嵌套的孔洞交给原精确判定。仅打开孔洞筛选这一项，City-L 的完整首次保存中位数从 292.03 ms 降到 130.32 ms。

各场景 A/B 交替 15 轮。计时从保存入口到文件写完。首次保存每轮重新打开模型，重复保存使用同一场景，Arco 实体化场景额外测试了对象网格的保存。

| 模型与状态 | 原版中位数 | 新版中位数 | 耗时下降 | P95 |
|---|---:|---:|---:|---:|
| City-L（331,124 面），首次保存 | 355.41 ms | 130.32 ms | 63.3% | 372.78 → 146.94 ms |
| City-L，重复保存 | 95.14 ms | 85.12 ms | 10.5% | 102.65 → 91.82 ms |
| Arco Yanque，首次保存 | 32.82 ms | 26.56 ms | 19.1% | 40.53 → 32.17 ms |
| Arco Yanque，实体化后保存 | 50.71 ms | 47.79 ms | 5.8% | 54.17 → 50.31 ms |
| Courtyard Pavilion，首次保存 | 3.76 ms | 3.36 ms | 10.6% | 4.08 → 3.79 ms |

City-L 的焊接从 26.19 ms 降到 12.62 ms，边界密集点和稀疏点测试分别从 28.41 降到 20.13 ms、24.98 降到 18.37 ms，顶点位置、映射和创建顺序逐项一致。A/B 覆盖三种模型、六个历史样例，所有对应的 IGZ 输出逐字节一致。六条历史指纹断言在原版也失败，当前提交保留原指纹。fast-anything 复剖析中，City-L 的打开约 314 ms，保存约 232 ms，打开是这两步中耗时更长的一步。

### IGZ 打开与旧格式 JSON 解析

以 `a3c3e96e` 为起点。fast-anything 和分段复测定位到压缩成员读取、群组恢复和旧文档的 JSON 网格解析。仅用文件前缀识别 ZIP。小几何块按归档顺序读取，有单块达 512 KiB 的多块归档继续并行解压。City-L 的 257 块单独解包从 31.8 ms 降到 17.5 ms，City-XL 的 785 块从 75.5 ms 降到 48.9 ms。含 16 个 6 MiB 成员的归档中，原并行解压为 49.5 ms，顺序解压为 158.1 ms。

旧格式 JSON 从 2 MiB 起使用现有 Rust 网格解析器，ZIP 成员的预分配解压缓冲仍从 32 MiB 起用。Format 3 的网格元数据从文档树转交给网格，避免深复制，同时支持进度回调分批释放文档树。群组直接使用存档标识，复用矩阵转换，沿用旧文档的确定性标识和编号。

17 轮交替 A/B 使用窗口打开时的进度回调，计时从进入 `load_into` 到场景载入完成。下表为进程预热后的中位数。首次进入读取路径的 9 轮独立进程对照中，City-L 从 182.4 ms 降到 153.2 ms，Arco 从 249.1 ms 降到 165.4 ms。

| 模型 | 原版中位数 | 新版中位数 | 耗时变化 |
|---|---:|---:|---:|
| City-L（331,124 面） | 63.18 ms | 35.72 ms | 下降 43.5% |
| City-XL（1,075,020 面） | 175.00 ms | 105.30 ms | 下降 39.8% |
| Arco Yanque | 131.11 ms | 26.81 ms | 下降 79.6% |
| Luminaria Solar Yanque | 34.05 ms | 8.78 ms | 下降 74.2% |
| Pileta Fuente Yanque | 78.54 ms | 75.05 ms | 下降 4.4% |
| Courtyard Pavilion | 2.65 ms | 2.73 ms | 增加 0.08 ms |

两款城市模型、六个历史样例和 Courtyard 打开后重新保存的文件逐字节一致。每个模型首次删面前后、撤销和重做的顶点与边面顺序、环和孔洞及属性一致。大块和小块归档的 CRC 错误均按成员请求顺序报告。

### 大模型打开后的首次绘制

以 `54512db2` 为起点。fast-anything 在 City-XL 的硬件窗口打开中，将准备绘制数据的 1,113 ms 中约 753 ms 定位到 `_bake_arrays`。City-L 单独测到 284 ms 的绘制准备，首帧的 VBO 分配和写入调用约 6.5 ms。

Rust 计算逐面明暗，并在一次遍历中组装拾取三角形、默认背面、硬边和局部包围盒。拾取保持双精度差向量和原索引顺序。无纹理或显式背面涂装时跳过相应的三角形流，着色与边图层处理减少临时数组。仅计网格绘制数组组装，City-L 从 214.24 ms 降到 101.96 ms，City-XL 从 658.92 ms 降到 300.02 ms。

在 NVIDIA RTX PRO 6000、OpenGL 3.3.0 NVIDIA 591.86 上使用 841 × 622 视口，从真实窗口的打开命令计到第一次绘制的 `glFinish` 完成。城市模型各交替 7 轮，另两款各交替 5 轮，取中位数。Windows 有若干次在窗口创建期间发生访问冲突，在开始模型计时前重试。

| 模型 | 绘制准备 | 打开到首帧 | 首帧总耗时下降 |
|---|---:|---:|---:|
| City-L（331,124 面） | 291.8 → 190.9 ms | 665.2 → 551.5 ms | 17.1% |
| City-XL（1,075,020 面） | 949.8 → 546.0 ms | 1,624.8 → 1,195.3 ms | 26.4% |
| Arco Yanque | 60.3 → 51.3 ms | 362.6 → 346.3 ms | 4.5% |
| Courtyard Pavilion | 12.5 → 12.1 ms | 234.4 → 230.7 ms | 1.6% |

四个窗口场景的帧缓冲和每个场景 32 个位置的面拾取完全一致。逐网格比对另含 Pileta Fuente Yanque，核对几何字节、拾取向量、边图层、包围盒、纹理和透明面渲染分组。fast-anything 复剖析中，City-XL 的 `_bake_arrays` 累计耗时从 753 ms 降到 377 ms，实例绘制和边缓冲同步分别累计约 207 ms 和 186 ms。

### 首帧的实例池和大缓冲上传

以 `ce15f0c1` 为起点。City-XL 的分段剖析中，实例池逐个计算 4,000 个包围盒累计约 107 ms，首次上传 VBO 累计约 70 ms。实例池批量复用已有 Rust 世界包围盒内核。能确定零符号的贴地变换交给内核，其他矩阵仍由 Qt 计算。完整静态绘制分类的实例列表在同一场景和同一批放置对象上供实例池复用。

大缓冲在至少 8 MiB、每块平均至少 16 KiB 时直接按原偏移上传已有块，减少首次上传的全量中间复制。City-XL 的分项对照中，批量包围盒加逐块上传后的实例池是 22.7 ms，复用静态分类后是 13.7 ms。将上传拆成 2 MiB 的拼接批次测得约 71–73 ms，整块拼接约 67–68 ms，直接写各块约 46–49 ms。

NVIDIA RTX PRO 6000、OpenGL 3.3.0 NVIDIA 591.86，841 × 622 视口。同一模型交替 7 轮，完整首帧计到 `glFinish` 完成。表中均为中位数，首帧绘制阶段另在 `paintGL` 内计时。

| 模型 | 实例池 | VBO 上传路径 | 首帧绘制阶段 | 完整打开到首帧 |
|---|---:|---:|---:|---:|
| City-XL | 69.24 → 13.23 ms | 68.46 → 41.14 ms | 237.17 → 104.28 ms | 1,157.31 → 1,037.42 ms |
| City-L | 21.56 → 4.19 ms | 21.91 → 18.08 ms | 81.42 → 49.58 ms | 580.08 → 514.48 ms |

City-XL 和 City-L 的全部 4,000 和 1,200 个实例落入 Rust 批量计算，完整池的包围盒、矩阵、分组顺序和逆矩阵均与原版一致。Arco Yanque 对照 9 轮，实例池 0.63 → 0.56 ms，完整打开到首帧 352.19 → 365.21 ms。三个模型的帧缓冲逐字节一致，每个模型同时核对了 32 个固定位置的拾取。Windows 偶发建窗访问冲突的样本在计时前重试。拖动顶点的测试在原版和新版的 Qt 离屏环境中均未启动预览，用 Windows 桌面 OpenGL 后通过。

fast-anything 复剖析中，City-XL 的结构面板刷新累计约 510 ms，其中重建约 405 ms。

### 结构面板组树重建

以 `1b7430d3` 为起点，A/B 两边使用同一套主题代码。City-XL 的 4,784 个组和组件在原版每次重建时各计算两次行状态。新版在挂入 Qt 树之前批量组装层级，复用本次刷新的图标。重建完成后直接同步选择和筛选，已有树的刷新复用行类型和数量计算。

同一进程内交替 11 轮，下表为中位数。行状态刷新保留现有的 Qt 树，图标刷新覆盖主题切换使用的重绘入口。

| 模型 | 行数 | 重建树 | 行状态刷新 | 图标刷新 |
|---|---:|---:|---:|---:|
| City-XL | 4,784 | 308.11 → 124.51 ms | 28.82 → 10.77 ms | 173.60 → 106.00 ms |
| City-L | 1,456 | 89.50 → 44.16 ms | 9.08 → 3.85 ms | 51.14 → 29.61 ms |
| Arco Yanque | 30 | 3.11 → 2.33 ms | 0.86 → 0.76 ms | 2.12 → 1.71 ms |

结构面板展开时，在 NVIDIA RTX PRO 6000、OpenGL 3.3.0 NVIDIA 591.86 和 841 × 622 视口下，每个城市模型交替 5 轮。计时从窗口的打开命令开始，视口首帧计到 `glFinish`，结构树填充时间包含原有的延迟刷新。

| 模型 | 打开到视口首帧 | 打开到结构树填充 | 面板刷新累计时间 |
|---|---:|---:|---:|
| City-XL | 1,013.91 → 1,019.94 ms | 1,584.08 → 1,468.83 ms | 231.88 → 109.50 ms |
| City-L | 401.37 → 409.55 ms | 810.33 → 773.44 ms | 68.94 → 34.38 ms |

面板默认折叠时，City-XL 首帧前的面板刷新约 1 ms，整窗首帧为 1,045.11 → 1,027.46 ms。三个模型的树层级、行顺序、图标像素、选中和展开状态一致。两个城市模型在面板展开时的帧缓冲和各 32 个位置的拾取一致。Windows 偶发建窗访问冲突的样本在计时前重试。fast-anything 复剖析中，City-XL 的面板刷新累计约 210 ms，绘制准备累计约 810 ms，窗口初始化累计约 1,030 ms。

### 启动时的停靠标签样式

以 `e71aaff5` 为起点，A/B 两边使用同一工作区主题。窗口启动时，Qt 连续发出子对象、可见性、位置和图标事件。每批事件只安排一次停靠标签样式刷新。刷新中产生的新布局请求继续安排到下一批，标签图标仍在布局后同步。

Windows 真实窗口，NVIDIA RTX PRO 6000、OpenGL 3.3.0 NVIDIA 591.86，窗口设为 1,280 × 800。11 轮交替 A/B，每次使用新进程和独立的应用设置。计时从构建主窗口开始，首帧以 `glFinish` 为准，启动事件处理测量 `show()` 返回后连续八次处理事件的总时间。

| 指标 | 原版中位数 | 新版中位数 |
|---|---:|---:|
| 停靠标签样式刷新次数 | 189 | 2 |
| 停靠标签样式刷新累计耗时 | 122.83 ms | 23.81 ms |
| 窗口显示后的启动事件处理 | 228.28 ms | 123.94 ms |
| 构建窗口到首帧 | 1,319.85 ms | 1,354.76 ms |
| 构建窗口到启动事件处理完毕 | 1,600.70 ms | 1,545.13 ms |

启动、把结构面板移动到左侧和切换到竖排标签三种状态的窗口布局、标题、图标像素和视口帧缓冲均一致。两组有少量 Windows 建窗访问冲突，重试后采样。fast-anything 复剖析中，工作区的工具图标请求累计约 190 ms，其中大部分时间花在生成首次用到的图标尺寸与状态。

只应用本提交的独立检出另测 7 轮。样式刷新 184 → 2 次、耗时 86.19 → 21.96 ms，窗口显示后的事件处理 168.43 → 99.72 ms，构建窗口到启动事件处理完毕 1,367.58 → 1,308.16 ms。首帧为 1,151.45 → 1,163.02 ms，三种窗口状态的快照一致。

### 启动图标解析与 Alt 事件监听

以 `f2d250bd` 为起点。工作区的图标库让图稿相同的尺寸共享 SVG 解析结果，保留 8 个字形独有的小尺寸图稿。构造位图时复用同一状态的颜色对象。Alt 吸管的应用事件监听直接复用 Qt 事件类型，应用仍接收菜单栏上的 Alt 按键、组合键和点击。

Windows、Qt 6.11.3、NVIDIA RTX PRO 6000 OpenGL 3.3，1,280 × 800 窗口。同一工作区主题下各交替运行 9 次，每轮使用新进程和独立设置。表中为中位数，图标生成计入所调用的解析时间。

| 指标 | 原版 | 新版 |
|---|---:|---:|
| SVG 解析次数 | 750 | 383 |
| 图标位图生成累计耗时 | 166.15 ms | 149.02 ms |
| 主窗口构建 | 883.42 ms | 837.90 ms |
| 构建开始到视口首帧 | 1,289.53 ms | 1,243.50 ms |
| 构建开始到启动事件处理完毕 | 1,464.78 ms | 1,423.82 ms |

新版有一个样本在窗口显示阶段耗时偏长，启动完成时间为 2,105.86 ms。三种窗口状态的布局、标签和视口帧缓冲一致，另有 32,770 组像素比对通过，覆盖全图标库的小尺寸、半透明墨色、各状态和多种缩放。按尺寸延迟生成的原型只构造了 119 张位图，复制后修改图标触发了 PySide 崩溃，工作区保留标准 Qt 图标。

独立检出中，通过 Qt 派发 30,000 个普通事件，交替 11 轮的中位数从 45.26 ms 降到 18.47 ms。fast-anything 在实际启动中采得约 30,000 次该监听调用。提交涵盖 Alt 监听和鼠标组合键测试，SVG 修改与工作区现有的图标库一起验证。

### 小面的三角化与不透明面颜色缓冲

以 `78ca9570` 为起点。Rust 用栈数组投影单环四边形，在相同的凸性判定通过后直接保存两个有序三角形。单环三角形沿用顶点顺序，并复用已算出的 Newell 向量长度。凹面和环孔继续走原有的 Earcut 判定。City-XL 的 387,192 个不同面中有 369,756 个是单环四边形。只计这 785 个网格的面几何，两个构建分别预热后各测 5 次，中位数为 99.39 → 84.04 ms。

延迟网格的不透明纯色正面与拾取、默认背面共用一次 Rust 三角形遍历，逐点写入同一个颜色缓冲。带纹理、透明或显式背面材质的面继续按原顺序分组，已实体化网格的圆滑角着色也沿用原逻辑。

NVIDIA RTX PRO 6000、OpenGL 3.3.0 NVIDIA 591.86。城市模型在 841 × 622 视口各交替 7 轮，Arco 在 841 × 594 视口交替 5 轮。计算从打开命令到首帧 `glFinish` 完成，表中为中位数。

| 模型 | 颜色与绘制数组组装累计 | 绘制准备 | 打开到首帧 |
|---|---:|---:|---:|
| City-XL | 303.82 → 247.23 ms | 521.96 → 448.16 ms | 1,005.30 → 944.99 ms |
| City-L | 124.17 → 106.21 ms | 188.01 → 170.88 ms | 553.64 → 523.07 ms |
| Arco Yanque | 55.95 → 55.28 ms | 47.91 → 48.55 ms | 339.09 → 326.74 ms |

City-XL 仅启用小面三角化时，绘制准备中位数为 529.34 ms、首帧为 1,005.34 ms。完整改动的主要收益来自减少颜色缓冲的单独组装。fast-anything 的两份实窗剖析分别测到数组组装累计 356.4 和 299.6 ms，进度回调里其他面板触发的工作随采样变化。

四个模型逐项比对 1,140 份绘制缓冲，覆盖纯色、透明、纹理和仅正面着色。City-XL 的所有面几何和额外 1,200 个合成面逐字节一致。三款实窗模型各核对 32 个固定位置的面拾取和帧缓冲。Arco 的同一像素偶尔有 1 个绿色级别的波动，两版均复现两种输出，也采到了逐字节相同的帧。Rust 单测 11 项通过，相关 Python 测试 298 项通过。`1e30` 坐标的预览测试在两版都于 Python 参考着色路径遇到 NaN。

### 图层计数与使用状态筛选

以 `b140d19d` 为起点。只有显示实体数量或按数量排序时才安排自动计数。打开文件的进度回调可以处理 Qt 事件，计数定时器遇到还在打开的文档会等待打开完成。按数量排序时，计数更新后随即重排图层。在未标记边的延迟网格上，“使用中”直接读面属性表和组标签，省去仅为确定图层存在而准备的边拓扑。精确计数复用未实体化网格的计数结果，单次遍历同时收集不同网格和各组的标签。

四个模型各交替 11 轮。冷查询和冷计数在各自新加载的场景上计时，重复精确计数沿用刚计完的场景。表中为中位数。

| 模型 | 冷查询“使用中” | 冷精确计数 | 重复精确计数 |
|---|---:|---:|---:|
| City-XL | 161.54 → 9.00 ms | 165.00 → 146.26 ms | 22.78 → 2.37 ms |
| City-L | 48.60 → 5.08 ms | 48.37 → 39.03 ms | 6.92 → 0.69 ms |
| Arco Yanque | 5.81 → 0.10 ms | 8.86 → 8.50 ms | 0.54 → 0.04 ms |
| Courtyard Pavilion | 0.31 → 0.04 ms | 0.25 → 0.27 ms | 0.03 → 0.01 ms |

四个模型的精确计数、返回顺序与使用中图层集合一致。冷查询“使用中”时，City-XL 的 785 份和 City-L 的 257 份延迟网格拓扑准备均降到 0。

Windows 实窗，NVIDIA RTX PRO 6000、OpenGL 3.3.0 NVIDIA 591.86，841 × 622 视口。City-XL 每种场景交替 7 轮，City-L 交替 5 轮。计数列显示的压力用例在文件已载入第一批组时安排一次定时器，复现计数落在加载中的情况。

| 模型与场景 | 打开到首帧 | 实体计数累计耗时 | 打开到数量显示完成 |
|---|---:|---:|---:|
| City-XL，默认隐藏数量列 | 1,044.83 → 986.58 ms | 22.69 → 0 ms | — |
| City-XL，数量列显示 | 992.67 → 991.35 ms | 33.04 → 4.46 ms | 1,498.91 → 1,470.46 ms |
| City-L，数量列显示 | 372.59 → 377.82 ms | 15.90 → 1.67 ms | 731.02 → 719.98 ms |
| City-XL，图层筛为“使用中” | 1,028.07 → 979.86 ms | 23.70 → 0 ms | — |

实窗“使用中”查询另计 23.02 → 3.57 ms。两款模型显示数量列时，自动计数由两次降到一次，打开期间的计数均降到零。fast-anything 复剖析时，默认布局和“使用中”布局的自动精确计数也均为零。所有场景的视口帧缓冲、各 32 个拾取点和最终图层数据一致。数量列隐藏后的排序与延迟网格首次改标签后的计数也经过回归测试。

### 静态边线与面的绘制同步

以 `be071302` 为起点，在同一份工作树上切换待测方法。边线和面复用这一轮同步已经判断的组可见性与实例化状态。重建边线时取得的网格绘制数据可以直接供面使用。打开文档预备绘制时，同一组的材质与缓存键供预烘焙和原型准备共用。City-XL 的 fast-anything 复剖析中，组绘制数据查询从 7,140 次降至 6,356 次。

Windows 实窗使用 NVIDIA RTX PRO 6000，OpenGL 3.3.0 NVIDIA 591.86。每个模型按随机先后顺序交替 7 轮，表中为中位数。绘制同步单独测量已载入且缓冲内容不变的场景，强制重新收集边线和面，各交替 34 轮。

| 模型 | 打开到首帧 | 首帧绘制 | 重新收集边线和面 |
|---|---:|---:|---:|
| City-XL | 976.23 → 974.91 ms | 133.38 → 118.60 ms | 7.90 → 4.86 ms |
| City-L | 540.33 → 530.75 ms | 51.79 → 52.76 ms | 2.58 → 1.58 ms |
| Arco Yanque | 341.48 → 329.64 ms | 64.98 → 61.19 ms | — |

三个模型的绘制缓冲字节、边线跨度及各 32 个固定位置的拾取一致。City-XL 和 City-L 的帧缓冲逐字节一致。Arco Yanque 在两版均出现相同的两种帧哈希。另在含嵌套实例和透明面的模型中验证了 12 个绘制状态，覆盖图层显隐、编辑组淡化、暂时隐藏推拉面、移动预览、删除、撤销和重做。

实窗的删组和撤销、推拉预览、实例组编辑相关回归测试 16 项通过。实窗混合拖拽测试首轮通过 38 项。缩放预览的缓冲断言单独复测时两版均通过，选中面点纹断言两版均失败。离屏验证有 167 项通过，19 项依赖 OpenGL 顶点预览的混合拖拽用例在两版均失败。

### 大模型打开时的网格预加载

以 `7082b11d` 为起点。Rust 保留每条边的顺序、方向、标记和邻接面顺序。缺少曲线编号或边图层时，整列以空值返回，Python 批量生成等长列表。绘制时无边图层的网格按硬边、软边数量批量生成图层列表。网格预加载已在多个网格之间并行，较小网格在单个任务内完成三角化，较大网格和独立烘焙仍可使用 Rayon。

已载入的网格源数据每轮清除拓扑和三角化缓存。每版测 18 轮，下表为中位数。单线程拓扑列只计拓扑构建，批量预加载包含顶点焊接、拓扑构建和面几何。

| 模型 | 延迟网格 | 单线程拓扑构建 | 批量预加载 |
|---|---:|---:|---:|
| City-XL | 785 | 130.87 → 119.07 ms | 132.29 → 91.41 ms |
| City-L | 257 | 38.69 → 33.35 ms | 42.60 → 30.34 ms |
| Arco Yanque | 30 | 4.65 → 4.20 ms | 6.59 → 6.35 ms |

三个模型逐网格比对顶点坐标、边与边标记、曲线编号、图层、环顶点、边面邻接、法线、面中心和三角化，两版结果一致。Arco Yanque 包含 14 份采用旧格式顺序焊接的延迟网格。

实窗使用 Windows、NVIDIA RTX PRO 6000、OpenGL 3.3.0 NVIDIA 591.86，视口 841 × 622。每个城市模型 A/B 交替 9 轮，表中为中位数。第一组只改拓扑和线程调度的试验中，预加载缩短，打开到首帧的中位数反而增加。加入无边图层的批量绘制处理后，完整结果如下。

| 模型 | 实窗网格预加载 | 准备绘制 | 打开到首帧 |
|---|---:|---:|---:|
| City-XL | 137.90 → 99.57 ms | 425.02 → 371.60 ms | 920.40 → 853.00 ms |
| City-L | 51.13 → 34.34 ms | 167.52 → 143.82 ms | 542.46 → 474.06 ms |

两款城市模型的绘制缓冲、边线跨度、视口帧缓冲和各 32 个固定位置的拾取一致。

Python 回归 334 项通过，覆盖旧版 IGZ、曲线编号、焊接、孔洞、延迟网格转为可编辑网格和编辑撤销重做。Rust 单测 11 项通过。本地虚拟环境更新到新模块后，`main.py --check` 成功。

### 打开文档时的进度更新和结构面板

以 `0e4b8b8c` 为起点，A/B 共用工作区的窗口与主题代码。fast-anything 在 City-XL 剖析中记录到 101 次 IGZ 进度回调，其中组放置阶段 96 次。进度回调处理 Qt 事件时，有机会触发上一轮安排的结构面板刷新。实窗复现中，原版在文档完成前为 4,784 个对象生成一遍树。

组放置阶段报告起始进度，后续间隔至少 50 ms。文档载入期间收到的结构树刷新由原有的场景刷新计时器处理。关闭进度窗口后，在本次回调返回时停止剩余读入或绘制准备。

Windows 实窗使用 NVIDIA RTX PRO 6000、OpenGL 3.3.0 NVIDIA 591.86 和 841 × 622 视口。两款城市模型各交替测 7 轮。结构面板展开，测试在载入完成前安排一次待处理的刷新。表中为中位数。

| 模型 | IGZ 载入 | 打开到首帧 | 打开到结构树就绪 | 放置组回调次数 |
|---|---:|---:|---:|---:|
| City-XL | 382.42 → 256.64 ms | 994.19 → 842.43 ms | 1,374.37 → 1,338.97 ms | 96 → 1 |
| City-L | 201.26 → 130.12 ms | 452.44 → 385.42 ms | 784.24 → 751.08 ms | 30 → 1 |

两款模型的最终结构树、边线跨度、绘制缓冲、视口帧缓冲和各 32 个固定位置的拾取一致。

默认布局的 City-XL 另交替测 7 轮。首帧中位数 889.22 → 892.41 ms，放置组的回调累计耗时 8.66 → 3.12 ms，结构树、帧缓冲和拾取结果一致。

打开和关闭窗口的 9 项专项回归均通过。其余回归 303 项通过、1 项跳过。6 个样例重存的指纹与固定期望不同，但和改动前的实际输出一致。缺少 OpenSKP 的导出用例和 Composer 标签图标断言也在改动前复现。实窗测试在少数样本的 Qt 建窗阶段发生访问冲突，计时开始前重试。

### OBJ 索引合并和文件写入

以 `bbceb688` 为起点。fast-anything 对 Arco Yanque 和 Pileta Fuente Yanque 的 OBJ 导出合计记录了 311,868 次角点的顶点索引查找，以及同样多的法线索引查找。Rust 分批接收点、法线和纹理坐标索引，按首次出现的顺序合并顶点与法线，按原材质顺序流式写入 OBJ。共同的导出三角化复用已经计算的平面法线，三个角的无孔面直接返回原来的三角形。

从已读入的 IGZ 开始计整个导出调用。首遍包含延迟网格的展开，再次导出使用同一场景。Arco 和 Pileta 各交替 7 轮，City-L 交替 3 轮。表中为中位数。

| 模型 | 场景面数 | 首遍导出 | 再次导出 |
|---|---:|---:|---:|
| City-L | 331,124 | 16,412.37 → 10,700.92 ms | — |
| Arco Yanque | 10,370 | 672.52 → 492.43 ms | 571.66 → 415.91 ms |
| Pileta Fuente Yanque | 37,445 | 2,470.43 → 2,027.73 ms | 2,147.86 → 1,771.89 ms |

City-L、Arco 和 Courtyard Pavilion 的 OBJ、MTL 及贴图均逐字节一致。Pileta 在两版的独立进程中均见平滑法线表波动。固定同一批世界坐标几何，3 轮 A/B 的全部文件逐字节一致。固定几何时 Arco 的剩余导出耗时 393.83 → 225.26 ms，Pileta 从 1,813.33 → 1,284.58 ms。

4,000 个合成三角形核对了顶点合并、顺序、十进制舍入边界、带符号的零和 Unicode。Arco 的 STL、GLB 输出逐字节一致，DAE 除创建与修改时间字段外一致。

Python 回归 349 项通过、39 项跳过。Rust 单测 11 项通过。更新本地虚拟环境的 Rust 模块后，`main.py --check` 通过。

### 矢量出图的共线线段合并

以 `a4e36597` 为起点。fast-anything 用已收集的几何剖析 Pileta 轴测，线段合并占 285.66 ms 中的 212.08 ms。Rust 按原来的九格搜索顺序和桶内插入顺序合并同类、同层、在三维中首尾相接的线段。返回原输入的端点索引，保持投影坐标和世界坐标。已注册进度回调时，建索引和合并每处理 256 行调用一次报告器，也能由回调取消。

Windows 上复用同一份几何数组运行俯视和轴测。普通视图每版 14 轮，隐藏线和图层场景 10 轮，带剖切的场景 6 轮。City-L 取前 100 个组，每版 10 轮。表中为完整隐藏线计算的中位数。

| 模型和视图 | 原版 | Rust 合并 |
|---|---:|---:|
| Arco Yanque，俯视 | 129.03 ms | 85.89 ms |
| Arco Yanque，轴测 | 149.93 ms | 96.33 ms |
| Pileta Fuente Yanque，俯视 | 127.35 ms | 64.48 ms |
| Pileta Fuente Yanque，轴测 | 158.31 ms | 71.13 ms |
| Arco Yanque，俯视，隐藏线与图层 | 3,069.28 ms | 311.84 ms |
| Arco Yanque，俯视，剖切、隐藏线与图层 | 1,404.38 ms | 340.13 ms |
| City-L 前 100 个组，轴测 | 1,931.19 ms | 594.81 ms |

Arco 另测从场景收集几何开始的完整计算，每版 10 轮。俯视 394.49 → 377.99 ms，轴测 421.77 → 369.92 ms。

16 个实模 A/B 场景逐字节对齐，核对投影线段、世界端点、线型、图层和剖切填充环。Arco 隐藏线俯视为 8,752 条线，剖切填充为 22 个环。City-L 样本轴测为 47,204 条线。另逐项核对 649 组排序、方向、角度容差和大坐标边界输入，并验证取消异常经 Rust 返回。

Python 回归 269 项通过、1 项跳过，覆盖矢量出图、图层、剖切、DXF/SVG 和取消。Rust 单测 11 项通过。更新本地虚拟环境的 Rust 模块后，`main.py --check` 通过。

### 矢量出图的隐藏线去重

以 `2186865a` 为起点。fast-anything 复剖析 Arco 俯视，在 478.24 ms 的剖析时间中，去重占 246.38 ms。Python 沿用原来的长度、角度和舍入计算，Rust 为每条投影直线维护已覆盖区间的有序并集，只查询在隐藏段范围内的覆盖。可见线先占用区间，留下的隐藏段继续按原顺序参与遮挡，裁剪后的世界端点仍沿原线段插值，图层取自原线段。

复用同一批几何数组。Arco 和 Pileta 的隐藏线视图每版 14 轮，剖切视图每版 6 轮，City-L 取前 100 个组，每版 6 轮。下表为中位数。

| 模型和视图 | 去重 | 完整隐藏线计算 |
|---|---:|---:|
| Arco，俯视 | 109.12 → 7.42 ms | 306.50 → 200.68 ms |
| Arco，轴测 | 102.80 → 10.24 ms | 306.48 → 210.57 ms |
| Pileta，轴测 | 25.40 → 2.62 ms | 112.09 → 88.42 ms |
| Arco，剖切俯视 | 79.79 → 5.62 ms | 310.50 → 240.67 ms |
| City-L 前 100 个组，轴测 | 860.17 → 68.92 ms | 2,002.99 → 1,201.56 ms |

Arco 从场景收集几何并计算隐藏线的轴测，从 614.14 → 511.91 ms。只画可见线的轴测 89.79 → 88.42 ms。

14 个实模 A/B 场景的投影线段、世界端点、线型、图层及剖切填充环逐字节一致。City-L 样本轴测为 141,190 条线。另对 1,815 组有序、反向、跨图层、近容差、退化及大坐标输入做了逐字节对照。

Python 回归 270 项通过、1 项跳过，Rust 单测 11 项通过。更新本地虚拟环境里的 Rust 模块后，`main.py --check` 通过。

### 矢量出图的可见区间和剖切遮挡

以 `124fd3a8` 为起点。fast-anything 剖析 Arco 隐藏线俯视，237.48 ms 中已单独计时的阶段合计约 77 ms。Rust 按原顺序生成隐藏线区间、逐剖切帽扣除遮挡，并保留线段来源和线型。Python 批量插值投影和世界坐标，并继续使用原来的长度计算决定退化线段和轮廓探测。

A/B 使用相同模型、相机和几何。普通隐藏线场景每版 14 轮，剖切和 City-L 前 100 个组每版 6 轮，只画可见线和从场景重新收集几何各 10 轮。表中是完整出图计算的中位数。

| 模型和视图 | 原版 | 新版 |
|---|---:|---:|
| Arco，隐藏线俯视 | 207.11 ms | 79.48 ms |
| Arco，隐藏线轴测 | 221.94 ms | 83.85 ms |
| Pileta，隐藏线轴测 | 90.35 ms | 34.16 ms |
| City-L 前 100 个组，隐藏线轴测 | 1,496.58 ms | 321.39 ms |
| Arco，剖切与隐藏线轴测 | 291.12 ms | 141.30 ms |
| Pileta，剖切与隐藏线轴测 | 333.55 ms | 294.50 ms |
| Arco，只画可见线轴测 | 92.24 ms | 57.28 ms |
| Arco，从场景收集几何并画隐藏线轴测 | 541.19 ms | 404.76 ms |

14 个实模场景的投影线段、世界端点、线型、图层和剖切填充环逐字节一致，另有 1,800 组有序区间、退化段、近容差、剖切环与大坐标输入逐字节一致。复剖析时，Arco 隐藏线俯视的 Rust 区间生成耗时 0.44 ms。额外计时显示，Pileta 单剖面轴测约 302 ms，其中几何数组展开为 Python 元组约 125 ms。剖切盒轴测约 627 ms，其中多次三角形和边线裁剪累计约 373 ms。

Python 回归 324 项通过、1 项跳过，Rust 单测 11 项通过。更新本地虚拟环境的 Rust 模块后，`main.py --check` 通过。

### 矢量出图的剖面和剖切盒裁剪

以 `86109ba7` 为起点。fast-anything 和分阶段计时显示，Pileta 单剖面最大的开销是把几何数组转为 Python 元组，剖切盒最大的开销是逐三角形和边线裁剪。新路径保留数组，由 Rust 依原顶点和输入顺序裁剪，返还三角形、边线、剖切线及它们的源行。固定输入按图层首次出现的顺序分组一次，源行用于跟踪裁剪后的图层和软边法线。只需剖切线时省去生成裁剪后的三角形。

复用同一批几何数组。带图层和隐藏线的单剖面每版 10 轮，剖切盒与无图层视图每版 8 轮，表中是完整出图计算的中位数。

| 模型和视图 | 原版 | 新版 |
|---|---:|---:|
| Arco，单剖面轴测 | 146.35 ms | 78.03 ms |
| Pileta，单剖面轴测 | 303.87 ms | 37.33 ms |
| Arco，剖切盒轴测 | 463.95 ms | 152.89 ms |
| Pileta，剖切盒轴测 | 658.32 ms | 64.39 ms |
| Pileta，剖切盒透视 | 413.24 ms | 17.84 ms |

24 个实模视图的投影线段逐字节一致，平行投影同时比对了世界端点、线型、图层和填充环。无剖切的四个场景用时差异在 3% 以内。包含从场景重新收集几何的单剖面轴测，Arco 为 407.42 → 365.47 ms，Pileta 为 1,442.96 → 1,366.55 ms。此路径仍主要耗在几何收集。

在同一进程中交替重收几何，每版 5 轮，Arco 轴测为 411.42 → 377.76 ms，Pileta 轴测为 1,386.70 → 1,382.93 ms。Pileta 的总耗时仍约 1.38 s。复剖析中，已准备几何的剖切盒主要开销转到剖切线串环和图层分组。从场景开始时，遍历网格、变换实例、面三角化和软边绕向判定占用大部分时间。

另外 2,000 组随机、近容差和大坐标用例的三角形、边线、剖切线和源行均逐字节一致。Python 回归 366 项通过、1 项跳过，Rust 单测 11 项通过。本地更新 Rust 模块后，`main.py --check` 通过。

### 场景出图的批量面三角化

以 `2f79a7d1` 为起点。fast-anything 在 Arco 和 Pileta 的俯视、轴测单剖面中记录到 95,624 次逐面三角化调用。出图从世界坐标网格按原面序收集多边形与孔，一次调用面朝向已有的 Rust 三角化内核。面法线与三角形一并返回，软边沿用原绕向规则。出图和 Composer 直接使用数组，原有元组接口也从同一批结果生成。

同进程交替 A/B，每轮从已经加载的场景重新收集几何。单剖面带隐藏线和图层，Arco 与 Pileta 各每版 5 轮，City-L 前 100 个组每版 3 轮。无剖切和透视每版 3 轮。表中为完整出图计算中位数。

| 模型和视图 | 原版 | 新版 |
|---|---:|---:|
| Arco，单剖面轴测 | 385.09 ms | 243.33 ms |
| Pileta，单剖面轴测 | 1,403.05 ms | 726.02 ms |
| City-L 前 100 个组，单剖面轴测 | 1,019.67 ms | 352.38 ms |
| Pileta，无剖切轴测 | 1,439.87 ms | 721.70 ms |
| Pileta，单剖面透视 | 1,321.75 ms | 694.38 ms |

三个实模的三角形顺序、硬边、软边、法线及图层逐字节一致。9 个实模视图的出图结果一致，另有 300 组凹多边形、孔洞、软边、隐藏面和反向绕序用例一致，覆盖由 Qt 提供平面投影的路径。复剖析中，主要剩余开销集中在变换实例时重建网格，以及收集软边时查询相邻面的绕向。

Python 回归 388 项通过、1 项跳过，Rust 单测 11 项通过，`main.py --check` 通过。

### 实例出图复用焊接拓扑

以 `153668d8` 为起点。fast-anything 将实例网格重建和软边绕向列为几何收集的热点。出图与编辑共用实例坐标打包逻辑。批量变换和嵌套实例的出图直接使用 Rust 焊接后的顶点、面环和边面邻接数组。Rust 按原邻接顺序选择可见面，并在判定软边绕向时按实心侧处理孔环。小型单实例保留原有逐点焊接及边插入顺序。

在同一进程、同一模型、同一相机下交替 A/B，源网格已完成首次展开。带图层和隐藏线的剖面视图每版 5 轮，City-L 前 100 个组、无剖面及透视每版 3 轮。表中为从场景收集几何并绘制的中位数。

| 模型和视图 | 原版 | 新版 |
|---|---:|---:|
| Arco，单剖面轴测 | 252.57 ms | 145.67 ms |
| Pileta，单剖面轴测 | 733.76 ms | 315.87 ms |
| Pileta，无剖面轴测 | 710.89 ms | 298.56 ms |
| Pileta，单剖面透视 | 761.27 ms | 301.51 ms |
| City-L 前 100 个组，单剖面轴测 | 356.76 ms | 334.88 ms |

三款实模的三角形顺序、硬边、软边、法线和图层逐字节一致，9 个视图的出图结果一致。192 组绘图对照覆盖嵌套、共享原型、镜像、近退化变换、孔洞、隐藏面、软边、非流形邻接及 Qt 平面投影。96 组独立对照确认编辑用网格的坐标、孔环、属性和边面邻接顺序一致。

另在每轮模型加载完成后测首次剖面轴测，每版 5 轮。Arco 从 379.65 → 260.68 ms，Pileta 从 1,014.36 → 612.31 ms，图纸结果逐字节一致。两版首次出图分别展开 Arco 的 28 份和 Pileta 的 35 份源网格，复剖析也显示源网格展开仍是首次出图的主要开销之一。

Python 回归 495 项通过、3 项跳过。SKP 导出用例因环境缺少 OpenSKP 失败，原版复测同样失败。Rust 单测 11 项通过。更新本地 Rust 模块后，`main.py --check` 通过。

### 直接从延迟网格生成矢量图

以 `1e6d901a` 为起点。fast-anything 显示，首次出图仍有大量时间花在展开实例的源网格。普通组直接从延迟网格的 Rust 拓扑、边图层和面属性出图。批量变换及嵌套实例使用源拓扑的焊接顶点和面环，按原顺序变换并焊接到世界坐标。镜像按环反向，复制和保存共用嵌套孔筛选规则。小型单实例保持原有逐点变换和边插入顺序。

每轮重新加载同一份文档，计时从加载完成开始。同一进程按随机先后交替测 5 轮，图层、隐藏线和单剖面轴测相同。表中为首次完整出图的中位数及因出图而展开的源网格数量。

| 模型 | 原版 | 新版 | 展开网格数量 |
|---|---:|---:|---:|
| Arco | 257.23 ms | 108.03 ms | 28 → 11 |
| Pileta | 560.88 ms | 111.93 ms | 35 → 3 |
| City-L 前 100 个组 | 665.23 ms | 167.33 ms | 100 → 0 |

让同一场景重复出图时，Pileta 从 260.51 → 110.72 ms，City-L 样本从 321.73 → 177.05 ms。源网格预先全部展开的三组对照差异在 3% 内。

三个实模首次出图与重复出图的投影坐标、世界端点、图层、线型和剖切填充环逐字节一致。96 组对照覆盖传统 JSON 与二进制 IGZ、嵌套、共享定义、镜像、近退化变换、孔洞和隐藏面，核对了绘图结果及首次展开后的编辑网格。两种存储格式均通过首次进入共享组件编辑、编辑、撤销、重做及退出后共享定义的回归。

Python 回归 561 项通过、3 项跳过。排除了环境缺少 OpenSKP 的既知导出用例 1 项。Rust 单测 11 项通过，`main.py --check` 通过。

### 重复出图复用世界拓扑和软边判定

以 `6898240d` 为起点。fast-anything 和分段计时显示，Pileta 重复出图的几何收集约 75 ms，其中实例转世界坐标拓扑约 25 ms，软边判定约 9 ms。出图按延迟源拓扑、参与折叠的放置顺序和世界矩阵复用拓扑，仍读取当前面属性和图层。软边结果随可见面掩码更新。世界拓扑缓存按文档管理，依最近使用顺序回收，计入边结果后预算为 32 MiB。Pileta 的 19 个缓存条目计入约 6.7 MiB。

三个实模同进程交替 A/B。每版重复出图 5 轮，首次出图则每轮重新加载模型。表中为带图层和隐藏线的剖面轴测中位数。

| 模型 | 首次出图 | 重复出图 |
|---|---:|---:|
| Arco | 106.39 → 105.11 ms | 97.28 → 89.80 ms |
| Pileta | 109.31 → 109.79 ms | 99.41 → 71.18 ms |
| City-L 前 100 个组 | 167.80 → 166.32 ms | 158.21 → 155.87 ms |

Pileta 的重复出图由 19 次焊接、35 次软边批处理降到零。预先展开全部源网格的三组对照也逐字节一致。验证了实例矩阵原地修改、改挂图层、隐藏子组、首次编辑、撤销重做及重新打开文档后图纸与几何一致。

Python 回归 562 项通过、3 项跳过，排除了环境缺少 OpenSKP 的既知导出用例 1 项。Rust 单测 11 项通过，`main.py --check` 通过。

### 剖切出图的稳定图层分组、串环和环裁剪

以 `27ff6bd3` 为起点。Rust 根据图层首次出现的顺序生成连续分组，每组保留原行顺序。剖切线按原来的邻格搜索和插入顺序连接成环，返回原端点与来源线段的索引。剖切盒其余平面逐批裁剪这些环，沿用 NumPy 逐环计算的平面距离。跨图层环的归属仍按各层轮廓长度确定。

三个实模在同一进程交替 A/B，每版每场景计 6 轮。表中为带图层和隐藏线的轴测出图中位数。

| 模型和场景 | 原版 | 新版 |
|---|---:|---:|
| Arco，剖切盒，几何已准备 | 143.05 ms | 89.99 ms |
| Pileta，剖切盒，几何已准备 | 50.48 ms | 18.87 ms |
| City-L 前 100 个组，剖切盒，几何已准备 | 312.40 ms | 209.69 ms |
| Arco，剖切盒，从场景收集几何 | 162.93 ms | 105.97 ms |
| Pileta，剖切盒，从场景收集几何 | 93.24 ms | 62.33 ms |
| City-L 前 100 个组，单剖面，从场景收集几何 | 160.57 ms | 131.12 ms |

13 个实模视图的投影坐标、世界端点、线型、图层和剖切填充环逐字节一致。另对照 1,800 组串环、600 组混合图层、1,200 组稳定分组及 960 组逐平面环裁剪，覆盖分岔与开放链、重复及反向线段、孔洞、临界容差、非有限坐标的错误和超大坐标。

fast-anything 复剖析的 Arco 剖切盒轴测中，剖切环生成从 147.5 → 9.1 ms，线段遮挡查询成为该视图开销最大的一步，约 33 ms。

Python 回归 566 项通过、3 项跳过，排除了环境缺少 OpenSKP 的既知导出用例 1 项。Rust 单测 11 项通过。更新本地 Rust 模块后，`main.py --check` 通过。

### 矢量出图的三角形深度平面和全遮挡判定

以 `6a22bfe9` 为起点。fast-anything 配合临时 Rust 计数显示，Arco 普通轴测有 26,876 个三角形，一张图重复求解遮挡深度平面 120 万次。改为每个相机视图为每个三角形求解一次。Rust 在遍历网格时完成候选筛选和区间裁剪，复用区间缓冲。一个区间已按原有容差遮住整条线时，结束该线的查询。

固定四条 Rayon 线程。两版各在两个独立进程出图，交换运行顺序，每进程预热一次并采样五次。以下是完整出图的中位数，除单独标出的仅可见线场景，均包含隐藏线、轮廓和图层。

| 模型和视图 | 原版 | 新版 | 耗时下降 |
|---|---:|---:|---:|
| Arco，俯视 | 80.90 ms | 39.01 ms | 51.8% |
| Arco，轴测 | 82.54 ms | 62.99 ms | 23.7% |
| Arco，俯视，仅可见线 | 55.70 ms | 15.76 ms | 71.7% |
| Arco，单剖面轴测 | 70.02 ms | 53.10 ms | 24.2% |
| Arco，剖切盒轴测，几何已准备 | 85.01 ms | 72.37 ms | 14.9% |
| Arco，剖切盒轴测，从场景收集几何 | 109.08 ms | 95.72 ms | 12.2% |
| Pileta，俯视 | 37.54 ms | 33.57 ms | 10.6% |
| Pileta，剖切盒轴测，几何已准备 | 19.35 ms | 19.53 ms | −0.9% |
| City-L 前 100 个组，剖切盒轴测，几何已准备 | 229.46 ms | 226.67 ms | 1.2% |

Arco 俯视的 Rust 遮挡查询从 45.14 ms 降到 3.79 ms，剖切盒轴测从 33.28 ms 降到 16.98 ms。Pileta 剖切盒增加的预计算开销约 0.2 ms，出图总耗时差异低于 1%。7 组实模遮挡和 320 组生成对照的区间、偏移表与轮廓标记逐字节一致。13 个完整实模视图的投影端点、世界端点、线型、图层和剖切填充环逐字节一致。回归覆盖略小于和略大于遮挡容差的端点缺口。

fast-anything 复测中，剖切盒轴测的几何裁剪在 Arco 和 Pileta 分别占用约 11 ms 和 14 ms。Python 回归 568 项通过、3 项跳过，并单独排除依赖缺失的 OpenSKP 导出用例。Rust 单测 11 项通过，本地模块更新后 `main.py --check` 通过。

### 剖切盒的多平面三角形与边线批处理

以 `874c05ab` 为起点。fast-anything 和分阶段计时显示，City-L 前 100 个组的剖切盒轴测中，三角形和边线的逐平面裁剪分别占用约 25 ms 和 14 ms。现在 Rust 连续裁剪三角形块并复用两个工作缓冲，边线逐平面更新两个端点。结果按原行及原平面顺序合并，批处理只在返回最终几何和各平面的剖切线时生成 NumPy 数组。软边法线和图层通过源行索引取回，历次剖切线仍按原图层分组顺序裁剪。单剖面使用同一裁剪逻辑连续处理输入。

固定四条 Rayon 线程。两版各用两个独立进程，交换顺序，每进程预热一次并采样五次。以下为完整出图中位数。

| 模型和剖切视图 | 原版 | 新版 | 耗时下降 |
|---|---:|---:|---:|
| Pileta，剖切盒，轴测含图层和隐藏线 | 21.74 ms | 14.95 ms | 31.3% |
| Pileta，剖切盒，轴测，从场景收集几何 | 69.95 ms | 60.61 ms | 13.4% |
| Pileta，剖切盒，透视 | 17.09 ms | 12.40 ms | 27.5% |
| Pileta，单剖面与剖切盒同时启用，轴测 | 6.97 ms | 4.12 ms | 40.9% |
| Arco，剖切盒，轴测含图层和隐藏线 | 79.95 ms | 76.70 ms | 4.1% |
| City-L 前 100 个组，剖切盒，轴测含图层和隐藏线 | 210.56 ms | 182.36 ms | 13.4% |

分阶段复测中，City-L 的完整裁剪阶段从 44.39 ms 降到 13.47 ms。单剖面的完整出图差异在 1.3% 以内，无剖切的对照场景差异在 4.1% 以内。19 个实模视图逐字节一致，包含透视、无图层、单剖面与剖切盒叠加。360 组原生对照的三角形、边线、各平面剖切线及源行逐字节一致，涵盖跨块、退化、临界容差、超大及非有限坐标。

City-L 复测的隐藏线去重和共线段合并分别约 31 ms 和 29 ms。Python 回归 569 项通过、3 项跳过，并单独排除依赖缺失的 OpenSKP 导出用例。Rust 单测 11 项通过，本地模块更新后 `main.py --check` 通过。

### 矢量出图的端点索引和重复方向复用

以 `74e68917` 为起点。City-L 前 100 个组的剖切盒轴测中，分段计时显示隐藏线去重约 31 ms，其中 Rust 区间计算约 8 ms。共线段合并约 29 ms，其中 Rust 网格查询和合并约 24 ms。

Rust 用共享缓冲保存端点格内的插入顺序，建索引时复用已有的空间格散列。图层键沿用 Python 字典的等价规则，连续的同一对象只查一次。隐藏线投影按坐标差的位模式复用归一化方向和角度，仍用当前解释器的 `math.hypot` 和 `math.atan2` 计算各个不同的方向。保留原角度、偏移取整和区间裁剪规则。

固定 City-L 剖切盒轴测的输入后，共线段合并从 30.67 降到 14.14 ms，隐藏线去重从 33.72 降到 20.77 ms。完整出图固定四条 Rayon 线程。两版各在两个独立进程交换运行顺序，每个进程预热一次并采样五次。

| 模型和视图，含隐藏线和图层 | 原版 | 新版 | 耗时下降 |
|---|---:|---:|---:|
| City-L 前 100 个组，俯视 | 142.01 ms | 112.18 ms | 21.0% |
| City-L 前 100 个组，轴测 | 283.56 ms | 225.94 ms | 20.3% |
| City-L 前 100 个组，剖切盒轴测 | 216.53 ms | 182.91 ms | 15.5% |
| Arco，俯视 | 39.14 ms | 31.92 ms | 18.4% |
| Arco，轴测 | 63.52 ms | 53.91 ms | 15.1% |
| Pileta，轴测 | 32.37 ms | 30.27 ms | 6.5% |

19 个完整实模视图、六组实模中间结果和 720 组生成对照一致。投影线段、世界端点、线型、图层和剖切环逐字节比对，生成对照覆盖邻格与插入顺序、不同图层、反向线、角度与偏移临界值、带符号零、退化及大坐标。非有限输入的错误也一致。

仅可见线的剖切盒另用每版三个进程复测。Pileta 轴测从 12.55 降到 10.88 ms，第一轮观察到的变慢未复现。City-L 剖切盒轴测复剖析中，生成可见及隐藏区间、剖切填充遮挡的 Rust 函数占用约 24 ms。

Python 回归 570 项通过、3 项跳过，另排除依赖缺失的 OpenSKP 导出用例。Rust 单测 11 项通过，更新本地模块后 `main.py --check` 通过。

### 剖切填充遮挡的高度索引与有序并行

以 `11bd016d` 为起点。fast-anything 复测时，City-L 前 100 个组的剖切盒轴测约 24 ms 用于生成出图区间。固定 64,684 条投影边和剖切环后，原版区间生成耗时 24.62 ms，移除遮挡数据的诊断对照耗时 1.20 ms。

Rust 每张图预计算环边向量。判定区间中点的奇偶性时，只检查可能穿过该高度的环边，仍用原来的交点算式。若长边在索引中占用太多格，直接检查环边。较大的遮挡任务按边分块计算，保留原行顺序和每行先隐藏线、后可见线的次序。固定 City-L 轴测输入，单线程耗时 18.20 ms，四线程耗时 5.77 ms。Arco 剖切盒轴测耗时从 9.81 ms 降到 2.35 ms。

完整出图固定四条 Rayon 线程。两版各在两个独立进程交换运行顺序，每个进程预热一次并采样五次。下表均包含隐藏线与图层。

| 完整出图场景 | 原版 | 新版 | 耗时下降 |
|---|---:|---:|---:|
| City-L 前 100 个组，剖切盒俯视 | 102.84 ms | 89.22 ms | 13.2% |
| City-L 前 100 个组，剖切盒轴测 | 162.51 ms | 142.13 ms | 12.5% |
| Arco，剖切盒俯视 | 33.67 ms | 29.04 ms | 13.7% |
| Arco，剖切盒轴测 | 64.69 ms | 57.38 ms | 11.3% |
| Pileta，剖切盒轴测 | 13.74 ms | 13.59 ms | 1.1% |

Pileta 叠加剖切盒和单剖面的首轮样本慢了约 0.8 ms，另用每版四个进程交替复测为 4.54 → 4.42 ms，这一场景在区间计算前返回空图。24 个完整实模视图逐字节一致。14 组冻结的 Rust 输入在一和四线程下与原版逐字节一致。600 组生成对照覆盖孔洞、环边顶点、临界容差、退化边以及超大和非有限坐标。

fast-anything 复剖析的 City-L 剖切盒轴测中，区间生成约 5 ms，隐藏线去重约 18 ms，剖切环生成和线遮挡查询各约 15 ms。Python 回归 571 项通过、3 项跳过，另排除依赖缺失的 OpenSKP 导出用例。Rust 单测 11 项通过，本地模块更新后 `main.py --check` 通过。

### 矢量出图的端点整理与剖切环邻格查找

以 `d57af606` 为起点。fast-anything 配合分段计时发现，City-L 前 100 个组的普通轴测约 49 ms 用于屏幕端点、短线过滤、轮廓探测和世界端点整理。剖切盒轴测的这段约 24 ms，剖切环生成约 14 ms。

Rust 在一次遍历中生成保留线段的屏幕端点、世界端点和轮廓探测参数。屏幕坐标差相同的线段复用 `math.hypot` 的结果，保留短线过滤和轮廓阈值。图层直接从原始边索引取回。剖切环串接沿用邻格和格内访问顺序，跳过超出所有端点边界的空格，并复用已有的空间格散列。

固定 142,679 条 City-L 普通轴测区间，在同一进程交替计时，端点整理从 44.24 降到 7.72 ms。剖切盒轴测端点整理从 21.97 降到 4.14 ms。同一视图的剖切环串接输入逐次计时，耗时中位数合计从 8.23 降到 2.60 ms。

完整出图固定四条 Rayon 线程。两版各在两个独立进程交换顺序，每个进程预热一次并采样五次。下表均包含隐藏线和图层。

| 完整出图场景 | 原版 | 新版 | 耗时下降 |
|---|---:|---:|---:|
| City-L 前 100 个组，普通俯视 | 109.23 ms | 84.70 ms | 22.5% |
| City-L 前 100 个组，普通轴测 | 221.37 ms | 179.49 ms | 18.9% |
| City-L 前 100 个组，剖切盒俯视 | 88.88 ms | 70.56 ms | 20.6% |
| City-L 前 100 个组，剖切盒轴测 | 142.20 ms | 115.38 ms | 18.9% |
| Arco，剖切盒俯视 | 30.50 ms | 24.63 ms | 19.3% |
| Pileta，普通轴测 | 33.99 ms | 29.61 ms | 12.9% |

Pileta 剖切盒俯视首轮样本慢了 0.26 ms，另用每版四个进程交替复测为 12.55 → 11.05 ms。24 个实模视图和 4 个关闭轮廓探测的对照逐字节一致。另验证 12 组实模端点整理输入、28 组实模剖切环串接输入与各 900 组生成对照。复剖析中的 City-L 剖切盒轴测，剖切环生成约 9.62 ms，Rust 端点整理约 3.59 ms。

Python 回归 572 项通过、3 项跳过，另排除依赖缺失的 OpenSKP 导出用例。Rust 单测 11 项通过，更新本地模块后 `main.py --check` 通过。

### 画线悬停的边线网格候选查询

以 `5d51708b` 为第一轮基线。Windows 实窗复测使用 NVIDIA RTX PRO 6000、OpenGL 3.3.0 NVIDIA 591.86 和 841 × 622 视口。City-L（331,124 面）的旋转、平移中位数约 3 ms。fast-anything 和分段计时将画线悬停的两个开销定位到首次拾取建表和每次稳态边线查询。首轮采样中，首次建表约 297 ms。

Rust 在读取邻近格和长边后校验候选编号，避免每次遍历整张索引表。候选密集时用位标记去重，再按原边序输出。固定 City-L 的 708,792 条边和 59 次查询，单次平均耗时的中位数从 0.439 降到 0.172 ms，所有有序候选逐字节一致。另对照了 1,200 组稀疏、密集和跨标记字边界的输入。

同一组 60 个光标位置，A/B 各用四个独立进程并交换运行顺序。每个进程做两遍原有的悬停交互基准，包含事件队列和 GPU 完成等待。表中取四个进程的中位数。

| 实窗画线悬停 | 原版 | 新版 | 耗时下降 |
|---|---:|---:|---:|
| 事件中位数 | 22.57 ms | 21.54 ms | 4.6% |
| 事件 P95 | 27.86 ms | 26.72 ms | 4.1% |
| 悬停计算中位数 | 8.93 ms | 8.37 ms | 6.3% |
| 网格查询中位数 | 0.739 ms | 0.213 ms | 71.2% |

60 个位置的边线端点、所属组、吸附类型和吸附坐标一致。取每个进程较慢一遍的 P95 再取中位数，为 39.40 → 39.78 ms。一次原版建窗触发 OpenGL 警告且没有进入模型计时，进程超时后重试。根据最近两轮的停止规则，记录本轮的完整事件收益 4.6%，下一轮完成后用同一指标核算两轮合计收益。

拾取、网格和吸附回归 391 项通过、1 项跳过。Rust 单测 11 项通过，本地模块更新后 `main.py --check` 通过。

### 画线悬停直接使用网格候选距离

沿用上一轮的 City-L 模型、60 个光标位置、841 × 622 视口和 NVIDIA OpenGL 3.3 硬件环境。Rust 返回候选边后，拾取与吸附直接使用按原边序排列的编号和距离。带固定边的延迟拾取按固定部分的原始边数使用相同的排序规则。无网格查询的全量结果仍由原调用产生。

将 `5d51708b`、`0643bae1` 和第二轮版本同期交替运行，每版用四个独立进程，每个进程重复两次。以下是整个悬停事件的中位数及分段数据。

| City-L 画线悬停 | 第一轮之前 | 第一轮之后 | 第二轮之后 | 两轮合计省时 |
|---|---:|---:|---:|---:|
| 事件中位数 | 21.12 ms | 19.85 ms | 14.30 ms | 32.3% |
| 事件 P95 | 25.42 ms | 23.89 ms | 18.49 ms | 27.3% |
| 悬停计算中位数 | 8.15 ms | 7.63 ms | 5.59 ms | 31.4% |
| 60 次事件的距离查询累计耗时 | 138.98 ms | 105.51 ms | 30.21 ms | 78.3% |

第二轮完整事件中位数省时 27.9%。两轮合计超过 8%，画线悬停继续调优。Arco 对照的事件中位数为 14.56 → 14.09 ms，P95 为 26.51 → 25.57 ms，较慢一遍的 P95 中位数为 28.97 → 30.36 ms。City-L、Arco 和 City-XL 各 60 个实窗位置的边线、所属组、吸附类型和坐标一致。City-L 的 fast-anything 复剖析显示，首次拾取建表和悬停上下文构建仍占较多时间。

在测试进程中将 City-XL 的延迟拾取阈值设为 50 万面，两版均有 4,000 个延迟实例和 933,176 条固定边。额外 60 个位置的拾取和吸附一致。专项回归 399 项通过、1 项跳过，`main.py --check` 通过。

### 画线悬停第三轮：实例拾取坐标

以 `0cef7d6d` 为基线。City-L 首次拾取为 1,200 个实例生成世界坐标。fast-anything 配合分段计时将开销定位到硬边端点与三角形坐标变换，以及此时还用不到的绘制计算。

Rust 在一次调用里变换硬边端点、三角形起点和两个方向向量。硬边仍按 float32 存储，三角形仍使用 float64，并沿用原有浮点运算顺序。组件平移更新用同一套变换刷新拾取数据。绘制缓存首次读取相关数据时，再求法线变换矩阵或检查是否需要重新着色。

两版在 NVIDIA RTX PRO 6000、OpenGL 3.3.0 NVIDIA 591.86 下交替采样。City-L 使用 841 × 622 的视口和每版六个进程。Arco 使用 841 × 594 的视口和每版四个进程。每进程走两遍相同的 60 个位置。首次事件采第一遍，并同步等待 GPU。以下均为各进程结果的中位数。

| 模型和测量项 | 基线 | 本轮 |
|---|---:|---:|
| City-L 首次画线悬停 | 331.42 ms | 227.97 ms |
| City-L 首次拾取建表 | 281.20 ms | 175.02 ms |
| City-L 稳态事件中位数 | 14.95 ms | 15.18 ms |
| City-L 稳态事件 P95 | 19.97 ms | 19.48 ms |
| Arco 首次画线悬停 | 37.83 ms | 33.05 ms |
| Arco 首次拾取建表 | 12.33 ms | 7.52 ms |
| Arco 稳态事件中位数 | 14.02 ms | 14.08 ms |
| Arco 稳态事件 P95 | 25.04 ms | 26.20 ms |

City-L 和 Arco 的首次完整事件分别省时 31.2% 和 12.6%。模型打开时间的中位数分别为 0.47 → 0.50 秒和 0.43 → 0.44 秒。基准丢弃了回落到软件 OpenGL 的启动。

City-L、Arco 和启用延迟拾取的 City-XL 各 60 个位置的边线、所属组、吸附类型和坐标一致。City-XL 含 4,000 个延迟实例和 933,176 条固定边。另有 640 组坐标变换与原 NumPy 实现逐字节一致，25 组实例缓存对照覆盖首次生成、平移、旋转、镜像和退化缩放。

将实例变换接入必需的 Rust 加载接口后，City-L 又交换运行顺序复测两组。首次完整事件中位数为 387.33 → 223.99 ms，稳态中位数为 15.17 → 14.45 ms，60 个位置的拾取和吸附依然一致。

fast-anything 复剖析中，City-L 的稳态上下文构建每次约 4.94 ms。两遍共 120 次悬停触发了 1,080 次 `_face_any` 调用，其中包括从推理查询转给普通拾取的调用。下一轮测量重复的索引和射线准备。首次建表与稳态事件耗时分别记录。

Python 回归 833 项通过、3 项跳过。单独排除了 1 项在基线也因缺少 OpenSKP 而失败的导出测试。Rust 单测 11 项通过，本地模块更新后 `main.py --check` 通过。

### 画线悬停第四轮：启用原生射线检测

fast-anything 的 City-L 稳态剖析记录到每 60 次悬停调用 176 次射线检测。分段确认这些检测都在走 NumPy。Windows GNU 构建的点积校验使用库函数计算融合乘加，在抵消附近的舍入与射线内核使用的硬件 FMA 指令不同。校验在支持 FMA 的 x86-64 CPU 上改用同一条指令，本机 NumPy 2.5.5 的五组模式 `(28, 35, 24, 0, 0)` 全部匹配。启动样本逐位一致后立即启用 Rust。实时双跑通过原有的 `INGETRAZO_RAYS_SHADOW` 诊断项启用。

在 NVIDIA RTX PRO 6000 和 OpenGL 3.3.0 NVIDIA 591.86 下同期交替采样。City-L 为 331,124 面和 841 × 622 视口，三版各四个独立进程，每进程走两遍相同的 60 个位置并同步等待 GPU。

| City-L 完整悬停事件 | 第三轮前 `0cef7d6d` | 第三轮后 `ac0ff9eb` | 第四轮 | 两轮合计省时 |
|---|---:|---:|---:|---:|
| 首次事件 | 347.32 ms | 233.30 ms | 224.15 ms | 35.5% |
| 稳态中位数 | 15.37 ms | 15.33 ms | 13.88 ms | 9.7% |
| 稳态 P95 | 20.18 ms | 19.59 ms | 17.58 ms | 12.9% |
| 较慢一遍的 P95 | 23.93 ms | 24.18 ms | 21.34 ms | 10.8% |

本轮 City-L 稳态中位数省时 9.5%，最近两轮合计超过 8%。保留 64 次实时双跑的第一轮试验中，City-L 稳态中位数为 15.26 → 14.15 ms，较慢一遍的 P95 为 24.12 → 28.02 ms。最终版本在独立复测中将后者降到 21.34 ms。

Arco 的 841 × 594 视口各跑四个进程，稳态中位数为 15.36 → 13.10 ms，省时 14.7%。P95 为 28.24 → 20.60 ms。City-L、Arco 和启用延迟拾取的 City-XL 各 60 个位置的边线、所属组、吸附类型和坐标一致。三个模型都确认使用原生射线检测。City-XL 含 4,000 个延迟实例和 933,176 条固定边。

fast-anything 按同样的分段复剖析。City-L 一遍稳态悬停中的 176 次射线检测累计从 129.74 ms 降到 89.54 ms。吸附上下文构建的中位数仍约 5.33 ms。

Python 回归 898 项通过、3 项跳过，另排除基线已经因缺少 OpenSKP 而失败的导出测试。Rust 单测 11 项通过，本地模块更新后 `main.py --check` 通过。

### 画线悬停第五轮：仅收集射线命中面

以 `a86b52c3` 为基线。fast-anything 和分段剖析显示，City-L 一遍稳态悬停的 176 次射线检测在准备全量面距离数组上花约 58 ms，116 次取命中行另花约 17 ms。数组中的大多数面没有命中。

Rust 跨批次收集通过掩码的三角形命中，按原实体行号合并，并为每个面保留最近的有限距离。面拾取、组内推理、延迟实例参与时的最近面查询、活动剖切下的遮挡判断直接读取这些结果。供两种组内查询复用的结果仍以各自的掩码筛选。

实窗 A/B 使用 NVIDIA RTX PRO 6000 和 OpenGL 3.3.0 NVIDIA 591.86。City-L 为 331,124 面和 841 × 622 视口，两版各四个进程，每进程走两遍相同的 60 个位置并同步 GPU。

| City-L 完整悬停事件 | 基线 | 本轮 | 省时 |
|---|---:|---:|---:|
| 首次事件 | 223.62 ms | 222.28 ms | 0.6% |
| 稳态中位数 | 13.20 ms | 9.41 ms | 28.7% |
| 稳态 P95 | 17.70 ms | 12.60 ms | 28.8% |
| 较慢一遍的 P95 | 21.74 ms | 16.24 ms | 25.3% |

Arco 的 841 × 594 视口各跑四个进程，稳态中位数为 12.85 → 12.25 ms，P95 为 20.65 → 19.46 ms。City-L、Arco 和启用延迟拾取的 City-XL 各 60 个位置的边线、所属组、吸附类型和坐标一致。City-XL 的两版均有 4,000 个延迟实例和 933,176 条固定边。

最近两轮的三版同期复测各跑四个进程。City-L 稳态中位数从第四轮前的 14.57 ms 降到第四轮后的 13.13 ms，再降到本轮的 9.40 ms，两轮合计省时 35.5%，继续调优。

fast-anything 复剖析中，City-L 每遍 176 次射线检测累计耗时从 83.00 降到 19.62 ms。两遍共 232 次需要按面返回结果的查询平均命中 3.93 个面，最多 12 个。吸附上下文构建的中位数为 3.84 ms，稳态一遍的 104 次候选点批量遮挡检测累计约 69.85 ms。

Python 回归 1,279 项通过、4 项跳过，另排除基线已经因缺少 OpenSKP 而失败的导出测试。Rust 单测 11 项通过，本地模块更新后 `main.py --check` 通过。

### 画线悬停第六轮：遮挡批次的包围盒索引

以 `ba471bc9` 为基线。fast-anything 分段剖析中，City-L 一遍稳态悬停有 104 批遮挡检测。每批面对 1,456 个包围盒，通常只需对 1–4 个分块做三角形求交。原先的锥体筛选、包围盒求交和候选排序合计约 25.39 ms。

拾取索引现在缓存 Rust 包围盒树。分块多时，射线沿树查找在目标点之前能到达的包围盒。分块少时，保留原有的平行轴容差。Rust 按射线进入分块的距离排序，并返回各分块的原序射线编号。三角形命中判定和活动剖切的处理沿用原有算式。

City-L 三版在 NVIDIA RTX PRO 6000、OpenGL 3.3.0 NVIDIA 591.86 上同期交替运行各四个独立进程，视口 841 × 622。每个进程走两遍相同的 60 个位置并同步 GPU。

| City-L 完整悬停事件 | 第五轮前 `a86b52c3` | 第五轮后 `ba471bc9` | 第六轮 |
|---|---:|---:|---:|
| 首次事件 | 225.18 ms | 232.53 ms | 224.06 ms |
| 稳态中位数 | 13.06 ms | 9.76 ms | 8.41 ms |
| 稳态 P95 | 17.19 ms | 13.25 ms | 11.25 ms |
| 较慢一遍的 P95 | 22.10 ms | 19.76 ms | 15.81 ms |

本轮稳态中位数省时 13.8%，最近两轮合计省时 35.6%。首批独立 A/B 的稳态中位数为 9.07 → 8.04 ms，首次事件为 214.82 → 219.87 ms。

Arco 六组交替复测的稳态中位数为 11.90 → 12.12 ms，P95 为 19.03 → 19.47 ms。同进程用两个版本的 Rust 模块交替复放 Arco 的 416 批遮挡输入，各 12 遍，累计耗时的中位数为 64.13 → 63.07 ms。这些遮挡结果全部由已有的静态三角形索引直接返回。City-L、Arco 和启用延迟拾取的 City-XL 各 60 个吸附位置完全一致，分别核对了 104、416 和 170 批遮挡标志。City-XL 两版均有 4,000 个延迟实例和 933,176 条固定边。

City-L 复剖析的 104 次包围盒树查询累计约 1.66 ms，原先的筛选加排序约 25.39 ms。批量遮挡整体从约 70.91 降到 45.48 ms。包围盒树自身首次构建约 0.17 ms。

Python 回归 1,287 项通过、4 项跳过，另排除缺少 OpenSKP 的导出测试。少分块样例的裁剪数量断言调整为只检查树分支后，12 项包围盒专项复跑全部通过。Rust 单测 11 项通过，本地模块更新后 `main.py --check` 通过。

### 画线悬停第七轮：批量遮挡的射线输入

以 `8703c87c` 为基线。fast-anything 复测中，City-L 一遍稳态的 104 次方向和距离准备累计约 9.55 ms，158 次原生分块求交累计约 15.55 ms。固定输入同进程交替测量时，只去掉连续数组复制，求交累计耗时由 11.13 降到 9.62 ms。三版交替测量中，共享观察点的三角形预计算为 9.23 ms，直接读数组为 8.91 ms。

方向和距离准备复用 Rust 的 QVector3D 数值规则。Rust 直接读取连续三角形数据，跨步输入按逻辑行排列。分块求交按选中的射线行读取方向和距离，就地更新确定的最近命中，并把需要精确复核的行交给原有数值处理。固定 City-L 输入复放，104 次方向和距离准备为 2.15 → 0.34 ms，158 次选中射线的求交与结果写回为 10.99 → 8.82 ms。另验证了 240 组生成的分块输入和三种长度模式各 300 组输入，覆盖空数组、跨步、边界浮点和非有限值。

City-L 三版在 NVIDIA RTX PRO 6000、OpenGL 3.3.0 NVIDIA 591.86 上同期交替运行各六个独立进程，视口 841 × 622。每个进程走两遍相同的 60 个位置并同步 GPU。

| City-L 完整悬停事件 | 第六轮前 `ba471bc9` | 第六轮后 `8703c87c` | 第七轮 |
|---|---:|---:|---:|
| 稳态中位数 | 8.87 ms | 8.62 ms | 7.99 ms |
| 稳态 P95 | 12.79 ms | 11.28 ms | 10.84 ms |
| 较慢一遍的 P95 | 16.52 ms | 16.04 ms | 14.96 ms |
| 确认同步建表的首次事件 | 222.41 ms | 223.66 ms | 221.67 ms |

本轮稳态中位数省时 7.4%，最近两轮合计省时 9.9%。各版的首次事件使用确实在定时事件中建表的五个进程，稳态结果使用全部六个进程。

Arco 在 841 × 594 视口下各测六个进程，完整悬停的稳态中位数为 12.42 → 11.35 ms（省时 8.6%），P95 为 18.91 → 18.23 ms。其中一个基线进程在暂停后补测，去掉该配对时中位数为 12.40 → 11.35 ms。City-L、Arco、强制延迟拾取的 City-XL 各 60 个位置的悬停输出完全一致，分别核对了 104、416、170 批遮挡结果。City-XL 使用 4,000 个延迟实例和 933,176 条固定边，用于验证一致性。

City-L 改后再次用 fast-anything 剖析两遍画线悬停，累计耗时较高的应用路径包括推理获取（0.56 s）、吸附上下文构建（0.50 s）和候选边拾取（0.46 s）。这些调用互有包含，剖析数值包含工具开销。

Python 拾取、吸附、遮挡、实例和剖切回归通过 1,300 项，跳过 4 项。测试工具补正 pytest 对视口模块转发属性的临时替换，并排除缺少 OpenSKP 的导出用例 1 项。Rust 单测 11 项通过。更新本地 `.venv` 后，`main.py --check` 和直接从已安装模块运行的 5 项遮挡专项通过。

### 本次优化总结

从密集楼层删墙开始，先用三维筛选替换 T 接缝的 X 轴候选展开，并对重叠面配对做同样的筛选。随后将拆边候选、三角化、面朝向、射线和重叠面几何准备等热点交给 Rust，并复用撤销快照。此后用实际模型覆盖 IGZ 读写、首帧、结构树、面求交、OBJ/STL、矢量出图和画线悬停。下表为各自测试中同一模型、同一操作的中位数。

| 场景 | 比对耗时 | 省时 |
|---|---:|---:|
| 2,700 面密集楼层，后段完整 Delete 独立复测 | 60.31 → 36.10 ms | 40.1% |
| 8,193 面散面模型，单点编辑到首帧 | 426.76 → 295.35 ms | 30.8% |
| City-XL，打开到首帧（绘制准备批处理） | 1,624.8 → 1,195.3 ms | 26.4% |
| City-L，首次保存 IGZ | 355.41 → 130.32 ms | 63.3% |
| Pileta，与选择项求交 | 1,992.48 → 773.05 ms | 61.2% |
| City-L，首遍导出 OBJ | 16,412.37 → 10,700.92 ms | 34.8% |
| Pileta，首次单剖面轴测出图 | 560.88 → 111.93 ms | 80.0% |
| City-L，完整画线悬停最近两轮 | 8.87 → 7.99 ms | 9.9% |

删墙和局部编辑的原始测量见[建模优化验收](formo-blender-performance-candidates.md)。删墙验收核对了拆边顺序、拓扑、属性和撤销重做。文件与绘图验收在对应工作负载下逐字节对照，实窗验收还核对了帧缓冲、拾取或吸附结果。长墙推拉的面表差分原型留在独立工作树，实测主要耗时仍在重建。

按本次收尾范围，保留已验收的第七轮，暂停后续优化。
