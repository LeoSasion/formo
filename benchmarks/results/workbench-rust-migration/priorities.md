# 下一步迁移优先级

覆盖 [62 个功能组](domains.md)与其全部 [212 个入口](ownership.tsv)。已完成的工作按[批次](README.md)记录。这里评估余下的计算、数据传递和状态管理，新算法优先放入现有 `formo_core`。

**收益**按剩余工作能影响的规模和路径估计。高代表跨命令复用、成批处理或可减少整份网格的重复装配，中代表特定场景可获益，低代表数据很少或已有成熟路径。**风险**从局部格式处理、可对照的只读输出、写回有序几何到改动共享身份或历史逐级增加。两者均为代码审查判断。

**排序**先选高收益且风险低或中的操作。高收益且风险高或很高的操作，以及中收益且风险低或中的操作进第二档。第三档是中收益且高风险的操作。低收益留到最后。同档先看收益，再看风险，相同条件下沿用审计顺序。

**读表**每行最多列两个相关的[负载](workloads.md)，另有九个功能组链接至[独立补测](extra-actions.md)。括号内是该场景的原版 → 末版中位毫秒数和另行采集的 Python → Rust 调用数。相关场景可能只经过同一段算法，例如文字预览与文字提交。补测只列服务端响应中位数，不含系统剪贴板和渲染。相关场景的耗时不能当成下一轮可节省的时间。观测数来自[运行记录](dispatch-trace.tsv)，不能推断使用频率。

重新启动优化前先确认有新的输入、算法或工作范围。每次都要另测改动的调用链，并复核几何、失败回滚和撤销重做。已触发两轮节省不足 8% 的功能保留验收版本，不沿同一路径继续微调。

[机器可读表](priorities.tsv) · [调用开销](flow-costs.md) · [返回迁移路线图](../../../docs/workbench-rust-migration.md)

## P1 · 先做共用的只读计算和输出

