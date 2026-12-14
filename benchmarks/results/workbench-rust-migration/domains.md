# 工作台服务端功能归属

从[迁移路线图](../../../docs/workbench-rust-migration.md)进入这里，可以按功能找分派名称和服务端模块。下表涵盖 144 个命令和 68 个会话动作。分组依据来自服务端分派与实现。运行记录来自工作台相关测试、命令回放和服务适配测试。

补充回放覆盖剖面框的显隐、撤销和重做。桌面专用动作在隔离的内存服务上核验。控制台只读取空模型的面数，助手只停止空队列，交付和 Blender 只读预置文件并核对状态与返回字节。没有请求模型服务或渲染。每条入口至少出现一次正常返回，不代表所有分支或依赖已运行。[十次回复的两版摘要](extra-routes.json) · [另行验证的真实交付包](runtime-checks.md)。

**部分**表示组内至少一项计算由 Rust 提供，整个功能仍需要服务端状态。**尚未**表示主职责仍在 Python，例如维护活动层、样式、单位设置或动画帧。**保留适配**表示当前依赖宿主或外部服务，继续维持适配接口。完整的原生子算法与客户端职责见路线图。

每项列出有观测的分派数和总数。命令和动作依赖同一份服务记录，不能相加当成用户请求量。所有权来自代码审查，调用次数受测试输入影响。应答快照中的一次原生调用不能证明处理该命令的算法已经迁移。

[按入口查职责与原生符号](ownership.tsv) · [按组下载表格](domains.tsv) · [调用链](dispatch-paths.tsv) · [原生调用位置](native-trace.tsv) · [计时及调用计数](workloads.md)

## 建模和文档命令

