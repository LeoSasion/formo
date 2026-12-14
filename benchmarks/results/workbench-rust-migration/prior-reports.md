# 既有性能测试与本次迁移

这是基线提交 `dd3ee084` 下 benchmarks/results 一级目录的 25 篇 Markdown 报告。下表的数字均来自原报告，各自的客户端、适配器、场景和版本不同。中间列只用于解释为何选择这条调用链，不能拿来和此次结果计算提升。

本轮在同一份输入与构建条件下从头配对复测。图形侧沿用原客户端，没有重跑表中的显卡和浏览器实验。关联负载仅标出同类问题，场景、版本和计时终点请分别查阅。

[本次复测](workloads.md) · [历史报告源文件摘要与行号](prior-reports.tsv) · [迁移路线图](../../../docs/workbench-rust-migration.md)

## 建模与编辑

| 历史记录 | 原报告的观察 | 本次取舍与复测 |
|---|---|---|
| [早期 0.5.9](../motor-rust.md) | 旧版 8,000 交点记录为 112 秒，包含焊接退化导致的回滚 | 用新用例拆开查询、切段与失败恢复。此次相交基准没有复建当时的完整旧场景<br>[meetgrid-512](workloads.md#m08) · [meetnearcmd-256](workloads.md#m08) |
| [旧面覆盖](../workbench-plane-coverage.md) | 1,025 个候选曾触发 1,050,632 次点测 | 保留先前的批量查询，在同一轮廓上复用三角形及归属索引<br>[line-64](workloads.md#m02) |
| [消除重叠](../workbench-heal-snapshot.md) | 1,024 面擦边的命令与快照中位数分别从 71.51、46.43 降至 41.49、22.96 毫秒 | 拆开看几何命令、回复和编码，检查删除后的邻面顺序<br>[grid-32](workloads.md#m02) · [deletestripe-96](workloads.md#m09) |
| [画线重建](../workbench-line-rebuild.md) | 4,096 面画线命令曾从 532.61 降到 290.61 毫秒 | 区分画线命令和推拉、擦边、画线各带历史的整段总时<br>[line-64](workloads.md#m02) · [grid-64](workloads.md#m02) |
| [快照垃圾回收](../workbench-snapshot-gc.md) | 4,096 面快照的中位回收耗时曾从 0.10 升到 19.11 毫秒 | 在记录完整耗时的同时独立追踪回收。区分预先回收、自然触发与实际回复<br>[历史恢复](archive-gc.tsv) · [尺寸回放](anchor-natural.tsv) |
| [通信与预览](../workbench-modeling.md) | 68 组中移动单组，HTTP 正文从 4,575,977 降至 9,818 字节 | 保留局部回复和原协议，分别测生产请求头与诊断头<br>[回环 HTTP](http.tsv) |
| [全组移动](../workbench-group-translation.md) | 68 组桌面确认中位数曾从 211.13 降至 45.95 毫秒，确认正文 1,472 字节 | 保留确认条件，验证完整回复、位姿与普通移动的区分<br>[回环 HTTP](http.tsv) · [客户端解码](client-decode.tsv) |
| [历史回归](../workbench-regressions.md) | 三版对照中桌面大型全组确认中位数为 294.22、283.14、203.83 毫秒 | 沿用同配置交错顺序。客户端忙状态、HTTP 完成与命令耗时有不同终点<br>[回环 HTTP](http.tsv) |
| [连接开销](../workbench-settled.md) | 在新建连接的三组移动测量中，连接耗时中位数由 6.79 增到 14.10 毫秒 | 不从一个回环 HTTP 耗时直接推断内核占比，另看本地命令和快照<br>[回环 HTTP](http.tsv) · [grid-32](workloads.md#m02) |

## 打开、协议与内存

| 历史记录 | 原报告的观察 | 本次取舍与复测 |
|---|---|---|
| [服务端首快照](../workbench-server-first-snapshot.md) | 旧版 18 个进程的快照中位数为 172.36 毫秒，编码为 54.84 毫秒 | 分别优化首次物化、轮廓与编码，保留新进程开档测量<br>[wallsv3-64](workloads.md#m01) · [deck-5000](workloads.md#m01) |
| [真实客户端规模](../workbench-scene-scale-real-baseline.md) | RTX Web 的 10 万独立小网格单次首帧为 21.82 秒 | 保留独立、少量大组、多层和共享四种布局。这里复查服务端<br>[smallv3-10000](workloads.md#m01) · [multilevelv3-5000](workloads.md#m01) |
| [独立小网格](../workbench-small-mesh-cold.md) | 历史交付桌面与 Web 首帧中位数分别为 20.80、20.06 秒 | 相同规模验证上传、解析、首快照和编码，不计 GPU<br>[十万组响应](scale.tsv) · [服务端内存](deck-memory.tsv) |
| [共享原型协议](../workbench-shared-prototype-snapshot.md) | 10 万共享实例正文从 157,213,435 降至 66,855,155 字节 | 独立记录共享实例的响应体和原型展开结果<br>[十万组响应](scale.tsv) · [客户端解码](client-decode.tsv) |
| [原型位姿](../workbench-shared-prototype-pose.md) | 原有的一万例全组确认取消 32,000,000 字节的世界坐标位姿基准副本 | 保留确认与补丁规则，核查原型和位姿展开次序<br>[回环 HTTP](http.tsv) · [客户端解码](client-decode.tsv) |
| [启动内存](../workbench-startup-memory.md) | 上次三个冷进程的桌面工作集因版本而异，交付候选为 133.96 MiB | 另测服务进程的打开前后占用，不能据此推断桌面显存<br>[服务端内存](deck-memory.tsv) |

## 客户端与平台边界

| 历史记录 | 原报告的观察 | 本次取舍与复测 |
|---|---|---|
| [离屏规模](../workbench-scene-scale-baseline.md) | 10 万小网格 WARP 模型 pass 中位数 140.053 毫秒 | 保留为软件渲染基线。无本轮硬件结论 |
| [场景基础设施](../workbench-scene-infrastructure.md) | 10 万共享实例的首帧几何写入从 53,611,336 降至 27,211,648 字节 | 服务端按相同几何验证协议。显卡上的写入仍由视口管理<br>[客户端解码](client-decode.tsv) |
| [面拾取](../workbench-scene-picking.md) | 原序块层级把指定的 CPU 合成射线总时从 7,322.27 降至 4,633.80 毫秒 | 客户端的面拾取与服务端校验编辑权限分开。后者只按命中检查<br>[targetcold-64](workloads.md#m04) · [targets-64](workloads.md#m04) |
| [共享面缓冲](../workbench-shared-prototype-gpu.md) | 10 万共享实例就绪到首帧中位数曾由 124.10 降至 90.50 毫秒 | 检查服务端可复用的原型和顺序，保持 GPU 资源策略<br>[客户端解码](client-decode.tsv) |
| [视锥剔除](../workbench-frustum.md) | 历史两轮桌面与 Web 模型 pass 收益仅 0.48% 与 0.14% | 沿用原绘制路径，不将该实验计入迁移收益 |
| [会话并行](../workbench-web-session-parallel.md) | 历史 Web 导航到首次拖动减少 12.88% | 保留会话请求和设备初始化重叠的时序 |
| [响应与绘制](../workbench-web-response-to-paint.md) | 回复投递到消费帧开始由 147.30 降至 0.20 毫秒 | 本次服务端回复和 Rust 解码验证都不测浏览器帧队列<br>[客户端解码](client-decode.tsv) |
| [浏览器载模](../workbench-web-model-open.md) | 历史 16 对冷启动首帧中位数由 885.50 降至 844.25 毫秒 | 只在相同模型、相同请求范围内比较本次打开耗时<br>[wallsv3-64](workloads.md#m01) |
| [首帧与单组移动](../workbench-web-first-paint.md) | 20 个新进程复测的单组移动 P95 由 246.20 降到 227.80 毫秒 | 单列首次和连续请求，报告 P95 和配对方向<br>[回环 HTTP](http.tsv) |
| [悬停尾延迟](../workbench-web-hover-tail.md) | 原先 2.00 到 2.20 毫秒的回调 P95 差异未定位到可修复路径 | 不把悬停和拾取的变化归到服务端建模命令 |