| 功能组 | 收益 / 风险 | 下一步与风险依据 | 相关场景（毫秒，调用次数） | 观测 / 入口 |
|---|---|---|---|---:|
| [剖面与剖切盒](../../../scripts/workbench_annotations.py)<br>命令 · 部分 | 高 / 中 | 保留双面材质与可见性。剖切、排线与图纸可共用只读几何，需核对剖面缓存失效。 | [section-32](workloads.md#m25)（28.054 → 15.843，35 → 6）<br>[pochehatch-10](workloads.md#m25)（26.154 → 2.637，1 → 102） | 11 / 11 |
| [快照与命令入口](../../../scripts/formo_workbench.py)<br>会话 action · 部分 | 高 / 中 | 将本次修订内重复编码和列表装配作为下一步依据。完整回复内多次装配相同几何，协议和索引必须逐字节验证。 | [smallv3-10000](workloads.md#m01)（1724.140 → 687.101，30,004 → 50,007）<br>[grid-64](workloads.md#m02)（2113.003 → 1196.093，17 → 343） | 2 / 2 |
| [模型导出](../../../scripts/workbench_exchange.py)<br>会话 action · 部分 | 高 / 中 | 浮点格式化与宿主资源写出按完整负载取舍。文件写出仍需组织有序角属性、单位和外部资源。 | [exportglb-96](workloads.md#m15)（294.899 → 81.879，0 → 5）<br>[exportdae-96](workloads.md#m15)（187.385 → 62.553，0 → 6） | 3 / 3 |
| [矢量图](../../../scripts/workbench_vector.py)<br>会话 action · 部分 | 高 / 中 | 保留进度回调与输出次序。透视、材质和遮挡会重复取几何，要求矢量顺序及投影稳定。 | [ink-16](workloads.md#m27)（44.689 → 31.173，2 → 2）<br>[weavepersp-13](workloads.md#m27)（38.654 → 23.469，2 → 1,355） | 1 / 1 |

## P2 · 在独立验收下推进

| 功能组 | 收益 / 风险 | 下一步与风险依据 | 相关场景（毫秒，调用次数） | 观测 / 入口 |
|---|---|---|---|---:|
| [平面轮廓与绘制](../../../core/edits.py)<br>命令 · 部分 | 高 / 高 | 一起传递边界索引和环，核对共享边及用户分缝。批量写回能减少环和点的临时对象，顶点身份和分割线必须稳定。 | [line-64](workloads.md#m02)（404.226 → 242.420，4 → 287）<br>[drawmake-32](workloads.md#m08)（100.531 → 55.150，1 → 2,116） | 7 / 7 |
| [擦除与删除](../../../core/mesh.py)<br>命令 · 部分 | 高 / 高 | 相邻面与边的移除顺序必须稳定。可减少重建整组的次数，删除结果牵涉引用和重做。 | [deletestripe-96](workloads.md#m09)（251.323 → 43.483，1 → 3）<br>[deleteblock-96](workloads.md#m09)（954.049 → 76.064，9,266 → 9,268） | 2 / 2 |
| [拉伸与推拉](../../../tools/pushpull.py)<br>命令 · 部分 | 高 / 高 | 保留底面、近共面、穿墙和撤销逐例比较。多个步骤使用同一轮廓，穿墙和折叠限制必须一致。 | [pushcap-512](workloads.md#m12)（1265.628 → 34.724，14 → 525）<br>[pushdrop-256](workloads.md#m12)（347.333 → 31.879，14 → 272） | 2 / 2 |
| [变换](../../../core/history.py)<br>命令 · 部分 | 高 / 高 | 只对连续数据移交变换，保留对象绑定。可复用批量位移状态，需保留镜像绕向及焊点次序。 | [shiftwhole-96](workloads.md#m07)（11.420 → 9.422，0 → 50）<br>[turnwhole-64](workloads.md#m07)（32.611 → 24.164，0 → 23） | 5 / 5 |
| [工程载入与保存](../../../formats/igz.py)<br>会话 action · 部分 | 高 / 高 | 原有历史格式、资源和异常路径须能重开。大量小组和资源表都需要多次转换，格式兼容风险较高。 | [deck-5000](workloads.md#m01)（812.152 → 321.465，15,003 → 25,006）<br>[savemany-5000](workloads.md#m11)（270.705 → 95.600，10,000 → 15,001） | 3 / 3 |
| [导入](../../../scripts/workbench_imports.py)<br>会话 action · 部分 | 高 / 高 | 保留第三方格式库、伴随文件处理和取消。多格式可复用有序网格装配，文件单位、材质和坏数据处理不同。 | [stl-256](workloads.md#m03)（1047.541 → 216.588，0 → 96）<br>[skppacked-128](workloads.md#m03)（142.687 → 66.816，0 → 29） | 4 / 4 |
| [渲染快照](../../../scripts/formo_workbench.py)<br>会话 action · 部分 | 高 / 高 | 按修订复用可见网格。可按已保存的视图复用只读几何。视图可见性与当前编辑上下文不能混用。 | [render-scene](extra-actions.md)（35.589 → 34.404，服务端） | 1 / 1 |
| [组件与组](../../../core/group.py)<br>命令 · 部分 | 高 / 很高 | 先稳定组件间共享身份及撤销重做再动所有权。同一模型复用定义和几何，但拆组会改变父子关系与对象身份。 | [bundlecommit-31](workloads.md#m06)（52.562 → 14.954，0 → 8）<br>[unpackcycle-23](workloads.md#m06)（39.869 → 18.565，0 → 4） | 9 / 9 |
| [文档与历史](../../../core/history.py)<br>命令 · 部分 | 高 / 很高 | 撤销栈仍由服务端持有。按命令迁入可重放变更集。可减少网格和历史的重复表示，必须保持失败重试和引用身份。 | [archivecycle-56](workloads.md#m31)（23.061 → 17.232，0 → 3）<br>[handoffcycle-42](workloads.md#m31)（14.179 → 13.334，0 → 14） | 4 / 4 |
| [地理定位](../../../scripts/workbench_site.py)<br>命令 · 部分 | 中 / 中 | 避免本地向量和地理坐标的重复往返。共享投影计算有价值，文档仍须持有原始测点及精度。 | [sitesurvey-1000](workloads.md#m34)（13.356 → 7.225，0 → 1,000）<br>[siteutm-768](workloads.md#m34)（12.821 → 2.881，0 → 768） | 5 / 5 |
| [照片匹配](../../../scripts/workbench_photo.py)<br>命令 · 部分 | 中 / 中 | 吸附前后共享镜头基底，变化的控制点需重新定位。可按控制点增量复用标定，镜头重置要使相关结果失效。 | [photofit-1536](workloads.md#m37)（11.513 → 15.844，0 → 3,072）<br>[photowiresnap-128](workloads.md#m37)（6.585 → 4.991，0 → 384） | 1 / 1 |
| [图纸](../../../scripts/workbench_sheets.py)<br>命令 · 部分 | 中 / 中 | 保持单位、自动编号和文字编辑。图纸格点和尺寸计算能复用，页码及引用由文档管理。 | [papermeasure-3072](workloads.md#m32)（58.010 → 25.358，0 → 3,840）<br>[paperplace-24](workloads.md#m32)（7.422 → 0.169，0 → 1） | 10 / 10 |
| [材质、样式与贴图](../../../scripts/workbench_materials.py)<br>会话 action · 部分 | 中 / 中 | 按文件内容与资源引用管理失效。采样和缩放结果可按内容复用，读取路径和失效仍要检查。 | [palette-192](workloads.md#m41)（74.436 → 21.548，0 → 18）<br>[cutouts-96](workloads.md#m41)（48.180 → 6.337，0 → 96） | 5 / 5 |
| [地形](../../../scripts/workbench_terrain.py)<br>会话 action · 部分 | 中 / 中 | 同时验证稀疏与密集的测线。只读高程与沿线投影可批量计算，误差影响剖面。 | [graderead-100](workloads.md#m35)（8.489 → 0.669，0 → 2）<br>[gradeheight-1024](workloads.md#m35)（20.354 → 19.420，0 → 0） | 3 / 3 |
| [组件查询与预览](../../../scripts/workbench_components.py)<br>会话 action · 部分 | 中 / 中 | 索引、部件读取和缩略图存储由服务端管理。首次内置组件预览需读取、居中并发布几何，延迟共享必须保留落点与材质。 | [component-preview](extra-actions.md)（85.614 → 76.855，服务端）<br>[tinycopy-4](workloads.md#m06)（24.480 → 11.500，0 → 128） | 4 / 4 |
| [文字实体](../../../scripts/workbench_solid_text.py)<br>会话 action · 部分 | 中 / 中 | 字体发现与宿主依赖保留。字形轮廓和三角化可成批传递，保留字库错误信息。 | [textpreview-4](workloads.md#m23)（96.793 → 42.732，0 → 48） | 2 / 2 |
| [动画计划](../../../scripts/formo_workbench.py)<br>会话 action · 尚未 | 中 / 中 | 复用已有相机数据并保留输出次序。连续镜头可复用时间采样，场景切换点和视图插值不可改变。 | [tour-48](workloads.md#m36)（32.763 → 19.255，0 → 0）<br>[tourmany-600](workloads.md#m36)（32.281 → 15.089，0 → 0） | 1 / 1 |
| [场地数据](../../../scripts/workbench_site.py)<br>会话 action · 部分 | 中 / 中 | 地图服务、网络、凭据由宿主负责。场地数据与地形剖面同源，修改后要同时更新视图和导出。 | [gradecycle-100](workloads.md#m35)（26.283 → 1.124，0 → 2）<br>[sitesnapshot-384](workloads.md#m34)（3.411 → 1.174，0 → 387） | 4 / 4 |
| [实体诊断](../../../scripts/workbench_solid_inspector.py)<br>会话 action · 部分 | 中 / 中 | 批量处理多壳，保留问题对象定位。只读检测可以共享拓扑，报告需定位到原面。 | [inspect-16](workloads.md#m22)（48.741 → 12.164，1 → 261） | 1 / 1 |
| [路径跟随预览](../../../scripts/workbench_followme.py)<br>会话 action · 部分 | 中 / 中 | 预览和正式提交复用相同数值规则。预览沿路径反复生成，端点与局部朝向须和提交一致。 | [followpreviewarc-256](workloads.md#m18)（39.862 → 8.764，0 → 2） | 1 / 1 |
| [倒角预览](../../../scripts/formo_workbench.py)<br>会话 action · 部分 | 中 / 中 | 用冷启动和连续编辑分别检查。预览可共享曲线和候选边，不能更改最终半径限制。 | [bevelpatch-8](workloads.md#m21)（25.795 → 15.091，0 → 8） | 1 / 1 |
| [闭壳验证](../../../scripts/workbench_solids.py)<br>会话 action · 部分 | 中 / 中 | 保持验证失败时不修改输入。壳体与绕向可以合并读取，接缝及退化面需逐例对照。 | [bimshell-10](workloads.md#m16)（18.482 → 6.719，0 → 3） | 1 / 1 |
| [图纸](../../../scripts/workbench_sheets.py)<br>会话 action · 部分 | 中 / 中 | 打印、格式库与系统能力由宿主管理。场景引用、尺寸和样式有共享机会，注意视图更新与页签关系。 | [paperwire-512](workloads.md#m32)（9.823 → 4.615，0 → 643）<br>[papermixed-640](workloads.md#m32)（10.370 → 7.936，0 → 266） | 5 / 5 |
| [照片匹配](../../../scripts/workbench_photo.py)<br>会话 action · 部分 | 中 / 中 | 保留图像读取和 EXIF 解释。区分首次求解和刷新，缓存必须随照片或控制点更新。 | [camerareply-192](workloads.md#m37)（7.428 → 0.732，0 → 0）<br>[camerareplycold-96](workloads.md#m37)（3.816 → 3.849，0 → 195） | 3 / 3 |
| [纹理位置](../../../scripts/workbench_texture_position.py)<br>会话 action · 部分 | 中 / 中 | 保留钉点输入、尺寸与图片资源。同一变换能批量处理钉点，世界坐标与局部坐标必须可逆。 | [pinmap-48](workloads.md#m40)（19.280 → 9.028，0 → 4,609）<br>[pinworld-34](workloads.md#m40)（61.702 → 20.548，0 → 2,315） | 1 / 1 |

## P3 · 先限制写入范围和回滚风险

| 功能组 | 收益 / 风险 | 下一步与风险依据 | 相关场景（毫秒，调用次数） | 观测 / 入口 |
|---|---|---|---|---:|
| [组内编辑与选择](../../../core/scene.py)<br>命令 · 部分 | 中 / 高 | 先把组内外可编辑判定的结果复用于同一修订。权限来自活动组和图层，过期索引会选中不可编辑对象。 | [targetcold-64](workloads.md#m04)（12.828 → 0.503，0 → 0）<br>[targets-64](workloads.md#m04)（12.448 → 0.201，0 → 0） | 5 / 5 |
| [轴与真北](../../../core/group.py)<br>命令 · 部分 | 中 / 高 | 保留镜像、公用定义与组轴的联动。换轴的处理与服务端快照分别计时。跨实例修改坐标系需保持所有副本的位置和连接。 | [change_axes](extra-actions.md)（37.046 → 26.989，服务端） | 2 / 2 |
| [跟随路径](../../../scripts/workbench_followme.py)<br>命令 · 部分 | 中 / 高 | 先验证有孔与急弯轮廓的属性和顺序。首尾及内孔的顶点顺序决定侧壁方向和材质。 | [followtorus-64](workloads.md#m18)（65.202 → 41.040，20 → 11）<br>[followlathe-32](workloads.md#m18)（23.308 → 18.279，14 → 11） | 1 / 1 |
| [轮廓偏移](../../../tools/offset.py)<br>命令 · 部分 | 中 / 高 | 按一份轮廓共用局部坐标。尖角、共边和反向内环可能改变区域。 | [offsetannulus-256](workloads.md#m08)（63.610 → 21.727，9 → 1,038）<br>[fillinner-256](workloads.md#m08)（32.985 → 14.006，7 → 1,039） | 1 / 1 |
| [倒角](../../../core/fillet.py)<br>命令 · 部分 | 中 / 高 | 用冷提交与连续预览两个场景分别验收。改变接缝次序可能让原面丢失或误合并。 | [bevelcached-24](workloads.md#m21)（281.008 → 10.171，0 → 5）<br>[bevelpatch-8](workloads.md#m21)（25.795 → 15.091，0 → 8） | 1 / 1 |
| [材质与纹理](../../../scripts/workbench_materials.py)<br>命令 · 部分 | 中 / 高 | 图像字节整批传入。文档端保留有序登记与失败恢复。贴图可以共享运算，写入必须同时保护材质库、层和所有引用。 | [recoat-384](workloads.md#m26)（3.845 → 0.716，0 → 1）<br>[lacquer-12](workloads.md#m40)（181.133 → 14.047，0 → 2） | 4 / 4 |
| [曲线与边](../../../core/curve_segments.py)<br>命令 · 部分 | 中 / 高 | 保留分段身份与编辑前后历史。重分段需保留用户接缝和历史中的旧边。 | [reseggrid-64](workloads.md#m13)（547.823 → 22.598，0 → 260）<br>[tagcircle-512](workloads.md#m13)（251.884 → 38.856，7 → 2,575） | 3 / 3 |
| [文字实体](../../../scripts/workbench_solid_text.py)<br>命令 · 部分 | 中 / 高 | 保留字体读取与缺字反馈。文字落位可复用预览网格，仍需核查缺字、内环和分字对象。 | [solid_text_place](extra-actions.md)（24.837 → 17.523，服务端）<br>[textpreview-4](workloads.md#m23)（96.793 → 42.732，0 → 48） | 2 / 2 |
| [地形](../../../scripts/workbench_terrain.py)<br>命令 · 部分 | 中 / 高 | 按地形修订复用采样索引。修改相邻高程会改变多处地形及撤销状态。 | [landstamp-28](workloads.md#m14)（61.469 → 24.902，0 → 132）<br>[landrise-52](workloads.md#m14)（22.096 → 17.608，0 → 12） | 11 / 11 |
| [尺寸和标注](../../../scripts/workbench_annotations.py)<br>命令 · 部分 | 中 / 高 | 独立原型与高度共享场景分开测量。共享与独立网格差异大，必须防止锚点移到相邻顶点。 | [anchoradd-3400](workloads.md#m29)（40.585 → 12.968，0 → 7）<br>[anchoradddistinct-800](workloads.md#m29)（8.515 → 10.837，0 → 1,601） | 9 / 9 |
| [图层](../../../core/layers.py)<br>命令 · 部分 | 中 / 高 | 区分设置与绘制，保持已有对象归属。归层和可见性查询可批量处理，激活层与创建对象有明确先后。 | [layerline-32](workloads.md#m10)（144.235 → 75.154，12 → 1,195）<br>[guardlayeractivecolor-56](workloads.md#m10)（312.683 → 0.153，0 → 0） | 7 / 7 |
| [实体诊断](../../../scripts/workbench_solid_inspector.py)<br>命令 · 部分 | 中 / 高 | 继续以实际修复后拓扑和历史验收。诊断与自动修复须分开，修复会改变拓扑。 | [inspect-16](workloads.md#m22)（48.741 → 12.164，1 → 261） | 1 / 1 |
| [剪贴板](../../../scripts/formo_workbench.py)<br>命令 · 部分 | 中 / 高 | 保留宿主剪贴板及粘贴后的身份映射。文档内部粘贴按面计时，跨文档资源与系统剪贴板仍由宿主管理。 | [paste](extra-actions.md)（45.163 → 39.089，服务端）<br>[handoffcopy-38](workloads.md#m31)（10.853 → 8.364，0 → 8） | 4 / 4 |
| [BIM 查询和导出](../../../scripts/workbench_bim.py)<br>会话 action · 部分 | 中 / 高 | 由 IfcOpenShell 创建与验证实体。共享实体可复用几何，属性关联与坐标必须通过 IFC 回读。 | [bimcold-16](workloads.md#m16)（57.748 → 9.881，0 → 513）<br>[bimifc-10](workloads.md#m16)（44.081 → 20.165，0 → 300） | 2 / 2 |
| [粘贴预览](../../../scripts/formo_workbench.py)<br>会话 action · 部分 | 中 / 高 | 先复用已确认的组件几何。复制多面后可复用轮廓。坐标参照、重复边和预览上限必须保持。 | [paste-preview](extra-actions.md)（2.993 → 3.190，服务端）<br>[handoffcopy-38](workloads.md#m31)（10.853 → 8.364，0 → 8） | 1 / 1 |
| [布尔实体](../../../core/solids.py)<br>命令 · 部分 | 中 / 很高 | 避免从求解器输出还原多份临时列表。交集计算已有原生库，剩余成本要分开测算表面归属与装配。 | [solidcut-256](workloads.md#m17)（85.805 → 26.853，0 → 284）<br>[solidplaced-64](workloads.md#m17)（59.525 → 26.513，0 → 644） | 1 / 1 |
| [开洞](../../../scripts/workbench_entities.py)<br>命令 · 部分 | 中 / 很高 | 持久标识和跨墙重建先保持在文档。多面墙体开洞易破坏原有封闭体和后续回滚。 | [opening-256](workloads.md#m24)（210.230 → 101.779，7,221 → 105） | 1 / 1 |

## P4 · 低收益，保留现有路径

| 功能组 | 收益 / 风险 | 下一步与风险依据 | 相关场景（毫秒，调用次数） | 观测 / 入口 |
|---|---|---|---|---:|
| [样式与水印](../../../scripts/workbench_appearance.py)<br>命令 · 尚未 | 低 / 低 | 元数据操作避免复制网格。展示记录已按标量精简，保留编辑项独立副本。 | [marksmetatiny-256](workloads.md#m42)（9.806 → 6.618，0 → 0）<br>[lookactiveloop-144](workloads.md#m42)（74.327 → 0.299，0 → 0） | 6 / 6 |
| [图层图案](../../../scripts/workbench_drafting.py)<br>会话 action · 部分 | 低 / 低 | 同次回复共享图案几何。图案与色样已经复用，缓存不能泄漏可变记录。 | [markinkswatch-256](workloads.md#m38)（100.644 → 7.742，0 → 8）<br>[markinksnap-128](workloads.md#m38)（50.078 → 2.058，0 → 11） | 1 / 1 |
| [单位](../../../scripts/formo_workbench.py)<br>会话 action · 部分 | 低 / 低 | 保留项目单位规则和本地化字符串。英寸分数逐条调用，先核对常用刻度重复次数。保留进位、舍入和本地化规则。 | [lengthfraction-8192](workloads.md#m33)（16.024 → 4.812，0 → 8,192）<br>[lengthsheet-1536](workloads.md#m33)（29.758 → 12.830，0 → 3,072） | 3 / 3 |
| [辅助线与捕捉设置](../../../scripts/formo_workbench.py)<br>命令 · 尚未 | 低 / 中 | 优先控制快照大小，保持参考线自动归层。改动轻，载荷主要来自随后发布的几何。 | [guideactive-64](workloads.md#m20)（172.511 → 0.134，0 → 0）<br>[guidefull-32](workloads.md#m20)（70.405 → 15.850，1 → 2） | 4 / 4 |
| [BIM 标签](../../../scripts/workbench_bim.py)<br>命令 · 部分 | 低 / 中 | 优先避免反复解析同一批标签目标。重复读标签的收益有限，不能改变实例和定义的关联。 | [bimedit-16](workloads.md#m16)（75.652 → 9.885，0 → 513） | 3 / 3 |
| [交付与对象属性](../../../scripts/workbench_delivery.py)<br>命令 · 尚未 | 低 / 中 | 继续复用已有计量结果。项目字段校验与写入在服务端完成，单独核对百层工程。图纸与外部文件打包另计。 | [delivery_project_set](extra-actions.md)（1.650 → 1.698，服务端） | 2 / 2 |
| [场景与动画](../../../scripts/formo_workbench.py)<br>命令 · 部分 | 低 / 中 | 失效限定到变化的文件夹或相机。排序计算已复用，场景名称和目录循环仍需验证。 | [treeset-160](workloads.md#m39)（20.645 → 1.235，0 → 4）<br>[treesetmove-36](workloads.md#m39)（36.308 → 0.236，0 → 1） | 11 / 11 |
| [单位](../../../scripts/formo_workbench.py)<br>命令 · 尚未 | 低 / 中 | 不把轻量设置推到跨语言接口。分数英寸由 Rust 逐条求商和约分，单位设置与输入规则仍归文档。 | [lengthfraction-8192](workloads.md#m33)（16.024 → 4.812，0 → 8,192） | 1 / 1 |
| [模型及实体信息](../../../scripts/workbench_entities.py)<br>会话 action · 部分 | 低 / 中 | 避免每项属性重复读取同一对象。批量属性查询可复用同一份对象清单，权限和字段仍在服务端校验。 | [entity-properties](extra-actions.md)（1.704 → 1.415，服务端）<br>[bimcold-16](workloads.md#m16)（57.748 → 9.881，0 → 513） | 2 / 2 |
| [曲线预览](../../../scripts/formo_workbench.py)<br>会话 action · 部分 | 低 / 中 | 预览和正式命令保留相同分段规则。小查询跨语言占比较高，优先复用已有曲线摘要。 | [curveinfo-512](workloads.md#m13)（240.562 → 1.496，0 → 2） | 1 / 1 |
| [对象树](../../../scripts/workbench_entities.py)<br>命令 · 尚未 | 低 / 高 | 按请求核对权限，避免整树重复遍历。批量命名可共用索引。名称、权限和重挂规则由文档维护。 | [object_batch_rename](extra-actions.md)（7.958 → 3.525，服务端）<br>[targets-64](workloads.md#m04)（12.448 → 0.201，0 → 0） | 7 / 7 |

## 保留 · 保留宿主适配

| 功能组 | 收益 / 风险 | 下一步与风险依据 | 相关场景（毫秒，调用次数） | 观测 / 入口 |
|---|---|---|---|---:|
| [渲染设置](../../../scripts/workbench_blender.py)<br>命令 · 保留适配 | 保留 / 高 | 仅在独立数值热点有实测收益后考虑拆出。需要宿主和渲染器完成任务交接。 | — | 1 / 1 |
| [会话管理](../../../scripts/formo_workbench.py)<br>会话 action · 保留适配 | 保留 / 高 | 保留会话协议与所有权。会话、心跳及生命周期受服务进程约束。 | — | 3 / 3 |
| [交付](../../../scripts/workbench_delivery.py)<br>会话 action · 保留适配 | 保留 / 高 | 保持现有文件格式。打包、文件访问与外部工具依赖平台。 | — | 3 / 3 |
| [场景与 Blender](../../../scripts/workbench_blender.py)<br>会话 action · 保留适配 | 保留 / 高 | 继续用宿主接口。第三方任务调用不等于渲染计算，宿主交接需保留。 | — | 3 / 3 |
| [自动化与扩展](../../../scripts/formo_workbench.py)<br>会话 action · 保留适配 | 保留 / 很高 | 维持宿主 ABI 与用户脚本兼容。宿主脚本和插件可以改变文档，保留现有入口及生命周期。 | — | 3 / 3 |