| 功能和入口 | 整组进度与计算边界 | 服务端职责 | 后续取舍 | 观测 / 总数 |
|---|---|---|---|---:|
| [组内编辑与选择](../../../core/scene.py)<br><code>enter_group</code> <code>leave_group</code> <code>leave_all_groups</code> <code>outliner_pick_group</code> <code>selection_expand</code> | **部分**<br>入组所需几何规划与可绘轮廓。对象身份和权限在服务端 | 按当前上下文校验对象、切换编辑层级并管理选择 | 先把组内外可编辑判定的结果复用于同一修订 | 5 / 5 |
| [平面轮廓与绘制](../../../core/edits.py)<br><code>rectangle</code> <code>rotated_rectangle</code> <code>line</code> <code>circle</code> <code>polygon</code> <code>arc3</code> <code>draw_curve</code> | **部分**<br>线段相交、环追踪、覆盖与属性来源、三角化 | 管理画线拆边、属性继承、形状参数和落图 | 一起传递边界索引和环，核对共享边及用户分缝 | 7 / 7 |
| [辅助线与捕捉设置](../../../scripts/formo_workbench.py)<br><code>guide_circle</code> <code>guide_point</code> <code>guide_line</code> <code>modeling_aids</code> | **尚未**<br>设置、参考线和历史仍由服务端执行。捕捉几何另有原生查询 | 保存参考点、参考线、参考圆和绘图设置 | 优先控制快照大小，保持参考线自动归层 | 4 / 4 |
| [轴与真北](../../../core/group.py)<br><code>change_axes</code> <code>set_north</code> | **部分**<br>变换及重排所需的网格规划。真北设置仍为文档属性 | 管理坐标轴、子组关系和项目方向 | 保留镜像、公用定义与组轴的联动 | 2 / 2 |
| [跟随路径](../../../scripts/workbench_followme.py)<br><code>follow_me</code> | **部分**<br>扫掠与壁面索引、投影及缝合查询 | 选择路径及截面、组织扫掠结果和回滚 | 先验证有孔与急弯轮廓的属性和顺序 | 1 / 1 |
| [轮廓偏移](../../../tools/offset.py)<br><code>offset</code> | **部分**<br>点环关系、接触与孔归属 | 管理面环对应和偏移后的拓扑 | 按一份轮廓共用局部坐标 | 1 / 1 |
| [倒角](../../../core/fillet.py)<br><code>bevel</code> | **部分**<br>边界求交、圆角预览和局部几何 | 选择相邻边、参数与生成面 | 用冷提交与连续预览两个场景分别验收 | 1 / 1 |
| [擦除与删除](../../../core/mesh.py)<br><code>erase</code> <code>delete</code> | **部分**<br>批量边匹配、面轮廓查询、悬空对象规划 | 发布拓扑修改、清理悬空对象并维护撤销 | 相邻面与边的移除顺序必须稳定 | 2 / 2 |
| [拉伸与推拉](../../../tools/pushpull.py)<br><code>extrude</code> <code>push_pull</code> | **部分**<br>侧壁划分、折叠限制、共面筛选与平面重建 | 识别操作区域、重建共面关系和保留底面 | 保留底面、近共面、穿墙和撤销逐例比较 | 2 / 2 |
| [变换](../../../core/history.py)<br><code>rotate</code> <code>scale</code> <code>scale_exact</code> <code>flip</code> <code>move</code> | **部分**<br>顶点重排、移动规划、纹理基底、平面判定 | 管理编辑上下文、纹理、组轴与历史 | 只对连续数据移交变换，保留对象绑定 | 5 / 5 |
| [布尔实体](../../../core/solids.py)<br><code>solid_operation</code> | **部分**<br>闭壳验证、布尔输入整理和结果边来源。布尔求解用 Manifold3D | 验证操作数、调用 Manifold3D、恢复来源属性 | 避免从求解器输出还原多份临时列表 | 1 / 1 |
| [材质与纹理](../../../scripts/workbench_materials.py)<br><code>place_image</code> <code>texture_position</code> <code>apply_material</code> <code>material_edit</code> | **部分**<br>UV 基底、颜色变换、取样与图像透明度 | 持有材质库、纹理钉点、对象正反面及贴图引用 | 图像字节整批传入。文档端保留有序登记与失败恢复 | 4 / 4 |
| [曲线与边](../../../core/curve_segments.py)<br><code>join_segments</code> <code>curve_segments</code> <code>edge_soften</code> | **部分**<br>曲线识别、重分段、接缝平面与边标记查询 | 保持曲线身份、重分段、合并和软化规则 | 保留分段身份与编辑前后历史 | 3 / 3 |
| [BIM 标签](../../../scripts/workbench_bim.py)<br><code>bim_tag</code> <code>bim_untag</code> <code>bim_select</code> | **部分**<br>清单所需体积、面积和壳体计算。标签关联由文档管理 | 绑定构件标识、标签、分类和选择 | 优先避免反复解析同一批标签目标 | 3 / 3 |
| [交付与对象属性](../../../scripts/workbench_delivery.py)<br><code>delivery_project_set</code> <code>delivery_object_set</code> | **尚未**<br>项目字段、对象元数据与校验由服务端管理 | 项目字段、交付元数据与标识 | 继续复用已有计量结果 | 2 / 2 |
| [样式与水印](../../../scripts/workbench_appearance.py)<br><code>style_apply</code> <code>style_mix</code> <code>appearance_set</code> <code>watermark_update</code> <code>watermark_delete</code> <code>watermark_move</code> | **尚未**<br>样式与水印顺序、资源管理和命令仍在服务端 | 维护样式、水印、次序和外部图像 | 元数据操作避免复制网格 | 6 / 6 |
| [组件与组](../../../core/group.py)<br><code>component_place</code> <code>component_unique</code> <code>component_replace</code> <code>component_split</code> <code>component_parts_visible</code> <code>make_group</code> <code>explode</code> <code>component_make</code> <code>group_reparent</code> | **部分**<br>有序焊接、组装、候选面筛选与纹理变换 | 保留实例、共享定义和父子关系 | 先稳定组件间共享身份及撤销重做再动所有权 | 9 / 9 |
| [文字实体](../../../scripts/workbench_solid_text.py)<br><code>solid_text_place</code> <code>solid_text_edit</code> | **部分**<br>字形侧壁索引与几何拼装。字体轮廓来自 fontTools | 管理字体、文字轮廓与实体归属 | 保留字体读取与缺字反馈 | 2 / 2 |
| [地形](../../../scripts/workbench_terrain.py)<br><code>terrain_settings</code> <code>terrain_use_selection</code> <code>terrain_profile_add</code> <code>terrain_profile_remove</code> <code>terrain_grid</code> <code>terrain_deform</code> <code>terrain_stamp</code> <code>terrain_drape</code> <code>terrain_height</code> <code>terrain_contours</code> <code>terrain_points</code> | **部分**<br>三角网、等高线、压平、贴地、局部高度与剖面 | 管理来源、高程、采样、雕刻和版本失效 | 按地形修订复用采样索引 | 11 / 11 |
| [剖面与剖切盒](../../../scripts/workbench_annotations.py)<br><code>section_place</code> <code>section_enable</code> <code>section_reverse</code> <code>section_rename</code> <code>section_delete</code> <code>section_move</code> <code>section_fill</code> <code>section_frame</code> <code>section_box_add</code> <code>section_box_edit</code> <code>section_box_delete</code> | **部分**<br>交线、端帽、父环、孔洞与排线 | 维护剖面对象、开关、显示及图层材质 | 保留双面材质与可见性 | 11 / 11 |
| [尺寸和标注](../../../scripts/workbench_annotations.py)<br><code>dimension_add</code> <code>dimension_edit</code> <code>dimension_delete</code> <code>dimension_move</code> <code>label_add</code> <code>label_edit</code> <code>label_delete</code> <code>label_move</code> <code>annotation_style</code> | **部分**<br>锚点候选、尺寸线投影与英寸格式化 | 维护尺寸、锚点、引线与文字样式 | 独立原型与高度共享场景分开测量 | 9 / 9 |
| [对象树](../../../scripts/workbench_entities.py)<br><code>object_batch_rename</code> <code>object_hide</code> <code>object_show</code> <code>object_lock</code> <code>object_unlock</code> <code>object_rename</code> <code>object_layer</code> | **尚未**<br>名称、锁定、变层和选择规则仍由文档持有 | 实体名称、层次、锁定与权限 | 按请求核对权限，避免整树重复遍历 | 7 / 7 |
| [图层](../../../core/layers.py)<br><code>layer_add</code> <code>layer_rename</code> <code>layer_visible</code> <code>layer_lock</code> <code>layer_active</code> <code>layer_color</code> <code>layer_drafting</code> | **部分**<br>几何归层查询、图案裁剪与目录关系。活动层切换归文档 | 图层身份、活动层和绘图属性，图案裁剪用 Rust | 区分设置与绘制，保持已有对象归属 | 7 / 7 |
| [开洞](../../../scripts/workbench_entities.py)<br><code>cut_opening</code> | **部分**<br>墙体几何、闭壳与批量采样 | 管理开口所在墙体及洞口归属 | 持久标识和跨墙重建先保持在文档 | 1 / 1 |
| [实体诊断](../../../scripts/workbench_solid_inspector.py)<br><code>solid_inspector_repair</code> | **部分**<br>绕向、体积和闭合性检验 | 诊断报告、修复和回滚 | 继续以实际修复后拓扑和历史验收 | 1 / 1 |
| [地理定位](../../../scripts/workbench_site.py)<br><code>site_location</code> <code>site_point</code> <code>site_path</code> <code>site_path_move</code> <code>model_info_clear_location</code> | **部分**<br>WGS84 投影和测线点位解算 | 位置参考、路线、地理坐标和场地数据 | 避免本地向量和地理坐标的重复往返 | 5 / 5 |
| [渲染设置](../../../scripts/workbench_blender.py)<br><code>blender_lighting</code> | **保留适配**<br>Blender 宿主参数及任务接口 | Blender 场景光照选项 | 仅在独立数值热点有实测收益后考虑拆出 | 1 / 1 |
| [场景与动画](../../../scripts/formo_workbench.py)<br><code>scene_add</code> <code>scene_update</code> <code>scene_show</code> <code>scene_rename</code> <code>scene_move</code> <code>scene_delete</code> <code>scene_folder_add</code> <code>scene_folder_rename</code> <code>scene_folder_delete</code> <code>scene_tree_move</code> <code>animation_settings</code> | **部分**<br>有序目录解析及保存照片的相机解算。动画编排仍为服务端职责 | 保存场景次序、文件夹和过渡参数 | 失效限定到变化的文件夹或相机 | 11 / 11 |
| [单位](../../../scripts/formo_workbench.py)<br><code>units_set</code> | **尚未**<br>单位设置和解析由文档持有，分数格式化可复用原生实现 | 单位、格式和解析规则 | 不把轻量设置推到跨语言接口 | 1 / 1 |
| [照片匹配](../../../scripts/workbench_photo.py)<br><code>photo_save</code> | **部分**<br>标定基底、朝向、眼点与比例 | 设置照片位置与相机信息 | 吸附前后共享镜头基底，变化的控制点需重新定位 | 1 / 1 |
| [剪贴板](../../../scripts/formo_workbench.py)<br><code>copy</code> <code>cut</code> <code>paste</code> <code>paste_in_place</code> | **部分**<br>粘贴引用使用网格规划、纹理变换和对象重排 | 复制引用、选择与粘贴位置 | 保留宿主剪贴板及粘贴后的身份映射 | 4 / 4 |
| [文档与历史](../../../core/history.py)<br><code>undo</code> <code>redo</code> <code>new</code> <code>demo</code> | **部分**<br>有序成员差异、临时坐标与部分拓扑快照 | 管理场景替换、回滚、命令及撤销重做栈 | 撤销栈仍由服务端持有。按命令迁入可重放变更集 | 4 / 4 |
| [图纸](../../../scripts/workbench_sheets.py)<br><code>sheet_add</code> <code>sheet_print</code> <code>sheet_move</code> <code>sheet_settings</code> <code>sheet_place</code> <code>sheet_add_text</code> <code>sheet_add_dimension</code> <code>sheet_add_baseline</code> <code>sheet_edit_item</code> <code>sheet_remove_item</code> | **部分**<br>图框范围与可用格点搜索 | 图纸、视图、尺寸、文字和打印设置。摘要复用保存场景的名称索引 | 保持单位、自动编号和文字编辑 | 10 / 10 |

## 会话动作

| 功能和入口 | 整组进度与计算边界 | 服务端职责 | 后续取舍 | 观测 / 总数 |
|---|---|---|---|---:|
| [会话管理](../../../scripts/formo_workbench.py)<br><code>retire</code> <code>heartbeat</code> <code>saved-name</code> | **保留适配**<br>服务生命周期、心跳及名称 | 管理会话生命周期、心跳与名称 | 保留会话协议与所有权 | 3 / 3 |
| [快照与命令入口](../../../scripts/formo_workbench.py)<br><code>(empty)</code> <code>command</code> | **部分**<br>几何投影、显示计划和回复编码 | 会话、修订、协议协商、错误恢复与回复生成 | 将本次修订内重复编码和列表装配作为下一步依据 | 2 / 2 |
| [工程载入与保存](../../../formats/igz.py)<br><code>download</code> <code>recovery</code> <code>open</code> | **部分**<br>受支持的 JSON 与二进制网格解码、延迟拓扑和写出块 | 持有工程对象、资源与归档生命周期 | 原有历史格式、资源和异常路径须能重开 | 3 / 3 |
| [导入](../../../scripts/workbench_imports.py)<br><code>import-prepare</code> <code>import-companions</code> <code>import-cancel</code> <code>import-model</code> | **部分**<br>STL、GLB、OBJ 等格式的几何解码或装配、SKP 边标记及 DXF 焊点 | 格式选择、伴随文件、进度、取消和装配 | 保留第三方格式库、伴随文件处理和取消 | 4 / 4 |
| [材质、样式与贴图](../../../scripts/workbench_materials.py)<br><code>materials</code> <code>appearance</code> <code>watermark-import</code> <code>watermark-image</code> <code>material-texture</code> | **部分**<br>颜色采样、透明度检测和贴图解算 | 材质引用、资源解码和纹理位置 | 按文件内容与资源引用管理失效 | 5 / 5 |
| [BIM 查询和导出](../../../scripts/workbench_bim.py)<br><code>bim</code> <code>bim-export</code> | **部分**<br>体积、壳几何与 IFC 图元行 | 解析分类、计量、属性和导出选项 | 由 IfcOpenShell 创建与验证实体 | 2 / 2 |
| [交付](../../../scripts/workbench_delivery.py)<br><code>bim-delivery</code> <code>bim-delivery-package</code> <code>bim-delivery-zip</code> | **保留适配**<br>交付清单、校验与打包依赖宿主文件接口 | 校验、清单、资源打包与交付 | 保持现有文件格式 | 3 / 3 |
| [场景与 Blender](../../../scripts/workbench_blender.py)<br><code>blender-config</code> <code>blender-render</code> <code>blender-output</code> | **保留适配**<br>渲染任务交接和外部输出 | 管理渲染偏好、外部任务与文件交接 | 继续用宿主接口 | 3 / 3 |
| [地形](../../../scripts/workbench_terrain.py)<br><code>terrain-import</code> <code>terrain-profile</code> <code>terrain-profile-csv</code> | **部分**<br>测量数据三角化和沿路径高程 | 坐标选择、地形构造、剖面采样及输出 | 同时验证稀疏与密集的测线 | 3 / 3 |
| [图层图案](../../../scripts/workbench_drafting.py)<br><code>layer-pattern-import</code> | **部分**<br>图案与多环裁剪。文件选择与图案登记在宿主 | 保存填充图案与导入资源，复用预览和 Rust 裁剪 | 同次回复共享图案几何 | 1 / 1 |
| [组件查询与预览](../../../scripts/workbench_components.py)<br><code>components</code> <code>component-parts</code> <code>component-thumbnail</code> <code>component-preview</code> | **部分**<br>预览几何的延迟网格与三角化 | 组件列表、部件、预览与缩略图 | 索引、部件读取和缩略图存储由服务端管理 | 4 / 4 |
| [模型及实体信息](../../../scripts/workbench_entities.py)<br><code>model-info</code> <code>entity-properties</code> | **部分**<br>几何量、曲线和轮廓判断 | 实体检索、选择约束与属性元数据 | 避免每项属性重复读取同一对象 | 2 / 2 |
| [文字实体](../../../scripts/workbench_solid_text.py)<br><code>solid-text</code> <code>solid-text-preview</code> | **部分**<br>字形网格和壁面生成 | 管理字体参数、轮廓和文字预览 | 字体发现与宿主依赖保留 | 2 / 2 |
| [粘贴预览](../../../scripts/formo_workbench.py)<br><code>paste-preview</code> | **部分**<br>组件几何变换和显示所需三角化 | 解析已复制的对象并返回显示数据 | 先复用已确认的组件几何 | 1 / 1 |
| [动画计划](../../../scripts/formo_workbench.py)<br><code>animation-plan</code> | **尚未**<br>帧参数、过渡及时间线由服务端编排 | 组织过渡、帧与导出参数 | 复用已有相机数据并保留输出次序 | 1 / 1 |
| [单位](../../../scripts/formo_workbench.py)<br><code>unit-values</code> <code>unit-preview</code> <code>unit-defaults</code> | **部分**<br>英寸分数约分及格式化 | 格式预览、单位设置及默认值 | 保留项目单位规则和本地化字符串 | 3 / 3 |
| [场地数据](../../../scripts/workbench_site.py)<br><code>site-convert</code> <code>site-search</code> <code>site-preview</code> <code>site-overlays</code> | **部分**<br>坐标投影和路径坐标换算 | 坐标转换、搜索和外部地图资源 | 地图服务、网络、凭据由宿主负责 | 4 / 4 |
| [实体诊断](../../../scripts/workbench_solid_inspector.py)<br><code>solid-inspector</code> | **部分**<br>闭壳、绕向、体积和内外判断 | 汇总错误并定位实体 | 批量处理多壳，保留问题对象定位 | 1 / 1 |
| [路径跟随预览](../../../scripts/workbench_followme.py)<br><code>follow-me-preview</code> | **部分**<br>截面投影与扫掠规划 | 读取所选轮廓、组织扫掠预览 | 预览和正式提交复用相同数值规则 | 1 / 1 |
| [倒角预览](../../../scripts/formo_workbench.py)<br><code>bevel-preview</code> | **部分**<br>圆角与角部几何 | 选择倒角目标、生成预览 | 用冷启动和连续编辑分别检查 | 1 / 1 |
| [闭壳验证](../../../scripts/workbench_solids.py)<br><code>solid-check</code> | **部分**<br>壳体拓扑和体积 | 判定是否具备运算条件 | 保持验证失败时不修改输入 | 1 / 1 |
| [曲线预览](../../../scripts/formo_workbench.py)<br><code>join-preview</code> | **部分**<br>曲线识别及有序段计算 | 候选段、方向与链验证 | 预览和正式命令保留相同分段规则 | 1 / 1 |
| [模型导出](../../../scripts/workbench_exchange.py)<br><code>export-glb</code> <code>export-model</code> <code>exchange-preferences</code> | **部分**<br>OBJ、STL、GLB 写出及 DAE 索引规划 | 选择范围、格式、文件、单位和材质选项 | 浮点格式化与宿主资源写出按完整负载取舍 | 3 / 3 |
| [图纸](../../../scripts/workbench_sheets.py)<br><code>sheet-preview</code> <code>sheet-export</code> <code>sheet-export-set</code> <code>sheet-system-print</code> <code>sheet-capabilities</code> | **部分**<br>图框范围与布局查询，矢量图元复用隐线内核 | 预览、图集、系统打印和能力协商 | 打印、格式库与系统能力由宿主管理 | 5 / 5 |
| [矢量图](../../../scripts/workbench_vector.py)<br><code>export-vector</code> | **部分**<br>隐线、投影遮挡、裁剪及四点纹理投影 | 视图参数、图层、样式与文件输出 | 保留进度回调与输出次序 | 1 / 1 |
| [自动化与扩展](../../../scripts/formo_workbench.py)<br><code>workbench-bridge</code> <code>python-console</code> <code>assistant</code> | **保留适配**<br>宿主桥、控制台和扩展调用 | 保留宿主 API、Python 控制台与外部集成 | 维持宿主 ABI 与用户脚本兼容 | 3 / 3 |
| [照片匹配](../../../scripts/workbench_photo.py)<br><code>photo-import</code> <code>photo-match</code> <code>photo-image</code> | **部分**<br>标定与相机摆放 | 照片资源和相机匹配 | 保留图像读取和 EXIF 解释 | 3 / 3 |
| [渲染快照](../../../scripts/formo_workbench.py)<br><code>render-scene</code> | **部分**<br>按指定场景投影和几何编码 | 生成指定场景的相机和网格 | 按修订复用可见网格 | 1 / 1 |
| [纹理位置](../../../scripts/workbench_texture_position.py)<br><code>texture-position</code> | **部分**<br>纹理坐标、方向和基底变换 | 读取纹理坐标与钉点 | 保留钉点输入、尺寸与图片资源 | 1 / 1 |
