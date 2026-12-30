# FORMO 建模接口 v1

[命令定义](../rust/formo_api/src/lib.rs) · [事务执行](../rust/formo_core/src/model/mod.rs) · [Rust 插件](formo-plugin-api.md) · [复用目录](rust-open-source-reuse.md)

工作台、CLI、MCP 和插件共用结构化 JSON 命令。配方表示有序步骤和事务边界，算法与控制流程由调用方或 [Rust 插件](formo-plugin-api.md#公开-sdk-的验收顺序)承担。项目不开发独立脚本语言，也不把执行 Python 作为扩展接口。

独立桌面“建模配方”、原生 CLI 和 MCP 对收到的 JSON 检查 1 MiB 上限及各层对象键的唯一性。转义还原后同名也会拒绝，包括批次内的目标、插件参数和 JSON-RPC 外层。重复字段在选择操作和授权前失败。已被外部调用者解析、覆盖并重新编码的重复键无法还原。

## 从一个可运行的文件开始

Windows 独立包中，双击 `FORMO.exe` 进入桌面。命令行和 MCP 客户端请使用 `tools/formo-cli.exe`。从包根目录运行 `.\tools\formo-cli.exe --help` 查看用法。下文的 `formo` 指 Cargo 源码构建的 CLI，使用发行包时替换为 `.\tools\formo-cli.exe`，样板和配方见 `examples/`。

原生 CLI 直接链接 `formo_core`。本地新建文档无需 Python、窗口或显卡。以下命令在仓库根目录运行，输出文件须使用新路径。

```sh
cargo build --locked --manifest-path rust/Cargo.toml -p formo --release
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- schema
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/wall.json --output wall.fm
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/check-wall.json --open wall.fm
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/cylinder.json --output cylinder.step
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/courtyard.json --output courtyard.fm
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/shared-columns.json --output columns.fm
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/standalone-building.json --output building.fm
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- --licenses
```

`formo run` 也接受标准输入。单次 `run` 在自己的空文档或 `--open` 私有副本中可以省略 `apply` 的 `base`。返回结果始终包括 `document_id`、`revision` 和 `ok`。以进程退出码识别执行失败，读取结构化错误定位命令。输出路径错误走标准错误。原生文件导出支持新建的无附件 `.fm`、`.igz`、单实体 `.step`、`.stp`、[资源包 `.iglib`](#插件资源库与资源包)以及[几何预览 `.png`](#多构件预览)。

### 用原生 Rust 打开工作台文件

`run`、`stdio`、`mcp` 的 `--open` 支持两类不带附件的格式 1 文件。输入与按原生格式回写的结果都不能超过 64 MiB。

- 原生编码器的规范快照必须能逐字节重建。手工改过快照的排版也会被拒绝。
- 原生 FM 的外层版本由实际摆放决定。全为轴向或镜像轴向时保持 `igz_format: 1`，出现斜向摆放就写 `igz_format: 4`，包括嵌套摆放。v4 仍是 JSON，矩阵方向列需要双精度。旧 Qt 读写路径会在读取前拒绝 v4，防止另存时把尺寸端点变成静态坐标。修改标记不能转换文件。撤销到原轴向状态会恢复原编码。FM 文件版本、建模协议 v1、插件 ABI 分开协商。
- 当前工作台的自动格式 JSON 和显式 JSON 可以有不同的排版、字段顺序和等值的数值写法。读取时验证四段数字版本、标注样式和每个数组的有序内容。逐个核对面环、曲线编号、平滑边、几何坐标、资源引用和插件数据。重复键、无法保留的字段或不符的几何会使整个文件读取失败。另存保留来源版本、布局标记、单位和标注偏好。默认视角、镜头、分屏比例和四个相机槽位也随文件保留，独立窗格样式暂不支持。

可编辑的对象包括顶层[纯线组](#自由边与三维折线)、矩形、长方体、带孔或无孔的局部水平轮廓和直棱柱、带参数圆柱及共享原型。支持平移、[绕任意方向旋转](#绕任意方向旋转)、[坐标平面镜像](#镜像摆放)、纯色材质、普通图层、活动层、[插件公开记录](#随文档保存插件数据)和[资源库](#插件资源库与资源包)。工作台已有的私有插件字段若通过完整文件核验，会作为原有 JSON 随文件保存。公开记录的额度和读写接口不包含这些字段。模型内部仍使用米。显示单位不会改变配方单位。

原生模式还能[按路径读取嵌套组](#读取嵌套组和世界坐标)。带散落在根层的自由边、线面混合组、超出支持范围的嵌套、旧式非刚性矩阵、纹理、已保存场景或归档附件的工程，请用 `--workbench` 绑定服务模式中已经打开的文档。两种模式互斥。

CLI 和原生 MCP 按完整 FM 编码的字节数检查，恰好 64 MiB 可以保存。输入通过读取后若规范化编码超限，或命令产生的版本无法在限额内保存，返回 `fm_size`。新对象、装配子件、尺寸路径和插件声明的对象引用均按正式 ID 的长度计算，预览仍返回 `preview:…`。独立桌面在同一上限内为相机和分屏共预留 16 KiB，模型部分超过剩余额度时返回 `fm_view_size`。打开、校验、预览与提交共用该入口的规则。失败保留原有文档、撤销重做和事件游标。

重新打开保留对象 ID 和 IFC 命名空间，生成新会话与版本，撤销历史从空栈开始。`--open` 不写回输入。单次运行用 `--output` 指定新路径保存提交结果。只读 `query` 也可对打开的快照导出最后一步返回的 STEP。持久会话默认仅在内存中编辑。原生 MCP 可由启动方预先指定[一个新文件](#从无界面-mcp-保存一次快照)，工具参数中不能传入服务端路径。

[墙体示例](../examples/model/wall.json)的矩形、拉伸、材质和量测在同一批内完成。它生成带颜色的普通实体组，没有额外附加 IFC 墙类或构件关系。

```json
{
  "version": 1,
  "action": "apply",
  "unit": "mm",
  "steps": [
    {"op": "rectangle", "as": "w", "name": "外墙", "size": [4000, 200]},
    {"op": "extrude", "target": {"ref": "w"}, "height": 3000},
    {"op": "define_material", "name": "砖红", "rgb": [188, 73, 52]},
    {"op": "paint", "target": {"ref": "w"}, "material": "砖红"},
    {"op": "measure", "target": {"ref": "w"}},
    {"op": "inspect", "target": {"ref": "w"}}
  ]
}
```

## 自由边与三维折线

[管线中心线示例](../examples/model/linework.json)保留共用的三通端点和另一条独立的交叉线。提交后 `measure` 返回 6 个顶点、4 条边和 0 个面，`inspect` 报告 4 条孤边。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/linework.json --output lines.fm
```

- `points` 给出 2 至 8,192 个局部 XYZ 坐标，`origin` 为组的摆放原点，默认 [0, 0, 0]。两者使用请求单位。省略 `edges` 时顺次连线，可在末尾精确重复首点闭合。闭合后仍无面，`extrude` 会拒绝。可显式[线框成面](#线框成面)，也可用 `polygon` 从角点直接建面。
- `edges` 可明确给出 1 至 8,192 对从 0 开始的端点索引。共用索引建立连接，不自动拆分交叉或相交的线段。每个点都要用到。拒绝越界、自环、同向或反向重复的边，以及在 FORMO 存储精度下会焊合的不同点。出错的边位置见 `error.item`。点索引只对本步有效，跨会话用组 ID。
- 原生读取器核对每条边的顺序和方向，保留共享组件关系。支持[可保留的边材质与图层](#方向和局部涂装)。带隐藏、柔化或曲线数据的线框成面需另行检查。见[跨入口回归](../tests/test_formo_model_linework.py)和[轴网插件](formo-plugin-api.md#绘制楼层轴线)。

## 在任意工作平面画矩形

原生 `rectangle` 可在创建时指定 `plane`。省略时仍在世界 XY 平面绘制。局部 X 和 Y 分别对应 `size` 的两条正边长，`origin` 是它们的共同端点。单位随请求。平面只定方向，尺寸与位置不随方向向量的长度变化。

```json
{"op":"rectangle","as":"panel","origin":[2000,3000,1000],"size":[4000,2000],"plane":{"normal":[0,-3,4]}}
```

- `normal` 取非零世界向量，归一化后为局部 +Z。可选 `x_hint` 投影到工作面后确定局部 +X。局部 +Y 由 +Z 叉乘 +X 得出。显式参考向量为零或与法向夹角的正弦绝对值不超过 0.000001 时返回 `plane`。
- 省略参考方向时，投影世界 X。投影长度小于 0.1 时改投影世界 Y。桌面 R 采用同一约定。仅对完全平行于世界 YZ 的矩形，桌面沿用局部 X 对应竖向尺寸的存储顺序，四个世界角点和正面朝向保持不变。
- [斜板配方](../examples/model/inclined-profile.json)以毫米绘制 4 × 2 米板，沿法向正拉 250 毫米。局部顶面相对底面的世界偏移为 [0, −150, 200] 毫米。该板仍可分区、着色和查询，不会经过一个先水平建图再旋转的中间对象。原生 FM 按[摆放版本规则](#绕任意方向旋转)保存。
- 四个角点逐个核对原输入与最终显示位置，任一坐标误差达到 0.05 毫米会拒绝。无效参考方向、尺寸、网格或超差均使当前批次回滚。过渡文档服务遇到不能表示的斜向工作平面会拒绝请求。
- 显式建图创建独立对象。桌面在同一独立对象的可编辑面上起笔且保持原平面时，使用现有[面内分区](#在实体侧面分区和开窗)。切换平面后只借用起点。锁定方向和原面法向分别取证，不能仅按“几乎平行”决定改写哪个面。

## 显式批量构建

[带洞立面示例](../examples/model/build-mesh.json)用 `build_mesh` 生成竖直面和一条独立的横线。横线穿过面和孔洞，保持为一条自由边。下边界保留用户添加的中点。示例回读 11 个点、10 条边、1 个面，净面积 11 平方米。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/build-mesh.json
```

* Rust 插件可直接构造 `Step::BuildMesh` 和 `MeshTopology`。使用请求单位给出局部 XYZ `points` 与摆放 `origin`。用 `as` 供同批引用。读取结果一律以米计，不能把米值直接放进毫米配方。
* `edges` 和 `faces` 均可省略一项。使用零基下标。有向端点顺序保留，反向重复边也会被拒绝。每个面先写外环，再写孔环。各环自动闭合，不重复起点。孔环须与外环方向相反，严格在外环内，不得相交、接触或嵌套。保留顺向共线角点，拒绝折返、自交、重合点、面内重复索引和未使用的顶点。
* 先保留指定边，再按面、环、角点次序补上缺少的边。复用跨面的共同边，允许无邻面、开放边或三面及以上共边。不会自动求交、拆分、合面或从线框生成面。程序化轮廓仍用 `polygon`，普通 XY 线组用 `fill_profile`，显式网格的纯线框可用 [`fill_loops`](#闭合边线成面)。显式网格不接受专用于棱柱或轮廓的调高和拉伸。对独立显式平面用 [`pull_face`](#连续画线与闭合成面)。
* `soft` 与 `hidden` 是补边完成后的边下标。曲线分组缺少解析来源时不能靠 `curved` 还原，当前拒绝非空列表。按边首次使用顺序重新编号顶点。以同批 [read_meshes](#读取原始网格) 返回的图为准。
* 使用模型存储精度和既有焊接容差。所有环与外环平面的偏差须在 0.1 mm 以内。每面总共至多 512 个角点和 32 个孔。每份网格最多 8,192 个点、边、面和等价三角形，另受整批额度限制。
* 可选的 [attributes](#原始边和面属性) 指定边和面的图层、正背面及边材质、隐藏面和双面显示。
* 文件使用现有点、边和面环，在组的扩展字典保留 `formo.mesh.v1` 标记。缺失创建插件也可读取图形。原生读回核对边、面、属性和完整文档，不把损坏的旧棱柱降级为网格。参见[双向重开与历史回归](../tests/test_formo_model_build_mesh.py)。

## 线框成面

下面的 `fill_profile` 面向普通线组。需要保留局部编辑历史、处理任意平面或使用显式网格时，见 [`fill_loops`](#闭合边线成面)。

[中庭线框配方](../examples/model/fill-profile.json)先把 9 条方向混合的边显式连成一个外环和一个天井，再以 `{"op":"fill_profile","target":{"ref":"slab"}}` 原地成面。净面积为 20 m²，拉伸 250 mm 后体积为 5 m³。若用已有组，改用 `{"id":"组的稳定 ID"}`。既可成面后保存，也可在同一事务中继续拉伸。

- 输入为局部 Z 全为 0 的独立普通线组，最多 512 个点和 512 条边。每个点连接两条边。允许先绘制孔、逆向或打乱边，外环需包含其余全部环，最多 32 个孔。
- 保留原组 ID、摆放、组材质、组图层、共线分段、边顺序和方向。与 `polygon` 共用自交、相切、嵌套和孔检查。拒绝开放、分支、多个外环、带子组的线框、锁定组及共享几何。原生文档支持[逐边纯色和图层](#方向和局部涂装)。纯线组仍可独立存在。
- [带尺寸的中庭线框](../examples/model/measured-slab.fm)可在工作台和原生宿主按同一配方成面或拉伸。[端点](#保留尺寸端点)继续指向原边界，拉伸后位于底面。命令不为新增顶面自动加尺寸。
- [回归测试](../tests/test_formo_model_fill.py)覆盖混排边、保存重开、撤销重做和提交中断。多组处理可用[拉伸插件](formo-plugin-api.md#一次拉伸多个轮廓)。

## 带孔轮廓

[双天井楼板](../examples/model/courtyard.json)从 8 m × 6 m 的矩形切掉 3 m × 3 m 的角，另留两个 1 m² 的天井。先用 `polygon` 创建水平面，再用 `extrude` 拉伸 250 mm。净面积 37 m²，体积 9.25 m³。选取顶面只返回一个带两孔的面，在标高 3125 mm 处剖切得到一个外环和两个内环。

- `vertices` 和 `holes` 中每个环都用局部二维坐标，单位跟随请求。允许重复首点闭环，重复点也计入输入上限。外环从上方看为逆时针，孔为顺时针。输入相反时保留首点并调整顺序。沿直线向前的分段点会留下真实分割边。
- 每个环至少三个有效角点，顶点须满足模型的 0.1 mm 焊接精度。自交、折返、相切、孔越界、重叠或嵌套都使整批失败。无法完整保留边界时返回错误。外环、孔和侧壁直接写入模型，剖分对角线只供几何检查使用。
- `origin` 默认为 [0,0,0]。未拉伸的轮廓是合法开放面。拉伸后可以创建共享组件、单独改色、设图层、转动和导出平面 STEP。此操作创建新几何，已有实体开洞继续使用工作台的编辑工具。

### 接着编辑已有轮廓

[建轮廓](../examples/model/slab-profile.json)和[继续拉伸](../examples/model/raise-slab.json)使用独立进程。第一次把带天井的开放面保存为 `profile.fm`。第二次在新会话中按名称和图层查找唯一对象，沿 +Z 拉伸 250 mm。对象仍在二层，保留浅灰组材质，顶面净面积 44 m²，体积 11 m³。

```sh
formo run examples/model/slab-profile.json --output profile.fm
formo run examples/model/raise-slab.json --open profile.fm --output slab.fm
```

- 可以直接指定 `{"id":"已有对象 ID"}`，也可像示例那样用一次唯一匹配绑定 `ref`。跨会话复用 ID 时先查新版本，旧批次的临时别名已失效。
- 当前接受未共享的顶层组，使用受支持的摆放矩阵，局部 Z 为零，面朝上。组内只有一个普通面和完整的外环与孔边，最多 512 个角点、32 个孔。工作台也检查隐藏和嵌套摆放、保留定义、额外孤边、独立面边属性、曲线、软件管理的构件及扩展信息。相关数据无法保持时整批拒绝。请先拉伸，再转成组件。
- 已有组的事件把原 ID 写入 `updated`。同批读取可看到拉伸前后的区别。失败恢复原引用，撤销和重做各一步。原生文件另存新路径。批量操作可使用[插件命令](formo-plugin-api.md#一次拉伸多个轮廓)。

### 方向和局部涂装

`extrude` 的 `height` 是正长度。默认沿局部 +Z 拉伸，`"reverse": true` 沿局部 −Z 拉伸，固定面仍在原处。工作台的负向 P 操作传入绝对长度和这个方向。内核把反向存成同一棱柱与局部 Z 轴反射的组合。已有变换不改变用户选择的局部方向。后续 `set_height` 沿存下来的方向调厚。零长度、负长度和不超过 0.1 毫米的高度仍拒绝。

打开[双天井双色轮廓](../tests/data/standalone/painted-profile.fm)后，可以先预览以下配方。提交时使用实际文档的修订和构件 ID。配套的 [pull-down.json](../examples/model/pull-down.json) 可直接用于独立 CLI。

```json
{
  "version": 1, "action": "preview", "unit": "mm",
  "steps": [
    {"op": "extrude", "target": {"id": "b19f9a4f20204032939712b8ce19a424"}, "height": 250, "reverse": true},
    {"op": "inspect", "target": {"id": "b19f9a4f20204032939712b8ce19a424"}}
  ]
}
```

- 原生 FM 成面时，原边和属性顺序不变。拉伸时，按固定面的原顶点对找回每条边的独立颜色与图层，保留已有尺寸端点。新边不自动复制原边涂装。
- 两端保留原面的图层和隐藏状态。移动面继承原正反面。正向拉伸使固定面翻向外侧，若背面有独立材质则交换正反。仅正面涂色或双面共色时保留原涂装。反向拉伸时固定面不翻转。外侧壁和孔壁沿用原正面材质。单独执行 `mirror` 只改变摆放。
- 新建侧壁、边和线框生成的面使用默认层。原有及新用图层必须可写。每个实际复制出的边面属性行都计入批次额度。超出额度、无法证明对应关系或第二步失败时整批不生效。过渡宿主仍只接收无逐项属性的轮廓。
- [着色线框和复制件](../tests/test_formo_model_painted_profiles.py)与[方向对照](../tests/test_formo_model_pull_direction.py)覆盖成面、插件、预览、撤销、重做和文件重开。普通显式网格、附着面和带贴图轮廓仍不在这一命令的支持范围内。

### 改变已有构件的高度

[带孔楼板配方](../examples/model/resize-height.json)把 4 m × 3 m、带一个 1 m² 孔的楼板从 150 mm 调到 300 mm。体积从 1.65 m³ 变为 3.30 m³，仍然是原来的楼板和一个带孔的顶面。运行 `formo run examples/model/resize-height.json --output resized.fm`。

```json
{"op":"set_height","target":{"id":"<已有对象 ID>"},"height":300}
```

- `height` 是请求单位下的绝对高度。底面固定在构件局部 Z = 0，顶面沿局部 +Z 移动。摆放、图层、组材质、有向边、孔洞、曲线编号与圆柱分段保留。倾斜和镜像后按实际摆放方向解释局部高度。高度按模型的单精度存储，须大于 0.1 mm。
- 适用于独立长方体、按有序轮廓拉伸的直棱柱、带核实来源的圆柱。可用同批引用，或上次提交、打开文件后取得的稳定 ID。可在同批改高后转为组件并重复摆放。对组件调用 `set_height` 返回 `shared_geometry`，请显式[改变整个组件定义的高度](#改变整个组件定义的高度)。
- 原生 FM 核对原有分段、顶点顺序、每条边的方向、面环、孔环和软边。改高会保留可验证的边面纯色、图层、背面和可见性，若相关图层锁定或不可见会拒绝。过渡宿主仍拒绝带局部涂装的构件。额外边、受管理构件、过期的圆柱参数等仍不支持。自由面推拉使用现有专用命令。
- 成功返回同一对象。后续量测、面选取和分析读取新几何。对同一 ID 连续改高只记录一次对象更新，失败时整批回滚，撤销和重做各一步。可用 [Rust 插件批量调整](formo-plugin-api.md#批量调整已有构件的高度)。

[几何识别](../rust/formo_core/src/model/prism.rs) · [文件与历史对照](../tests/test_formo_model_height.py) · [跨入口性能](../benchmarks/results/reuse/README.md#已有构件改高)

### 调整正交棱柱与墙体洞口

`resize_prism` 用于修改已有独立长方体或沿局部 Z 拉伸的正交轮廓。先用 `read_meshes` 读取原始局部顶点，对各自的 X、Y 坐标去重并从小到大排序。提交两组新坐标，按原序逐一对应。局部基面仍为 Z = 0，`height` 是沿局部 +Z 的新厚度。坐标和厚度使用本次请求单位。

[带窗墙样例](../examples/model/resize-wall.json)使用毫米，局部 Y 朝上。原窗洞距起点 2500，底高 900，净宽 3000，净高 1500。以下一步把洞口改为起距 2200、底高 650、净宽 3200、净高 1700，墙高 3600、墙厚 240。执行 `formo run examples/model/resize-wall.json --output resized-wall.fm` 可创建并改动同一面墙，保留原先创建的高度标注。

```json
{"op":"resize_prism","target":{"ref":"wall"},"x":[0,2200,5400,8000],"y":[0,650,2350,3600],"height":240}
```

- 已有墙用稳定对象 ID 指定目标。门洞与地面相连，Y 只有地面、洞顶、墙顶三个高度。窗洞多一个窗台高度。不得合并、交叉、增删坐标，或把门改成窗。每次调整按底面角点数计入每批 8192 的几何预算，包括同批新件和连续修改。
- 同一平面上的所有边会一起移动。长方体的局部 X 和 Y 从零开始。圆柱、斜边轮廓、显式网格和组件不适用。仅改局部 Z 可继续用 `set_height`。桌面只为轮廓与构件工具相符的直立独立墙显示门窗尺寸。加厚时原基面固定，不自动调整相邻墙。
- 保留对象、摆放、孔环、分割边、受支持的边面属性和锚定尺寸。原生 FM 会校验子元素图层。过渡服务拒绝带局部涂装的既有棱柱，沿用其改高限制。坐标改变后先前的网格签名失效，`resolve_elements` 对原句柄返回 `stale`，请按新修订重读。未发布跨版本的子元素来源关系。

[轮廓重建](../rust/formo_core/src/model/geometry/prism.rs) · [标注、回滚与批次预算](../rust/formo_core/tests/prism.rs) · [镜像、图层和跨入口文件对照](../tests/test_formo_model_prism.py)

### 改变整个组件定义的高度

```json
{"op":"set_component_height","target":{"id":"<任一摆放 ID>"},"expected":3,"height":3250}
```

- 此操作改变当前定义的**所有摆放**。用任意一件的 `id` 或批内 `ref` 定位。必填 `expected`，含首件。先用 `find_objects` 的 `instances_of` 取得总数，并提供同一版本的 `base`。数量不符返回 `count_mismatch`，隐藏或锁定的同源摆放返回 `locked`，有无法纳入的共享引用时拒绝整个操作。
- 沿用独立构件的局部 +Z、单位、孔洞和分段校验。每件保留原 ID、名字、图层、组材质、变换和朝向。工作台还会检查非组件共享、嵌套使用、保留定义和来源一致性。原生文档保留上述可验证的逐面及逐边用料。过渡宿主仍拒绝带这些属性的改高。
- 没有楼内共享时，只改某一件可在同一个批次先对它调用 `make_unique`，再用 `expected` 为 1 改高。先改高再分离时，分离出的定义保留当时的高度。[三根柱示例](../examples/model/component-height.json)中有两根高 3.25 m，一根高 4 m，三件共用两份几何。
- 结果 `kind` 为 `edited`，带 `count`、`first_id`、`last_id`，顺序与文档一致。事件中的 `updated` 覆盖所有受影响的既有摆放，同批新建的对象只计入 `created`。整批失败保留历史和重做，一次撤销或重做恢复所有摆放及共享关系。可追加 [`summarize_objects`](#汇总选中构件) 复核工程量。

[共享改高事务](../rust/formo_core/src/model/batch/definition.rs) · [跨宿主回归](../tests/test_formo_model_component_height.py) · [Rust 插件](formo-plugin-api.md#调整完整组件定义)

## 多步会话和授权

| 入口 | 会话与授权 |
|---|---|
| Rust 宿主 | 通过 [Document](../rust/formo_core/src/model/document.rs) 的 `execute` 或 `execute_json` 调用。宿主传 `Access`，请求不能赋予自己权限 |
| `formo stdio` | 默认每行一个 v1 请求和回复。指定 `--command` 后每行传该插件命令的调用参数。单进程持有一份原生文档。可附加 `--workbench` 绑定本机已授权的服务模式工作台 |
| `formo mcp` | 标准输入输出 JSON-RPC。通过 `tools/list` 发现 `formo_model` 和显式加载的插件命令。默认只读，启动参数 `--allow-modeling` 放开本机写入。绑定模式还要工作台允许建模 |
| 工作台 | “建模配方”接受 JSON。普通配方省略 `base` 时使用当前显示的版本。带 `operation_id` 的写入必须显式传 `base`。保留显式传入的旧版本以检测冲突。工作台服务的会话路由为 `/api/session/{session}/model` 和 `/model-schema` |
| 绑定现有文档 | 服务模式显式启用本机桥，按工作台提供的会话配置运行 `formo mcp --workbench`。仅连接已启用的本机回环地址。建模与保存分开授权，保存排队或执行期间禁止桥写入。凭据只在受信宿主内传递。禁止写到配方、日志和版本库 |
| Rust 插件 | 由宿主显式[注册多个 WASM 插件](formo-plugin-api.md#多插件会话)，按入口、命令声明和宿主授权共同限制。返回有类型的步骤，全部交给同一个事务执行器 |

### 请求大小与解析

`stdio` 和 `mcp` 的一行请求最多 1 MiB，不计末尾一个 LF 或一对 CRLF。超限会整行拒绝，不解析截断的前缀，下一行仍可继续。见[行边界测试](../rust/formo_cli/tests/model_session.rs)。

MCP 的 `tools/call` 调用模型或插件时另有[参数大小校验](../rust/formo_cli/src/session/input.rs)。整行超限或 JSON 含重复键，协议层返回 `-32700`。整行有效时，参数转成紧凑 JSON 后仍须不超过 1 MiB。短指数写法可能在序列化时展开。参数超限时工具返回 `limit`，文档与撤销历史保持不变。CLI 直接读取配方时只检查原始字节数。

### 按明确选区移除构件

`remove_objects` 用于纠正先前的误画或误复制。仅原生文档接受，必须单独占用一个步骤。提供 1 至 255 个不同的顶层对象 ID。禁止别名、路径、筛选条件、隐式级联和夹带其他操作。用 `query` 中的 `list` 或 `find_objects` 获取实际 ID。校验与预览不会修改历史，也不表示获得提交许可。

```json
{
  "version": 1,
  "action": "preview",
  "steps": [{"op": "remove_objects", "ids": ["核对过的顶层对象ID"]}]
}
```

- 独立桌面选中对象后按 Delete。核对工程、数量、名称和 ID，点“确认删除”。Esc 或取消不写入。混有隐藏选区时先重新选择。选区、文档或修订变化后原确认失效。普通建模配方和插件写入权限均不包含此操作。
- 本地开发版的桌面确认入口 `Document::remove_confirmed_objects` 另支持顶层普通组。它同时校验原修订、移除授权和所有后代，含共享定义、隐藏或锁定成员、受保护数据或未解除的引用则整批拒绝。`Document::remove_reviewed_groups` 可另传按根选择顺序、组内深度优先次序核对过的共享叶实例 ID。若组件同时有顶层和嵌套实例，可移除顶层所有者并保留其他实例。按保存顺序确认首个保留的顶层和内嵌实例。若仅剩组内实例，撤销、重做和粘贴仍按内嵌定义恢复关联。仍会核对其余实例、父级及受保护数据。普通配方不能转移所有者。只有组内实例时，删除最后一个组会一并移除内嵌定义。若仍有嵌套实例则将关联移到首个保留者。曲线表按文件中首个定义位置移交，顶层和内嵌位置只写一次。若整套组件均在确认名单中，可撤下最后一个曲线定义。桌面确认移除、封组和解组会在必要时固定其他曲线的原编号，保存时需要支持编号表的 FM 版本。回执只列核对过的顶层 ID 和公开定义变更。混选时，`Document::remove_reviewed_selection` 复核 `RemoveSelectedRoots` 与绑定原网格句柄的 `EraseElements`，使用同一份嵌套实例清单。局部网格与整件须互不重叠。普通组内采用 `Document::remove_reviewed_members`，从带句柄的成员 `EraseElements` 取得父路径，另列确认过的直属子组 ID。每个后代都要通过可编辑、图层和引用检查。不可清空父组。共享实例须走另列实例清单的成员确认入口。任一目标失效则整批拒绝。此能力不扩展 `remove_objects` 配方、CLI、MCP 或插件授权。
- 本地 `formo run`、`stdio` 和 `mcp` 必须使用 `--open`，并为每个获准 ID 显式传一次 `--allow-remove ID`。授权集合与请求须完全相同，顺序可以不同。MCP 还需 `--allow-modeling`。只对打开时的修订生效。一次成功提交即消耗，先做其他写入再撤销也不会恢复。MCP 工具定义仅在有效时提供 `_meta["formo/confirmedRemovalCount"]`。保存新文件需另外授权，绑定服务模式不接受此参数。
- 命令行核对无误后把 `action` 改为 `apply`，有状态客户端同时提供原修订 `base`。成功返回 `kind: "removed"` 及请求次序的 `ids`，事件 `changes.removed` 与之相同。一次撤销恢复原对象、位置与引用。重做只能重放已确认的历史。丢失回复时，原请求重发可能得到 `permission`，请用[同号 query 探测](#断线后的提交确认)。
- `remove_objects` 配方支持独立顶层单件和组件副本。删除组件的定义所有者须显式选齐全部顶层实例，嵌套引用和装配暂不支持。锁定、隐藏、受保护图层、仍有尺寸或插件引用、没有声明引用的旧插件记录、会改动其他圆柱边圈号等情况都拒绝整批。不会删除材质库、图层、文件或插件记录。

见[内核回归](../rust/formo_core/tests/removal.rs)、[CLI 与 MCP 权限](../tests/test_formo_native_removal.py)及[桌面确认](../rust/formo_workbench/src/native_removal.rs)。

### 按需查询操作与插件参数

最后一条示例还需先[构建插件](formo-plugin-api.md#编译和执行示例)并[设置 `$wasmDir`](../CONTRIBUTING.md#定位插件输出目录)。

`formo schema` 和默认的 `formo mcp` 继续列出完整定义。只需查一项时，启动已经编译的原生 CLI。例如要在现场查询前确认楼栋汇总的参数，可以运行以下命令。

```sh
formo schema --compact
formo schema --op summarize_assembly
formo schema --op place_assembly
formo schema --plugin "$wasmDir/formo_inspector.wasm" --command formo.inspect.totals
```

`--compact`、`--op` 和 `--command` 在 `schema` 模式下三选一。单项操作返回 `version`、`op`、`inputSchema`。这份模式只描述 `steps` 中的一步，带齐它引用的类型，包括递归子组。命令查询返回该入口公开的完整工具定义。未知、未加载和未授权登记的命令以退出码 2 结束。

用 `formo mcp --compact` 启动后，先调用 `tools/list` 取得模型请求的外层字段、操作名和可用插件。精简目录省略模型输出模式和具体参数，只用于查找。按需向新增的只读工具 `formo_describe` 发送以下两种请求，每次只选一个字段。第二例需要启动时显式加载检查插件。

```jsonl
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"formo_describe","arguments":{"op":"summarize_assembly"}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"formo_describe","arguments":{"command":"formo.inspect.totals"}}}
```

- 结果在 `structuredContent`，文字块含同一份 JSON。传 `{"command":"formo_model"}` 可获取完整输入和输出定义。参数有误时检查 `isError` 和 `error.code`。
- 查询定义不读取工作台，不修改版本，不需要 `base`。目录中的 `formo/modelWrite` 表示本机 MCP 进程的写入开关。`formo/bound` 为真时还需工作台授权，可通过 `document_info` 读取有效权限。实际读写、插件调用和历史仍由原执行器校验。
- [定义提取](../rust/formo_api/src/discovery.rs)只复用编译版本的静态类型。[注册表](../rust/formo_plugin_host/src/lib.rs)按当前入口生成插件定义。参见[跨入口回归](../tests/test_formo_model_discovery.py)与[实测](../benchmarks/results/reuse/README.md#按需查询操作与插件参数)。

### 从无界面 MCP 保存一次快照

```sh
formo mcp --allow-modeling --allow-save --output result.fm
formo mcp --open wall.fm --allow-save --output copy.fm
```

两条命令分别启动一个会话。第一条允许建模并保存到预先指定的新文件。第二条仅允许读取和保存副本。启动、关闭、校验、预览和建模都不会自行写出文件。启动方同时提供 `--allow-save` 和 `--output` 才会公布本地 `save_document`。目标须为新 `.fm` 文件。使用你控制的输出目录，预先建好父目录。

1. 用 `formo_model` 发送 `{"version":1,"action":"query"}`，读取 `revision`。需要建模时，以它作为 `base` 验证和提交配方。Rust 插件提交的结果也在这份文档中。
2. 保存时使用最近一次成功的查询或提交返回的 `revision`。例如在标准输入发送下面这一行，将占位值替换为实际版本。

```json
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"save_document","arguments":{"base":"<revision>"}}}
```

成功回执包含 `version`、`document_id`、`revision`、`saved`、`format` 和 `bytes`。保存不改变版本、不占撤销项，保存后的编辑可以继续。每个会话只允许一次成功的写出。再次请求返回 `already_saved`，重开副本继续编辑时请指定另一个新路径。

- 不传版本返回 `base_required`。版本过期返回 `conflict`，请重新核对模型再决定是否保存。调用时不能传入文件路径、强制覆盖选项或其他额外字段。
- 没有启动授权时返回 `permission`。没有请求 ID 的通知不执行工具。授权限定在当前宿主。插件可按[执行类型](formo-plugin-api.md#协议版本与执行类型)返回查询、分析结果、临时交互反馈或建模配方，不能自行执行文件写入。
- 保存阶段仍校验实际写出的字节数，超过 64 MiB 返回 `limit`。其他写入失败返回 `save_failed`。未成功写出时可以重试，已有文件始终保留。新文件在目标目录临时写完并同步后，才以禁止覆盖的方式发布。文件系统在断电或进程异常退出时的恢复保证因平台而异。
- [工作台绑定](#连接正在编辑的文档)使用单独的保存服务。绑定时禁止指定 `--output`，保存仍由工作台确认自己的当前文件与授权。原生与绑定入口可通过 `tools/list` 查询各自的参数。

[实现](../rust/formo_cli/src/session.rs) · [跨进程回归](../tests/test_formo_native_save.py) · [保存实测](../benchmarks/results/reuse/README.md#无界面-mcp-保存)

### 连接正在编辑的文档

用 [Desktop 构建脚本](../scripts/build_formo_workbench.ps1)构建时，`formo` 与 `formo_workbench` 在同一目录。独立工作台尚未提供外部会话桥，独立包的 CLI 和 MCP 可各自打开 FM。服务模式桌面复制的连接配置使用旁边的 `formo mcp --workbench`。单独构建界面、缺少此程序的开发环境仍可使用服务提供的启动命令。配置含会话凭据，只交给受信的本机客户端。工作台换文档、停止桥或会话过期后，原连接失效。

[原生绑定入口](../rust/formo_cli/src/workbench.rs)默认通过 `tools/list` 公布五个工具和显式加载的插件命令。[精简模式](#按需查询操作与插件参数)额外提供 `formo_describe`。默认不能写入或保存。复制时已勾选的权限分别生成 `--allow-modeling`、`--allow-save`。客户端和工作台都要允许对应操作。工作台收回许可后，下一次服务请求按当前授权执行。新增授权时要重新复制配置并重启该 MCP 客户端。

| 工具 | 作用与边界 |
|---|---|
| `document_info` | 当前文档名称、ID、版本、修改状态和两项有效权限 |
| `query_model` | 既有工作台的几何计数、材质、图层与 BIM 数据 |
| `list_scenes` | 保存的视图名称，返回 JSON 数组 |
| `formo_model` | 与本地模式共用版本化命令、查询和批量事务。写入须有当前版本 |
| `save_document` | 仅请求工作台保存当前已有本地文件，无路径参数。等待对应请求的成功回执。保存排队或执行期间禁止桥写入。若超时，先在工作台确认状态再决定是否重试 |

上表五个内置工具中，只有 `formo_model` 接收参数。`formo_describe` 和插件使用自己的输入模式。保存状态轮询属于宿主内部协议。未绑定工作台时，原生模式使用本地文档、`formo_model` 和已授权的插件，可按配置提供精简发现和[单次本地保存](#从无界面-mcp-保存一次快照)。

1. 先发 `{"version":1,"action":"query"}`。将取得的 `revision` 作为不透明字符串使用。
2. 用 `validate` 校验同一批步骤，成功时不附逐步结果。需要看结果则用 `preview`。二者都不改文档，临时 `preview:` ID 不能在下次请求中使用。预览成功仍需实际写入权限。
3. 把当前版本填入 `base`，以 `apply` 提交。批内可通过 `{"ref":"w"}` 指向先前用 `as` 命名的对象。批外使用 `{"id":"…"}`，ID 取自创建结果或 `events[0].changes.created`。名称可修改，跨批定位优先保存稳定 ID。
4. 任一步失败时检查 `error.code`、`error.message` 和可选的从 0 开始的 `error.step`。失败不会发布部分编辑，也不会清空已有重做。遇到 `conflict` 先重新查询并核对意图，再决定是否重试。
5. 成功提交只产生一个事件和一个历史项。用新的 `base` 分别发 `undo` 或 `redo`，不能混入步骤。工作台桥只允许撤销或重做栈顶属于自己的建模批次，不能越过其他用户操作。原生文档保留最近 200 个历史项。

只读请求可以携带 `base` 检查版本。在工作台一组物体内部编辑时，先退出该上下文再使用顶层接口。批量操作按请求顺序执行，同批内后续查询可以看到尚未提交的变化。客户端只应在成功事件后更新持久对象引用。

### 断线后的提交确认

准备写入时，为一次操作生成一个全新的 `operation_id`，例如去掉短横线的小写 UUID。编号必须是 32 位小写十六进制字符串，省略时沿用普通版本检查。显式传 `null` 会被拒绝。编号与 `base` 和命令一起保存在客户端。桌面配方窗口只为未带编号的普通命令补入当前显示修订。带编号的写入必须显式传 `base`，包括插件 `apply`、撤销和重做。重放历史文本时保留原值。

```json
{
  "version": 1,
  "action": "apply",
  "base": "第一次读取的修订",
  "operation_id": "b3170b76fc35402bb7a3e049e95b660c",
  "steps": [{"op": "box", "size": [4, 0.2, 3]}]
}
```

[移除构件](#按明确选区移除构件)消耗一次授权，丢失回复时直接使用下述探测。其他操作若没有收到答复，在**同一份仍打开的文档**上用新的 JSON-RPC 消息 ID 重发原始命令，保持原编号和原 `base`。只想探测时可用 `{"version":1,"action":"query","operation_id":"b3170b76fc35402bb7a3e049e95b660c"}`，它也需要建模写权限。

- 收到 `ok: false`、`error.code: "operation_used"` 时，`operation_revision` 是占用该编号的提交，`revision` 是当前修订。此调用没有执行新的写入，不返回旧结果、插件数据或新事件。用原游标补读变更，核对对象及撤销重做。即使改了参数或换了 `base`，同一编号仍会被拒绝。宿主只记录编号和提交修订，不能证明两次请求的内容相同。
- 成功提交的 `apply`、`undo` 和 `redo` 各用独立编号。查询、校验、预览、失败、提交前取消和完全跳过的导入都不占用编号。撤销不会释放原编号。授权不足、非法请求和缺失写入基线仍可先被拒绝。
- 文档保留最近 64 笔带编号的提交，各入口共用。普通事件页过期后仍可核对已保留的编号。编号不会出现在事件或 FM 文件中。重开文档、独立启动下一次 `formo run` 或超出窗口后，不能通过未命中断定此前没有提交。保留原 `base`，遇到 `conflict` 或日志缺口先核对当前数据，禁止自动换用最新修订再次执行。
- 此机制只覆盖模型事务。保存文件、插件外部服务及断电恢复各有独立约束。[断线重连和回滚测试](../tests/test_formo_model_operation_ids.py)覆盖绑定工作台、独立 MCP 和两类 WASM 命令。

### 按版本读取已提交的变更

在同一份打开的文档里，以 `formo stdio`、MCP 或工作台 `/model` 持续读取。首次连接没有游标时，先读当前 `revision`，用它作 `base` 分页取得需要的对象和资源。多页读取遇到 `conflict` 就重新建立同一版本的初始清单。保存最后已处理的版本，后续发下面的请求。

```json
{
  "version": 1,
  "action": "query",
  "steps": [{"op": "changes_since", "since": "已处理的版本", "limit": 16}]
}
```

- `since` 是上次已处理的版本，不解析字符串内容。可选的 `base` 用于锁定本次读取时文档的当前版本。两者用途不同，不能用过期的 `base` 拉取新变更。
- 这一步单独查询。每页检查 1 至 64 个完整事务，默认 16 个。`results[0].items` 按提交顺序列出 `apply`、`undo` 和 `redo` 的原始事件，每个事件携带自己的 `revision` 和 `changes`。读取不会产生新事件，回复最外层的 `events` 为空。`preview`、`validate` 和失败的写入不会进入记录。
- 按事件顺序更新本地清单，处理完本页后保存 `next`。只要 `more` 为真就继续，不能用 `items` 是否为空判断结束。外层 `revision` 是当前版本，不能替代翻页游标。仅当 `since` 已是当前版本时，空页的 `next` 必然等于原游标。
- 事件提供变更 ID 和图层、材质等资源的新增、修改与移除，不携带模型副本。要读取最新对象属性，可在读到末页后使用该版本作为 `base` 调用 `get`。遇到版本冲突时，保留已处理的 ID，继续获取新变更再读取。
- 通过工作台菜单撤销或重做统一建模批次时，文档版本只前进一步，也能从这里收到相应事件。工作台用户可以撤销栈顶的 Agent 批次，其他 Agent 不能越过各自的授权和批次归属。若宿主在提交或历史回放完成前失败，文档、游标和两个历史栈保持原状。事务完成后，观察器的投递失败单独处理。`history` 表示没有可用的栈顶批次，`document` 可表示工作台回放时的文档回调失败。
- 窗口只保留最近 64 个事务，最多 16,384 条对象及资源引用，超出时整笔淘汰。更换文件、重新打开、游标过期或旧工作台操作跳过统一事件时，返回 `resync_required`，此时重新读当前清单。记录不会写入 FM 文件，不改变撤销栈。一条一条启动 `formo run` 会开启不同会话。

### 提交来源与历史关联

`origin` 区分菜单和建模请求。每个事件的 `source.entry` 另记文档宿主能核实的入口。独立桌面、CLI 和 MCP 调用各自注册的插件时，`source.plugin_command` 为完整命令名，例如 `formo.solid.fill`。通过服务绑定工作台时，文档只识别已授权桥，记录 `bridge`，不采信外部调用者声明的插件或入口。独立桌面记录 `workbench`，普通配方与菜单不带插件名。直接使用内核的默认入口为 `native`。这些信息不表示操作者身份，不可用于授权。

撤销或重做时 `source` 表示本次操作入口，`replay_of` 指向这笔编辑第一次成功提交的修订。重复回放不会改成指向上一笔撤销。普通提交没有 `replay_of`。即使最初事件已被挤出日志，历史仍保留该关联。它不能代替续读游标，也不保证原事件仍可取。按插件筛选不会隐式包含以后由其他入口回放的操作。需要追踪完整历史时另订阅撤销和重做，按修订关联。

### 按组件定义追踪变化

订阅同一组件的摆放时，从 `get`、`list` 或 `find_objects` 的返回对象读取 `prototype_id`。将它放入 `filter.definitions`。例如只读某一组件的撤销和重做记录时，可按撤销、重做操作过滤。

```json
{"version":1,"action":"query","steps":[{"op":"changes_since","since":"已处理的修订",
 "filter":{"definitions":["顶层原型的对象ID"],"actions":["undo","redo"]}}]}
```

每条事件的 `changes.definitions` 按 `prototype_id` 排序，同一键在一笔事务中只列一次。没有涉及组件时省略。组件键单独计数，整份日志最多保留 16,384 个键，超出时按整笔事务淘汰。它们不占用原有的 16,384 条对象与资源引用。撤销和重做沿用同一组失效标记。它们只指导重新读取，不携带网格。新增、更新和移除对象的准确范围继续使用 `created`、`updated` 和 `removed`。

| 标记 | 重新读取的范围 |
|---|---|
| `geometry` | 创建或替换局部几何。刷新该定义对应的几何、特征与派生查询 |
| `membership` | 成员范围或所有权改变，包括新增装配引用和分离。用新修订重新核对相关对象的 `prototype_id`，再用 `instances_of` 查询顶层成员。嵌套内容沿对应根及子路径重读 |
| `placement` | 原归属下已有摆放的状态发生变化，包括移动、变向、单件改色或改名。结合 `updated` 读取对象。单纯平移可以保留局部特征 |

同批命中多项时合并标记。分离会涉及旧键和新键，先更新成员关系。原型 ID 可能随首件分离而改变，它与拓扑句柄的 `owner` 不可互换。仅按定义筛选不要求事务主题为 `definitions`，例如移动组件会匹配定义键，但不会使共享网格失效。过滤始终返回整笔事务，多字段同时满足时，命中不同条件的可以是不同对象。

此范围覆盖显式组件写入和新装配引用。不会追踪材质库或图层修改的所有间接使用者，也不会为移动容器展开全部嵌套叶件。需要这些变化时可[读取摆放的间接依赖](#读取摆放的间接依赖)。切换筛选键后按新范围重取快照并接续游标。见[跨入口、换主件及历史测试](../tests/test_formo_model_definitions.py)。

### 读取摆放的间接依赖

组已明确分层时，未单独标层的边或面仍依赖 `Layer 0`。只有所有相关摆放及边面都已显式分层，依赖结果才可省略默认层。拓扑编辑同时检查原层与目标层，清空标记也要通过默认层的可见和未锁定检查。创建新几何、`fill_profile`、`extrude`、`set_height`、`resize_prism` 和 `set_component_height` 都要检查即将写入的边面层。显式网格可以为每条边和每个面另指定可写层。原生 FM 读取的基础体也会保留既有的边面分层。只要有未单独分层的边面，即使组在可写的自定义层，步骤执行时的默认层也必须可写。单独摆放一个已有定义不会重写其内部边面，见[跨入口回归](../tests/test_formo_model_profile_layers.py)。仅调整边面用料或层标记的提交、撤销和重做也会发布 `materials` 或 `layers` 主题。主题表示有关联的修改，资源表是否变化仍以事件中的具体键为准。

`read_dependencies` 从本步看到的对象状态生成一组可直接传给 `changes_since.filter.affected` 的键。工作台、命令行、MCP 和 [Inspector](formo-plugin-api.md) 使用同一个内核。以下请求中的 ID 需要替换为当前文档的实际 ID。

```json
{"version":1,"action":"query","steps":[{"op":"read_dependencies","targets":[
  {"root_id":"tower","path":["floor","column"]},{"id":"wall"}
]}]}
```

结果的 `affected` 是所有目标的并集，字段内按键排序去重，空字段省略。要逐件刷新可在同一配方分别读多组。组件同源、视图隐藏或图层锁定不意味着不同摆放具有相同材质或图层。

| 键 | 命中条件 |
|---|---|
| `roots` | 顶层摆放或路径所在根直接新增、修改或移除。移动、隐藏或重涂父容器会使子件快照过期 |
| `definitions` | 公开原型的共享几何或成员变化。仅移动、改名或重涂同源的其他摆放不触发此项。嵌入树私有的网格随所在根跟踪 |
| `materials` | 对应材质库条目新增、改色或移除 |
| `layers` | 对应图层新增、状态变化或移除。未设层按 `Layer 0` 处理。单独切换活动层不改变已放置对象 |

```json
{"version":1,"action":"query","steps":[{"op":"changes_since","since":"上次处理成功的修订",
 "filter":{"affected":{"roots":["tower","wall"],"definitions":["column-source"],
 "materials":["砖红"],"layers":["Layer 0","东侧"]}}}]}
```

`affected` 内任一字段的任一键命中即可，与外层 `topics`、`actions`、`origins`、`entries`、`plugin_commands`、`ids` 和 `definitions` 仍取交集。若要接收间接改色，避免额外限定 `ids`。也可单独传入非空的资源键集合。空对象、重复键、控制字符、空白键和超限请求会失败。观察器返回整笔事务，间接使用者不会被添加到 `updated`，也不会扩充提交日志。

读取范围包括目标的整棵子树和到达目标的祖先摆放，不展开兄弟分支。工作台另读所选网格的面、反面及边的命名材质与图层。一个请求步骤内的共享网格只查一次，延迟加载文件直接读取属性表，未使用的旧条目可能触发保守刷新。原生文件只接受可无损复写的范围。此查询不产生几何、不输出内部指针，也不把保守依赖当作精确的可见性或最终着色。

显式传 1 至 64 个 ID、批内引用或 1 至 32 层的已有子件路径。每字段最多 256 个不同键，ID 最多 256 字节，资源名最多 1,024 字节。每批累计最多 512 KiB 键文本，工作台属性表及已展开网格最多读取 1,048,576 行，同时遵守分页、树和路径扫描额度。遇到不支持的受管理节点或超限时缩小选择。预览返回的临时身份不可用于长期订阅。

**刷新流程**。用查询回复的文档和修订保存当前选择及其依赖。收到提示后从已处理游标续读。命中后按当前修订重新读取选择及依赖，从同一修订接续。执行批内修改后需要权威订阅快照时，把查询放到相关写入之后。撤销重做沿用原变更记录。丢失连续历史、切换文档、重开文件或更换范围时重新取得授权快照。见[工作台与原生测试](../tests/test_formo_model_dependencies.py)和[实测](../benchmarks/results/reuse/sdk-dependencies-1/README.md)。

### 按插件命名空间和活动层订阅

`changes_since.filter.affected` 还接受三个显式条件。它们可单用，也可与 `read_dependencies` 返回的键合并。它们不会自动附加到所选摆放上。

| 条件 | 何时命中 |
| --- | --- |
| `document_data` | 指定的插件公开记录变化，包括随同数据更新的模式迁移 |
| `resource_libraries` | 指定的插件资源库变化。与同名公开记录分开判断 |
| `active_layer: true` | 活动层切换。仅想跟踪新绘制对象将使用的图层时用此条件。它与图层条目自身的变化分开判断 |

```json
{"version":1,"action":"query","steps":[{"op":"changes_since","since":"上次处理的修订","limit":16,
  "filter":{"affected":{"document_data":["org.paper"],"resource_libraries":["org.paper"],"active_layer":true}}}]}
```

每组名称最多 256 个，使用插件 ID 的原始拼写和大小写，最长 48 个 ASCII 字节。只接受完整命名空间，`org.paper` 不匹配 `org.paper.aux`。省略或关闭 `active_layer` 时必须至少还有一个有效依赖。命中任一键时整笔事务返回一次。再与外层过滤条件取交集。判断插件写入的来源请用 `plugin_commands`，这里匹配的是被修改的记录或库。

条件只减少无关事务的投递。授权仍由宿主控制。命中后可以看到同一事务的其他变更键，事件不带记录值和资源内容。只有匹配页非空才运行观察器。空页按 `next` 继续，缺口须重新读取已授权快照。见[完整回归](../tests/test_formo_model_observers.py)与[64 笔混合提交实测](../benchmarks/results/reuse/sdk-event-owners-1/README.md)。

### MCP 修订通知

原生 `formo mcp` 支持 [MCP 资源订阅](https://modelcontextprotocol.io/specification/2025-06-18/server/resources)，可与 `--compact` 或 `--workbench` 并用。初始化声明 `resources.subscribe=true`。通过 `resources/list` 发现唯一的 `formo://model/revision`。读取结果中 `contents[0].text` 是 JSON 文本，只有 `document_id` 和 `revision`。资源订阅不授予保存或写模型的权限。

进入组编辑会结束原顶层文档订阅，即使在两次等待之间立即退出也要重新订阅。工作台用私有作用域代次核验，公开资源仍只返回文档标识和修订。恢复时从上次已处理的修订续读，遇到缺口则刷新授权范围。

初始化后可按下列顺序开始订阅及读取。示例每行是一条独立请求。

```jsonl
{"jsonrpc":"2.0","id":1,"method":"resources/subscribe","params":{"uri":"formo://model/revision"}}
{"jsonrpc":"2.0","id":2,"method":"resources/read","params":{"uri":"formo://model/revision"}}
```

收到的通知只有 URI。订阅生效后，即使客户端没有正在等待的请求，也可能收到这类消息。用 JSON-RPC 的 `id` 区分响应和异步通知。

```json
{"jsonrpc":"2.0","method":"notifications/resources/updated","params":{"uri":"formo://model/revision"}}
```

1. 第一次连接先订阅，再以读到的修订为 `base` 取得授权范围的快照。冲突时重读。已有可信游标的客户端在订阅后立即补读一次，覆盖断开期间或建立订阅前的提交。
2. 用上次处理成功的游标调用 `changes_since` 或 [Model Info](formo-plugin-api.md#只读模型观察器)。持续处理到 `more=false`，空页也要按 `next` 前进。读取期间又收到提示时再检查一次。提示允许合并，不能凭通知次数推进游标。打开会话或授权范围变化、返回 `resync_required` 时重新取得授权快照。
3. 结束时发送 `resources/unsubscribe`，参数与订阅相同。重复订阅不会叠加读取线程，重复取消也安全。重新初始化会取消旧订阅。无效 URI 和不可用的绑定返回 `-32002`。

[原生实现](../rust/formo_cli/src/session/revision.rs)在独立文档回复发出后检查修订。绑定工作台时，只有显式订阅才启动一个读取线程。[工作台服务](../scripts/workbench_mcp.py)确认等待名额后才回复订阅成功。一个服务最多有 16 个等待，满额拒绝新订阅，客户端可稍后重试。每次处理请求后及空闲检查时核实授权、文档和顶层编辑范围。变化时回复一个字节，读取线程再向授权宿主确认修订才发布提示。本进程和其他入口的提交共享同一机制。内部等待操作不出现在 MCP 工具清单中，不续期授权。

空闲约 1 秒后在下一次服务检查时续等。单次读取预算 2 秒，不保证长命令或系统繁忙时的响应时限。撤权、换文档、进入组编辑或读取失败会终止线程，不公开后继文档。取消后不再投递，断连后应重新订阅并从上次成功游标补读。对长时间静默的连接也应定期核对修订。见[跨进程测试](../tests/test_formo_model_notifications.py)和[外部编辑端到端对照](../benchmarks/results/reuse/sdk-dependencies-1/README.md)。

### 取消正在执行的 MCP 工具

按 [MCP 取消协议](https://modelcontextprotocol.io/specification/2025-06-18/basic/utilities/cancellation)，在同一连接发送无 `id` 的通知，`requestId` 必须与先前 `tools/call` 的字符串或整数 ID 一致。取消工具不会解除修订订阅。

```json
{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":"grid-17"}}
```

[输入线程](../rust/formo_cli/src/session/input.rs)解析请求、处理取消并向文档线程排队。文档串行执行，队列最多额外接收 4 条请求。队列已满时，新请求返回 JSON-RPC `-32000`，不执行工具，不占用操作编号。拒绝回复可以先于其他结果到达。客户端按消息 ID 匹配并持续读取输出，稍后用新消息 ID、原操作编号与原 `base` 重试。读线程仍可处理取消。若客户端停读导致输出管道阻塞，收到取消的时间仍可能推迟。取消通知不产生回复。已取消的调用也不再回复。未识别、已结束或类型不匹配的 ID 不影响其他调用，不能取消初始化。[MCP 基础协议](https://modelcontextprotocol.io/specification/2025-06-18/basic#requests)要求同一会话的每个请求都使用新的 ID。并行排队的工具调用若与尚未结束的调用使用相同 ID，宿主返回 `-32600`。

独立文档在配方步骤、批量摆放、空间探测、插件读取边界等位置检查取消。[提交前的原子检查](../rust/formo_core/src/model/control.rs)覆盖普通写入和撤销重做。取消先到则丢弃整批，不改变修订、历史或事件。已经开始提交的写入、已交给工作台的写入以及已开始保存的文件会继续完成。[WASM 命令和观察器](formo-plugin-api.md#执行中的取消)执行期间也会检查取消。模块启动、单条高成本指令、内核子计算和已发送的 HTTP 读取可能运行到下一个检查点。遇到时序不明或断连时，按[提交确认流程](#断线后的提交确认)核对修订和已提交记录。

### 观察器投递与恢复

建模接口和 `formo.inspect.changes` 共用可选的 [EventFilter](../rust/formo_api/src/events.rs)。[公开 Rust 观察器](formo-plugin-api.md#只读模型观察器)复用同一查询。示例从已处理到的修订继续读，最多检查 16 个事务。

```json
{"version":1,"action":"query","steps":[{
  "op":"changes_since","since":"已处理的修订","limit":16,
  "filter":{"topics":["geometry","topology"],"actions":["apply","redo"],"origins":["model","menu"]}
}]}
```

| 过滤项 | 支持的值与含义 |
|---|---|
| `topics` | `objects` 顶层对象、`geometry` 几何、`topology` 连接关系、`definitions` 共享定义、`placements` 摆放和状态、`materials` 材质、`layers` 图层、`document_data` 公开记录、`resources` 资源库、`dimensions` 尺寸。保守提示见[生成逻辑](../rust/formo_core/src/model/journal.rs) |
| `actions` | `apply`、`undo`、`redo`。撤销和重做的主题与原变更一致，新增和移除按实际方向列出 |
| `origins` | `model` 是统一建模调用，`menu` 是接入该记录的工作台菜单。由宿主确定，调用者不能指定提交来源。见[提交来源与历史关联](#提交来源与历史关联) |
| `entries` | `native`、`cli`、`mcp`、`workbench`、`bridge`，按 `source.entry` 匹配 |
| `plugin_commands` | 最多 64 个不同的插件完整命令名，按 `source.plugin_command` 精确匹配。没有可核实命令名的事件不命中 |
| `ids` | 最多 256 个互不相同的顶层对象 ID。每项最多 256 个 UTF-8 字节，不能是空白或含控制字符 |
| `definitions` | 最多 256 个互不相同的[组件原型 ID](#按组件定义追踪变化)，长度和字符限制与 `ids` 相同。按 `prototype_id` 匹配 |
| `affected` | [按摆放及资源依赖筛选](#读取摆放的间接依赖)，至少一个键。可与前述字段组合 |

省略条件或使用空数组均不限制该维度。重复值、非法 ID 或未知字段会被拒绝。过滤只筛选事务。可以读文档的插件仍能看到匹配事务中其他共同变化的对象。不要将过滤条件用作数据隔离策略。

**从同一份日志读取。** 每次实际提交新修订时记录一次，包括撤销和重做。只读、预览、失败、取消和整批跳过且未产生修订的资源导入不发布模型事件。事务成功后，宿主在事务外分发已确认记录。订阅者出错只影响自己的处理进度，不改变原操作的回复或历史。

**过滤整笔事务。** 先按入口和订阅者权限确定允许读取的范围，再按主题、操作、来源和顶层对象 ID 筛选。不同条件同时满足，同一条件内任一值匹配即可。未指定的条件不限制结果。ID 只匹配直接新增、更新或移除的对象。关注某层全部成员或某材质全部使用者时，还要独立跟踪相应资源变化及依赖。主题是事务级提示，一笔事务同时移动 A 和改色 B，不能据此断言 A 的材质也改变了。

**游标跟随已检查的范围。** 例如从修订 R0 开始只关注材质，每页检查两笔。R1、R2 只移动对象，R3 修改材质。第一页返回空列表、`next=R2`、`more=true`，第二页才收到 R3。这里用 R0 等代表不透明游标。改变筛选范围或授权时，要为新增范围重新取快照，不能靠旧游标追溯此前略过的对象。

**已接入的生命周期。** 原生桌面按显示版本变化触发后台补读，每个订阅同时只处理一页。收到空页时也按 `next` 前进。版本冲突保留原游标并等待显示新修订。会话变化、切换文档、退出顶层编辑范围、关闭、撤权或卸载时停用原订阅。超出保留范围会停止并报告 `resync_required`。CLI 和 MCP 由调用方保存游标并按需查询，原生 MCP 还可[订阅更新提示](#mcp-修订通知)。见[回放测试](../tests/test_formo_model_observers.py)。

原生桌面的[瞬时观察器](formo-plugin-api.md#桌面瞬时观察器)按当前授权接收选择、工具、相机、指针、活动场景和环境。它使用独立的窗格版本与序号，只读当前状态，不向日志写入事件。[文档生命周期](formo-plugin-api.md#桌面文档生命周期)独立授权，绑定结束时不写历史或向旧插件发送下一文档的信息。CLI 与 MCP 继续使用事务游标。

**后续验收。** 下列规则适用于新增订阅类型。目前观察器只能返回数据，不能发起后续写入，也不提供外部副作用去重服务。

1. 将订阅绑定到插件、入口、打开会话、文档、授权范围和过滤条件。先在同一修订读完快照，再从该修订补读并衔接通知。切换到实时通知期间发生的提交也要覆盖。快照冲突或日志缺口走上面的重新同步流程。
2. 按修订的提交顺序消费。每个订阅以会话、文档和事件修订识别重复投递，处理完成后再推进游标。重连允许重送，不能重复产生外部副作用。慢订阅者仅占用有界队列，积压超过可补读范围时明确要求重建快照。禁止堵塞提交或静默丢弃模型变化。
3. 来源由宿主记录。区分菜单和建模请求等调用路径，不能把调用路径当成插件身份。观察器提出修改时，重新检查当前修订和权限，作为新事务提交。宿主在内部关联触发记录、插件与后续事务，抑制自身回送并限制跨插件循环。观察器失败不得重试原始写入。
4. 取消、卸载、撤权、切换或关闭文档时停止分发，释放队列并拒绝迟到写入。选择、指针、相机等瞬时通知按窗口和视口合并，重新连接时读取当前视图。保存场景和可撤销的外观设置保留各自的文档事务，见[视口契约](viewport-presentation.md#版本与结果回看)。

## 命令边界

| 步骤 | 输入和结果 |
|---|---|
| `rectangle` | 以 `origin` 为起点，按 `size` 绘制独立矩形，可指定[工作平面](#在任意工作平面画矩形)。默认世界 XY，原点默认 [0,0,0] |
| `box` | 以 `origin` 为最小角点，按 `size` 新建正向实体，原点默认 [0,0,0] |
| `cylinder` | [圆柱示例](../examples/model/cylinder.json)以底圆心为原点，沿 +Z，半径 `radius`、高度 `height`、分段 `segments`。上下圈保留曲线，侧壁接缝平滑。每个圆柱 3 至 2048 段，计入[共享几何预算](#精度和预算) |
| `read_meshes` | 按范围读取[原始图、实例变换和句柄](#读取原始网格) |
| `add_dimension`、`list_dimensions` | [原生文档附着尺寸和读取已提交的尺寸](#创建与读取尺寸) |
| `inspect_skin` | [按原始边界诊断面与边](#按原始边界诊断面与边)，每份定义只读一次 |
| `edit_topology`、`resolve_elements` | [局部编辑与引用追踪](#局部拓扑编辑与引用)，支持拆边、拆合面、移点和翻面 |
| `build_mesh` | 按局部顶点、边与带孔面环[显式批量构建](#显式批量构建)，保留指定的连接关系 |
| `linework` | 新建无面的[三维线组](#自由边与三维折线)，按点序或明确给出的端点索引连线 |
| `polygon` | 以 `origin` 为局部原点，使用 XY 外环 `vertices` 和可选的 `holes` 新建一个[带孔轮廓](#带孔轮廓)或普通多边形面。允许凹多边形，单个轮廓最多 512 个输入角点和 32 个孔 |
| `fill_profile` | 把已有或批内新建的普通闭合线组[原地成面](#线框成面)，返回同一个组 |
| `extrude` | 沿 +Z 拉伸本批新建的矩形或多边形，也支持[已有的独立轮廓](#接着编辑已有轮廓)。保留原对象 ID 和每一条孔边。任意面推拉继续由现有工作台命令负责 |
| `set_component_height` | 按已核对的件数[改变整个组件定义的高度](#改变整个组件定义的高度)，一次提交覆盖所有摆放 |
| `change_axes` | [调整绘图轴](#调整绘图轴)，保持几何和标注位置，限原生文档 |
| `scale`、`scale_about`、`scale_exact` | [按局部坐标缩放](#按局部坐标缩放)，使用相对或绝对倍率，限原生文档 |
| `resize_prism` | [调整直墙、矩形洞口或正交楼板](#调整正交棱柱与墙体洞口)，保留轮廓和顺序 |
| `set_height` | 按局部 +Z [调整已有独立构件的绝对高度](#改变已有构件的高度)，保留底面、对象 ID 和孔边 |
| `make_component` | 把本批新建或[已有的独立组](#将现有楼板重复摆放到其他楼层)转为组件，保留 ID、材质和位置。拉伸须在这一步前完成 |
| `remove_objects` | [按明确选区移除构件](#按明确选区移除构件)，仅限另行确认的原生顶层单件或实例，必须独占整个配方 |
| `duplicate` | 原生文档复制一个可编辑顶层叶件。传入 `target`，可用 `as` 绑定新 ID、`name` 改名。普通组拥有独立几何，组件沿用当时的定义。保留来源姿态、外层漆和非默认图层，默认层上的副本使用当前活动层。不会复制原标注或插件记录。复制后通过批内别名执行 `translate`、`rotate` 或 `edit_objects`，默认原位创建。拒绝容器和成员路径。沿用定义分离的总几何额度与边面属性字节额度。过渡服务不支持此命令 |
| `instance` | 引用已有的可编辑组件 `target`，按绝对 `origin` 新建共享相同几何的实例。可给 `name` 和批内别名 `as`。继承所选摆放的朝向，外层材质初始为空，使用当前活动层 |
| `edit_objects` | [按引用或条件编辑一组构件](#编辑一组构件)。支持平移、直角转动、镜像、改层、赋材质、逐件改名和[隐藏与锁定](#隐藏与锁定单个摆放)。所有步骤共享事务 |
| `place_instances` | 在一个步骤内按 `origins` 或 `grid` [摆放多件共享实例](#在一次事务中摆放阵列)。可为两端指定批内引用，按提交事件返回有序 ID |
| `group_objects`、`ungroup` | [编组和解组已有构件](#编组和解组已有构件)，保留成员 ID 与内置尺寸的绑定，限原生文档 |
| `place_assembly` | 从一个或多个现有组件[创建嵌套组](#从组件创建嵌套组)，返回可编辑的根，保留有序的楼层、稳定子件 ID 与共享网格 |
| `make_unique` | 将可编辑的共享摆放 `target` 转为一个独立组件定义。保留对象 ID、名字、图层、外层材质与摆放。不会把组件拆成普通组 |
| `translate`、`rename` | 分别指定 `delta` 或 `name`。平移支持可编辑且能精确表示当前变换的叶件与[整个嵌套组](#量测和移动整栋)。保留共享原型和其他实例。锁定状态和当前新建图层由宿主判定 |
| `mirror` | 沿世界坐标 `axis`（`x`、`y` 或 `z`）[镜像摆放](#镜像摆放)，可指定世界坐标 `at`。保留图层、组材质与网格 |
| `rotate` | [绕任意方向旋转](#绕任意方向旋转)。给出世界轴 `axis`、有符号小数角 `degrees`，可选三维支点 `pivot` |
| `rotate_z` | 使用 `degrees` 绕竖轴旋转，原生支持正负小数，可选世界坐标 `pivot: [x, y]`。省略时绕本次摆放的原点转动。得到原对象的新位置与朝向 |
| `define_material`、`paint` | 以唯一名称和 0 至 255 的 RGB 新建材质。使用 `material` 名称给组着色，保留各面的独立用料。不会覆盖已有材质 |
| `rename_material` | 原生文档，需资源写权限，单独一步。以 `name` 指定原材质，`new_name` 必须未被使用。保留色板顺序、贴图尺寸、正反面 UV 和组继承。通过 `materials_removed` 和 `materials_added` 报告旧键与新键，撤销时两者交换。只改内置引用，不重写插件私有数据。 |
| `set_material_color` | [修改已有纯色材质](#改变全模型的同名材质)。填写 `name`、`rgb` 三个整数通道，提交需资源写权限 |
| `define_layer`、`activate_layer` | 提供 `name`，分别创建可见且未锁定的层，或把已有层设为后续创建的目标。两项写入均需资源写权限。不会改变已有对象的分层 |
| `rename_layer` | 原生文档，需资源写权限，单独一步。`name` 为可见、未锁定的非默认层，`new_name` 为未使用的新名称。保留原槽位，同步活动层、几何、辅助线、尺寸、引线与场景。事件在 `layers_removed` 标明旧键，在 `layers_added` 标明新键，撤销反向报告。只更新内置图层引用，不改写插件私有内容。 |
| `set_layer_rgb`、`set_layer_opacity` | 需资源写权限及可写图层。传 `name`。仅改色时传三分量 `rgb`，仅改色卡不透明度时传 `alpha` 与三分量 `fallback_rgb`。各分量为 0 到 255 的整数。原色未指定时才使用调用端显示的备用色。未修改分量沿用文件精度。多层可同批提交。 |
| `set_layer_face_opacity` | 资源写权限和可写图层。传 `name` 及 `opacity`，范围 0.1 到 1。只改变图层面的不透明度，保持色卡、图层归属、材质及纹理。多层同批提交。 |
| `set_layer_pen` | 资源写权限及可写图层。传 `name`、`pen`（`normal` 或 `cut`）与 `mm`（0.05 到 5 毫米，最多三位小数，或显式 `null` 恢复继承）。 |
| `set_layer_color`、`reset_layer_color` | 需资源写权限及可写图层。提供 `name`，设色时提供 `rgba` 四个 0 到 255 的整数，重置则恢复按名称配色。仅改变按层着色与关联排线。 |
| `set_line_type_color`、`reset_line_type_color` | 资源写权限。`name` 为图层名，目标为该层当前使用的共享线型。前者接受 0 到 1 的 `rgb` 三元组，后者恢复自动颜色。所有引用层须可写。FM 29 在 `scene.linetype_colors` 保存内置颜色，在 `scene.line_types` 的定义内保存自定义颜色。LIN 文件不含颜色。场景 `modeling_aids.model_linetypes` 控制视口是否显示线型及固定颜色，默认开启。 |
| `remove_lin` | 独立步骤，需要资源写入与删除权限。按当前修订核对自定义线型 `name` 和按文档顺序列出的全部引用图层名 `layers`，未使用时传空数组。任一引用层隐藏或锁定则拒绝。一次清除定义与专属颜色并将引用层还原为连续实线，返回 `lin_removed`。工作台仅在确认后提交。插件和普通工作台配方不能提交此删除。 |
| `import_lin` | 资源写权限。传 LIN `text`，返回 `lin_imported` 的 `names` 和 `skipped`。最多 500 个项目线型，单文件 4 MiB。支持简单序列或夹在两段负间隙中的单处文字。合并两段并沿用 Qt 的居中排版。导出均分间隙并重算偏移。多处文字、非零旋转或外部形状的条目跳过，全无可用条目则拒绝。导入同名条目时检查所有引用层。原生文档的 `export_lin()` 只读并回读校验，写入 `;%UNITS=MM`。 |
| `define_lin`、`set_layer_lin` | 资源写权限。前者传线型 `name` 和纸面毫米 `pieces`，最多 32 段，单段绝对值不超过 1000，总长至少 0.05，必须含非负绘制段和负间隙。前者可附 `"lettering":{"text":"GAS","size":2.5,"at":1}`，`at` 为从 0 起算的负间隙下标，纸面字高 0.5–20 mm，文字 1–24 字符。FM 30 一起保存 `text`、`text_size`、`text_at`。后者传可写图层 `name` 与线型名 `lin`。可同批提交。FM 28 保存 `scene.line_types` 与图层 `linetype` 的 `lin:名称`。切回内置线型仍保留项目定义。 |
| `set_layer_linetype` | 原生文档中设置图层线型。需资源写权限及可写图层。传 `name` 和 `linetype`。可用 continuous、dashed、dashed_short、dashed_long、dotted、dashdot、dashdotdot、center、phantom、border。非实线使用 FM 27，切回实线后沿用剩余数据所需的最低版本。线型只影响绘制。 |
| `import_pat` | 原生项目图案库。需资源写权限。传 `text`，如 `"*Board,Board joint\n0,0,0,0,2"`。按名称合并，返回 `pat_imported.names`，变更事件含 `patterns_changed`。引用被替换图案的层均须可写。库最多 512 项，共 4096 组线，每项 64 组，每组 32 个虚线段值。解析和单位见[桌面指南](rust-standalone.md)，各宿主请求上限仍适用。保存为 FM 26，保留原有组件缩放和图层选项。 |
| `set_layer_pat` | 需资源写权限和可写层。传 `name`、库中名称 `pat` 和 `hatch`，例如 `{"op":"set_layer_pat","name":"Layer 0","pat":"Board","hatch":{"pattern":"pat","angle":25,"scale":1.5}}`。可以和导入放在同一批。FM 图层引用为 `pat:Board`。用 `set_layer_hatch` 改用内置图案或清除覆盖，仍保留项目库。 |
| `set_layer_hatch` | 原生文档的图层排线。需资源写权限和可写图层。传 `name` 和 `hatch`，例如 `{"pattern":"brick","angle":30,"scale":1.5}`。支持 solid、diagonal、double_diagonal、dashed_diagonal、crosshatch、grid、dots、plus、brick、brick_header、brick_on_edge、brick_rowlock、brick_auto、brick_bond、brick_one_half、brick_cross、brick_flemish、brick_dutch、brick_honeycomb、block、aac_block、hollow_brick、perforated_block、concrete_brick、steel、aluminium、bronze、lead、glass、plastic、mesh、fire_brick、tile、rigid_insulation、parquet、hexagon、crops、water、earth、clay、waterproofing、plywood、clt、concrete、reinforced、lean_concrete、sand、fill、gravel、rammed_earth、plaster、asphalt、stone、rock、rubble、cobblestone、osb、shrubs、grass、wetland、wood_boards、wood_grain、wood_open、wood_flame、acoustic、tactile、canopy、wood_end、chequer_plate、roof_tile、wood、wood_diagonal、herringbone、wood_herringbone、insulation、insulation_zigzag、wood_cross、ashlar。`on_paper` 为可选布尔值，缺省保持已有原生间距。true 用 1∶50 纸面间距，false 对普通图案按 1∶100，对 tile、roof_tile、parquet、herringbone、wood_herringbone、wood_boards、cobblestone、tactile 分别按 300、250、240、100、70、140、120、60 mm 的基本单元。按砖和构件拟合的尺寸不受影响。`cross` 默认 false。木材开启后，沿法线的两段深度之和达到截面长边时改画对角线。无法测全深度时，长边不超过 600 mm 且不超过短边的 6 倍才改画。FM 字段 `hatch_on_paper`、`hatch_cross` 写入时采用格式 25，保留 base_format 与共享缩放、曲线编号。ashlar 基准为 800 × 400 mm。insulation、insulation_zigzag 和 wood_cross 随各块截面方向拟合，忽略角度，wood_cross 也忽略比例。角度默认 0，范围 −360 至 360 度，存为正向一圈内的角度。比例默认 1，范围 0.05 至 20。可选 `ink` 和 `ground`，值为三个 0 到 1 的 sRGB 分量或 `"layer"`。省略时分别继承剖切颜色、使用浅化线色。`offset_mm` 是沿剖切平面的 X、Y 偏移，单位固定为毫米，例如 `[115,-20]`，每轴限 ±10000。对砖纹系列、grid、tile、parquet、clt、fire_brick、ashlar、stone、roof_tile、wood_boards、wood_herringbone、herringbone、cobblestone、tactile 和 chequer_plate 生效。`brick_mm` 为 `[长,宽,高,灰缝]` 或 `[长,宽,高,水平灰缝,竖向灰缝]`，毫米，FM 字段为 `brick`。例如 `[240,115,50,8,12]`。长 60–600，宽 30–400 且不超过长，高 20–400，灰缝 0–40。两种灰缝相同压缩为四项。顺砖立面按砖长加竖缝、砖高加水平缝重复。`brick_header` 用宽 × 高，`brick_on_edge` 用长 × 宽，`brick_rowlock` 用高 × 宽。转向不交换灰缝。`joints` 省略为自动，显式值是 `single`、`double` 或 `none`。`mortar` 为布尔值，默认 false，只有双线显示时用灰色填缝。M153 中角度为零且平面短边 ≤1.5 m 或竖向剖面宽度 ≤0.7 m 时按每个区域排砖。顺砖排数为 `(厚度 + 竖缝) / (砖宽 + 竖缝)` 舍入到最近整数，正中取偶，至少一排。丁砖用砖长替代砖宽。侧砌和侧砌丁砖均为单排。`brick_auto` 在墙厚小于砖宽和砖高的平均值时用侧砌，其余一排用顺砖，多排用英式，无法适配时用顺砖。`brick_bond` 和 `brick_cross` 按 2–8 个半砖厚排英式或十字组砌，`brick_one_half` 固定三个半砖厚。`brick_flemish` 和 `brick_dutch` 在同皮中交替丁顺，荷兰式另插入全丁砖皮。复合组砌适配墙厚时，平面采用沿墙的 X 偏移，竖剖采用向上的 Y 偏移。用 `{"pattern":"from_section"}` 清除。仅影响“按图层”的截面显示 |
| `set_layer_state` | [图层保护](#保护图层和批量复核)。写入需资源写权限，提供 `name` 以及 `visible` 或 `locked`。可在同一批次用 `editable` 检查结果 |
| `assign_layer` | 提供 `target` 和已有的 `layer` 名称，只给这一次摆放分层。共享原型、其他实例与面上的标记保持原样 |
| `list_children` | [按父子路径分页](#读取嵌套组和世界坐标)，返回每个直接子件的属性、局部和世界坐标。支持只读。使用共同的分页与查询预算 |
| `list`、`get`、`materials`、`layers` | 分页读顶层对象、材质或图层，或按 ID 与[子件路径](#按路径检查楼层和子件)读单个对象。分页参数 `offset`、`limit` 默认 0、50，每页 1 至 100 行，全批累计请求最多 1024 行 |
| `put_resources`、`list_resources`、`get_resource` | 以类型、稳定 ID 和可选版本[写入、筛选和读取插件资源](#插件资源库与资源包) |
| `inspect_resource_bundle`、`import_resource_bundle`、`export_resource_bundle` | 检查和交换[带依赖的 `.iglib` 文件](#插件资源库与资源包)，配方接收与返回字节 |
| `get_document_data`、`set_document_data` | [随文档保存插件数据](#随文档保存插件数据)，按 `plugin` 名读取或整项替换 `value`。与建模步骤共用预览、权限和历史 |
| `changes_since` | [按已处理的版本获取后续事件](#按版本读取已提交的变更)。仅在持续会话中使用，分页、失败和过期规则见上文 |
| `find_objects` | [按条件查找](../examples/model/check-wall.json)。`filter` 至少一个精确条件，`name`、`layer`、`material`、`editable`、`hidden`、`locked`、`instances_of`、[`origin`](#按世界坐标查找构件)、[`bounds`](#按世界包围盒选择) 中指定的条件须同时满足。共享分页预算，每批扫描上限 65,536 条顶层对象记录。指定 `as` 要求 `offset` 为 0，所有页面中恰好一项匹配。绑定时无匹配返回 `not_found`，匹配多件返回 `ambiguous` 并整批回滚。去掉 `as` 可分页取得候选 ID |
| `list_edges` | [按原始顺序读取边](#按页读取边)，返回有向端点、弦长、相邻面数和显示标记，支持无面或非流形的叶组 |
| `measure`、`inspect` | 量测支持[整组](#量测和移动整栋)，返回顶点、边、面数量及世界坐标包围盒。检查返回边界、孤边、非流形、退化、壳数量、绕向和面积。单一闭合正向实体才给体积。允许报告开放几何，不自动修补 |
| `summarize_objects`、`summarize_assembly` | [汇总选中构件](#汇总选中构件)或[整栋与单层](#汇总整栋或单层)。返回件数、几何来源数、点边面数量、世界包围盒、表面积和可用体积 |
| `snap_points` | [捕捉原始边和顶点](#捕捉原始边和顶点)。按世界坐标匹配顶点、中点或最近线段，保留孔边和独立交叉 |
| `trace_rays`、`nearest_surfaces` | [多命中射线与最近表面](#多命中射线与最近表面)。给出原面、摆放路径、距离及可选拓扑印记 |
| `classify_points` | 按摆放判定[点与实体的关系](#点与实体的关系)，返回内外、边界及最近面或无法判定的原因 |
| `intersect_elements` | [原边、构造线和面求交](#原边构造线和面求交)，保留孤立接触点、重合区间和带孔的共面区域 |
| `intersect_planes`、`adjacency` | [任意平面剖切与局部邻接](#任意平面剖切与局部邻接)。支持原边、孔洞、开放面及紧凑量测输出 |
| `cast_rays` | [用射线拾取面](#用射线拾取面)。按输入顺序返回最近命中或空值，支持带孔面、共享实例和可选的拓扑句柄 |
| `select_faces` | 通过 `by` 指定方向或极值，如 `top`、`sides`、`max_x`。返回中心、法线、面积、孔数。命中孔洞面的部分三角形会拒绝。结果用于本次定位，面序号未承诺跨拆面、合面持久 |
| `features` | 单件平面和拟合圆柱的返回数量（分别至多 16 和 32）、圆柱候选及可用的采样厚度估计 |
| `feature_reports` | [批量几何特征](#批量几何特征)，含世界坐标下的区域法向、面积、估计中心、拟合圆柱和可选拓扑印记 |
| `section` | 单实体内部世界高度 `z` 的截面积、周长和环数。避开端面，按实际分段面计算 |
| `clearance` | 以 `a`、`b` 选两个对象。返回间距和接触估计。薄重叠可能归入 `contact_or_thin_overlap`，回复给出尺度相关阈值。精确干涉审查还需实体布尔 |
| `check_clearances` | [批量净距检查](#批量净距检查)。对 2 至 64 件实体按 `max_gap` 筛出成对结果和接触估计 |
| `render` | 按需渲染单个对象的 CPU 四视图 PNG，`size` 取 128 至 512，默认 256，每批一幅。仅显示形状。MCP 通过独立图像块返回，结构化字段中的图片字符串置空 |
| `render_selection` | [将选中的构件画在一张图上](#多构件预览)。按 ID、批内引用或精确筛选传入 `targets`，支持 1 至 64 件，返回有序 `ids`、`view`、`size` 和 `png_base64` |
| `render_assembly` | 指定一个 `target`，[预览整栋或单层](#预览整栋或单层)。返回同样的图片结构，`ids` 只列本次选中的组或叶件 |
| `export_step` | 每批一个单实体，返回 AP214 文本、表示方式、面数和体积。文件以 mm 计量，最大 2 MiB。只交付几何，不携带材质库、图层、历史或 IFC 属性。MCP 不接受服务端文件路径 |

### 编组和解组已有构件

在同一个原生文档中，把已有构件的父级改为新组，或解除一层父级。每项单独占一笔事务。先读取当前修订和顶层 ID，使用 `preview` 或 `validate` 检查。提交时提供同一修订。原生工作台、CLI 和 MCP 共用操作，插件调用需有当前入口的模型写权限。过渡服务返回 `unsupported_host`。

下面是[双窗样板](../tests/data/standalone/revised-building.fm)中北墙和南墙的预览请求。重新生成的工程会有不同 ID。

```json
{
  "version": 1,
  "action": "preview",
  "steps": [{
    "op": "group_objects",
    "name": "南北墙",
    "ids": ["561d6bb8e30b47a7b60096577623481c", "6332988a883d44bcb76d6a79c0afb855"]
  }]
}
```

- `group_objects` 接受 1 至 255 个不同的顶层独立单件。新组放在首个入选位置，使用活动层、单位变换和指定名称。成员按文档顺序排列。顺序不连续的选区也能一次撤销到原位置。已有对象、材质、图层、几何与局部姿态不变。
- `ungroup` 的 `id` 是父组 ID。要求该组没有自带几何或共享定义，且直接子件都是独立单件。子件按顺序在父组原位置成为顶层对象。组合平移、刚性旋转和镜像得到世界姿态。没有自身涂装的子件继承原组纯色。成员原图层保留。父组的 ID、名称和图层归属随解组退出，撤销可恢复。若希望连原来的间隔位置也保留，请撤销编组。
- 两种操作都返回 `kind: "reparented"`，含 `ids` 和 `parent`。用提交结果的 `parent.after` 获取新组 ID，再用 `{"op":"ungroup","id":"新组ID"}` 解组。预览 ID 不可提交。事件的 `changes.reparented` 含 `before`、`after`，空值表示文档根。纯整件编组时它描述 `updated` 列出的所有成员。混合局部编组时 `members` 只列出实际改父级的 ID。显式命令的 `created` 或 `removed` 只列父组。撤销会对调父级。订阅顶层数量时使用 `Changes::top_level_delta()`。
- 工作台一次炸开多个顶层普通组时只发一个事件。`changes.reparentings` 按选择顺序逐组列出 `before`、`after`、`members` 和已合并的 `joined` 对。被吸收的成员仍在所属组的 `members` 中，并列入 `removed`。撤销时逐组交换父级，保留原始合并映射。单组沿用 `changes.reparented`。用 `Changes::parent_changes()` 遍历两种形式，用 `Changes::top_level_delta()` 计算顶层净变化。显式批量请求仍需单独提交解组命令。
- 原生桌面按 Ctrl+Shift+G 解组时会在同一事务内[检查未编组网格的接触](rust-standalone.md#共用点和边)。发生合并时，`removed` 还会列出被并入的对象 ID。先按 `updated` 处理成员移出，再按 `removed` 排除退出的 ID，重新读取保留对象的拓扑。撤销会恢复原组及相邻对象。显式 `ungroup` 保持原有连接关系。
- 编组后用 `{"root_id":"组ID","path":["构件ID"]}` 重新读取命中和拓扑句柄。解组后重新使用 `{"id":"构件ID"}`。原尺寸端点随路径迁移，保存时重新计算并核验端点证明。不能用旧句柄修改新路径上的几何。
- 混有隐藏或锁定对象、受保护图层、组件、多层嵌套、插件记录引用或无法判定依赖的记录时拒绝。解组永久写入世界原点，任一轴误差达到 0.05 毫米时拒绝。若会改变存量圆柱的圈号，先撤销造成变化的操作。超出文件或显示容量时撤回整批，不产生历史。

见[内核回归](../rust/formo_core/tests/regroup.rs)、[宿主与观察器验证](../tests/test_formo_native_regroup.py)。从组件新建层级请使用下一节的 `place_assembly`。

### 从组件创建嵌套组

[创建乙座](../examples/model/place-assembly.json)先新建一根柱、转成组件、绕 Z 轴转 90°，再切换到主体层。一次 `place_assembly` 创建两层和三根柱。镜像整栋后，首层东柱的世界原点为 `[-15,20,0]` 米，楼栋范围为 `[[-15,20,0],[-9,21,8]]` 米。原柱仍在默认层。示例可从空白文档运行，使用空闲输出路径。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/place-assembly.json --output building.fm
```

每个新组需要 `name` 和非空的 `children`。根可指定批内别名 `as`。`origin` 省略时为零，根用世界坐标，各层用直接父级的局部坐标，统一使用请求单位。子件按以下规则依次展开。

| 子件的 `op` | 输入及结果 |
|---|---|
| `group` | `name`、`children` 和可选 `origin`。下一级继续按相同规则展开 |
| `instance` | `target`、可选 `name` 和 `origin`。引用可编辑的顶层叶级组件，可用本批已绑定的别名。继承其朝向，默认沿用名称 |
| `place_instances` | `target` 和二选一的 `origins` 或 `grid`，可给等长 `names`。沿用[阵列顺序](#在一次事务中摆放阵列)。规则阵列检查局部和世界坐标下的相邻位置。显式坐标允许有意重合 |

- 本步返回根对象。提交事件中仅根占一个顶层创建 ID。对子级使用 [`list_children`](#读取嵌套组和世界坐标)。可以在本批量测、变换和查询刚创建的根。预览 ID 只用于阅读结果，外部请求不得把它作为对象或路径传回。
- 每层组和每件实例都计入全批 8,192 件创建额度。根以下至多 32 层。新件使用当时的活动层，组材质初始为空。源件保持原位，原定义的面、边和孔不变。只在根上执行整组编辑。
- 先完成定义改高和首件分离，再把组件放入新组。同批反向操作返回 `definition_conflict`。已有楼内件时见[分离方式](#顶层和嵌套组件共用定义)。任一步失败保留原版本及重做历史。
- [Rust 楼层插件](formo-plugin-api.md#按标高生成整栋)可按重复网格构建整栋。另见[原生历史与文件验证](../rust/formo_core/tests/assembly.rs)、[工作台和插件对照](../tests/test_formo_model_place_assembly.py)与[五入口实测](../benchmarks/results/reuse/README.md#创建嵌套组)。

### 读取嵌套组和世界坐标

[双层示例](../examples/model/assembly.fm)的六根柱共享一份网格。甲座绕 Z 轴转了 90°，第二层沿 Y 方向镜像。运行[查询配方](../examples/model/inspect-assembly.json)，先绑定甲座，再读两层、第二层全部三根柱和第一层的第二根柱。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/inspect-assembly.json --open examples/model/assembly.fm
```

- `list_children` 的 `target` 为顶层 ID 或本批已绑定的引用。`path` 默认空，每个 ID 必须属于上一个对象的直接子级。最多向下 32 层。同名对象可以存在。路径不符返回 `not_found`，同层存在多个匹配 ID 返回 `ambiguous`。每次查找计入全批 65,536 条扫描额度。分页沿用 `offset` 和 `limit`，只读取本页的完整属性。
- 回复给出 `root_id`、`parent_id`、`offset`、`total` 和有序的 `items`。到达叶节点或翻出最后一页时 `items` 为空。子件含稳定 ID、名称、是否为组件、直接子件数、自身的图层、组材质、隐藏和锁定标记。父组隐藏不改写子件标记。
- `local` 相对直接父级，`world` 则从根逐级合成。两者都有米制 `origin` 和按行排列的三阶矩阵 `frame`，支持 48 种精确坐标轴组合以及原生双精度正交方向。点的变换为 `frame × 点 + origin`。示例中第二层第三根柱的世界原点是 `[11,15,6.5]` 米。跨批翻页建议带 `base`，遇到版本冲突重新读取。
- 原生读写保留父子顺序、空容器、共享网格和各自标记，工作台文件中的组 ID 可为 16 或 32 位小写十六进制。原生新建 ID 与 IFC 命名空间使用 32 位。支持[顶层和嵌套组件共用定义](#顶层和嵌套组件共用定义)，同一份网格只写一次。
- 顶层容器可以改名、隐藏或锁定。子件的 ID 仅沿路径读取，不能直接当作顶层写目标。[量测与变换](#量测和移动整栋)会处理整组，复制和拉伸等叶级命令仍单独限制。参见[文件、回滚与历史验证](../tests/test_formo_model_hierarchy.py)和[五入口实测](../benchmarks/results/reuse/README.md#按层读取嵌套摆放)。

### 按路径检查楼层和子件

先用 `list_children` 逐层取得 ID，再以顶层对象的 `root_id` 和各级子件 ID 组成地址。以下请求量测二层第三根柱子。用[完整配方](../examples/model/query-members.json)可同时读取楼层、柱子摆放、拓扑、两条原始边和两层选中柱子的工程量。

```json
{"op":"measure","target":{"root_id":"0100000000000001","path":["0200000000000002","0302000000000003"]}}
```

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/query-members.json --open examples/model/assembly.fm
```

- 地址从已有顶层组开始，必须给出 1 至 32 个直接子级 ID。请保存完整路径并用 `base` 约束读到的版本。叶件 ID 不能脱离父级使用。同一批内重复查找按每层兄弟节点数计入 65,536 条扫描额度。换错楼层返回 `not_found`，同层有多个符合该 ID 的对象返回 `ambiguous`。
- `get` 给出该摆放的世界位置、朝向和自身属性。子件不属于顶层通用编辑索引，`editable` 为 `false`，不提供可编辑的顶层原型引用。局部改图要另行核对整条路径和网格句柄。需要局部坐标和组件标记可用 `list_children`。`measure` 可以量测单件或从这个节点向下的整组。两者都会使用本批前面步骤暂存的根变换。
- `inspect`、`features`、`section`、`select_faces`、`list_edges`、`export_step` 和 `render` 接受可分析的叶件。双对象净距、`check_clearances`、`cast_rays`、`trace_rays`、`nearest_surfaces`、`classify_points`、`feature_reports`、`intersect_elements`、`intersect_planes`、`snap_points`、`render_selection` 和 `summarize_objects` 可在显式列表中混用顶层对象和子件。筛选条件仍只查顶层，分析额度、几何和来源校验仍然生效。
- 路径支持[独立子件拓扑编辑](#独立子件拓扑编辑)和[单个嵌套组件的编辑](#独立编辑一个嵌套组件)。直接修改子件摆放、经由子件复制或修改共享定义会被拒绝。路径失效时撤回整批，保留版本、选择与历史。参见[原生测试](../rust/formo_core/tests/members.rs)、[工作台和插件测试](../tests/test_formo_model_members.py)、[五入口计时](../benchmarks/results/reuse/README.md#按路径检查楼层和子件)。

### 独立子件拓扑编辑

对已存在的独立叶件，使用同一份 `edit_topology`。从 `read_meshes` 或带句柄的捕捉等取得当前网格身份，提交时携带读到的 `base` 和 `expected`。目标须包含 `root_id` 和从直接子件到叶件的 `path`，句柄的 `path` 最前面多一个根 ID。独立子件省略 `scope`。顶点位置始终用叶件的局部坐标和配方单位。保留原来的组、摆放变换、图层与材质。

* 宿主逐级检查路径、隐藏和锁定状态、图层、几何来源及编辑权限。组件祖先、无法证实独立的网格、受保护属性或重复 ID 不得借此写入。子件 ID 不进入顶层对象集合。
* 同批后续量测和捕捉、祖先包围盒过滤、整组汇总、依赖与邻接必须读到暂存几何。成功时按受影响的顶层组报告 `updated`，多次修改同一树只记一次，实际受改的子件句柄见各步的 `topology_changed`。失败或预览不改变模型。
* 工作台按原始顶点映射及完整祖先链转移尺寸端点。回放和文件重开保留仍可验证的对应。独立 Rust 宿主也会核对[文件中的端点](#保留尺寸端点)。参见[子件、回滚、跨入口和文件回归](../tests/test_formo_model_member_edits.py)。

### 量测和移动整栋

运行[整组变换示例](../examples/model/move-assembly.json)。配方对[双层工程](../examples/model/assembly.fm)先量测、再平移、绕 X 轴转 90°，最后沿 Y 方向镜像。第二层第三根柱的世界原点从 `[11,15,6.5]` 经 `[13,12,7.5]` 变到 `[13,9.5,12]` 米。末步用 `bounds` 选中变换后的甲座。请使用新的输出文件名。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/move-assembly.json --open examples/model/assembly.fm --output moved-assembly.fm
```

- 顶层组有子件时，`get` 与清单返回直接子件数 `child_count`，有可用变换时同时给出父组摆放。`measure` 合并每一级的实际几何及其世界范围。共享摆放各算一次，包含隐藏、锁定的子件。父组自带的网格也计一次，允许空容器。示例的六根柱合计 48 个顶点、72 条边、36 个面。
- `translate`、`rotate`、`rotate_z`、`mirror` 与相应的 `edit_objects` 使用顶层权限，只改父组矩阵。子件的局部矩阵、图层、材质、标记和网格引用保持原样。同一批后续量测、`list_children`、`filter.bounds` 立即使用暂存的新位置。上述配方只有一条更新事件和一个撤销项。
- 每批整组量测和变换校验累计最多访问 65,536 个摆放，含父组和每次重复访问。轴向改动在单精度下消失、叶网格为空、图片、受管理的开洞或地形、外部链接、BIM 等有额外语义的子件均会使整批失败。检查实体、选面、分离几何和导出 STEP 仍以受支持的叶件为目标。见[跨入口计时](../benchmarks/results/reuse/README.md#嵌套组的量测与变换)及[测试](../tests/test_formo_model_hierarchy.py)。

### 独立编辑一个嵌套组件

对一件已经摆放在普通组中的组件，使用 `edit_topology`、完整路径和本件的 `expected`，再传 `"scope":{"kind":"instance"}`。例如楼层里的窗框与样板间共用定义时，可只改这一扇。局部变更和分离在一次提交内完成，受影响的摆放保留原 ID、完整路径和组件标记。

* 从根到直接父级都必须是可编辑的独立组。路径经过组件祖先会返回 `shared_geometry`。独立叶件误用组件范围返回 `not_component`。路径上的锁定、隐藏、受保护图层、未知属性和歧义 ID 仍会阻止写入。不能用一条路径授权修改整份定义。
* 每次单实例修改计入 8,192 件编辑额度。后续读图、射线、汇总及属性读取只在选中件上看到修改。同批再改它须使用上一步的新句柄。未修改的同源摆放继续使用原几何，若首件分离，保存时由最先保留原几何的摆放接管。文件仍只为每个定义保存一份来源历史。
* `updated` 按顶层根组报告。若原来有顶层定义，事件还会提示其成员关系变化。嵌套实例的 `handle.owner` 绑定具体摆放，内部原型键不作为公共引用。工作台和独立 Rust 宿主都按实际路径及原始顶点映射转移已保存的尺寸端点。

[原生连续拆分](../rust/formo_core/tests/members.rs)和[跨入口回归](../tests/test_formo_model_member_forks.py)涵盖首件、同级件、镜像、顶层同时分离、同批新装配、撤销重做及文件往返。

### 顶层和嵌套组件共用定义

原生读写与工作台可以在顶层直接放置楼内共用的柱。文件由深度优先遍历遇到的第一件写入网格。接口的 `prototype_id` 始终指向第一个受支持的顶层叶件，`instances_of` 也只返回这些顶层摆放。楼层内的实例依旧经过 [`list_children`](#读取嵌套组和世界坐标) 查询。先读到嵌套件和先读到顶层件的文件都能按原顺序保存。

- 只要还有嵌套成员，`set_component_height` 即使传入正确的顶层件数也会返回 `definition_conflict`。前面暂存的改动一并撤回。希望仅改某一根顶层柱时，先提交该件的 [`make_unique`](#从共享组件分离一件)，再按新版本改高。
- 分离首件后，其余已有顶层件和楼内件继续共享原网格。分离最后一个已有顶层件后，嵌套关系原样保留。一次事务里先摆放新件再分离唯一顶层原件，新件接收独立副本。先分离再摆放，新件与分离后的顶层件共享定义。
- [对照测试](../tests/test_formo_model_mixed_definitions.py)覆盖两种保存顺序、带孔板、圆柱、隐藏和锁定引用、事务与重开。[实测文件](../benchmarks/results/reuse/README.md#跨层共享组件的文件读写)含单一原型与 500 份等形但独立的定义。

### 汇总选中构件

[三层楼板及基准线](../examples/model/summarize.json)可直接交给 `formo run`。在已有文档中，以下步骤按图层汇总[柱阵列](../examples/model/column-grid.json)的 5,000 个实例。

```json
{"op":"summarize_objects","targets":{"filter":{"layer":"东区"},"expected":5000}}
```

- `targets` 接受一组不同的 `{"id":"…"}`、`{"ref":"…"}` 或[叶件地址](#按路径检查楼层和子件)，也可使用 `filter` 加精确的 `expected`。按输入顺序或筛选后的文档顺序计入，读取本批此前的几何、拆分和摆放结果。重复项返回 `duplicate_target`，数量不符返回 `count_mismatch`。可用 `base` 固定版本。
- `kind` 为 `summary`。`placements` 是件数，`sources` 是这些摆放引用的几何定义数。独立组各算一个，分离的定义单列，同一组件的不同方向仍算同一来源。`geometry` 按 `measure` 累加原始顶点、边、面并合并世界包围盒，单位为米。
- `area_m2` 累加 `inspect` 的表面积，`solids` 统计其中具有体积的件数。全部满足单壳、封闭、绕向等检查时，`volume_m3` 给出逐件相加的体积，否则为 `null`。本项不检测自交。相互重叠的两件各计一次，接触面不扣减。圆柱沿用实际分段，孔洞沿用当前环。
- 示例中三块楼板共 48 个顶点、72 条边和 30 个面，表面积 141 m²、体积 15 m³。加上基准线后件数为 4，实体仍为 3，边数为 73，总体积为 `null`。本命令选中容器或不支持的摆放会中止整批。需要容器及其全部子件时用 [`summarize_assembly`](#汇总整栋或单层)。
- 每批可汇总 8,192 件次，每步按不同的几何定义与朝向组合扣除分析额度。同一方向的 5,000 个共享实例只占一次。跨步重复调用重新计入，变更后的网格重新检查。每步至少一件。支持只读、校验和预览。[插件命令](formo-plugin-api.md#多插件会话)为 `formo.inspect.totals`。需要嵌套对象的涂装、BIM 分项和 CSV 时仍用工作台[完整报告](../benchmarks/results/reuse/README.md#工作台与绑定-mcp-的模型信息)。

### 汇总整栋或单层

[整栋及二层的示例](../examples/model/summarize-assembly.json)在同一份[双层工程](../examples/model/assembly.fm)中统计全部六根柱子和第二层三根柱子。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/summarize-assembly.json --open examples/model/assembly.fm
```

- `summarize_assembly` 的 `target` 可用顶层 ID、本批已经创建或唯一选中的别名，也可用[子件路径](#按路径检查楼层和子件)。按自身网格在前、子件按文件顺序在后的深度优先顺序计量。可在创建、旋转、镜像之后直接读出当前结果，无需分页请求每件的 ID。
- 结果与 [`summarize_objects`](#汇总选中构件) 相同。件数按具有几何的摆放统计，空容器不增加件数，容器自带的网格占一件。包括隐藏和锁定的摆放。一个共享网格出现三次算三件，`sources` 只计一份。开放面、非流形或孤边仍参与计数，有任意一件不能确定体积时总量为 `null`。
- 这两个汇总命令共用每批 8,192 件次上限，且每步每个来源与朝向组合消耗一次分析额度。层级遍历与整组量测共用 65,536 个摆放上限。遇到无法处理的节点或超限时整批失败，不提供不完整的总数。仍可用 [`summarize_objects`](#汇总选中构件) 只统计指定的叶件。
- [回归](../tests/test_formo_model_assembly_totals.py)和[五入口实测](../benchmarks/results/reuse/README.md#汇总整栋或单层)核对逐件汇总、独立世界坐标和跨版本文件重开。

### 读取原始网格

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/read-meshes.json --open examples/model/assembly.fm
```

[这条查询](../examples/model/read-meshes.json)按完整路径读取一个叶件。一次 `read_meshes` 接收 1 至 64 个不同摆放，`targets` 可用已有 ID、批内别名、嵌套路径或带预期件数的筛选。每个摆放消耗一次分析额度。同一步的共享来源只传一份网格。子件必须保留完整路径，不能只传末级 ID。

* `instances` 按选择顺序返回 `object`、`axes` 与指向 `definitions` 的下标 `definition`。局部顶点经矩阵左乘后加 `object.translation` 得世界坐标，缺省平移为零，长度为米。Rust 可调用 `MeshInstance::world_point`。
* 每份定义的 `points` 是原始局部点，`edges` 是按建模顺序排列的两个端点下标，`faces` 每面首环为外轮廓，随后为各孔洞。相邻点和首尾点构成有向边。可按无向边汇总邻接面，允许没有邻面、一面或多于两面。可选的 `soft`、`hidden`、`curved` 均为边下标列表。
* 下标从零开始，仅在当前版本和结果范围内有效。定义上限为 8,192 点、32,768 边、8,192 面及 32,768 个面环顶点。每批按点数加两倍边数再加面环顶点数累计，最多 131,072。超过额度返回 `limit`，不会截断或提交前面的步骤。
* 这里没有三角化或强制补面。返回对象级图层和材质引用，`handle` 可用于[编辑与追踪局部引用](#局部拓扑编辑与引用)。按需读取[原始边和面属性](#原始边和面属性)。逐角点 UV 和解析参数尚待补全。参见[回归](../tests/test_formo_model_topology.py)和[插件内自主诊断](formo-plugin-api.md#让插件读取拓扑并返回诊断)。

[事件游标](#按版本读取已提交的变更)与几何查询共用当前文档修订。[视口原位图像契约](viewport-presentation.md)另设视图版本，模型请求不能取得捕获、展示或联网授权。

### 按原始边界诊断面与边

运行 `formo run examples/model/inspect-skin.json` 可在[双房间预览](../examples/model/inspect-skin.json)中检查共用墙。最后一步 `inspect_skin` 只读，`targets` 与 [read_meshes](#读取原始网格) 相同，按原始图大小扣减同一批次的预算。工作台、CLI、MCP 和获准读取模型的 Rust 插件共用[同一条查询](../rust/formo_core/src/model/batch/topology.rs)。

返回 `kind: "skin"`。`instances` 保留选择顺序、局部坐标轴、完整摆放句柄和定义下标。`definitions` 每个来源只出现一次，只传索引与统计。原图中所有边、面下标从零开始，配合对应修订、`instances[i].handle` 及 [局部引用](#局部拓扑编辑与引用) 使用。镜像不改变局部出现次数。不要把同一个数组下标跨版本用于写入。

| 内容 | 范围与规则 |
| --- | --- |
| `faces`、`edges` | 原始数量，保留孔洞、孤边、开放面和非流形 |
| `loose`、`boundary`、`non_manifold` | 分别列出使用零次、一次和超过两次的原始边 |
| `same_direction` | 有且仅有两次使用，且这两次沿相同方向通过的边 |
| `partitions` | 工作台已明确标为内部隔断的面。保留原下标，后续检查跳过这些面 |
| `duplicate_faces` | 按原始顶点身份和连接顺序比较外环与各孔环，保留首面，列出其余面。仅坐标相同不能合并 |
| `internal_walls` | 去重后外环及全部孔边每一步仍有超过两次引用的面。是 Inspector 的拓扑判据，不代表已证明空间包含 |
| `xy_cycles` | 无面、无特殊边标记的局部 XY 线框通过了闭环初筛。填面仍须完成全部几何检查 |

后三种面下标列表为空时省略。边统计保留重复面的使用次数。只有判定内墙时才去重。示例中返回重复面 `[6]`、内墙 `[1]` 和四条过度连接的边。原版诊断顺序为重复面在前、内墙在后。每个环允许改变起点或反向，孔洞可换序，重复的顶点和孔洞仍按出现次数比较。外环和孔环不能互换。顶点集相同、连接不同的[两个凹面](../tests/test_formo_model_skin.py)各自保留。查询不改变几何，不推测全局朝向或修复方式。需核实单一闭合外壳及体积时另用 `inspect`。见[跨入口回归](../tests/test_formo_model_skin.py)和[实测](../benchmarks/results/reuse/sdk-skin-1/README.md)。

原生文档按定义复用未变化的诊断。只在嵌套构件内部摆放的网格也能[跨请求复用诊断和空间投影](../benchmarks/results/reuse/sdk-nested-reads-1/README.md)。内部定义键不能代替完整路径。每次重新解析实例路径、摆放和可编辑性，检查权限并按完整原始图计入预算。只改属性也不能返回上次编辑的句柄。暂存的几何和活动工作台的隔断标记按当前状态读取。见[容量与失效](../benchmarks/results/reuse/sdk-skin-2/README.md)及[从首次到重做的完整操作](../benchmarks/results/reuse/sdk-skin-replay-1/README.md)。

### 原始边和面属性

[可运行配方](../examples/model/mesh-attributes.json)构建一块 1.2 × 2.4 米的板，在底边指定封边层和陶土材质，正反面分别用陶土与灰泥。沿对角线拆开后，只把第二个面的两侧改成灰泥。整批成功一次撤销。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/mesh-attributes.json
```

只需要属性、边标记和句柄时用 `read_mesh_attributes`。以[示例](../examples/model/mesh-attributes.json)中的同批引用为例，读取步骤如下。

```json
{"op":"read_mesh_attributes","targets":[{"ref":"panel"}]}
```

返回 `kind: "mesh_properties"`。与 `read_meshes` 共用 1 到 64 个目标、过滤及数量检查、实例变换、完整路径、定义次序和句柄。每份 `definitions[i]` 只含 `edge_count`、`face_count`、稀疏的 `attributes` 及非空的软边 `soft`、隐藏边 `hidden`、曲线边 `curved` 原始序号。无属性时 `attributes` 为 `{}`。不传点、边端点或面环。内核仍按完整拓扑和实际属性表检查限额。按局部元素及邻域读取请用[邻接查询](#由命中读取局部属性)。

需要同时取得坐标与连接关系时，在 `read_meshes` 显式指定 `with_attributes: true`。回复中 `attributes` 与 `definitions` 一一对应。没有属性的定义对应 `{}`，共享件沿用 `instances[].definition`，同一定义只传一份。省略开关时没有这张表。使用返回的完整实例句柄、修订和局部序号定位，不从显示网格取下标。

| 表 | 输入和返回 |
|---|---|
| `edges` | `edge` 为补边后的原始序号。可设 `material` 和 `layer`。软边和隐藏边仍在拓扑图上 |
| `faces` | `face` 为面序号。可设 `layer`、正面 `material`、`hidden`，背面可选择单独的 `back_material` 或 `double_sided: true` 跟随正面 |
| 只读字段 | `protected: true` 表示有当前写入路径无法保留的数据。工作台可返回 `texture` 和 `back_texture` 中有效的 `sw`、`sh`（米）、原始 `rot` 和可选的八个 `uvw` 系数。这里只提供局部贴图映射，不包含文件地址、附件内容、业务私有字段或逐角点 UV |

* 按序号严格递增传行，允许稀疏。只写已登记的纯色材质和可写的普通图层。过渡宿主会将无法用 8 位 RGB 无损表达的边面材质标为 `protected`。原生 FM 可按名称引用已验证的精确纯色。使用默认层时省略 `layer`。同批定义的资源可以直接引用。属性行的保守编码估算在整批内累计限 2 MiB，仍须满足当前入口的消息上限。
* `build_mesh` 将 `attributes` 放在与 `mesh` 同一级，每行至少设置一项。局部写入用 `edit_topology` 的 `edit: {"kind":"set_attributes","attributes":{"faces":[{"face":0}]}}`。只替换列出的**整行**。仅给序号清空该行，不列出的行保持原样。没有实际变化返回 `unchanged`。旧层和新层都要可写，不能通过清空绕过锁定。
* 拆边、拆面时两个结果继承原来的行。新对角线无附加属性。翻面保留正反面各自字段。合面要求两面的行相同且公共边没有独立属性，否则返回 `attribute_conflict`。合并后其余行与原始边面一起重排。存在只读数据时整份网格拒绝此类编辑，返回 `protected_mesh`。
* 通过 [read_dependencies](#读取摆放的间接依赖) 获取同批可见的图层及正面、背面、边材质键。改色后按修订重新读取。支持显式网格及[已验证基础体](../tests/test_formo_model_painted_primitives.py)的纯色属性随 FM 保存和重开。原生文档可对有属性的实体改高。[直接链接内核的宿主](#方向和局部涂装)已支持在可验证的带色线框和轮廓上成面及拉伸。过渡宿主仍拒绝带局部属性的这两项操作。独立原生文档仍拒绝需要纹理附件的文件。工作台读写 FM 时，[边和面的贴图](../tests/test_igz_edge_textures.py)共用打包和恢复逻辑，含背面和调色原图。要求仅内嵌资源时，在解包前拒绝外部图片路径及普通 JSON 的配套目录。这个文件读写能力不授予插件文件访问或纹理写入权限。见[建模与恢复回归](../tests/test_formo_model_attributes.py)、[原生 FM 校验](../rust/formo_core/tests/fm_attributes.rs)和[公开插件](formo-plugin-api.md#让插件读取拓扑并返回诊断)。

仅改属性时，已通过校验的显式网格复用原有点、边、各面环和孔洞三角形。新建属性仍会生成新的编辑句柄，占用一条拓扑变更记录。首次给基本体加属性仍需构建显式图。旧句柄只能通过来源链定位后继。见[连续 67 次变更与文件回读](../tests/test_formo_model_attribute_history.py)和[共享定义实测](../benchmarks/results/reuse/sdk-attribute-edits-1/README.md)。

### 局部拓扑编辑与引用

[完整配方](../examples/model/edit-topology.json)在 4 m × 2 m 矩形上拆面，再拆两面共用的对角线。提交后有 5 个点、6 条边、2 个面，面积仍是 8 m²。两次编辑和创建合并为一次撤销。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/edit-topology.json
```

先用 `read_meshes` 取得实例的 `handle` 和局部定义。保存元素引用时，记录该句柄以及 `{"kind":"face","index":0}` 这样的局部定位。支持 `vertex`、`edge`、`face`。句柄包括根组到当前摆放的完整 `path`、由文件身份和来源限定的 `owner`、有序图及最近一次编辑的 `stamp`。把这三个字段视为整体。打开同一文件后，可用新会话复核引用。写入仍要传当前会话的 `base`。预览中创建的临时标识不能用于正式提交。

`edit_topology` 接收 `target`、`expected`、`edit`，组件还需指定 [`scope`](#编辑单个实例或整份定义)。编辑存量对象要把当前 `handle` 原样填到 `expected`，同批新建组可按别名省略。后续编辑以最新图为准，可从上一步预览结果取得下一份句柄。支持可编辑的顶层叶组和[独立父组下的叶件](#独立子件拓扑编辑)，修改后使用显式网格保存。组级材质、图层、变换和对象 ID 保留。组件祖先下的子件、受管构件、解析圆柱以及无法保留的边面属性仍会被拒绝。工作台和原生文档可保留[顶点尺寸](#保留尺寸端点)。命令不会猜测未知属性如何分配。

| `edit.kind` | 调用约定 |
|---|---|
| `set_attributes` | `attributes` 按[稀疏行](#原始边和面属性)替换指定边或面的附加属性 |
| `split_edge` | `edge` 是原始边序号，`parameter` 是沿该边的开区间 (0, 1) 参数。更新使用该边的每个外环和孔环，保留软边及隐藏标志。孤边和多面共边也可拆分。按原始端点插值得到的局部坐标，任一轴在存储时偏移达到 0.05 mm 都返回 `precision`，沿边的偏差也计算在内 |
| `extend_path` | `point:[x,y,z]` 是下一顶点在定义中的绝对局部坐标，用请求单位。沿[有序开放折线](#连续画线与闭合成面)再画一段 |
| `fill_loops` | 按已有直边[闭合边线成面](#闭合边线成面)，可传局部 `eye` |
| `close_path` | 末点连回首点，形成一个平面。可用 `eye:[x,y,z]` 指定同一局部坐标系中的观察点 |
| `split_face` | `face` 与 `vertices:[a,b]` 指定外环两点，插入面内对角线。完整孔环归入相应子面。接触边界中途的顶点、切孔、穿出凹面或重复已有边都会失败 |
| `cut_face` | 在[两条原始外边上取点](#按外边位置分割面)，需要时同时拆边和分面，保留一条来源记录 |
| `cut_across` | 按[经由的原面](#跨已有分区画直线)一次分割多个相邻共面区域，保留共边和各自的拆分来源 |
| `inset_rectangle` | 用 `face` 和 `corners` 在[已有矩形面内分区](#在实体侧面分区和开窗) |
| `move_opening_edge` | 以 `edge` 和 `distance` 同时调整贯穿孔的前后边界，见[沿邻边调整贯通孔](#沿邻边调整贯通孔) |
| `move_partition_edge` | 用 `edge` 和 `distance` [沿支承移动共面分界](#沿支承移动共面分界)。跨交点保持连接 |
| `inset_circle` | `face` 指定板面。`points` 给出 12 至 256 个等角度圆周点，保留[分面与贯通的曲线引用](#偏移和区域推拉) |
| `offset_face` | `face` 选择独立单面或多面网格上的简单面。按局部平面内的 `distance` 偏移外环，独立单面正内负外，多面网格只接受向内，生成[共用边界](#偏移和区域推拉) |
| `pull_face` | `face` 选择[满足局部环条件的显式面](#偏移和区域推拉)、墙带、独立内面、[矩形内面](#在实体侧面分区和开窗)或[能推到连通对面的内环](#推到连通的对面)。`distance` 为沿面法线的有符号距离。`keep_base` 默认 `false`，保底和引用变化见[已分割表面](#从已有分割边推拉一个面)与[偏移区域](#偏移和区域推拉) |
| `merge_faces` | `edge` 必须由且仅由两个共面外环反向使用。只消去指定的公共边 |
| `move_element` | 选择一个 `element` 和局部 `delta`，[联动移动点边面](#联动移动点边面)并验证全程 |
| `move_connected` | 从一个 `element` 出发，按局部 `delta` 平移它所在的连通部分 |
| `move_with_folds` | 开发版。以 `expected` 绑定原始选区，输入 `elements` 和局部 `delta`，允许被拉翘的邻面折开，返回每个原面的所有后继 |
| `move_elements` | 在同一拓扑快照中，按局部 `delta` 平移 `elements` 覆盖的原始顶点并集 |
| `move_vertices` | `positions:[{"vertex":0,"point":[0,500,0]}]` 用请求单位指定局部绝对位置。先同时移动，再校验结果，拒绝重合点、破坏平面或环形的变更 |
| `reverse_faces` | `faces:[1,2]` 一次反转指定面的所有环，固定各环首点。带洞参数墙返回 `parametric_wall`，保留原有尺寸编辑能力。参考[方向修复插件](formo-plugin-api.md#基于相邻关系的局部修复) |

成功返回 `topology_changed`，包含对象、更新后的句柄和 `change`。其中 `input`、`output` 依次是点、边、面数量。`relations` 记录原元素到目标序号的变化，包括由边首次使用次序引起的点重排。未列出的元素沿用原序号。一次批次中的选择、编辑与关系记录共用工作量预算。

用 `resolve_elements` 的 `target`、`from`（原句柄）、`elements`（1 至 256 个定位）回查。返回顺序和输入一致。只有 `unique` 可以直接确定目标。`ambiguous` 给出多个候选并要求选择，`removed` 表示没有后继，`stale` 表示无法证明来源。拆出的两面再次合并后，原面的多个候选会收敛。撤销、重做恢复对应版本的几何和关系。文件键 `formo.topology.v1` 为每份显式图保留最近至多 64 次变更和总计 8,192 条关系，超过时按最旧的完整变更移出。缺失的链路不按坐标补猜。详见[跨入口与历史用例](../tests/test_formo_model_edit_topology.py)。

### 选中边面的提取、封组与移除

原生工作台的 `copy_elements` 传入独立顶层目标 `target`、本次网格句柄 `expected`、不重复的 `elements`，可用 `as` 给副本命名以供同批变换。面包含所有环。点须在所选边面上。沿用原摆放、图层和可支持的两侧纯色。副本有新身份，尺寸仍绑定原件。阵列在同批对原始目标重复提取和变换，按步数及拓扑预算限制。

在独立组的成员或已明确选择共享定义的顶层组件内，工作台将 M 的复制动作转换为 `edit_topology` 的 `copy_within`。必须提供原始路径的 `expected` 句柄。组件另需 `scope.kind = definition` 和准确实例数。传入原始 `elements` 与 1 到 129 个 `offsets`。每个向量表示从同一原件出发的世界位移，使用请求单位。工作台的步数和几何预算可能进一步限制数量。副本写入同一网格，原尺寸仍绑定原件。同一条边在一批中最多留下三段可追踪的后继。若面重叠、材质冲突或丢失位移精度，整批拒绝。对可能接触同组其他散网格的副本，交互入口必须证明每个候选都能安全合并。显式配方遇到这些候选仍保守拒绝。独立直边的柔化状态随复制和切分保留，共用边的状态不一致时整批拒绝。接合散网格或同层成员时，自定义正反面贴图按放置变换转入保留网格的局部坐标，核对所有外圈和孔边。隐藏直边可在原有端点精确相接。若需要切分、重合、吸合近点或改变隐藏区间，整次拒绝。曲线、贴图精度不足或属性冲突仍会阻止接合。

原生文档的 execute_gesture 仅在识别到工作台整批复制并变换别名的步骤时，允许 duplicate 从已提交的顶层普通组复制独立层级。每个成员获得新的放置 ID，几何和贴图保留，尺寸仍绑定来源。带共享定义、受保护成员、地形或立体字的容器不进入此路径。普通请求的 duplicate 仍限叶件。

原生桌面另有 `Document::execute_family_gesture`，用于打开无子项组件后提交单步 `edit_topology`。传入当前修订、完整实例路径、对应网格句柄和包含普通组内实例的总数。内核在当前文档中重查所有实例和父组，最多检查 65,536 个摆放节点，最多 8,192 个实例。局部移除另需确认和移除授权。事件只报告受影响的顶层根和存在的顶层定义。所有实例均在组内时，内部定义 ID 不向外发布。对应的 `capture_family_geometry` 按选中实例的世界姿态取出独立边面。常规配方、插件命令和 `set_component_height` 的范围不变。

同一工作台窗口的已打开项目之间，可在用户粘贴时用目标文档的 `import_geometry_clip` 同时核对源文档和独立几何快照。目标必须已有相同的材质和贴图，提交时再次校验图层、输入和修订。该接口拒绝共享引用。整件叶组件可用 `import_component_clip` 核对每个源定义，再在目标项目顶层或打开的普通组内为每种源定义建立独立的新定义，同一次粘贴和续排共享。普通组内的共享叶实例也可转移，按深度优先次序将每个原定义映射至一个新的本地定义。可同时选择同定义的顶层实例。整套剪切前通过源文档的 `prepare_component_cut` 暂存已核对的定义，只有确认移除事务成功后才替换工作台剪贴板。`import_component_clip` 可从仍开启的源项目传递此快照。目标阵列持有的本地快照不能再作为外部源。可以同时复制散网格或选中的局部边面。混选剪切若包含组件定义所有者，`prepare_component_cut` 会检查所有根和后代，仍有未选实例则拒绝。`prepare_root_cut` 可在剪切前把引用指向首个保留实例，包含剪贴板子组中的引用。同批可以剪切整套定义与仍有实例保留的部分定义。`prepare_root_cut` 和 `prepare_member_cut` 逐个解析定义。整套剪走的组件在剪贴板记录中使用首次出现的位置，保留实例的组件仍绑定存活定义。`GeometryClip::linked_instances` 列出直接选中的、粘贴时保留关联的实例 ID。跨项目导入时重新核对保留者，目标项目为各组件分别建立新定义。`permits_embedding` 标明是否可以在普通组里恢复定义，实际放置还要检查 `permits_path`、目标父路径和存储精度。同一项目的顶层整套剪切也能原位粘入普通组。`permits_transfer` 在跨项目粘贴前检查快照类型与路径深度。整套剪切的圆柱组件可在普通组内重建，确认移除和粘贴各有独立历史。若同一次剪切既重建定义又保留与其他曲线组件的关联，同项目内须在顶层粘贴。跨项目复制完整组件及组内实例时，目标为同一源定义分配一个新定义。嵌入曲线可能改变写出顺序时，先记录已有曲线的编号，必要时随事务保存可撤销的编号表。项目间相同的组 ID 不构成祖先关系。同项目仍禁止粘入原组及其后代。散网格贴边合并后未必产生新 ID。续排按原次序匹配未被合并的组与实例，为每个散网格保留空位。受保护的边面属性仍拒绝。常规粘贴仍会拒绝外部文档的句柄。导入快照不产生历史，实际放置在目标项目内提交一次。

原生桌面用 `capture_geometry` 保存当前文档中独立几何的不可变副本。`capture_component_geometry` 还可按当前修订、实例 ID、预期实例数和非空边面选集提取顶层叶组件中的独立几何。要求整族可编辑且未嵌套使用。保留实例的世界位置、方向、图层与涂装，不带出共享定义身份、组件轴和倍率记录。完整叶组件以空选集调用 `capture_geometry`，保留定义引用，普通组可含这类实例。粘贴时按文档历史、定义所有者、不可变网格、组件轴、倍率和资源重新核对。分离剪贴板引用的顶层所有者或剪贴板所在历史分支已消失时拒绝。仅剩普通组内的实例时，可重新复制整件。首个粘贴到顶层的副本接回已有定义。组内编辑须另走上述完整路径确认入口。插入到原首个嵌套实例之前时，文件所需的首个定义记录随事务转移，成员身份与尺寸路径不变。

在打开的叶组件内，`paste_family_array` 使用实例路径、预期实例总数、当前修订和已绑定的独立边面快照。位移使用世界坐标米。按点选实例的坐标系合入同一份定义，保留原有历史。替换已有阵列仍须明确授权和核对首次修订。受保护曲线、整组、跨放置图层和整件实例均拒绝。

`paste_rotation_array` 在打开的普通组内接收原几何快照、世界方向、世界中心（米）和有符号角度列表（度）。每个角度从原选区计算。本批不能重复同一转角或包含整圈。可含同文档中能复核的共享叶实例。跨项目新定义和暂存剪切快照不可用。替换时须额外核对原轴和中心，不能与平移阵列互换。

`paste_geometry_array` 按原点至各落点的世界位移（米）整批放置，单次 1 至 129 处，所选来源数与本次落点数的乘积不超过 256。检查组层级、图层、材质、精度、接合和文档修订。仅限确认后的 `replace_paste_array` 可以替换已有粘贴阵列，必须匹配同一份剪贴板快照、目标路径、首次修订、当前修订和已放置数量。跨层后不再依赖原网格下标。顶层和成员级事件均排除旧阵列中已经被吸收的临时副本。重排恢复的邻接构件不会自动进入选区。上述接口不接受外部序列化剪贴板内容。

工作台确认重排后，`replace_copy_array` 的单次变更事件只反映两个阵列之间的差异。被旧阵列接合的原件重新独立时以原 ID 列入 `created`，新阵列仍将其接合时不会重复列入 `removed`。副本选区以本次命令的输出为准。

直接旋转使用 `edit_topology` 的 `rotate_elements`。传入原始句柄 `expected`、`elements`、世界轴 `axis`、请求单位的世界基点 `pivot` 和一个有向角度 `degrees`。选区按原始点和面环展开。独立连通片在同一网格内按整圈旋转包围盒排除固定边面，重新核对存储后的法向、净距、闭合体和控制边。短角度也可能被保守拒绝。共享定义的基点以命中的实例为准。定位图片的正反面仿射坐标随移动部分旋转。沿外圈及每条洞边核对存储后的贴图误差，未选的独立片保留原坐标。

M215–216 增加 `rotate_with_folds`。使用与 `rotate_elements` 相同的参数和句柄，先尝试刚性转动。若选区连接未选顶点，且需要拉动邻面，则允许按 `move_with_folds` 的分割和继承规则折面。例如 `{"kind":"rotate_with_folds","elements":[{"kind":"vertex","index":0}],"axis":"y","pivot":[1,0,0],"degrees":60}`。这条变形路径要求绝对角度小于 360°。混合环仅接受三角面或运动全程保持一个局部坐标不变的无孔平面。定位贴图、光滑边与解析曲线仍受保护。按有向圆弧校验每一段的净距，再复核存储后的精度、朝向和引用。旧的 `rotate_elements` 仍不折开邻面。

M170 还允许沿原有直共边刚性转动同一网格的一侧。轴线必须精确穿过共边并平行世界坐标轴。摆放仅允许坐标轴的带符号置换。从 M171 起，两侧各占一个以共边为界的半平面，可从已有斜角继续。每段轴上边必须恰有两个反向使用，分别来自转动面和静止面。有向角度的绝对值须小于 360°。以各侧全部顶点的角度范围排除运动中两侧同向的情形，故跨侧点对的最小间距出现在起点或终点。另验舍入扫掠。轴上分割线可以转为折线，其他可编辑分割链及开洞控制必须保留。不拆分邻面。

同样的原始选区可使用 `rotate_within`。参数为 `elements`、世界方向 `axis`、以请求单位表示的世界基点 `pivot` 和 1 至 129 个有向角度 `degrees`。每个角度从同一原始选区计算。重排时不得将旋转序列改为位移序列。拒绝整圈、无有效位移、重叠或存储后不再严格共面的结果。

### 调整绘图轴

原生文档的 `change_axes` 步骤接收 `target` 和世界坐标点 `origin`、`red`、`green`，使用请求单位。红轴从原点指向第二点，第三点在垂直红轴的平面上的投影确定绿轴方向。点重合、共线或精度不足时整批拒绝。独立顶层组省略 `instances`。顶层叶组件须给出全部实例数 `instances`。实例数不符、实例被锁定、隐藏或嵌套时拒绝改轴。

命令以选中实例的放置矩阵为基准，将绘图轴存入对象局部坐标。事件记为放置更新，网格、实例变换和尺寸绑定不变。读取绘图数据时用 `Item::drawing_frame()` 取得当前实例的世界绘图轴，拾取网格仍用 `Item::world`。只含自定义轴且无累计缩放倍率的文件使用 `igz_format` 5，组的 `axes` 为列主序刚性矩阵。旧版可能无法打开。保存非单位倍率时格式改为 6，其他文件沿用原有格式。

### 在独立组内编辑成员

原生文档的 `path` 从根 ID 开始，末项为当前父组。工作台按当前修订读取直接子件的完整路径和句柄。锁定、隐藏、共享或无法保留引用的层级会阻止操作。

- 顶层原生编组和解组手势可转移部分或全部叶组件实例，包括普通组中的后代叶实例。按存储顺序复核顶层与组内的首个实例，二者指向同一网格。保留每个实例的 ID、位置、朝向、尺寸和材质。新旧顶层定义句柄均记录成员变化。普通配方未开放此操作。
- 仅限桌面原生手势，普通组内的局部几何可附加同层直属子组或叶组件实例，一起编组、解开新增的一层或联动移动、旋转。普通子组可含共享叶实例。编组时可仅选直属子组或叶组件实例，工作台用当前父路径和不带网格句柄的完整成员行绑定选区。实例不离开原根组，不改共享定义。原父级、修订、选区、关联实例和图层均须可验证。若编组使选中实例排到原内嵌定义之前，共享句柄随之转移。受保护的曲线归属变更会阻止提交。直接移动或旋转限对齐的父级。普通配方仍不能把无句柄的组件行提交为局部几何。
- `group_members` 单独提交，参数为 `path`、`name` 和 `selections`。每项含 `id`、`expected` 和 `elements`。选中全部原边和面时保留子件 ID 并调整尺寸路径。局部选区使用同一事务提取，邻面仍使用的原边留在原处。`ungroup_member` 使用 `path` 和直接子组的 `id`，检查子件变换后原地解开一层。变更事件的 `reparented` 记录父路径、原有成员、新提取成员和合并时的 ID 对。
- M252 工作台专用步骤 `reparent_objects`。原父路径 `path` 与目标父路径 `destination` 均从根开始，空列表是文档根。将 `ids` 中 1 至 255 个同级整件按原文档顺序追加到已有普通组或根。只接受独立的原生工作台请求。沿用原 ID 和网格，重算局部姿态与尺寸路径，继承材质在需要时转为显式材质。事件 `reparented.path` 是两侧公共前缀，`before`、`after` 是直接父 ID，`members` 是实际移动的整件。`updated` 包括受影响的根和共享定义所在根。无移除或新建事件。拒绝清空组、改动组件内部、锁定、路径不唯一、依赖不明及不能保持世界位置或外观的请求。
- 在一条 `rectangle`、`linework`、`radial_profile` 或 `draw_curve` 后追加 `place_member` 和父路径。几何使用世界坐标，写入前转换到父组，再核对存储位置。交互入口可把相接边界合并，附着折线续画必须仍命中原成员。显式批次不自动合并。`extrude` 可对一个独立平面子件单独提交，使用 `target.root_id` 和从根下一级到叶子的 `target.path`，沿用原始轮廓的曲线、涂装和顶点绑定。
- 工作台确认的 `erase_elements` 可以在同一组内同时处理整片和局部。仅在明确列出某成员全部边和面时才可移除该成员。重做再次检查移除授权。无法保留父组中至少一个成员时拒绝整批。组内成员增减写入事件的 `members.path`、`created`、`updated` 和 `removed`，顶层只报告根更新。缩短已合并的局部阵列时，恢复的原成员出现在 `members.created` 中。

`group_elements` 使用 `name` 和 `selections`，每项为 `id`、`expected`、`elements`。同批随后逐项提交对应 `edit_topology` 的 `erase_elements` 并设 `keep_shared: true`。校验网格、句柄、顺序和原始选区完全一致，保留支承剩余面的边。可见面包含的隐藏边按原标记复制，未选邻面的共边保留在原网格。禁止单独复制或擦除隐藏边。涉及无法迁移的尺寸端点、受保护属性、隐藏面或锁定内容时原子拒绝。

原生桌面从单一独立网格制作局部组件时，将选区提取到新定义，命名后转为组件并分离原选区。内核逐一比对原对象、选择行、网格句柄、新对象别名和步骤顺序。该组合只用于原生工作台。保留原放置坐标系，共用边、尺寸、层锁和属性保护同编组。

原生工作台独占步骤 `component_elements` 使用 `name` 和 2 至 255 个 `selections`，每项带独立来源的 `id`、`expected` 和 `elements`。逐项验证后将所选几何投到同一坐标系，保留正反面贴图位置，共用相容的接触边。只选面会留下未选边，整片迁入新定义前检查原对象的外部绑定。预览不消耗原对象，确认提交只产生一个事件。普通配方、插件、重复来源和追加步骤均被拒绝。

原生工作台在普通组内按 G 时将当前选区转换成单步 `component_members`。`path` 到已打开的普通父组为止，`name` 为新名称。`selections` 只含一个直属独立散成员的 `id`、从原实例读出的 `expected` 和非空 `elements`。沿用当前修订和可写授权。选满边面时保留 UID 并原位建立定义。局部提取在同一父组下新增叶组件，保留未选边、邻面和相容属性。返回 `Outcome::Object`，事件的 `changes.members` 记录父路径、原件更新和可能的新件。撤销恢复原始选择行。拒绝共享定义、跨父路径、受保护边界、无关点及无法保真的引用。禁止在配方、插件和组合批次中直接提交此步骤。

`make_unique_member` 仅供工作台在打开的普通组内绑定。`path` 为父组路径，`id` 为直属实例，`expected` 为含该实例的完整原路径与网格句柄，`name` 为可选新名称。只允许同步重命名同一实例。提交前检查全部同伴和受保护引用。保持该实例的 UID、变换和几何，剩余实例继续共享，必要时把原定义移交给仍在使用它的实例。带受保护曲线的持有者、隐藏面、图片或定义冲突会使整个操作失败。撤销与重做均为单步。不能通过配方、插件或多操作批次预先绑定该步骤。

同一个 `group_elements` 的可选 `whole` 数组可列出同时编入组的完整独立根对象，不能和局部来源重复。完整对象保留 ID。事件中的 `changes.reparented.members` 标出改父级的成员，原地修改的来源保留在 `updated`。

普通 `erase_elements` 需要单独确认的移除权限。只允许同批移除不同的独立目标，不能混入其他编辑。移除面保留边，兼容的共面分界边按原序合并并记录后继。空洞内圈断开前检查补面区域，完整内嵌面按相反方向的同一圈合并。其余未选边可成为散线。合面时要求两侧属性与定位一致，并在存储后复核映射。贯通孔边和多重邻接不执行补面。局部操作无法清空整个网格。混合删除的专用首步 `remove_selected_roots` 列出明确确认的整件 `ids`，其后必须为其他网格的逐件局部移除。整件与局部合计最多 255 个目标。原有 `remove_objects` 仍须独占配方。工作台插件不获得移除权限。

原生工作台在编辑范围内确认局部删除时，允许同一父路径下互不重复的 `member`，或单个顶层组件的 `definition` 并核对 `expected` 实例数。每个目标均需当前修订的完整路径句柄。常规成员删除禁止混入整件、辅助对象、其他编辑或插件命令。原生确认入口 `remove_reviewed_members` 另可移除一起核对过的同层完整普通子组，参见前述移除权限。若选取同层的直属叶组件实例或含实例的普通子组，`remove_reviewed_member_selection` 要求在全部已核对的完整成员 ID 之外，另传本次逐个确认移除的组件实例 ID，含所有后代。仅选择完整的直属子组或实例时，用 `remove_reviewed_children` 传入修订、完整父路径、直属成员 ID 和全部实例清单。该入口独立核对父路径及移除授权。不能重复、漏列或留下空组。首个内嵌成员被移除时，按存储顺序由首个剩余实例接管定义。原生剪切须在确认前调用 `prepare_member_cut`，仅在移除成功后替换剪贴板。返回 `None` 时保留本次捕获的引用，返回快照时使用已重定向的引用或完整的内嵌定义。成员变更和原顶层定义的实例计数变化进入同一事件。重做仍需移除权限。组内独立成员或已确认共享定义的单面平面轮廓可以按命中面提交推拉，保留原有邻接、图层、材质与尺寸检查。顶层独立轮廓仍走整件拉伸。

### 独立圆与正多边形

原生文档的 `radial_profile` 接收圆心 `origin`、正半径 `radius`、边数 `sides`（3 至 512）和 `smooth`。距离按配方单位。可传 `plane` 的法线 `normal` 和首点方向 `x_hint`。圆与正多边形分别使用柔化和硬侧边。FM 的 `formo.radial.v1` 记录米制半径、高度、边数与柔化模式。重开须与边、面和曲线编号一致。支持 `extrude`、`set_height` 及两个径向倍率相同的 `scale`。局部提取和改拓扑无法保留圆环时整批拒绝。

### 原生分段曲线

开发版 M122 至 M123 中，`copy_elements`、`group_elements` 提取跨界弧上的单个分区时，以该面的实际外环决定带入的新弧段。仍由原网格使用的弧保持原编号。只选部分裸弧段、所选面在同一弧上留下不相连的区间，或提取后无法证明剩余共点关系时，拒绝整批操作。经复核的 `erase_elements` 选中完整共面分界弧时，分别合并每个区间两侧的相容面，保留穿过该弧的另一条分界。多对原面各自指向对应的新面，已删除的边没有后继。尺寸若绑定在将消失的顶点上会阻止提交。旧版可能拒绝读取只在一段弧上有双侧面的文件，请先另存副本。
开发版 M120 至 M121 允许原生交互在同一可编辑成员内用两点弧一次切分一系列可见共面分区。沿用绑定目标的 `Get` 和 `DrawCurve` 手势，显式批量建模保持原有语义。每个分区只经过一次，弧段碰到直分界时分段并共享接点，整条弧保留一个编号。请求的采样段数不一定等于存储后的边数。用 `resolve_elements` 查询分界和各原面的后继，每个被一分为二的元素均有两个结果。不要用旧序号直接继续编辑。间隙、重复经过同一面、折面、不可见或可能改变旧边位置的交点会阻止提交。早期版本可能无法打开此类文件，请保留副本。
开发版 M118 至 M119 的 `PullFace` 支持两个自由面片沿一条完整弧线共用连续侧壁。位于同一支承面上方的两顶面可交错、追平、分开。等高时以静止顶弧为准，`resolve_elements` 将移动顶边与静止顶边解析到同一后继。分开时旧边留在静止一侧。旧顶点若没有后继且受尺寸约束，将拒绝该笔事务。每次成功后重新读取网格句柄。共享定义、非连续接缝、丢失材质或部分弧段仍拒绝。旧版可能无法读取这类显式网格。
开发版 M116 至 M117 沿用原有 `PullFace` 事务和句柄。带完整弧链的自由面支持多个内环，外环与内环均按有向侧壁匹配各自底环，独立内面保持原位。继续推拉只移动顶面和侧壁的相应顶点。混用局部底环、缺段、越过底面、受保护或无法保持引用的编辑均可被拒绝。普通直边墙洞继续使用原有开口编辑控制。仍使用显式网格标记 2，旧版可能拒绝带此类弧线的 FM 文件。
开发版 M114 至 M115 的工作台绘制可将直线端点接到开弧的已有顶点或弦段中点，支持轮廓外支线和可验证的横穿线框。保持原曲线编号及每个子段的方向。用原句柄调用 `resolve_elements` 时，被切分的边返回 `ambiguous` 及所有有序后继，其余边即使换序仍返回各自的后继。顶点按实际存储顺序重映射。使用者必须处理多解。沿用网格标记值 2 及拓扑记录，旧版可能拒绝弧上有分支的网格。批量构造不自动联接。
M236 在已确认的顶层移除中，如果同一定义仍有实例且没有嵌套同伴，原网格由下一个顶层实例接管。整行曲线编号一起转移，写出顺序改变时才需固定编号。普通 remove_objects 不获得交接权限。

M237、M238 对存留共享网格分别用原树和结果树的 `FileTree::owner` 解出唯一 FM 写入位置。剪切后有嵌套同伴、仅剩组内实例、首次粘入更早的组、调整组内顺序或封组解组时，按同一已核验网格的完整曲线行移交，不用形状相似性匹配。剪贴板引用仍优先选顶层可编辑实例。混合剪切重建已完全移走的定义，保留有同伴的实例关联，仍检查目标深度、自身子树、源修订、材质和编辑权限。

M235 组内核对过全部原始边和面的独立散面成员移除时，与已确认的整件子组一样复核所有存留曲线的编号。仍须通过编辑范围、删除权限、非空父组和引用检查。

M113 对局部删除和封组先比较旧写入器生成的编号。移走一条完整弧后，若原文件后续定义会被重新编号，改用下述 FM 23 保留其身份。若编号仍然一致，不需要为这次操作升级格式。
开发版 M111 至 M112 允许在同一编辑范围接通两条有编号的独立弧。沿用工作台手势和原始句柄，普通批量创建不自动合并。合并既有弧或移除前段导致剩余曲线在同一定义内换序时，原生文档可写 FM 23。顶层 `base_format` 保留原几何与显示所需版本，`curve_ids` 按文件中首次定义的对象 UID 存放有序正整数，逐个对应从 1 起的曲线槽位。每条边仍写原有 `curve`。重开检查数量、全局唯一性、有效范围及每条边与表的一致性。旧读者会拒绝 FM 23。撤销首次迁移恢复原格式，未触发的工程仍按原规则保存。该表不替代拓扑句柄、修订或实例路径。
开发版 M110 允许对普通组内的独立面片提交 `TopologyEdit::RoundCorner`。用完整的 `Target::Member` 和同一修订读取的原始句柄，沿用顶层的外圈凸角、净距及属性限制。组件定义、脱离共享定义的同次编辑、缺失或失效句柄仍拒绝。原生 Ctrl+S 保留当前会话的编辑范围，不将组内选区或当前工具写入 FM。
开发版 M108 的工作台手势可在普通组内用 `Get` 绑定原成员，接着 `DrawCurve` 并在同一父路径 `PlaceMember`。只在同一编辑范围内处理接触，跨父路径、破坏曲线编号或不能保留尺寸的操作仍拒绝。桥接两条独立直线后重输段数，要求原端点、存留成员和被吸收集合不变。只在首次合并的事件列出被吸收对象，重输发布存留对象更新，撤销可恢复原两条线。显式批量构造的语义不变。
开发版 M107 支持通过 `Target::Member` 编辑普通组内独立成员的完整分段弧。用同一修订读到的完整路径和句柄提交 `CopyWithin`、`RotateWithin`、`EraseElements` 或 `PullFace`。复制依据原始选区计算每个偏移及转角，新的曲线沿用前一份提交前的接触检查和连续编号。仅复制直边时不生成弧标记。提取到子组仍走 `GroupMembers`。解组时若完整有向弧与静止成员精确匹配，按 `ParentChange.joined` 恢复存留成员。共享定义编辑不在本次开放范围。
开发版 M105 至 M106 沿用 `CopyElements`、`GroupElements`、`TopologyEdit::EraseElements` 和既有选择句柄。显式网格中只有完整弧链才可提取为新定义。复制面自动包含环边，选择单条弧时不带邻面。目标的弧链从新编号开始，不复用原件的历史引用。单个定义内删除或提取不能重排幸存弧的编号。若会拆断一条弧，返回 `curve_selection`，若会改变其他编号，返回 `protected_curve`。工作台移除仍须复核当前修订和选区。精确复合时，`ParentChange.joined` 记录吸收的成员与存留对象，`members` 保留变更父级的成员，`updated` 报告存留对象。继续使用 `Changes::top_level_delta` 计算顶层数量。该路径限顶层未编组的显式网格。使用 M106 或更新版本读写。

开发版 M104 的 `TopologyEdit::PullFace` 支持顶层独立混合网格上的单环自由面，原面必须包含完整的有序弧链，提交时提供当前句柄。首次推拉保留底弧，为顶弧分配独立编号。重开后按侧壁的有向四边形和底环恢复整条顶弧，继续推拉不再增加编号。拾取使用 `edit_controls().pulls` 和 `PullTarget`。未通过完整弧链检查时可返回 `arc_pull`。多环、组内、共享台阶变高以及只选弧形侧壁的一段不适用。需 M104 或更新版本读取。

开发版 M103 的混合网格按首次出现的顺序将独立曲线映射到 1 至 255，0 仍表示普通边。曲线须连续、有序并满足原环邻接约束。加入第 256 条时返回 `wire_capacity`，不写历史。网格和编辑规模限制独立生效。FM 保留已读入的稀疏曲线编号，新增曲线沿用原有前两个位置，其余从未占用的编号区间分配。超过两条曲线的混合网格请使用 M103 或更新版本读取。

开发版 M102 可在拾取快照上调用 `PickSource::rounded_arc_corners(first)` 取得第一条直边可用的原角点信息。`ArcCorner::equal_leg` 沿原两条支承线的交点量距，`already_rounded()` 标识是否需要保留旧弧。结果只适用于原实例和快照。工作台把较大的弧作为 M100 绑定可见面的 `draw_curve` 交互提交，使用同一事务保留原弧并增加分面。后一次操作不调用 `round_corner`，因为此时不存在待裁的原顶点。沿用混合网格和曲线编号限制。

开发版 M101 新增 `edit_topology` 的 `{"kind":"round_corner","edges":[0,1],"distance":500,"segments":8}`。应传递同一对象的当前 `expected` 网格句柄。示例在毫米请求中从公共顶点沿两条边各退 500 mm，生成八段相切弧。distance 是沿边距离，只有直角时等于半径。段数为 2 到 720，并受存储间距、实体边界与预算限制。限定为独立顶层可编辑面外圈的凸角，角上只允许两条普通直边，每条边仅用于这个面。原边缩短，保留边、面与饰面引用，原顶点在关系表中的目标为空。尺寸端点丢失、邻接干涉、图层保护、编号不足时原子拒绝。FM 沿用显式曲线标记，最多两条弧链。含单侧圆角的文件使用 M101 或更新版本打开。

开发版 M100 允许交互绘制开弧的端点分割直边。顶层工作台还可把直边内部起笔的两点弧绑定到可见面的原对象。每段必须由同一面完整支承，两个端点均在外圈，洞分配给对应子面。边和面分割保留一对多引用，两个子面沿相反方向共用弧段。此类 FM 沿用网格标记值 2，须使用 M100 或更新版本。独立批量构造不自动执行这类分割。

开发版 M99 的顶层交互绘制支持开曲线与线框端点接合。批量配方仍保留显式拓扑。FM 混合线框写入 `formo.mesh.v1` 值 2 和拓扑历史，边上的 `curve` 编号按首次出现映射到两个独立路径，历史核对各段角色。旧原生版无法打开这种混合定义。独立曲线继续使用下述格式。

`draw_curve` 接收依次排列的世界点 `points`，使用配方单位。开放曲线最多 721 个点。重复首点时建立平面轮廓。可选 `center` 连接起点和终点形成扇形，直边不归入弧段。闭合后最多 512 个角点。沿用旧版分段曲线语义，读取和拾取使用原始有向边，FM 的 `formo.curve.v1` 记录连续曲线边数。平面推拉产生两个独立曲线编号。单独复制完整平面时保留其曲线定义。拆段、曲线相交合并或改组导致其他曲线重编号时整批拒绝。

### 原生辅助线与辅助点

原生文档的 `add_guide` 接收 `point`。可选的 `origin` 是辅助点虚线的起点，`parallel_to` 是平行辅助线参考边的两个点，两者互斥。给出其中一项后还可用带符号的 `distance` 沿指向或垂直于参考边的方向定距。所有坐标和长度按配方单位提交。结果和 `list_guides` 的分页条目使用世界米，直线含单位向量 `direction`。辅助对象使用当前可写图层，独立于网格和统计。原生文档最多 8192 条。

`remove_guides` 需要独立确认的移除权限，独占普通配方。原生工作台可将同一次确认的辅助行放在几何删除之后，合计最多 255 个所属对象及辅助行，任一失败整批回滚。插件不能使用此入口。`indices` 是本次观察修订下从零开始的行号，最多 255 个，不能重复。隐藏或锁定的图层阻止整批移除。事件含 `guides_changed` 和 `document_data` 主题。撤销恢复原序。FM 保留点、参考起点、方向和图层。`add_guide_circle` 需要 `center`、`normal`，以及 `radius` 和 `rim` 二选一。圆周点沿法向投影到圆所在平面。读取结果的 `point` 表示圆心，`direction` 表示法向，`radius` 是以米计的半径。FM 的 `guide_circles` 数组与 `guides` 分开保存。重开后先列点和线，再列圆，操作前必须重新取本次修订的行号。

用 `rotate_guide` 绕世界轴旋转辅助对象。提供当前修订的 `index`、`axis`、带符号的 `degrees` 和使用配方单位的 `pivot`。旋转会同步变换辅助点引线的起点、直线方向和圆法线，保留半径。多选时在同一事务中逐项提交，任一行不可写则整批拒绝。可用 `copy: true` 复制到原图层。

用 `translate_guide` 移动单个辅助对象。按修订提供 `index` 和三维 `delta`，位移按配方单位。`copy: true` 将副本追加在原图层，保留引线起点相对位置、方向和半径。移动原件返回 `guide_moved`，复制返回 `guide_added`。同一批的 `list_guides` 读取前面步骤的暂存结果。读取旧修订的行号、目标图层不可写或坐标损失精度会导致整批失败。

### 原生文档定北

`get_north` 读取相对 +Y 顺时针的角度。原生 `set_north` 需要模型写入和资源写入授权，`degrees` 按六位小数归一到 (-180, 180]。同批后续读取能看到新值。变更事件用 `document_data` 主题和 `changes.north_deg` 的 `before`、`after`，不改变几何。零度省略文件字段。含未支持定位信息的文件仍须通过整文件等价校验。

### 联动移动点边面

在一次 `edit_topology` 中提交 `{"kind":"move_element","element":{"kind":"edge","index":5},"delta":[250,0,0]}`。位移按请求单位沿定义局部轴，转动或镜像后的世界位移由宿主先转换。用本次读取的句柄绑定 `expected`。对象和组件范围沿用[局部编辑规则](#局部拓扑编辑与引用)。

- `move_elements` 传入非空的 `elements` 数组。每项使用与 `move_element` 相同的种类和索引，不能重复。选中面及其边时，共用顶点只移动一次。整体检查路径、受保护的相邻几何和落盘精度。保留原面环，不允许隐式折面。
- M213 起，原生 M 的局部平移改用 `move_with_folds`。例如 `{"kind":"move_with_folds","elements":[{"kind":"vertex","index":2}],"delta":[0,0,250]}`，外层 `edit_topology.expected` 必须是当前摆放的网格句柄。只折开请求与落盘精度一致判定为非平面的无孔直边面。每个待折环最多 130 个角，每笔最多 128 条新折边。新面继承原层与双面涂装，折边沿用面图层，原面指向全部子面。隐藏、定位贴图、解析曲线和原有编辑控制不能保留时整批拒绝。
- 原生工作台混选直属独立组和局部网格后，`Document::execute_gesture` 可以在同一打开的普通组中，按原网格句柄提交若干 `move_elements`、`move_with_folds`、`rotate_elements` 或 `rotate_with_folds`，最后附上明确列出同层子组的 `edit_objects`。若仅移动或旋转完整普通子组或叶组件实例，可单独提供一次 `edit_objects`。每个目标均使用完整 `root_id` 和 `path`，不能指向普通散网格。内核从首个目标确定父路径，复查修订、可写父级、目标唯一性和成员归属。逐个验证世界位移与各网格局部位移一致，或使用相同的世界轴、基点和角度。父组的世界轴需与坐标轴对齐。闭合子组按原 ID 更新放置记录，后代、关联尺寸与局部网格一次提交。常规配方仍不开放子组放置编辑。
- `move_connected` 接受相同的 `element` 和 `delta`。以原始点、边或面为起点，沿共点的边和同一面的所有环扩展，包括内环。它不会按坐标重合跨对象扩展。定义中其他不相连的几何保持不动。桌面三击后按 M 时，局部连通部分使用这个操作，整件连通时沿用对象移动。
- `vertex` 只平移该点，`edge` 平移该段的两个端点，`face` 平移外环和所有孔环。共享原顶点的边面一同变化。相同位置的其他对象各自独立。原始顶点和边序保留，已有标注随真实锚点更新。只有 `move_with_folds` 可将原环分成多个面。保持直线分区完整时用 [`move_partition_edge`](#沿支承移动共面分界)，同时改贯穿孔两侧宽度时用 [`move_opening_edge`](#沿邻边调整贯通孔)。
- 选择可写、可见的直边和面。支持合法孤边、开放面、多面共边、带孔分区以及可继续控制的共角凸起。除显式请求 `move_with_folds` 外，上述移动命令不自动折面。移动命令本身不跨对象焊接或解除原参数约束。原生桌面的[交互接边](rust-standalone.md#共用点和边)在同一事务中处理可验证的未编组边界。不能保留的解析曲线、软边、隐藏几何、受保护附加数据和参数化洞口会拒绝。显式定义的编辑保留受支持的边色、双面涂装和图层。
- 位移超过 0.1 mm，存储时逐轴误差小于 0.05 mm。每个受影响的面的目标位置在请求和存储精度下都要保持平面。运动全程检查原图内的非关联点、边、面和空孔，要求超过 0.1 mm 的安全间距。检查相邻面时只允许拓扑可证的共边或共点。保留面朝向、闭壳方向、已有推拉与洞边控制。若不能证明可行，连同同批其他步骤一起回滚。
- 交互预览显示关联轮廓和候选折线，确认时再验证实际扫掠。单次最多 262144 个分离区间检查，单对递归深度最多 26。预算不足、退化或临时三角剖分不能证明不穿越时会拒绝，即使终态外观看似可行。服务返回 `move_contact`、`limit` 或相应几何错误。见[拒绝样本](../rust/formo_core/tests/draw_path/linked.rs)。

### 闭合边线成面

对[斜线框](../examples/model/inclined-wire.json)先移动外侧边，再用最新句柄提交 `{"kind":"fill_loops","eye":[500,1000,4000]}`。已有面时拒绝。所有可见直边须组成一个平面外环与最多 32 个互不接触的孔，总共最多 512 个角点。每点恰接两边。按最大投影面积选择外环，再验证包含、相交、平面和三角剖分。混排、反向及孔在前的边流都保留原始有向边、顶点及标注。可选的 `eye` 是定义局部坐标，遵循 [`close_path`](#连续画线与闭合成面) 的新面朝向规则。孔的绕向与外环相反。

创建的面可用 `pull_face` 推拉。已有 `fill_profile` 继续处理普通局部 XY 线组，`close_path` 补一条闭合边，`fill_loops` 只使用已经闭合的原边。联动移动和显式批量建图都不隐式成面。

### 在实体侧面分区和开窗

[完整示例](../examples/model/free-window.json)用毫米。先以 `rectangle` 画 4000 × 200 的底面，以 `extrude` 拉高 3000。下面是同一批中对同一个对象按顺序提交的三个 `edit`。索引对应示例当时的图，不能照搬到其他实体。

```json
[
  {"kind":"inset_rectangle","face":2,"corners":[[1400,0,900],[2600,0,2400]]},
  {"kind":"pull_face","face":6,"distance":-200},
  {"kind":"move_opening_edge","edge":13,"distance":300}
]
```

| 步骤 | 可验证的结果 | 拒绝条件 |
| --- | --- | --- |
| 在面内画矩形 | 用定义局部坐标系的两个对角点。保留原外圈和已有孔，新增一个孔和同向内面，二者继承原面属性。原面引用产生两个候选 | 面须与定义的一张坐标平面平行。矩形须在实际外环内且避开孔洞。先完成已有待推面。每个角点距面须小于 0.05 mm。宽、高和四周余量都须大于 0.1 mm，按实际存储坐标复核 |
| 推凹或调整深度 | 沿内面法线输入负值向内推。短推保留底面和四个侧壁，继续推拉时沿用同一底面和各个侧壁。正值可减小已有的凹进深度。每次从**当前底面**计算增量 | 要求有可确认的矩形内面，沿法线存在完整覆盖它的反向平行面。位移绝对值、实际凹进深度和余厚均须大于 0.1 mm，`keep_base` 为 `false`。不支持越过起始面向外凸出 |
| 推至背面打通 | 输入负值，推距绝对值与剩余厚度之差小于 0.05 mm。底面消失，原底面引用报告 `removed`。前后圈和四个侧壁仍在，后续面索引及属性行按来源顺移 | 仍要求本次推距绝对值大于 0.1 mm，内外环和所有侧壁须匹配。超出背面容差，或仅剩无法保真的薄片，返回 `pull_depth` |
| 移动一条洞边 | 选择前或后表面孔环上的原始边。正值扩大，负值收窄，四个对应顶点一起移动。相邻面和标注仍指向原对象 | 矩形窗的两圈与四个侧壁须完整匹配。一般轮廓见[孔环联动](#沿邻边调整贯通孔)，移动后仍须留足余量。紧凑参数墙用 [`resize_prism`](#调整正交棱柱与墙体洞口)，不能靠移边改写成普通网格 |

推穿和移边按当前拓扑判断，不需要保存特殊的墙对象或记住上次工具。重新打开后先读当前句柄，用新 `base` 和 `expected` 继续编辑。单独画一个矩形分区并不保证对象满足推穿条件。可在带地面的[连续墙带](../rust/formo_core/tests/window_opening/connected.rs)和带斜屋顶的平面墙身上从不同方向开孔。各次推拉只在同一对象、同一连通范围内找背面。侧壁存在无法配对的分割、路径穿过其他面或孤边、对应关系不明确时拒绝。范围外的自由边、原始分割和墙脚三面共边保留。

[双窗示例](../examples/model/two-windows.json)在同一面开两扇窗，然后只加宽第一扇。正背两面可交替操作，矩形孔须互相分离，单面最多 32 个孔，含待推矩形。每一对孔在面内至少沿一条局部轴须有超过 0.1 mm 的间隔，移动时也要避开待推面。提交前会对实际存储值复查。间距不足返回 `opening_gap`。内核按坐标、反向环及各侧壁配对，允许两面孔序和环起点不同。示例结果为 24 点、36 边、14 面的单个封闭体，左窗宽 800 mm、右窗宽 1500 mm，体积约 1.71 m³、表面积约 22.02 m²。

[窗与壁龛](../examples/model/window-niche.json)中，先把右窗推穿，再将左侧内面 10 推入 80 mm。壁龛未穿时，正面两个内环，背面只有一个。模型有 24 点、36 边、15 面，体积约 1.944 m³。保存重开后在内面 10 输入 `+20` 回拉，再输入 `-140` 即贯通，体积约 1.80 m³。也可直接输入 `-120` 打通。每次用新句柄。侧壁首次生成时继承原内面的双面纯色和图层，续推时保留各自的涂装。原大面与矩形内面均为分割前面的候选后继，推穿后只剩原大面。打通前可移动另一扇通窗的边，不能再分出新的待推矩形。

单窗示例只创建一个对象。移边后应为 16 点、24 边、10 面，净宽 1500 mm，净高 1500 mm，体积约 1.95 m³，表面积约 23.5 m²。末尾三条射线分别穿过新扩的区域、击中墙面和从洞内击中右壁。整批只产生一次历史。用独立桌面逐步绘制时，每个确认动作各有一次历史。参见[内核回归](../rust/formo_core/tests/window_opening.rs)、[跨入口对照](../tests/test_formo_model_free_window.py)和[按世界坐标定位的插件](formo-plugin-api.md#用世界坐标定位洞边)。

### 矩形接合已有边界

`inset_rectangle` 的 `join_boundary` 默认为 `false`。普通面内分区继续保留四周净距。传 `true` 后，矩形的一整侧可以贴合外环上连续、同向、共线的一段边界。接触的两端都要有直线延续。落在已有分点时，原坐标和存储坐标必须能够确定同一个点，复用其身份。新增点须离原分点超过 0.1 mm。贴合位置与边界的偏差须小于 0.05 mm，沿原边接合并复查存储精度。其余边界和孔边净距须超过 0.1 mm。遇到转角、折返、第二条贴合侧或归属不明时拒绝。显式 `build_mesh` 的边面保持调用者指定的拓扑。

- 只在需要新增接触点的位置拆边，同时更新全部相邻环，包含三面共边。两点在同一原边内部时产生三个后继，在不同边内部时各产生两个。中段保留原分点、边序与属性。新增内面和原大面仍然是原面的两个后继。现有参数化正交门窗墙保留 `resize_prism` 控件。
- 触边分区只支持一次推到完整覆盖它的反向平行面，`keep_base` 为 `false`。未到或越过背面返回 `boundary_depth`。同一支承面的两个环可以接合成一个环，一个外环也可能分成两面。保留两侧和过梁共三个侧壁。前后两面可以有不同的分段，全部接触段须由同一支承面反向覆盖。只有失去全部面引用的接触段才会消失。仍归地面所有的中段保留原顶点。若穿透会留下不连任何边的孤点，整步拒绝。
- 用 `move_opening_edge` 移动任一侧的对应边时，向另一侧同步四个顶点。保持位于同一直边上的地面分点，拒绝导致额外面变形、触及固定分点、跨越孔环或其他边界的修改。即使地面只接在中间一段，也检查两侧端点扫过的完整区间。供拾取的编号仅在对应的摆放、定义和修订下有效。历史中的消失项为 `removed`，一对多为 `ambiguous`，按需重新读取匹配。带有三后继的边来源仍写入 `formo.topology.v1`。仅接受两个后继的旧版会拒绝含此类记录的 FM，旧文件在新版中仍可读。
- [原生 Rust 例子](../rust/formo_cli/examples/connected_room.rs)和[实测](../tests/test_formo_model_connected.py)演示如何先查询再提交。按射线重新选中分区后的内面，移边前用 `snap_points` 取当前原边。已存在对象的写入使用 `expected` 和当前 `base`。在空白文档重现录制的配方时可使用批内别名。整批成功只有一次提交，任何失败均回滚。

### 按外边位置分割面

在 `edit_topology` 的 `edit` 中提供当前的面和两个边界点。下面的[完整配方](../examples/model/divide-face.json)在 8 m × 6 m 楼板距左边 3 m 处画一条分界线。

```json
{"kind":"cut_face","face":0,"ends":[{"edge":0,"parameter":0.375},{"edge":2,"parameter":0.625}]}
```

两个边序号都取自同一份编辑前的网格。参数无单位，沿各边存储方向从 0 到 1。端点直接复用，内点使相邻面环同步增点。边界必须属于指定面的两条不同外边。分界线内部须严格在面内，不能沿原面边界、碰孔、穿出凹面或擦过其他环顶点。内核校验计算位置及落盘精度下的分割，任一失败都不保留拆边。完整的孔分别归入子面。分出的边和面继承原属性，新建的分界段使用默认层，锁定时拒绝写入。

**沿分界线接合孤边。** `cut_face` 的可选布尔值 `join_crossings` 默认关闭。普通分割碰到未连接的边时返回 `crossing`，不留交叉线或重边。桌面 L 工具按住 Ctrl 起笔时启用接合，CLI、MCP 和 Rust 插件须显式指定。批量 `build_mesh` 仍保留输入的连接关系。

- 只处理同一可编辑拓扑内与本次分界线实际相交的可见直线孤边。十字交点只拆一次，两个子面和原孤边共用新顶点。丁字接头复用原端点。落在分界线上的完整共线段沿用原边、图层和颜色。每次最多接合 64 条。见[斜面样例](../examples/model/join-wires.json)和[接合实现](../rust/formo_core/src/model/topology/edit/crossings.rs)。
- 按局部米坐标检查三维有限线段。二维投影重合本身不能触发接合。遇到已附面、隐藏、软化或跨出平面的边，局部重叠、共点关系不明确或新增分点间距小于等于 0.1 mm 时拒绝。已有连接可正常共用端点。按原始坐标和存储坐标核对接触关系，原交点到最终值任一轴的偏差须小于 0.05 mm。变形段若产生额外接触，返回 `precision`。
- 参数化的带孔或带凹口正交棱柱用 `resize_prism` 继续调整。若切开洞口侧壁会失去原有的推拉或移边控制，返回 `opening_controls`。允许切开能保留控制的墙面区域。

编辑已有对象用当前的 `expected` 句柄和修订，组件按原有 `scope` 规则。原面和拆开的边各有两个后继，查询返回 `ambiguous`。[跨入口用例](../tests/test_formo_model_cut_face.py)覆盖镜像实例、带孔楼板、孤边、多面共边、失败整批回滚和保存重开。工作台和[公开插件](formo-plugin-api.md#按世界坐标分割已有面)都通过原边捕捉和 [BoundaryPair](../rust/formo_api/src/topology/division.rs) 对齐两处原始邻接。对 `cut_face`，两点须在同一面外环，顶点命中时按该面环的出边和原始方向返回参数。工作台按当前机位核对起止点和整条线段的可见区域，插件提供显式面引用。没有公共外环或有多个候选外环时拒绝。`cut_face` 仍严格校验原始边和分界线。

### 跨已有分区画直线

`cut_face` 仍只处理一个原面。用 `cut_across` 提交按画线方向依次经过的 2 至 64 个不同原面，起点取自首面外环，终点取自末面外环。所有编号来自同一个编辑前的句柄。下面的编号仅对应[三块相邻斜面](../examples/model/span-panels.json)的原始网格。重开或修改后先查询。

```json
{"kind":"cut_across","faces":[0,1,2],"ends":[{"edge":7,"parameter":0.5},{"edge":3,"parameter":0.5}],"join_crossings":true}
```

- `faces` 限定本次允许分割的面。内核检查同向、共面和实际接合关系。相邻两面的外环在直线上须有唯一可用的交接位置，通常取共边上的交点。能复用的原顶点直接沿用。漏报中间面、折面、重复面、沿缝重合、穿孔或跨多个摆放时拒绝。隐藏、软化和曲线接缝不作为直线分界。
- 路径只填直线真正穿过内部的面。交接用到原顶点时，顶点须在三维中与整条直线共线。若有三条或更多边相接，[检查该点周围的环](../rust/formo_core/src/model/topology/edit/span/junction.rs)。每条接缝须有唯一反向相邻面，整圈可见、同向，同时符合进出两侧的支承平面。每个扇区至多半周，直线只穿过其中两个扇区的内部。只有共点、缺面、绕两圈、隐藏扇区、弯折、共点有额外孤边或沿原边画时拒绝。未穿过的面不会拆分。
- 保留原接缝。按原边计算交点，必要时同步拆开两侧面环。每段用单面的弦和孔归属检查。分别核验存储前后的位置、先后次序、孔洞及孤边接触。不能保留已有推拉或移边控制时整笔失败。`join_crossings` 只决定如何处理孤边，默认关闭。开启时按整条直线求交，再分配给各段，共用 64 条接触预算。
- 交互分割在第二次点选时按当前机位检查整段可见性，包含中途的遮挡和接缝。显示三角形只提供候选覆盖。原始面和原始边决定实际连接。无界面调用显式给出路径，不验证相机遮挡。两种入口均由同一个[内核操作](../rust/formo_core/src/model/topology/edit/span.rs)按同一修订提交。每个原面独立传递属性，拆开的边和面各有两个后继。成功只有一次历史和一次事件，预览和失败均不留部分接点。
- 样例从两端中点横向贯穿，重开后应有 12 点、17 边、6 面。两个交点各连四条边和四个面。见[跨入口验证](../tests/test_formo_model_span.py)和[插件的世界坐标用法](formo-plugin-api.md#按世界坐标分割已有面)。
- 在[九格斜板](../examples/model/inclined-grid.json)上，从 `[0,0,0]` 到 `[5000,4000,2000]` 画对角线，单位为毫米。两个交点各有四个相邻面，但整条路径只含三个面。分割后保持 16 个点，增加三条边和三个面。顶点和原边引用唯一，原面拆分后返回多个后继。见[尺寸与历史核验](../tests/test_formo_model_junction.py)。

### 面内闭合分区

[`inset_loop`](../examples/model/raised-profile.json) 在 `edit_topology` 中接收当前面 `face` 和 3 至 256 个局部三维 `points`，按配方单位解释，末点自动连回首点。传简单环，首点不要重复。可凹、可反向、可带共线分点。选择同一摆放中的一个可见面。轮廓须在面内，与现有内外环的距离大于 0.1 mm。可完整包围旧孔，内面接收这些孔，外围保留其他孔。贴边、跨孔和自交不属于此操作。

按原面法线投影，输入离面距离、落盘后的离面距离及各坐标轴从输入到保存位置的偏差都须小于 0.05 mm。复用[分界线接合](#按外边位置分割面)的 `join_crossings` 选项，默认关闭。一次闭合合计最多 64 处接触。一根孤边在同一次分区中最多可拆两次，对应三个后继。通过 `resolve_elements` 处理一对多，勿把数组下标当作永久身份。局部交点、属性和孔归属无法保真时整批失败。示例随后对新面执行 `pull_face`，面序号只适用于这份固定输入。交互和外部命令应按当前快照重新拾取。

### 连续画线与闭合成面

[山墙配方](../examples/model/drawn-gable.json)在世界 Y = 10 m 处起笔。先用 `linework` 画两段，再用 `extend_path` 经过屋脊和左檐，`close_path` 连回起点。观察点的局部 Y 为 −5 m，对应世界 Y = 5 m。最后向背面拉 200 mm。量测得到 10 点、15 边、7 面，实体体积 6.08 m³。整份配方只需一次撤销。

- 只接受按点序存放的单条开放折线，至少两个点，边依次为 `[0,1],[1,2],…`，无已有面、分叉或其他孤边。桌面以首段起点为局部原点。续画保留原点序、边序和属性。已有对象需指定当前句柄与修订，批内新建可用 `ref`。不要把上一步的局部数组下标当成永久身份。
- 闭合要求 3 至 512 个顶点构成简单共面环。末段只加一条边，起点无须再传。以局部 Newell 法向判断，单位法向的 Z 分量绝对值大于 0.5 时让正面朝上，其余有观察点时朝向观察点，无观察点时保留输入方向。反转环仍保留首点。自交、非共面或重合端点会拒绝整批，不自动焊接或删除原边。
- 独立桌面 L 每确认一段形成一次可撤销编辑，点击起点闭合。Esc 先清除正在输入的数值或方向锁，再结束续画。已确认的段仍在文件里。取消或失败不会新增历史。桌面可接到同层可编辑的未编组网格并续画，交叉直线会共用交点。显式命令保留输入连接关系，调用方可用当前句柄继续编辑重开的折线。暂不支持任意边网自动寻面。
- 显式平面可以带孔，其他几何需避开整个扫过区域。`pull_face` 保留固定面并生成移动面与侧壁。原面引用返回两候选，原边和固定端点身份保留。正向拉伸翻转固定面和独立正反面颜色，负向拉伸翻转移动面。普通 `rectangle`、`polygon` 或 `fill_profile` 产生的紧凑轮廓用 `extrude`。普通矩形不能使用 `pull_face`，即使几何句柄也过期，两个宿主都先返回 `pull_scope`。对支持的网格则检查当前句柄。见[内核用例](../rust/formo_core/tests/draw_path.rs)和[交叉验证](../tests/test_formo_model_draw_path.py)。

### 偏移和区域推拉

在原生文档中，`edit_topology` 的 `inset_circle` 使用当前 `expected` 句柄、`face` 和按配方单位给出的局部三维 `points`。传入同一方向等角度采样的完整正圆，末点不重复首点。选择可见、独立且未缩放的顶层板件。圆须完整落在面内，且能沿法向到达经过验证的对面。原网格含受保护、隐藏、柔化或曲线边时拒绝。分面后重新读取句柄，查询 `pull_target`，仅按 `stop.depth_m` 换算成请求单位的负值执行 `pull_face`，`keep_base` 为 `false`。只支持一次贯通，保留入口圆边的曲线编号，出口圆边共用另一编号。后续可涂装。盲孔、再分面、跨组件和无法保留引用的操作不在此路径内。

对未分割的独立长方体，首次 `extrude` 之后可以直接按当前面执行 `pull_face`。从所选环沿每段四边形侧壁追到同一个反向底环，验证各角的邻接和同一法向位移。正值外拉，负值内推，保留大于 0.1 mm 的厚度，`keep_base` 须为 `false`。沿用原有点、边、面和涂装。首次局部编辑会把紧凑体转为显式网格，后续按当前句柄继续编辑。带孔或带凹口的参数化正交棱柱仍用 `resize_prism`。

[周边墙配方](../examples/model/perimeter-walls.json)从 8 m × 6 m 矩形开始，向内偏移 200 mm，沿法线拉高外围 3 m。三步在一笔事务中完成，最后两步量测和检查。结果只有一个对象、16 个点、24 条边和 11 个面。地面、墙底与内墙共用的四条边各有三个邻面，属于合法的非流形编辑状态。用 `inspect` 检查，不能把整件当作封闭实体计量。

- 两项编辑都用请求的长度单位，绝对距离须超过 0.1 mm。输入局部面，实例摆放保持不变。工作台 F、P 每次确认分别提交。配方合批只发一个事件，一次撤销。已有对象必须按[局部编辑契约](#局部拓扑编辑与引用)提供观察到的句柄和组件范围。
- 多面网格上的 `offset_face` 只接受简单无孔的面，距离为正。按原面平面计算内环，再用面内分区检查邻接、存储精度和已有控制。外框与内面保留共同边界，内面继承原面的属性。后续按当前句柄选内面执行 `pull_face`。
- 独立面偏移接受没有孤边的单个平面，含孔面及显式单面也可以。只偏移外环，外环最多 256 点。原始边方向、用户分割点和图层涂装保留。每个孔须完整留在一个区域中。接触、跨孔、坍缩、多区域、失去某段、需要削角或超出模型精度时拒绝整批。原始外环与新环逐段核对，不能只比较点数。
- 独立面内偏后面 0 为墙带，面 1 为中心面，原面引用分成两个候选。外偏后面 0 是原面，面 1 是新墙带，原面引用保持唯一。以上序号只适用于这一笔刚完成的偏移。重新选择时要读取当前网格，按共用内环辨认两个面。
- 初次偏移后的两个同向共面区域中，外围的一个孔与中心外环反向共边。墙带或保留底面的中心面各自新增顶面，原引用对应固定面与移动面。其他情况下中心面随拉伸移动，引用唯一。固定边和原有尺寸锚点不跟随移动面。墙带正向拉伸时翻转底面并对调两侧独立涂装，中心面保留底面时不翻转。新侧壁继承原正面颜色。
- [局部推拉](../rust/formo_core/src/model/topology/pull.rs)逐环检查原始边。对于偏移和完整内环，每个环的边须全为自由边，或与另一个同向共面区域的完整环反向共边，一方为外环、一方为孔环。对角线及直线划出的分区按[原始外边](#从已有分割边推拉一个面)检查。反向邻面或起拉时已有第三个面共用活动边等情形暂不支持。其他区域有三面共边不妨碍当前操作。同一宿主内可分出多块互不相交的面，在第一块推起后继续下压另一块。按当前快照选面，旧控制不得在分区时丢失。
- [扫过区域](../rust/formo_core/src/model/topology/pull/sweep.rs)覆盖起点、终点和途中。避开相邻支承面以外的面和孤边，含隐藏线。先按三维范围筛选，再用原面的等距投影核实边界和包含关系。0.2 mm 保护距离覆盖焊接半径及移动端点的存储偏差。投影、距离与高度范围不能证明分离时保守返回 `pull_contact`，不自动删除障碍或切穿任意对象。见[倾斜面及孔洞用例](../rust/formo_core/tests/draw_path/local_pull.rs)。
- 原面通过建图校验，仍需验证沿实际法线的投影。重查原面与共边邻面的环、孔归属和绕向，按实际存储的移动点逐个核对高度。用最大横向偏移保护整个扫过区的边界，最后核对新顶盖。轻微翘曲、近共线尖角或舍入导致折返时返回 `precision`。
- 无论向上拉还是向下压，独立墙带的外墙朝外，内墙朝向房间。中心面另有洞时也遵守这项规则。带内的其他洞壁朝向对应洞口。穿过多层表皮、任意实体上的连续推拉和跨对象布尔仍在范围外。参阅[内核测试](../rust/formo_core/tests/offset.rs)、[各宿主对照](../tests/test_formo_model_offset.py)及[插件调用](formo-plugin-api.md#用轮廓生成周边墙)。

### 沿支承移动共面分界

对[九格斜板](../examples/model/inclined-grid.json)执行 `read_meshes` 取得当前句柄，用 `snap_points` 在 `[2500,1500,750]` mm 取唯一边。把该边在本次快照中的序号填入 `edit_topology` 的 `edit`。这个样例的首个命中为 1。

```json
{"kind":"move_partition_edge","edge":1,"distance":350}
```

- `distance` 使用请求单位，表示在局部支承平面内垂直于分界的有符号位移。单位方向向量取绝对值最大的坐标分量为正。近似并列时按局部 X、Y、Z 顺序确定正向，容差为两端合计 0.1 mm 除以线长，限制在 0.000001 到 0.0001 之间。镜像实例按自身坐标系换算。存储后方向会反转或无法保真时整笔拒绝。
- 从任一段的内部选取。按共面邻接穿过用户分点和有唯一延续的四向交点，直到两边界或丁字接头。每个交点沿自己的原支承直线移动，保留原点、边、环和面身份。邻边不必与分界垂直。不会越过固定分点、改变其他分区的连通关系或扩大到另一件。带拐角的折线、多重岔口、穿孔环、折面、隐藏或软化的支承不在支持范围。
- 位移和剩余间距都要大于 0.1 mm。执行前和存储精度下检查主扫掠区及支承段微偏引出的三角区域。已有孔、孤边、其他面、受保护的支承或精度不足均可阻止写入。常见诊断为 `partition_edge`、`partition_clearance` 和 `precision`。预览不发事件，成功提交一笔历史。撤销重做、保存和重开后重新读取当前句柄。
- 样例第一笔把 X 为 2.5 m 的四点移到约 2.85 m。重开后从 `[2000,1000,500]` mm 再取横边，移 `+223.6068` mm，四点的 Y、Z 分别增加约 0.20 m 和 0.10 m。仍为 16 点、24 边、9 面。此时可继续[推拉中心格](#从已有分割边推拉一个面)。贯穿孔的一对边另用 [`move_opening_edge`](#沿邻边调整贯通孔)。

### 从已有分割边推拉一个面

对[九格斜面](../examples/model/inclined-grid.json)可选中角格、边格或中心格。桌面用 P 点可见面内部，命令从同一摆放的射线读取局部面号与 `handle`。按法线移动，分割线保留原位。首笔只能选单外环，至少有一条边与相邻同向共面外环反向共用，其余可为自由边。也支持用一条对角线分开的三角区。

| 原来的边界 | 第一次移动 | 继续移动 |
| --- | --- | --- |
| 有自由边 | 保留底面和原共边，新增顶面。原面引用分为两个候选。正拉翻底面及两侧独立涂装，负拉翻新顶面及侧壁 | 重新拾取顶面后按该面当前的 `axis` 输入增量 |
| 全部与其他分区共边 | 默认原面随移动，原分界保留。指定 `keep_base: true` 则保留原面，另建顶面 | 核对原始分界和已有侧壁，只更新原有动点 |

- 固定原边、共角及对应的标注端点。新侧壁按原正面颜色创建，续推保留侧壁的现有材质和图层。单笔保底可产生合法三面共边。三面共边只有在[两侧共墙](#相邻分区共用侧壁)能完整恢复时才可继续。沿侧壁恢复关系的条件见[侧壁遍历](../rust/formo_core/src/model/topology/connectivity/strip.rs)。
- [局部支承](../rust/formo_core/src/model/topology/pull/partition.rs)须在同一编辑上下文。沿同向共面邻面确认交点处的扇形连接，允许四向交点。仅共用点坐标的散面、穿入内部的弦、与原边重合的额外面、折面、标记为隐藏或柔化的分界和扫掠范围内的孤边不能当作可融合支承。有效支承的非共边部分也要检查净空。
- 该分区本身不推断贯通目标。对独立抬起的单格可以再画一个内面。点内面时仍按[原有贯通条件](#推到连通的对面)检查背面。点外围时保留内面位置，首次补侧壁，随后按每个支承环各自的高度继续。禁止再次保底、跨过支承面、拖动隐藏边或破坏其他可继续推拉的内面。落盘后无法恢复对应时整批拒绝。首次分区已带孔和跨折角接合尚不支持。

### 相邻分区共用侧壁

同一可编辑网格中的单环分区两两共用完整直边时，可按同一支承面法向先后正拉至等高或不同高度。按 P 或提交原有 `pull_face`。第二笔重新读取当前摆放的射线命中和句柄。原面若保底，射线选中的是新顶面。后续不能拿底面号代替当前顶面。

| 本次位置 | 处理及来源 |
| --- | --- |
| 第二格低于第一格 | 在原墙两端棱上拆点，拆开原墙面，共用下段。原棱和原面分别对应两个候选，两段继承原涂装和图层 |
| 第二格与第一格等高 | 复用现有墙、顶边和两端点。顶边由两格和原墙共用，保留分界线和原涂装，不生成零高面 |
| 第二格高于第一格 | 原墙和两条棱保留。在两端经过已有点，只补高出的部分，新墙按第二格的侧壁规则涂装 |
| 已有高差时重开并调整任一顶面 | 按两侧有向邻接恢复底环、顶环与侧壁。重新计算当前顶点位置，已存的边和面保持身份。标注跟随原顶点，旧整棱引用按拆分结果解析 |
| 从等高位置再次推拉一格 | 原顶边、两端点、依附其上的尺寸和涂装留在静止一侧。所选顶面沿两条侧边得到新端点。向下降会拆原墙并在翻面时交换独立的正反涂装。向上升只补高差 |

[共墙识别](../rust/formo_core/src/model/topology/pull/terrace.rs)同时验证两侧的支承、侧壁和现有分割，允许真正共用的三面接缝。落盘后两条棱上的中间点须在底点和高点之间，点到线段的距离小于 0.05 mm。检查运动体积、高差墙以及两端可能偏转的侧壁，线段按实际高度范围裁剪。临近的独立面或孤边不会自动成为支承。

第二格首次拉起时可接平。法向高度差小于 0.05 mm 时检查共用端点各轴精度。若斜面落盘使恢复的高度差达到 0.05 至 0.1 mm，还要求独立取整的两个端点分别与原顶点完全一致。每个坐标偏差始终须小于 0.05 mm。接合判定同时用于扫掠、端点复用和最终写入，只有低位分段才要额外检查上段可能偏转的侧壁。参见[等高验收](rust-stage-review.md#相邻分区等高连接)。

同一顶面可以一次接合或分开[多条独立接缝](rust-stage-review.md#多条独立接缝)。共享一条完整边时，端点既可独立，也可与另一条[已证接缝](#多条接缝共用角点)相接。根据实际有向边、完整支承环、三面共边处的上段和底部邻接，分别判断等高或高低。接平的一组顶面要能从原支承沿同一法向平移得到。中间分区可以一侧接平、另一侧形成高差。动一侧时，远端接缝必须保持不动。相邻分区的其他部分仍参与净空检查。

有效层高和非零高差都必须大于 0.1 mm。可在同侧[接平和交换高低](#接平和交换高低)。暂不支持反向起拉或在共墙组合上开内环。若分割会使任一续推控件失效，整笔拒绝。该限制不影响单格的已有内环操作。参见[共墙验收](rust-stage-review.md#相邻高低分区)。

### 多条接缝共用角点

同一可编辑显式网格内，沿原边连成一片的分区可在同一角点相遇。每对分区可共用一条完整边，也可以只在共用支承上的一个原端点相接。仍用 `pull_face`，按当前拾取取得面与句柄。首次相接可等高或错层，等高后可分开。共享直棱按每个高度只插入一个顶点，所有相邻环同步使用同一段边。调用方通过[来源查询](#局部拓扑编辑与引用)区分唯一端点和拆成多段的原边。

[角点检查](rust-stage-review.md#多条接缝共用角点)根据实际入射关系恢复每个侧壁、端点和相邻支承。只碰到一个点的独立面、断开的面扇、方向相同却未焊接的重边都不能充当支承。隐藏或受保护的侧壁不可借拆边修改，远端和其他对象保持原样。非零高差在每个接点按请求和实际存储位置分别检查。未能证明接触或支持关系时整批拒绝，不改变文档历史和事件。

### 接平和交换高低

同一支承上已有高差的顶面可以追平相邻格，或越过邻格高度。保持在原支承同侧。仍由 `edit_topology` 中的 `pull_face` 执行，`distance` 按请求单位计，正负沿返回的世界轴。上中、左中、中心三格分别高 450、250、200 mm 时，中心相对左中的行程是 +0.05 m。接平并重新查询后，中心相对上中是 +0.2 m。

完整的 `pull_target` 可返回 `levels`，按原面号列出同一支承的邻接高度。每项的 `face` 仅对返回的句柄有效，`distance_m` 是带符号的米数，不随输入单位改变。只查轴、没有可用参照或已等高时可省略。共角可构成参照，画面投影重叠本身不构成邻接。重新拾取须绑定当前文档、修订、完整实例路径和定义。参照只指示平面，不保证沿途没有干涉。

[局部重建](../rust/formo_core/src/model/topology/pull/terrace/relevel.rs)核对所有受影响接缝、点列、支承和扫掠。接平保留原分界与静止端，原顶面可继续编辑。消失的高度段按[拓扑来源](#局部拓扑编辑与引用)显式失效。物理两侧涂装随真实方向保存，无法无损合并的属性、被标注的待消失端点、受保护的分段、碰撞或精度超限均整批拒绝。仍不支持跨过原始支承、任意共墙打孔或无法证明唯一来源的重建。[验证与计时](rust-stage-review.md#m28-接平和交换高低)。

### 推到连通的对面

[斜板样例](../examples/model/sloped-through.json)的末次射线分别指向三角形和 L 形。两次开孔之间要重新获取当前命中。第一个面消失时，后方的局部面号可能改变。调用 `cast_rays` 或 `trace_rays` 时设置 `with_handles: true`，从结果中的目标取 `path`、`owner` 和 `stamp`。

1. 在 `steps` 中加入 `{"op":"pull_target","target":{"ref":"panel"},"face":6}`。这里的 6 只示意本次命中的局部面号。指定 `expected` 时核对同一摆放的版本，过期返回 `stale`。返回本次 `handle`、`face`、世界单位方向 `axis` 和 `stop`。只需运动方向时传 `axis_only: true`，跳过对面搜索，`stop` 为空。未识别、存在障碍或目标隐藏等情形可返回 `stop: null`。该查询不写文档。
2. 可用的 `stop` 包含反向面 `opposite`、正的米制余量 `depth_m` 和 `through_only`。后者为真时，触边分区只接受一次贯通。以 `unit: "m"` 提交 `pull_face`，距离用 `-depth_m`，关闭 `keep_base`。其他单位先换算。按读到的 `base`、`expected` 及编辑范围提交，实际修改时仍要校验属性、权限、精度和全部扫过区域。
3. 一般轮廓须为与支承面完整反向共环的单环内面。背面与支承面反向平行，有一致的边朝向并通过原始边相连。每个角沿 `axis` 到达同一背面。开口完全位于背面的有效区域内，避开边界、孔、其他面和孤边。先用一点筛选候选，再验证整个轮廓。目标高度用最高与最低残差的中点，误差计入两端的偏差和存储舍入。任一角无法满足 0.05 mm 界限就拒绝。
4. 成功后原内面引用标记为移除，支承面、被开孔的面、固定边和无关分区延续原来的来源。侧壁继承内面的正反面材质及图层。已有洞口编辑控制须仍可解析。贯通孔的边可在满足[两圈对应条件](#沿邻边调整贯通孔)时移动。检测按当前摆放内的显式拓扑进行，其他对象不会被隐式切开。

参阅[几何反例](../rust/formo_core/tests/draw_path/punch.rs)、[跨入口回归](../tests/test_formo_model_punch.py)及[插件射线推拉](formo-plugin-api.md#从射线选面并推拉)。

### 沿现有侧壁继续推拉

对刚才的内面短推后，仍用 `pull_face` 选择现有顶面或凹底，`keep_base` 关闭。距离是本次增量，正值沿 `axis`，负值反向。例如在斜板 L 形上依次输入 −100、+40 mm，凹深为 60 mm。此时 `stop.depth_m` 约为 0.163607。重新读句柄和局部面号后输入该余量的负值即可贯通。

- 面内完整轮廓的[局部识别](../rust/formo_core/src/model/topology/pull/extension.rs)要求单个外环。每条边经过一张独立四边侧壁，另一侧回到同一支承孔环。动点只能连接两条环边和对应的侧边。原始支承环决定方向。短边或大坐标舍入可能让射线法线与实际运动轴有差别。不要用命中法线替代 `axis`。
- 顶面不能跨过支承环。校验每个动点从当前坐标开始的位移，并从支承环重算总深度。检查本次经过的体积和保留的侧壁。回拉时不得穿过孤边或其他表面。错位、附加连接、折叠、权限不足等无法安全确定时拒绝。[已有分割边](#从已有分割边推拉一个面)另按局部相邻关系恢复。触边开口按 `through_only` 执行。
- 有完整背面时首次内推沿用贯通的正反面材质和图层。独立薄片和仅局部遮盖的折返面沿用单面拉伸的侧壁规则。后续不重涂侧壁。顶点、侧边及侧面保留原引用，贯通后底面失效。见[分步与一步对照](../tests/test_formo_model_punch.py)。

### 沿邻边调整贯通孔

把两面的孔环视为同一个可编辑开口。用当前句柄和批次版本，向 `edit_topology` 提交 `{"kind":"move_opening_edge","edge":13,"distance":100}`。例中编号仅示意，实际用 `snap_points` 或本次网格读取返回的原始边。正值扩大孔，负值收窄。在支承平面内垂直于所选边量距，单位随请求。选择任一侧应得到相同几何。

- 完整孔环按反向共边经过各自的四边侧壁找对面。两张支承面须相背、平行且有可核实的共同穿透方向。斜面、三角孔和凹多边形可用。端点按各自的原邻边延长或缩短，因此移边后线段长度也可能改变。两侧移动共用一次确认，完整保留点、边、面、属性和相关尺寸。墙脚开口仍按[原有分点与支承规则](#矩形接合已有边界)处理。
- 拒绝共线邻边、会越过相邻端点的位移、无法配对的侧壁、附加共点、隐藏的相关元素或被锁定的图层。检查实际扫过的区域、邻孔和支承面余量，再按存储精度复核。扫到一条孤边时不提交，孔中未接触的孤边不动。参数墙仍用 `resize_prism`。
- [斜板](../examples/model/sloped-through.json)两孔贯通后，俯视下三角形水平边的两侧可分别在世界毫米 `[1100,400,450]` 或 `[1100,500,250]` 捕捉。指定 `190.06578` mm，边长从 1300 变到约 1430 mm。两端在 X 方向分别移动 −50、+80 mm。再对 L 形内拐角处的竖边输入 200 mm，体积约为 3.8682375 m³。参见[内核](../rust/formo_core/tests/draw_path/punch/slide.rs)及[跨入口和重开测试](../tests/test_formo_model_slide.py)。

### 创建与读取尺寸

独立桌面、原生 CLI 和本地 MCP 共享这两个命令。过渡期的 Python 文档服务对这两个步骤返回 `unsupported_host`，原来的服务标注操作仍独立保留。可运行[四墙、门窗洞口、共享柱和三条尺寸](../examples/model/standalone-building.json)。

```json
{
  "version": 1, "action": "apply", "unit": "mm",
  "steps": [
    {"op":"box","as":"post","size":[300,300,3200]},
    {"op":"add_dimension","target":{"ref":"post"},"binding":{"kind":"span","axis":"z"},"offset":[450,0,0]}
  ]
}
```

在会话中提交时另传当前 `base`。目标是一个叶件，支持当批别名和完整成员路径。偏距是按配方单位给出的世界向量。校验使用与视口相同的投影结果。指定轴时，垂直于测量平面的分量不产生有效偏移。尺寸线起点偏移在各轴都不超过 0.1 毫米时返回 `dimension`。若偏距、端点或最终尺寸线坐标的存储误差达到 0.05 毫米，返回 `dimension_precision`，请使用更近的原点。新尺寸在活动层上创建。先完成拆合、成面和拉伸等拓扑变更，再附着尺寸。已有标注后续随原有端点映射迁移。`validate`、`preview` 与 `apply` 在整批结束时按最终姿态核对新增和发生位移的标注。若端点超出上述精度或变换后偏距失效，则整批拒绝。查询和视口复用已提交的坐标，撤销与重做一起恢复。新建时每份文档最多 8192 条，仍受批次的拓扑读取额度约束。

* `span` 在指定世界轴上查找覆盖整个跨度的实际直边，优先选择靠近偏距方向的边，同分按原有向边顺序。没有完整边时返回 `dimension_span`。保存后绑定到选定端点，后续不会跳到新的极值点。
* `between_vertices` 的 `expected` 是两个不同摆放的当前网格句柄，顺序分别对应两个顶点序号 `vertices`。第一个句柄必须与 `target` 对应。第二个句柄提供另一个摆放的完整路径。内核按相同修订重读这两个目标。返回的 `dimension_added` 含 `handle`、`second_handle` 和两端的测量信息。
* `add_fixed_dimension` 是单独的操作，给出两个世界点 `points` 和偏移 `offset`，均按配方单位输入。可选测量轴 `axis` 为 `x`、`y` 或 `z`。投影跨度退化时拒绝。省略时按实长标注。旧 JSON 无需修改，直接构造 Rust 的 `Step::AddFixedDimension` 时为实长传 `axis: None`。沿用已有 FM 轴字段。它不关联几何体，移动端点附近的物体时尺寸不变。`list_dimensions` 中的两个 `paths` 都为 `null`。
* `vertices` 传入 `expected`（同一摆放的最新 `MeshHandle`）、`vertices`（两个有序原图顶点序号）以及可选的投影轴 `axis`。旧句柄、无效点、退化距离或无效偏距会拒绝整批。返回 `dimension_added`，包括本步句柄、顶点及米制测量结果。顶点序号仅在此拓扑状态下有效。
* 用 `{"version":1,"action":"query","steps":[{"op":"list_dimensions","offset":0,"limit":50}]}` 读取已提交版本，和写入分开。每页 1 至 100 条。配方内对所有尺寸页累计计入文字、图层、轴名和端点实例路径的 UTF-8 字节，上限 1 MiB。重复读取同一页也会计入，超出返回 `limit`。返回总数和 `items`，其中 `anchors_m`、`offset_m`、`length_m` 都以米计。`paths` 分别给出两端的完整实例路径，静态端点为 `null`。列表位置不能当作持久身份。新增、撤销和重做，以及可能影响已有锚点的改动，通过 `dimensions` 主题通知重读。即使全部端点都是静态坐标，图层状态变化也会触发该主题。

### 保留尺寸端点

原生工作台以 `edit_dimension` 步骤编辑已有尺寸。`text` 使用 `index` 和 `text`，空白恢复自动读数，`<>` 在显示时按尺寸样式展开。`move` 使用 `indices` 和请求单位的 `delta`，双端绑定时扣除沿测量线的分量后调整偏移，两端未绑定时平移两点，单端绑定时只移自由端。`remove` 使用 `indices`，须确认并具备删除权限，重做时再次核验权限。行号对应观测修订的原始尺寸表。重复行号、越界、隐藏或锁定图层均拒绝整批操作。独立尺寸编辑不改写几何和绑定证明，产生一条 `dimensions` 主题事件。

工作台混选移动先执行几何和辅助对象步骤，再移动尺寸，最后可移动引线。各步骤须对应同一世界位移。两端按同一位移跟随时保留原偏距，只有一端跟随时按更新后的测量方向计算偏移。混选删除先指定要移除的尺寸行，再移除几何、辅助对象和引线。其余尺寸仍须通过端点校验，任一步失败整批回滚。

工作台及受支持原生 FM 的既有尺寸可以随 `fill_profile`、`extrude`、`set_height`、`resize_prism`、`set_component_height`、`make_unique` 和支持的 `edit_topology` 编辑更新。工作台、CLI、MCP 和 Rust 插件都使用内核提供的原始顶点对应关系。插件不传入尺寸对象、内存指针或顶点替代名单。

- 成面按原有向边首次出现的次序传递端点。工作台顶点表、轮廓环和边的存放顺序可以不同。拉伸按构造时的对应关系逐点核实底面，顶面及侧壁的新增顶点不参与旧引用匹配。外环、孔环和共线分段用同一规则。端点的局部坐标保留零值符号，不能按位复现的矩形不压缩为长方体模板。[跨入口验收](../tests/test_formo_model_dimension_profiles.py)覆盖成面与拉伸同批、分次保存和后续显式拆边。
- 改高前核对原始顶点、边序和环序。复制保持原顶点顺序。显式编辑按变更关系组合本批全部顶点重排，每个最终定义单独传递。组件分离后，端点跟随原来的摆放，其他成员仍共享其定义。标注传递与 64 步公开查询历史分开，过期查询仍返回 `stale`。
- 同一批次发布前准备两侧的实际引用。预览和校验不换引用。失败恢复几何、端点、历史候选和坐标缓存。成功只占一笔历史。不能证明底面顶点对应时返回 `protected_mesh`。仍须满足[线框成面](#线框成面)和[轮廓拉伸](#带孔轮廓)的普通几何限制。
- 新建或编辑后的工作台 FM 文件在 `dimensions[].anchors` 写入版本 1 和两个独立端点。静态端点写 `null`。活动端点保留完整摆放路径、文件内原型、原有向边与端点侧、局部坐标和随文档命名空间计算的核对值。空路径限定散几何。原型和边序号只对这份快照有效。核对值用于发现错配，不提供鉴权。
- [工作台和原生宿主共用核对值计算](../benchmarks/results/reuse/sdk-dimension-batches-1/README.md)。工作台写入时直接完成各端点的记录，读取时只把已解析地址按最多 512 条送入内核。一条尺寸的两端可分属不同批次。历史组 ID 的 JSON 转义继续按原文件身份核对。
- 工作台读回时逐层查找唯一成员，并核对局部与世界坐标、原型和实际顶点。路径冲突、版本未知或记录损坏时记录警告，冻结受影响端点的世界位置，禁止吸附到附近或重合对象。整个字段缺失才沿用旧文档的首次坐标绑定。未编辑的旧文件保留原写法，原记录缺失的历史身份无法还原。

独立桌面、CLI、原生管道和独立 MCP 可以打开[含重合组件的示例文件](../examples/model/measured.fm)。第一、二件重合，两个端点都属于第二件。原生入口只接受能完整往返的工作台快照。支持有效的版本 1 绑定、显式静态端点、尺寸偏移、文字、方向轴、图层和既有样式。新建见[尺寸命令](#创建与读取尺寸)。

原生读取先按文件中的原型与有向边核对局部坐标，保留参与校验的零值符号，再核对重建后的路径、原型、首个有向边端点、世界位置及核对值。若重建改变了核对所需的坐标位，拒绝打开。原型次序随拆分改变时，按新文件次序重算引用。每个被引用的原型只建立一次顶点表。历史只交换本批改变的端点序号。在没有新修订时直接沿用已核对的记录。

无法证明对应关系的原生输入会在写入前被拒绝。包括缺少 `anchors` 的历史标注、以空路径标注的散几何、损坏或未知字段，以及超出原生文件支持范围的内容。请在工作台打开这些文档。拒绝时源文件不变。

见[工作台事务与插件](../tests/test_formo_model_dimension_anchors.py)、[工作台文件](../tests/test_formo_model_dimension_files.py)、[原生文件与跨入口对照](../tests/test_formo_model_dimension_native.py)、[Rust 引用与历史](../rust/formo_core/tests/dimensions.rs)以及[工作台](../benchmarks/results/reuse/sdk-anchors-1/README.md)和[原生整次计时](../benchmarks/results/reuse/sdk-native-dimensions-1/README.md)。

### 编辑单个实例或整份定义

[三块板的配方](../examples/model/component-topology.json)先用对角线拆开共享面，再只合并中间板。运行 `formo run examples/model/component-topology.json`。最后的 `read_meshes` 返回两份定义，三个摆放依次引用 0、1、0，面数依次为 2、1、2。整批只需撤销一步。

对组件的 `edit_topology` 必须明确选择写范围。顶层的 `expected` 是刚读取的目标句柄，即使使用同一网格，也不能换成另一摆放的句柄。只有几何来源完全在当前批次创建时才可省略。给已有定义新建摆放仍要提供该摆放的句柄，应先提交摆放，再按真实 ID 读取。预览生成的临时 ID 不能用于后续提交。

| `scope` | 修改效果 | 保护条件 |
|---|---|---|
| 省略 | 只编辑普通独立组 | 组件报 `shared_geometry`，不能默认扩大修改范围 |
| `{"kind":"instance"}` | 独立编辑一个顶层或[嵌套组件](#独立编辑一个嵌套组件)，保留其 ID、摆放与容器属性，其余实例保持原几何 | 嵌套时必须提供完整路径和该件句柄，所有祖先必须是可写独立组 |
| `{"kind":"definition","expected":3}` | 修改一份共享定义，所有受影响的 ID 都在事件中列出 | 内层 `expected` 是当前应有的实例总数，计入每批 8,192 件额度。数量不符、不可写、嵌套使用或来源冲突时整批拒绝 |

从顶层非首件分离时，`change.fork` 记录该摆放的来源变更。不要手写或解释该值。分离第一件时，其余组件会选出新的定义拥有者，事件也列出这些重新归属的 ID。若旧句柄无法证明归属，`resolve_elements` 返回 `stale`，须重新读取。可追踪的拆面仍报告多候选，重合坐标不构成证明。FM 对同一组件的历史只存一份，重开时核对来源。参见[实例与定义测试](../tests/test_formo_model_component_topology.py)、[方向修复插件](formo-plugin-api.md#基于相邻关系的局部修复)和[5,000 个实例的开销](../benchmarks/results/reuse/sdk-components-1/README.md)。

### 按页读取边

运行[管线示例](#自由边与三维折线)后用[边查询配方](../examples/model/check-edges.json)找到对应组，读取原始顶点连接和每段长度。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/check-edges.json --open lines.fm
```

- `target` 接受对象 ID、批内别名或[叶件地址](#按路径检查楼层和子件)。返回 `kind` 为 `edges` 的一页，附对象 `id`、边的 `total`、从零开始的 `offset` 和有序的 `items`。每页 1 到 100 条，默认 50 条。超出末尾得到空页，整批与其他列表共用 1,024 行请求额度。续读请传同一个 `base`，版本过期需重新定位。
- `index` 是当前网格里的边序号，`vertices` 是按起终点顺序排列的两个顶点序号。共享定义的不同摆放可以复用局部编号。拆合、拉伸或其他几何编辑可能改变编号，同一配方中也要以当前步骤为准。跨会话引用对象 ID。
- `start` 和 `end` 为应用当前摆放后的世界坐标，单位米。局部存储值与摆放值按 f64 计算。工作台显示端写入单精度坐标时可能再舍入一次。刚性摆放不改变 `length_m`，它是原始线段的直线长度，曲线组内也只计当前弦长。`curved` 仅表示属于曲线组。`soft` 和 `hidden` 表示边自身的标记。`faces` 表示相邻面的数量，可以是 0、1、2 或更多。查询保留内孔边、用户分割边和孤边，不引入三角化对角线。
- 支持顶层组、受支持摆放的实例、只读锁定对象和本批新几何。工作台每个叶网格最多 8,192 个顶点、32,768 条边，未建立计划的延迟网格还限制原始点、边、环索引各 32,768 项。需要子件的边时指定叶件路径。不会自动展开容器，图片、受管理的开洞或不支持的矩阵仍会被拒绝。见[跨入口回归](../tests/test_formo_model_edges.py)。

### 捕捉原始边和顶点

[中庭楼板与轴网配方](../examples/model/snap-points.json)创建带孔楼板和两条独立相交的轴线。运行 `formo run examples/model/snap-points.json`。倒数第二步的五个结果依次是孔角顶点、孔边中点、孔边上的投影、空值和第一条轴线的中点。最后一步只找顶点，两条线交叉处没有共享顶点，返回空值。

```json
{"op":"snap_points","targets":[{"ref":"slab"}],"points":[[2000,1000,3254],[3000,2000,3250]],"tolerance":5}
```

- 用 `query` 读取已保存的几何，也可在同批提交前复核中间结果。`targets` 支持 1 至 64 个互异的摆放 ID、批内引用或带 `expected` 的筛选。支持的网格与[按页读取边](#按页读取边)一致。只判断世界空间几何，不计算视口遮挡。默认跳过标为隐藏的边，`include_hidden: true` 也检查这些边。软边和曲线的原始弦段都参与。
- 非空的 `points` 和非负的 `tolerance` 使用请求单位。各坐标绝对值至多十亿米，探针按双精度比较。可限定 `feature` 为 `vertex`、`midpoint` 或 `edge`。最后一种取到闭线段的最近点，包括端点。省略时取三类的最近结果。按实存坐标计算三维距离，恰在容差上也命中。距离相等时按顶点、中点、线段的顺序，再依目标、边、起终点顺序处理。
- 返回 `snaps.items`，顺序对应输入。超出容差的位置为 `null`。命中提供稳定对象 `id`、当前 `edge`、`feature`、从原始起点计的 `parameter`（0 至 1）、米制 `point` 和 `distance_m`，另附 `hidden`、`soft`、`curved`。仅顶点命中有 `vertex` 编号。边和顶点编号仅对当前步骤和版本有效。
- `feature: "edge"` 的命中如果在同一容差内还有其他原始边，则包含 `multiple_edges: true`。省略表示假。仍返回按原始顺序判定的最近边，供非编辑查询使用。写操作需要单一边时，请缩小范围或换一个点。重合的不同摆放也计入候选。插件的 `BoundaryPoint` 拒绝有多条候选边的命中。分面插件允许将与本地存储值完全吻合、误差小于 1 µm 的标称角点还原为顶点，仍须核实原边关联。
- 需要读邻接、追踪拆边来源或提交局部编辑时，传 `with_handles: true`。返回 `snaps.targets`，依本次实际选中顺序列出完整的 `MeshHandle`，包括未命中的摆放。按每个非空命中的 `target` 下标查表，取 `path`、`owner` 和 `stamp`，再用 `edge` 或 `vertex` 选择元素。不要保存下标作为 ID。用同一修订的 `base` 约束摆放变换和外部改动，用 `expected` 复核该步的网格身份。嵌套叶件遵循[子件读写边界](#按路径检查楼层和子件)。
- 请求句柄会额外使用[原始网格](#读取原始网格)预算。每步每个共享定义只读取一次，命中和句柄取自同一份原图。没有请求句柄时继续使用精简边页，不返回 `targets` 和 `target`。
- 整批合计最多 256 个探针、32,768 条原始边，隐藏边与重复检查的摆放照计。对象数与其他分析共用 64 件次额度。预算不足会拒绝整批，非法点在 `error.item` 标明位置。[只读 Rust 插件](formo-plugin-api.md#多插件会话)和[几何回归](../tests/test_formo_model_snap.py)使用同一查询。

### 用射线拾取面

[中庭楼板示例](../examples/model/cast-rays.json)在一个事务里创建带孔楼板和首层地面，再从不同位置检查它们。运行下列命令，查看最后一步的 `items`。四个位置依次对应楼板顶面（1.75 m）、穿过孔洞后的首层地面（5 m）、超过 2 m 限距的空值和孔侧壁（1 m）。

```powershell
$reply = cargo run --locked --release --manifest-path rust/Cargo.toml -p formo -- run examples/model/cast-rays.json | ConvertFrom-Json
$reply.results[-1].items | ConvertTo-Json -Depth 5
```

- `targets` 按顺序指定 1 至 64 个不同的摆放，接收 `id`、批内 `ref` 或带 `expected` 的精确筛选。只读调用使用 `query`。同一批次已写入的几何和变换立即参与检测。
- `rays` 不能为空，整批合计最多 256 条。世界坐标 `origin` 与可选正数 `max_distance` 随请求单位，非零 `direction` 自动归一。原点各分量的绝对值不超过十亿米。沿射线取大于 0.000001 米且不超过限距的最近交点。距离完全相同时优先靠前的目标，再取靠前的面。
- `ray_hits.items` 与射线一一对应，未命中为 `null`。每项给出摆放 `id`、当前几何从 0 起的 `face`、世界位置 `point` 和距离 `distance_m`（米）、有向单位法线 `normal`、是否迎面 `front`。背面也能命中。同一个带孔面的三角片共享原面号，几何编辑后请重新查询。
- `with_handles: true` 时，`ray_hits.targets` 按解析后的目标顺序给出 `path`、`owner`、`stamp`。命中的 `target` 指向本步表中的位置，和原面号 `face` 一起使用。调用 Rust SDK 时可用 `targets[hit.target.unwrap()].mesh_handle()` 取得句柄。按原图预算对每个不同定义核验一次。只需最近面时用此选项，查询命中总数或更深位置时用 [trace_rays](#多命中射线与最近表面)。默认不输出表及索引。
- 例如用印记读取 `adjacency` 时，将句柄传入 `expected`、将原面序号作为 `elements` 的 `face` 索引。仍须核对返回修订。若上一步将该面拆开，旧印记不能再用于原位读取和编辑，改用 `resolve_elements` 核对一对多来源。[回归与原始数据](../benchmarks/results/reuse/sdk-ray-handles-1/README.md)。
- 按所选几何计算，不依赖相机、视口隐藏设置或 GPU。支持开放面和按实际分段建模的侧壁，纯线组返回空命中。对象选择和投影沿用[分析限制](#精度和预算)。无效方向、超限、无法可靠投影等错误会取消整批。[回归样例](../tests/test_formo_model_rays.py)也覆盖共享实例、重叠、孔边、镜像和文件往返。

### 批量净距检查

[示例配方](../examples/model/check-clearances.json)在[共享柱](../examples/model/shared-columns.json)所建的三个构件中，筛出相距不超过 100 毫米的组合。命中上下相接的柱 A 和柱 C。可对已有的 `columns.fm` 执行以下命令。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/check-clearances.json --open columns.fm
```

- `targets` 选择 2 至 64 个不同摆放。显式 `id`、批内 `ref` 按列表次序处理，带非空 `filter` 与准确 `expected` 的筛选按文档顺序处理。先检查所有对象，包括远离其他物体的对象。仅收单个闭合、绕向正确且没有孤边的实体，锁定对象可读。失败时整份配方回滚。对象错误的 `item` 从 0 开始。
- `max_gap` 为非负数，使用本次请求单位。以单对 `clearance` 算出的 `gap_m` 为准，含上界。传 0 可检查接触及疑似重叠。间距使用实际分段和孔洞，结果和 `flush_tolerance_m` 均为米。Sculta 的 `contact_or_thin_overlap` 可能含薄重叠，`likely_overlap` 需再确认。
- `clearances` 返回有序 `ids`、`max_gap_m`、组合数 `pairs` 和命中总数 `total`。按第一件的位置、再按第二件的位置依次返回 `items`。每对仅出现一次，带稳定 ID `a`、`b`。用从 0 开始的 `offset` 翻页，`limit` 默认为 50，范围 1 至 100。各页传同一 `base`，版本变化后重新检查。每次请求按实际选择件数占用[分析预算](#精度和预算)。
- [只读插件](formo-plugin-api.md#多插件会话)与建模入口使用同一查询。[测试](../tests/test_formo_model_clearances.py)将各对与单独查询比较，并检查孔内构件、镜像、零间距、图层、错误回滚和重开。

### 多命中射线与最近表面

运行 `formo run examples/model/surface-probes.json`。[中庭示例](../examples/model/surface-probes.json)在预览里生成一块开洞楼板和首层地面。第一条射线依次穿过楼板上表面、下表面和地面，`total` 为 3，按 `limit: 2` 只返回前两项。第二条穿过天井，只命中地面。三个最近点查询分别得到四个等距的洞壁、上表面和空值。预览结束后没有新增对象。

| 操作 | 输入和范围 | 按输入顺序返回 |
|---|---|---|
| `trace_rays` | `rays` 沿用[单命中射线](#用射线拾取面)的坐标、方向和每条限距。`limit` 为每条保留的原面数，默认 4，可取 1 到 64 | `ray_stacks.items` 每项给出截断前的 `total` 和 `hits`。按距离、目标、原面顺序排列。相同摆放同一原面的剖分片只取最近一次，重合的独立面均保留。未命中时总数为 0，列表为空 |
| `nearest_surfaces` | 世界坐标 `points`，每轴绝对值不超过十亿米。可选非负 `max_distance`，含端点，随请求单位，0 仅接受计算距离为零的点 | `nearest_surfaces.items` 每项为 `null` 或 `{hit, ties}`。`ties` 统计双精度距离平方完全相等的不同摆放和原面组合。取靠前目标的首个最近面。同面多个解按剖分片顺序选取。表面包含面边界，排除孔内空白和自由孤边。实体内部也量到表面，不给出带符号距离 |

两者共用 [SurfaceTarget 和 SurfaceHit](../rust/formo_api/src/spatial.rs)。每个 `hit.target` 指向这一步的 `targets` 表，表中含从根开始的完整 `path` 和定义身份 `owner`。面号 `face` 从 0 开始，对应该步的原始面。位置 `point`、距离 `distance_m` 以米表示，`normal` 为世界有向单位法线。只有射线命中有 `front`。圆柱按文档分段表面查询。最近点可能位于多面共边，若要无歧义地编辑，应先检查 `ties` 和面来源。

需要复核时传 `with_handles: true`，成功时每个目标都带与 [read_meshes](#读取原始网格)一致的 `stamp`。Rust 侧用 `SurfaceTarget::mesh_handle()` 取回句柄。必须同时保存文档、版本与步骤上下文，跨版本再用 [resolve_elements](#局部拓扑编辑与引用) 核实。默认省略印记，目标表索引不跨步骤复用。开启句柄额外消耗拓扑预算，每步按不同定义计费，缺少有效拓扑时整批拒绝。带印记的表面查询可以在本次请求内[复用未编辑定义的读取结果](../benchmarks/results/reuse/sdk-scoped-reads-2/README.md)。同一批内的编辑优先于先前的投影和印记。

`targets` 可提供 1 到 64 件的显式列表或带 `expected` 的筛选，规则同[射线拾取](#用射线拾取面)。三种面查询和[点分类](#点与实体的关系)每批共享 256 个探针。多命中、最近面和点分类另共用 1,024 个请求名额，分别按射线数乘每条上限、最近点数、分类点数乘摆放数预扣。无命中也计入。每件仍计入原分析预算。输入不合法、超额或几何不可可靠投影时整批失败，见[跨入口用例](../tests/test_formo_model_spatial.py)。

### 批量几何特征

运行 `formo run examples/model/feature-reports.json`，[示例](../examples/model/feature-reports.json)预览同一圆柱的竖放、转向和镜像。直接命令和只读插件 `formo.inspect.features` 复用同一份 Sculta 提取结果。每件按实际摆放计算世界方向和位置。

```json
{"version":1,"action":"query","base":"当前修订","steps":[{"op":"feature_reports",
 "targets":{"filter":{"instances_of":{"id":"摆放ID"}},"expected":3},"with_handles":true}]}
```

- `targets` 也可传由顶层 ID 或嵌套路径组成的显式列表。1 至 64 个叶件，每件按完整逻辑用量扣减共享分析额度。重复摆放地址、错误数量和预算不足均拒绝。模型可以保留孤边，本项分析要求选中件有面且不含游离边。
- 返回 `feature_reports.targets` 与 `items` 一一对应，地址表包含完整路径和不透明的几何归属。设置 `with_handles=true` 额外读取当前原始拓扑并附加印记。引用时保留外层文档和修订。批内查询看见先前已暂存的编辑。
- `planes` 最多 16 个区域。面积按平方米，`centroid` 为区域估计中心，单位米，可能位于孔内。世界方向 `normal` 不带长度单位。Sculta 排除已计为圆柱的片区，按面积筛选和排序。面积阈值取投影网格总表面积的十万分之一与 10⁻¹⁰ 平方米中的较大值。
- `cylinders` 最多 32 个拟合区域。轴向、世界中心、米制半径和高度、圆弧覆盖角度与单件 `features` 使用同一口径。两类区域的 `faces` 都计投影网格的面片，带孔原面可能分成多片。列表截取后的长度不能用于推断全部原面数。拟合区域没有可直接编辑的原面索引，需用[射线或最近表面](#多命中射线与最近表面)重新定位。
- `sampled_thickness` 只有在通过单壳实体检查且采样有效时返回米制估计值和样本数。开放面仍能报告平面，厚度为 `null`。此估计不能证明全局最小壁厚或工程合规。

### 原边、构造线和面求交

运行 `formo run examples/model/intersections.json`。[中庭示例](../examples/model/intersections.json)将一块带孔楼板与立面、独立边和同标高区域依次求交。第一项沿 Y 方向得到 0 至 1 米、3 至 4 米两段交线。第二项命中世界坐标 (1, 2, 3) 米。第三项从 16 平方米扣除 4 平方米中庭。穿过天井的竖线无交点，最后一条有限线段与原边重合 3 米。整份配方只预览。

`intersect_elements` 的 `pairs` 每项恰有两个[操作数](../rust/formo_api/src/intersections.rs)。`edge`、`face` 用 `target` 选择本步目标表的行，用 `index` 选择该对象[原始图](#读取原始网格)的边或面，均从 0 开始。面号无固定方位含义。例如当前长方体的 0 号面是顶面，圆柱的 0 号面是底面。按方位定位请用 `select_faces` 或拾取结果。`segment`、`line` 各用 `points` 指定两个不同的世界点。前者包含端点，后者向两端无限延伸。

`targets` 接受 1 至 64 个叶件，或带数量校验的顶层筛选。只比较构造线时可省略。结果 `element_intersections.targets` 包含有序的完整 `MeshHandle`。下一次读取可将整表原样传给外层 `expected`。路径、顺序、定义或拓扑印记不符会返回 `stale`。摆放移动可能不改变拓扑，跨调用还应传 `base` 约束修订。批内会看到此前步骤已暂存的修改。[拆面后的旧号](#局部拓扑编辑与引用)须由调用方复核来源。

| `items` 按输入对的顺序返回 | 含义 |
|---|---|
| `disjoint` | 没有公共点。包括异面直线和穿孔而过的线 |
| `linear` | `points` 只收孤立点，`segments` 给出闭区间两端。内外环的边界都属于面。相切可只有一个点，共边按原边界保留。结果顺序不代表编辑方向 |
| `coincident_lines` | 两条无限直线重合 |
| `planar_overlap` | 两个共面区域有面积。每个 `regions` 分量首环为外环，其后为孔，隐式闭合。`area_m2` 为扣孔后的总面积。返回有面积部分，另处孤立点和共边不另列 |
| `indeterminate` | `non_planar` 表示无法由同一平面表示原环，`precision` 表示数值条件不足，例如近乎平行的远距外推或投影顶点坍缩。不要将其当作无交集 |

输入随请求单位，每轴绝对值不超过十亿米。输出是世界米制双精度坐标。构造线与网格比较时用单位的整数比例换算到公共尺度，避免分别乘近似小数导致角点偏离。模型沿用已存储的坐标和摆放变换。按自适应方向判据区分两侧，不使用吸附容差或三角剖分。相交坐标仍有浮点舍入。共面面积使用局部整数网格，`projection_axis` 给出丢弃的轴（X、Y、Z 分别为 0、1、2），`grid_m` 是另外两轴的米制步长。它不代表总误差，也不能用来焊接顶点。圆柱按文档分段计算。

单步至少一对，每批最多 256 对。原图读取仍计入[拓扑预算](#读取原始网格)。每批两个操作数累计最多 1,048,576 次面角点访问，进入共面裁切时另计双方角点数量之积，累积上限 4,194,304。每批最多 4,096 个输出坐标，空结果、重合直线和无法判定各计一个。非法点、无效索引、过期句柄和超额会使整批失败，错误里的 `item` 可定位出错的输入对。见[原生用例](../rust/formo_core/tests/intersections.rs)和[跨入口用例](../tests/test_formo_model_intersections.py)。

### 任意平面剖切与局部邻接

运行 `formo run examples/model/plane-sections.json`。这个[预览](../examples/model/plane-sections.json)沿五个平面剖切带中庭的楼板，再读取顶面、边和顶点的邻接。水平截面的外环为 24 平方米，孔环为 −4 平方米。竖切得到两个各 0.25 平方米的环。斜切沿洞口竖边经过时保留原边，平移剖面后重新得到两个独立环。预览不修改模型和历史。已有 `section` 继续用于封闭实体内部的水平量测。

`intersect_planes` 在世界空间使用 1 到 16 个 `planes`。每项含 `origin` 和非零 `normal`，原点及可选的非负 `tolerance` 随请求单位，每轴绝对值与容差不超过十亿米。默认容差是 10⁻⁹ 米，传 0 表示按浮点运算的符号精确比较。目标用 `targets` 指定 1 到 64 个叶件或带数量校验的筛选。

[返回值](../rust/formo_api/src/sections.rs)的 `targets` 是完整的句柄表。按输入顺序读取 `items`，每项含米制原点、单位法向及与目标同序的 `cuts`。未相交时该件仍有一行。顶点在容差带内时保留实际位置，覆盖带内的线段也不会强行压到平面上。

| 字段 | 如何使用 |
|---|---|
| `points` | 世界米制交点及 `source`。切点取原顶点，严格跨过平面的边取插值点。按顶点再按边的原顺序排列。不同来源即使重合也保留 |
| `segments` | `endpoints` 指向当前行的两个点。共面原边按存储方向只出现一次。面内弦标记原面，依剖面法向与面法向的叉积定向，考虑镜像。凹面和孔环可以产生多条独立弦 |
| `coplanar_faces` 与 `ambiguous_faces` | 前者列出所有顶点在带内的面。后者包含无法可靠求得面内弦的面，例如明显翘曲或交点次序不确定。保留可确定的点和原边，不补猜测线段 |
| 可选 `contours` | 仅当每个点都有一条入弦和一条出弦、全部可组成至少三条弦的有向环，且没有共面或歧义时提供。按段索引追踪环，`length_m` 为原三维长度，`signed_area_m2` 为朝给定法向的投影代数面积。保留孔洞符号。图闭合本身不能证明实体或无自交 |

`output` 默认 `graph`，返回上述完整的 `plane_sections`。只需量测时传 `"output":"measures"`，`plane_measures` 以数量替换每个切面的点、段、共面及歧义面列表，也以数量替换每个环的段列表。目标句柄、环的顺序、有向面积、长度和缺省条件不变。两种输出共用计算和限额。

`adjacency` 接受一个 `target` 和 1 到 256 个不重复的 `elements`，每项可直接用上一步的 `source`。再次使用旧编号时传入对应句柄 `expected` 和当前文档修订 `base`，句柄不符返回 `stale`。新句柄不保证模型没有移动，跨版本仍需[复核来源](#局部拓扑编辑与引用)。结果的 `vertices`、`edges`、`faces` 升序去重，不包含种子本身。点邻接沿边，边邻接按共端点，面邻接按共边。自由边的面列表为空，三面以上共边完整返回。

有向 `uses` 按面、环、角点顺序返回。顶点给出从该点出发的角，边给出所有使用该边的角，面给出完整的内外环。每项的 `ring` 为 0 表示外环，`corner` 指向起点，`reversed` 表示与原边存储方向相反。已取得原网格时，Rust 插件可直接用 [MeshTopology::visit_edges](../rust/formo_api/src/topology.rs) 一次遍历全部有向边。

#### 由命中读取局部属性

`adjacency` 和 `formo.inspect.adjacency` 默认返回局部邻接。按需传 `with_placement: true` 取得同一修订的世界变换 `placement`，含米制 `origin` 和有向正交坐标架 `frame`。没有受支持的变换时缺省该字段，调用者不得假定单位变换。镜像会改变坐标架，仍可复用同一局部几何。属性另传 `with_attributes: true`。对捕捉命中的原边，用 `snaps.targets[hit.target]` 作为 `expected`，用命中的 `edge` 作为元素编号。可用同一方式从射线命中读取面的属性。下面的占位字段应替换为实际引用。

```json
{
  "op": "adjacency",
  "target": {"id": "摆放 ID"},
  "expected": {"path": ["摆放 ID"], "owner": "来源", "stamp": "网格戳"},
  "elements": [{"kind": "edge", "index": 0}],
  "with_attributes": true
}
```

返回一张[稀疏属性表](#原始边和面属性) `attributes`，只覆盖所选边和面及本次邻接列表内的边和面。按原始编号升序去重。顶点自身没有附加属性，可经由关联的边和面读取。未设置属性的元素省略，没有任何局部属性时返回 `{}`，没有请求时不返回该字段。表格与句柄对应同一网格。嵌套目标仍须指定完整路径。贴图只给映射系数，保留 `protected` 标记。局部表计入同一批的属性限额。

两项均使用[原始网格预算](#读取原始网格)。单步每个共享定义只读一次。每批剖切最多 256 个摆放与平面组合，每个组合按顶点数加两倍边数再加角数计，总计至多 1,048,576。交点、线段、共面和歧义面共限 4,096 项。邻接编号和有向使用共限 8,192 项。超限整批失败，不截断或保留前面的写入。见[原生用例](../rust/formo_core/tests/sections.rs)和[跨入口对照](../tests/test_formo_model_sections.py)。

### 点与实体的关系

运行 `formo run examples/model/containment.json`。[预览](../examples/model/containment.json)分别检查带洞平台和独立开放面。平台内、洞内、洞壁及高出顶面 0.005 毫米的四个点，在 0.01 毫米容差下依次返回 `inside`、`outside`、`boundary`、`boundary`。开放面各项均返回 `indeterminate`，原因为 `open_shell`。

`classify_points` 接受 1 到 256 个世界坐标 `points` 和 1 到 64 个叶件 `targets`，也可传带 `expected` 的筛选。坐标与可选的非负 `tolerance` 使用请求单位，换算后每轴绝对值和容差均不超过十亿米。默认容差 10⁻⁹ 米，取 0 时只有计算距离为零才算边界。

结果 `point_classes.items` 按点的顺序排列。每项的 `relations` 与结果 `targets` 同序，按摆放分别计算，不取并集。按[表面命中规则](#多命中射线与最近表面)解释完整路径、定义、可选的 `with_handles` 和命中的原面。

| `state` | 含义 |
|---|---|
| `boundary` | 到该摆放最近表面的距离不大于 `tolerance_m`。返回 `nearest.hit` 和该摆放内的等距面数 `nearest.ties` |
| `inside`、`outside` | 离开边界带后，按模型的实际分段和孔洞区分内外。包围盒只能排除外部点 |
| `indeterminate` | 本次无法建立内外关系。检查 `reason`，可取 `loose_edges`、`non_manifold`、`degenerate`、`open_shell`、`multiple_shells`、`winding`、`no_usable_volume` 或 `uncertain`。前七种针对整体几何，即使点落在某个面上也不给实体结论。对开放面的距离可改用 `nearest_surfaces` |

[实体判据](../rust/formo_core/src/model/analysis/picking/containment.rs)要求与 `inspect` 一致的单壳正向可用体积。通用计算使用补偿求和的立体角，归一化绕数的绝对值与 0 或 1 相差不超过 10⁻⁷ 才给结论，其他情况返回 `uncertain`。这些检查不证明几何无自交。对输入不合法、超额或无法建立可靠面映射的请求，整个批次失败。

每个点占一个共享探针名额，按点数乘摆放数预扣命中名额。每批另限 4,194,304 对点与可判定实体的三角片组合。命中缓存也按原规模计。见[原生用例](../rust/formo_core/tests/containment.rs)与[工作台、CLI、MCP 和插件对照](../tests/test_formo_model_containment.py)。

### 空间查询的身份与边界

**现有返回值。** [射线](#用射线拾取面)和[捕捉](#捕捉原始边和顶点)支持[嵌套叶件](#按路径检查楼层和子件)。未请求句柄时，`RayHit` 和 `SnapHit` 返回摆放 ID 及当前步骤的面、边或顶点序号。调用方要保留输入的根与完整路径，并且只能在能唯一关联该输入时使用命中。需要后续编辑时，可在查询中指定 `with_handles: true`，或在同一修订和相同几何状态下用 [read_meshes](#读取原始网格) 取得句柄，几何改变后用 [resolve_elements](#局部拓扑编辑与引用) 复核。不能用子件 ID、首件 ID 或渲染三角形下标代替完整引用。

以下是新增查询的协议要求。现有命令继续遵循各自声明的范围、顺序和[预算](#精度和预算)。

| 问题 | 约定 |
|---|---|
| 如何定位命中 | 返回可关联到本次目标表的索引或完整摆放路径。需要跨步骤复核时复用 `MeshHandle`、子元素种类与局部定位。按根和完整路径区分摆放。来源不明时报告歧义或失效，禁止按最近坐标改绑 |
| 如何比较坐标 | 明确输入单位、世界或局部空间、距离单位、端点是否包含、容差作用对象与精度限制。实例变换只应用一次。镜像后的法线、正反面与模型实际绕向一致。精度不足要返回可诊断结果 |
| 如何报告多命中 | 按射线距离、输入目标顺序、原始面顺序确定次序。同一原面在内部剖分边的重复命中合并。公共边上的不同原面、重合但独立的摆放保留来源。等距最近点规定稳定决胜顺序，交叠线段保留区间。超额时明确总数、截断范围、分页或报错 |
| 如何处理边界 | 区分候选、近似诊断和可确认的几何结果。点与实体关系区分内部、外部、边界、无法判定。缺少闭合条件的开放面或非流形结构仍可用于支持它们的查询，实体判断应报告条件不足。截面指定平面、法向及共面处理，区分闭环、开放链和相切 |
| 如何更新索引 | 由 `formo_core` 管理。几何按定义和内容版本复用，摆放和世界范围按完整路径与变换更新。仅改变颜色保留几何索引。改共享定义时更新受影响实例，分离实例后隔离新旧定义。批内查询可见前序暂存编辑，失败丢弃暂存索引。撤销、重做和重开须复核缓存归属 |

[局部索引实测](../benchmarks/results/reuse/sdk-spatial-1/README.md)覆盖首次、重复和编辑后查询。每个打开的文档按定义与方向最多保留 8 份投影，顶点数与面角数合计不超过 65,536。单份少于 512 或超过上限时不保留。原生宿主检查写时复制网格身份，工作台核对实际坐标、面环、孤边数量、投影参数和解析来源。批内编辑使用临时投影。可见性等筛选条件单独失效。插件读取查询结果，索引的具体算法与内存布局留在内核。参见[跨入口验收](formo-sdk-acceptance.md#事件与空间查询验收)。

### 多构件预览

把[共享柱](../examples/model/shared-columns.json)保存为新文档，再用[预览配方](../examples/model/preview-selection.json)查出柱 A 所属的全部摆放。命令行的 `--output` 只创建新文件。输出 PNG 时最后一步须为 `render_selection`、`render_assembly` 或 `render`，支持将建模和预览放在同一份 `action: preview` 配方里。完整 JSON 仍写入标准输出。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/preview-selection.json --open columns.fm --output columns.png
```

- `targets` 复用 [`edit_objects` 的选择规则](#编辑一组构件)。显式列表按输入顺序，筛选按文档顺序且必须给出准确的 `expected`。支持批内刚建立的引用和即将提交的位置、旋转与镜像。若选择依据会变，提交时带上预览所依据的文档 `base`。
- `view` 可取 `quad`（默认四视图）、`front`、`back`、`left`、`right`、`top`、`iso`。图像为正方形，边长 128 至 512 像素，默认 256。调用 Sculta 的 CPU 几何预览，保留相对位置，不反映视口材质或光照。只组装选中对象的临时投影，不焊接或改写原网格。
- 显式读取可包含锁定对象。无面、含孤边、不支持的几何、引用重复和数量不符都会使整批失败。三种渲染共用每批一幅图及[分析预算](#精度和预算)。MCP 用独立 PNG 图像块，结构化结果中的图像字符串为空，桌面配方窗口直接显示图片。
- [跨入口测试](../tests/test_formo_model_preview.py)核对真实工作台文件、只读 WASM、预览不写入、图像字节和文件保护。

### 预览整栋或单层

[示例配方](../examples/model/preview-assembly.json)先汇总，再用相同的对象引用生成一张 512 像素的等轴测图。输出文件请用新路径。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/preview-assembly.json --open examples/model/assembly.fm --output building.png
```

要单独查看样例中的第二层，使用它相对楼栋的直接子件路径。

```json
{"version":1,"action":"query","steps":[
  {"op":"render_assembly","target":{"root_id":"0100000000000001","path":["0200000000000002"]},"view":"top","size":256}
]}
```

- `target` 接受顶层 ID、刚在本批创建的别名或已有的[子件地址](#按路径检查楼层和子件)。图片反映这一步之前的变换，包含容器自身网格与所有子件，包括隐藏和锁定的摆放。按深度优先顺序渲染，不焊接网格。颜色、照明和视口可见性仍由工作台负责。
- 和[多构件预览](#多构件预览)共用七种视角、尺寸、图片额度及返回类型 `render_selection`。`ids` 只返回当前请求的一个对象 ID，避免把整棵树的引用逐个传回。使用成员地址时，保留输入中的完整路径供后续读取。
- 每幅图不超过 8,192 件有几何的摆放。每种来源和朝向计入原分析额度，展开后再检查顶点数与面角数之和，最多 262,144。例如一个普通长方体有 8 个顶点和 24 个面角。超过额度、含自由孤边或不能可靠投影时，整批拒绝，不省略部分对象。可以分层查询。核对几何的场景仍使用 `measure`、`summarize_assembly` 等数值结果。
- 在 [Rust 插件](formo-plugin-api.md#多插件会话)中，用 `formo.inspect.preview` 的 `assembly` 传同一个目标。见[工作台与插件回归](../tests/test_formo_model_assembly_preview.py)及[原生事务测试](../rust/formo_core/tests/assembly.rs)。当 `summarize_assembly` 后立即按同一目标请求 `render_assembly`，只遍历一次摆放。每步仍消耗完整额度，改动或换目标后重新读取。参见[五入口实测](../benchmarks/results/reuse/README.md#整栋与楼层的图片预览)。

### 随文档保存插件数据

用以下请求把楼层表写入文档并立即核对。持续会话在提交时还要带上当前 `base`。若再追加一个找不到组件的摆放步骤，整批失败，原表和历史不变。[可执行的 Rust 楼层插件](formo-plugin-api.md#保存楼层表和楼板)把表和楼板一起提交。

```json
{"version":1,"action":"apply","steps":[
  {"op":"set_document_data","plugin":"demo.project","value":{"levels_mm":[3000,6100]}},
  {"op":"get_document_data","plugin":"demo.project"}
]}
```

- 写入需要建模与资源写权限。返回 `data_stored` 及记录的紧凑 UTF-8 JSON 字节数。读取返回 `document_data` 和原值，缺失返回 `value: null`。同批后续步骤能看到新值。提交、撤销和重做在 `changes.document_data` 列出涉及的插件名，不把内容复制到事件。
- 名称最多 48 个 ASCII 字节，按点分段，段内可用字母、数字、下划线和连字符。每个文档最多 32 条，每条最多 64 KiB。每批读写累计不超过 1 MiB，包括重复读取。不接受顶层 `null`、超过 16 层的嵌套或绝对值超过 9,007,199,254,740,991 的数字。嵌套值可以为 `null`。接口不提供删除操作。
- 记录放在 FM 的 `scene.plugin_data` 下，键为 `formo.plugin.v1/<插件名>`。原有其他键不经此接口读写。可完整读写的工作台文件中，前缀外的私有 JSON 随文档保留，不占用 32 条公开配额。私有字段仍受文件大小、数字精度和嵌套深度限制。未知的 `formo.plugin.v1/` 保留后缀会阻止原生重写。WASM 只能请求本模块名下的记录。已授权的建模客户端可直接指定任一公开记录，勿存敏感信息。未声明的单位和业务字段由插件定义。需要验证的数据版本、对象 ID 和资源请用[版本化记录](#版本化记录与依赖)。文档重开后按新会话版本提交。
- [原生历史与边界测试](../rust/formo_core/tests/document_data.rs)及[工作台与 MCP 对照](../tests/test_formo_model_data.py)覆盖保存重开、写后失败、历史回调异常、权限收回以及大文档中的旧数据。

### 版本化记录与依赖

给 `set_document_data` 增加 `schema`，可以要求严格检查之前读到的数据版本。下例创建对象和记录，用对象的批内别名建立正式引用，再把同一份数据从版本 1 升到 2。两步只产生一个文档事件，撤销也只需一次。完整配方见[记录升级示例](../examples/model/versioned-record.json)。

```json
{"op":"set_document_data","plugin":"demo.project",
 "schema":{"from":1,"to":{"version":2,"objects":[{"ref":"wall"}]}},
 "value":{"name":"外墙","reviewed":false}}
```

| 已读状态 | 写入条件 |
|---|---|
| 没有记录 | 省略 `schema.from` 或用 `null`。可从任一正整数版本开始 |
| 旧记录有值且没有 `schema` | `from: 0`，首次升级至版本 1。省略整个 `schema` 时仍写未版本化的值 |
| 已有版本 `n` | `from: n`，`to.version` 只能为 `n` 或 `n+1`。一次配方可以顺序提交多步升级。每步核验前一步的暂存结果 |

- 文件格式、建模版本、插件 ABI、记录模式版本和当前文档修订各自独立。写入仍需核对 `base`。过期、漏报、跳过中间版或降级会分别收到 `schema_conflict`、`schema_required` 或 `schema_step`。元数据不合法时返回 `schema_invalid`。错误不会截断重做历史。查询返回 `schema` 和原 `value`，写入结果增加 `schema_version`。
- `to.objects` 最多 128 项，接受顶层 ID、先前绑定的别名和完整子件路径。别名在写入时替换为对象 ID，不能把预览 ID 当作永久引用。`to.resources` 最多 128 项，使用同一插件的[资源引用](#插件资源库与资源包)，指定版本时必须精确匹配。先前被引用的资源发生替换时，内核还要核对整批结束时的依赖。可以在同一批内更新记录与资源。缺少来源或版本不符时整批失败。
- 元数据随原记录存储在键名后附 `:schema` 的保留位置。记录与元数据各限 64 KiB，共占一个公开记录名额，两者的读写均计入每批额度。事件只列一次插件名。内核只检查显式声明的引用，不推断插件自定义内容中字符串的含义。
- [公开 SDK 数据类型](../rust/formo_api/src/resources.rs) · [内核校验](../rust/formo_core/src/model/batch/records.rs) · [跨入口和恢复测试](../tests/test_formo_record_versions.py) · [升级成本](../benchmarks/results/reuse/sdk-records-1/README.md)

### 插件资源库与资源包

[标准层示例](../examples/model/level-bundle.json)把青砖、窗框和楼层放进一个文档资源库。后两项共用青砖，导出时包里只包含一份青砖。最后一步返回 `resource_bundle` 和可移植的 `data_base64`。在仓库根目录运行以下命令，第二条只检查文件。要保存含资源库的模型，请把第一条的输出路径换成一个新 `.fm` 文件。

```sh
cargo run --locked --release --manifest-path rust/Cargo.toml -p formo -- run examples/model/level-bundle.json --output standard.iglib
cargo run --locked --release --manifest-path rust/Cargo.toml -p formo -- run standard.iglib
```

| 操作 | 输入和结果 |
|---|---|
| `put_resources` | 指定 `plugin` 与 `items`，每项有 `ref`、可选的 `dependencies` 和原始载荷的标准带填充 `data_base64`。整批验证后写入，允许顺序任意。结果分列 `imported`、`skipped` |
| `inspect_resource_bundle` | 传 `.iglib` 的 `data_base64`。只读，返回 `root`、依赖在前的 `items` 和包外引用 `external`。检查包内容与清单，不判断业务载荷的含义。可检查多插件组合包 |
| `import_resource_bundle` | 指定 `plugin` 和包的 `data_base64`。与 `put_resources` 共用冲突规则。依赖只可在同一插件的文档库或本次输入中解析。跨插件包只能检查 |
| `list_resources` | 指定 `plugin`，可按 `type_key` 过滤，按写入顺序用 `offset` 和 `limit` 分页，默认 50 项，最多 100 项。返回总数和每项的引用、依赖、字节数，省略二进制内容 |
| `get_resource` | 指定 `plugin` 和 `ref`。按稳定键和可选版本读取一份完整资源 |
| `export_resource_bundle` | 指定 `plugin` 和 `root`。按依赖顺序导出可达项，根在最后。返回输入根引用、条目数与包字节。指定新 `.iglib` 输出时应为最后一步 |

`ref` 与 `root` 均使用 `{"type_key":"formo.levels:level","resource_id":"标准层","version":"1"}`。身份由类型和 ID 组成。版本可省略，指定时精确匹配。依赖可加 `"optional":true` 标记允许缺失的引用。类型的本地名称和版本各限 128 个 UTF-8 字节，资源 ID 限 256 个字节。插件名沿用上面的命名规则。已授权的客户端可直接读写指定插件的公开资源库，WASM 写入则限已授权的本模块。

- 两条写命令的 `conflict` 默认 `error`。已有同一 ID 且显式版本一致时总是跳过。其他冲突可用 `skip` 保留现有项，或用 `replace` 原位替换。无版本的两项不能据此判定内容一致。库中其他资源的版本要求也要保持有效。若全部跳过且无其他写命令，版本、历史、重做栈和事件都不变。
- 资源与普通文档记录使用不同键。库保存在 `scene.plugin_data` 的 `formo.plugin.v1/<插件名>:resources`，与公开记录共享 32 项上限。每个库占一项，编码后连同元数据限 64 KiB。允许 1 至 128 项资源、512 条依赖。整批的记录读写累计最多 1 MiB。变更和历史事件仅列 `changes.resource_libraries` 的插件名。与几何写入共享一个事务。
- [可移植格式](resource_bundle.md) v1 的 ZIP 包只接受普通存储和 Deflate。归档与展开总量分别限 128 KiB，清单和每份载荷各限 64 KiB，整批累计展开及打包内容限 1 MiB。核对大小、CRC、局部文件头、重名、重叠、清单和根引用。仅接受从 `resources/0000.bin` 连续编号且由根可达的条目。不解压到磁盘。只检查包时不受写入库的 64 KiB 总长限制。
- [测试](../tests/test_formo_model_bundles.py)覆盖损坏成员、引用成环、原提供器读取、双宿主保存重开与发布中断。[楼层插件示例](formo-plugin-api.md#导入和导出标准层资源)演示实际授权和命令。

### 改变全模型的同名材质

用开头的 `wall.fm` 执行[改色配方](../examples/model/recolor-wall.json)。`set_material_color` 保留名称、对象 ID 和已有引用。先查 `materials` 确认名称，需给个别构件改用另一种材质时请用 `paint`。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/recolor-wall.json --open wall.fm --output darker.fm
```

- 输入为已有材质的准确名称和 0 至 255 的三个整数通道。颜色按 8 位 RGB 比较，同色请求保留原有高精度值。原生 FM 以 0 到 1 的双精度通道保存已支持的纯色和其引用。查询和色板将各通道乘 255 后舍入到最近整数，半整数取偶数。即使两种材质的色板值相同，改色仍按名称独立处理。找不到材质时返回 `missing_material`。过渡宿主不支持的带图或无色材质返回 `material_color`。原生 FM 中修改带图材质的 RGB 不会改变内嵌像素或逐面定位。后续步骤看到更新后的颜色，任一失败会中止整批。
- 修改资源会影响所有使用它的摆放，包括隐藏或锁定的摆放。组和图层本身的保护状态保持原样。工作台同时更新散面、已放置组内的面、组和边。正面与单独指定的背面分别按名称匹配，保留背面其他字段、透明度、局部贴图坐标和未摆放定义的处理范围。独立工作台的[材质库](rust-standalone.md)将创建或改色与选区涂装组合为一个请求。独立版支持更换内嵌贴图。材质改名需单独提交，透明度编辑仍需过渡宿主。
- 同批多次修改以最后一次为准。事件 `changes.materials_updated` 只列已有材质的净变化，按名称去重排序，查看器应刷新引用它们的对象。新建后改色只列入 `materials_added`。仅改资源不重复列出对象 ID，撤销、重做仍按一个历史项执行。详见[工作台与文件测试](../tests/test_formo_model_color.py)。

### 给构件分层

[分层示例](../examples/model/layers.json)先在默认层画底座，再创建并激活“一层”。两根柱子共用几何，第二根通过 `assign_layer` 标为“待复核”。末尾的查询返回默认层的底座、当前活动层和三个顶层对象。

```powershell
cargo run --release --manifest-path rust/Cargo.toml -p formo -- run examples/model/layers.json --output layers.fm
```

- `layers` 返回 `active`、`total` 和分页的 `items`，每项有 `name`、`visible`、`locked`。默认层的正式名称是 `Layer 0`。用它筛选、激活或取消对象的自定义分层。对象上的 `layer: null` 表示未单独标记。
- 新建对象使用该步骤执行时的活动层。建层不会自动激活。未知层返回 `missing_layer`，重名返回 `layer_exists`，隐藏或锁定的目标层返回 `layer`，源对象受到保护返回 `locked`。不自动解锁、不补建缺失的目标层。
- 同一批可多次切换，事件的 `active_layer` 只记录初始和最终名称 `before`、`after`。无净变化时省略。新增和撤销建层分别使用 `layers_added` 和 `layers_removed`。整批失败不留新层、改动或历史。
- 工作台菜单 `layer_add`、`layer_active`、`layer_visible`、`layer_lock` 在顶层普通图层上共用上述事务。用户点选非默认层作为活动层时，菜单可在激活前明确请求显示并解锁。配方的 `activate_layer` 仍只接受可写图层。失效的活动层、不可用的默认层激活、超长名称和组内编辑由工作台处理，可能需要重新同步。
- 原生文件支持图层名称、可见性、锁定和活动层。文件中仍标为活动的非默认层必须可写。带颜色、线型、文件夹等附加设置时，继续在工作台打开。

### 保护图层和批量复核

`set_layer_state` 按名称设置 `visible`、`locked`，至少传一个布尔值。省略的项保持原值。把当前活动层隐藏或锁定会将后续绘制目标切回默认层。默认层也不可写时，创建失败。显示或解锁一层后仍需显式激活。组本身或父级受到保护时，解锁图层不会使它可编辑。

[批量锁定示例](../examples/model/lock-layers.json)把“一层”和“待复核”一起锁定，查询同批次的最终图层表。配合上一节的 `layers.fm` 使用。

```powershell
formo run examples/model/lock-layers.json --open layers.fm --output reviewed.fm
```

- 预览、`get`、`list`、按 `editable` 筛选和后续写入都读取该步骤之前的图层状态。前一步已移层的对象按目标层判断。批内失败不会发布部分更改。
- 现有图层的净变更按名称列在 `changes.layers_updated`。订阅者须刷新这些图层和成员的可编辑性。仅改显示或锁定状态时不会在 `updated` 中重复列出成员。建层、修改、撤销和重做均遵循同一事件规则。
- 工作台隐藏图层后会从选择集中移出不可选择对象。只改图层不会重建网格，也不会给旧的默认层几何重新分层。

### 重复摆放一个组件

[三根柱子的配方](../examples/model/shared-columns.json)只生成一份圆柱网格，第二根从第一根创建，第三根引用第二根。三根有独立的 `id`，同一个 `prototype_id` 指向首个可用的顶层摆放。实例可以独立平移、改名和着色。原型中的面属性随几何共享，例子只有第二根设置了组材质。定义通过现有 IGZ 的 `proto` 索引保存，独立组即使形状相同也不会合并。

跨批次用需要操作的摆放 ID。查询同一份几何的所有摆放时，以任一可用实例为条件，如 `{"op":"find_objects","filter":{"instances_of":{"id":"替换为实例ID"}}}`，结果包括第一个摆放。批内也可用 `{"ref":"c"}`。工作台的 `prototype_id` 取当前文档顺序中第一个可用的同网格组件，其他编辑改变定义或删除首件后应重新查询。不要把首件 ID 当作独立定义的永久 ID。

版本 1 共享顶层叶级组件，支持平移、绕三条世界坐标轴的直角转动和镜像。普通组须先显式转为组件。嵌套、受管理构件、外部来源、带自定义轴或其他扩展的对象仍由工作台保留，不允许用此命令复制。没有可共享原型时返回 `not_component`。实例不会重新占用圆柱分段生成额度，仍须遵守步骤和查询预算。

### 在一次事务中摆放阵列

[十层柱网示例](../examples/model/column-grid.json)先建原型柱，再在“东区”层摆放 25 × 20 × 10 根。每件有自己的 ID。末尾量测首末两件，按同一定义查到第 5,001 件。所有对象共用一份 770 面网格。

```sh
formo run examples/model/column-grid.json --output columns-grid.fm
```

- `place_instances` 的 `target` 可用本批已创建的组件或文档内可编辑的组件。与单件 `instance` 一样，继承朝向、使用当时的活动层和空的外层材质。可用等长的 `names` 逐件命名，省略时使用源摆放的名字。
- `origins` 和 `grid` 二选一。前者为有序的三维绝对坐标清单，可有意重合。后者指定世界坐标 `origin`（默认原点）、每轴数量 `counts` 和带符号的间距 `spacing`。三个数量均须为正，重复轴的间距不能为零。按 X 最快、Y 次之、Z 最慢展开。存入模型后若相邻坐标重合，返回 `precision` 并取消整批操作。
- `first_as` 和 `last_as` 可给两端建立批内引用。成功时得到 `kind: "placements"`、`start`、`count`、`first_id`、`last_id` 与执行这一步时的 `prototype_id`。中间对象 ID 取自提交事件的 `changes.created`，从零基下标 `start` 连取 `count` 项。示例先创建了原型，所以 `start` 是 1。预览返回临时端点 ID，不发事件。
- 每批累计最多新建 8,192 件，包含普通组、原型和嵌套子件。对具体坐标或名称的错误，`error.step` 表示步骤，`error.item` 表示该步中的行号，二者从 0 开始。数组长度、权限等整步错误不一定有行号。提交和撤销均只占一个历史项。

### 按世界坐标查找构件

已有[十层柱网](#在一次事务中摆放阵列)时，[移动一根柱子](../examples/model/move-column.json)用名称、图层、可编辑状态和摆放原点定位第三层的一根柱，沿 Y 轴平移 1 米，按原 ID 量测并查询同层组件。最后一次查询返回总数 500，页内有 3 件，第二件为这根柱，更新后坐标为 `[56, -19, 6]` 米。

```sh
formo run examples/model/move-column.json --open columns-grid.fm --output columns-moved.fm
```

- `filter.origin` 接受单个点 `[x,y,z]` 或闭区间 `{"min":[x0,y0,z0],"max":[x1,y1,z1]}`。每轴最小值可以等于最大值，反向范围报 `invalid_filter`。输入沿用本次请求的 `unit`。
- 条件匹配顶层叶件的世界摆放原点 `translation`。整组定位请使用 `filter.bounds`。按 FORMO 模型存储精度比较，不计算形心、外包框相交或最近距离。坐标相近到存储后重合时，`as` 仍要求结果唯一。缺少受支持变换的组不参与此条件。
- 同批新建、平移、转动和改名的结果都立即可查。多件命中时省略 `as` 分页，或补充筛选条件。若通过 `as` 指定单件且遇到 `ambiguous`，已计划的编辑全部取消。

### 按世界包围盒选择

[十层柱网](#在一次事务中摆放阵列)的第三层柱底在 6,000 毫米处。要找经过 7,400 毫米水平面的柱子，用[按构件范围查找](../examples/model/check-column-bounds.json)。第一步命中 500 件，页内第二件与后面两次查询、量测指向同一个 ID。

```sh
formo run examples/model/check-column-bounds.json --open columns-grid.fm
```

`filter.bounds` 使用本次请求单位的 `min` 和 `max` 三维坐标，关系 `relation` 必填。两端都包含在内，允许点、线或平面。先检查每轴上下界，再按存储精度与 `measure` 给出的世界坐标包围盒比较。

| 关系 | 成立条件 |
|---|---|
| `intersects` | 对象包围盒与查询范围有公共点，贴边也算 |
| `inside` | 整个对象包围盒落在查询范围内 |
| `contains` | 对象包围盒包含整个查询范围 |

筛选时先检查名称、层、材质、原点、共享来源和可编辑状态。同批刚拉伸、改动、转动或分离过的几何按新状态判断。[嵌套组](#量测和移动整栋)取完整世界范围。余下候选中有空叶网格、受管理的子件或不支持的变换时，量测失败并取消整批操作。应先通过其他条件限定可量测对象。没有变换的普通独立组沿用世界坐标。

包围盒包含孔洞和曲面外侧的空白区域。需要验证实体接触或剖面时继续用 `clearance` 或 `section`。通过 `edit_objects` 修改前给出 `expected`。跨多次调用应传入原始版本，避免另一笔操作改变命中对象。

### 编辑一组构件

[抬高一层的 500 根柱子](../examples/model/raise-columns.json)复用[十层柱网](#在一次事务中摆放阵列)。主柱和另九层的 4,500 个摆放保持原位，第三层柱原点从 6,000 毫米升到 6,250 毫米。同一批最后按新位置找到其中一根并量测。

```sh
formo run examples/model/raise-columns.json --open columns-grid.fm --output columns-raised.fm
```

`edit_objects` 只有 `targets` 和 `edit` 两项业务参数。一次操作先解析目标，再将变更应用到这些对象，随后的步骤可以看到新状态。提交仍需当前版本和写入权限。可先用 `preview` 检查选择与结果。

- `targets` 可以是非空的 ID 或批内引用列表，例如 `[{"id":"已保存的ID"},{"ref":"本批别名"}]`。按输入顺序执行。不同引用指向同一件会报 `duplicate_target`。
- 也可用 `{"filter":{"layer":"三层"},"expected":500}`。沿用 `find_objects` 的全部条件、文档顺序与扫描上限。匹配的是当前批内状态的完整集合，不使用分页参数。命中件数与预期不符时返回 `count_mismatch`。名称、材质或图层可能变化，需精确指定个体时使用稳定 ID。
- `edit` 为一种已有编辑，支持 `{"op":"translate","delta":[0,0,250]}`、`{"op":"rotate_z","degrees":90,"pivot":[0,0]}`、`{"op":"rotate","axis":"x","degrees":90}`、`{"op":"mirror","axis":"x","at":1000}`、`{"op":"assign_layer","layer":"三层"}`、`{"op":"paint","material":"灰色"}`、`{"op":"set_hidden","hidden":true}`、`{"op":"set_locked","locked":true}` 或 `{"op":"rename","names":["A","B"]}`。改名时按目标顺序逐个提供，其他操作给所有目标同一个参数。旋转省略 `pivot` 时各自绕自身原点转动。
- 每笔配方的 `edit_objects` 和 `set_component_height` 合计最多编辑 8,192 件次。同一对象在不同步骤各计一次。任一步失败会取消整笔事务。对象级错误提供从 0 起算的 `error.step` 和 `error.item`。权限、总量或整组条件错误可能没有行号。
- 每步返回 `kind` 为 `edited` 的摘要，含 `count`、`first_id` 和 `last_id`。事件按整笔事务对 ID 去重。同批新增再编辑的 ID 只列入 `created`，原有对象按首次编辑顺序列在 `updated`。变更清单也可由其他入口通过 `changes_since` 读取。

### 隐藏与锁定单个摆放

[三件共用一份几何](../examples/model/object-state.json)的例子中，原件可编辑，第二件隐藏，第三件锁定。末尾三步分别查到第二件、第三件和原件。

```sh
formo run examples/model/object-state.json --output review.fm
```

用下面的步骤显示“审核”层内唯一隐藏的对象。提交时应指定原始版本，数量改变时整批拒绝。

```json
{"op":"edit_objects","targets":{"filter":{"layer":"审核","hidden":true},"expected":1},"edit":{"op":"set_hidden","hidden":false}}
```

- 查询结果里的 `hidden` 和 `locked` 只表示对象自身状态，省略时为 `false`。按这两个字段筛选能找到需要显示或解锁的摆放。判断能否移动或改高时请查 `editable`，它还考虑所属层和所有者。
- 两项编辑都需要模型写入权限。设为 `true` 要求对象当前可编辑，工作台会把刚隐藏或锁定的件移出选择。解除已有标记时，另一项标记和图层保护仍有效。下一步若修改受保护的对象，整批回滚。
- 状态随每个摆放写入 FM，不复制组件定义。见[文件、选择与撤销重做验证](../tests/test_formo_model_object_state.py)和[插件用法](formo-plugin-api.md#显示或锁定摆放)。

### 工作台对象菜单

顶层可编辑的组可使用原菜单改名、批量改名、更换图层或用已有文档材质上色。工作台先按原有顺序校验选择、名称和锁定状态，再交给 `edit_objects`。这些菜单一次只改一个字段。未改动的批量名称不占历史。重复的分层或上色 ID 在菜单里按首次出现合并，直接提交清单仍会拒绝重复 ID。提交、撤销、重做可从 [changes_since](#按版本读取已提交的变更) 读取。

顶层组的 `object_hide`、`object_show`、`object_lock`、`object_unlock` 共用[摆放状态](#隐藏与锁定单个摆放)命令。重复 ID 按第一次出现的位置处理。工作台和获授权的建模会话能按当前版本撤销和重做，同一笔操作只发布一条事件。选择含面或边时保留整笔可见性命令，锁定仍只接受组。组内操作、与网格键可能冲突的标识符、超过 8,192 件的选择继续由工作台处理。参见[工作台计时和回归](../benchmarks/results/reuse/README.md#工作台菜单隐藏和锁定)。

移动菜单的 `move` 在没有开洞联动、仅选中顶层摆放且能按原精度表示时，使用同一个 `edit_objects` 平移操作。菜单的 `delta` 单位是米，传入计算内核前按工作台的单精度坐标保存。旋转、镜像、局部网格与组材质保持独立，撤销恢复原矩阵。支持的同步版本继续只传发生变化的摆放。增量回复、事件和历史的[实测](../tests/test_formo_model_menu.py)包括带独立开洞窗的墙体。

过渡 Python 工作台旋转菜单的 `rotate` 在相同选择范围内接入 `edit_objects` 的 `rotate`。支持沿正或负 X、Y、Z 轴的 ±90°、±180°、±270°。提交前核对每个摆放在原变换工具中的正向和逆向位置。只要一个位置在单精度运算中不同，整组继续使用原变换工具。支持的操作保持原共享网格、材质和图层。[矩阵和计时对照](../benchmarks/results/reuse/README.md#工作台整组旋转)也包括小数旋转中心和较大坐标。

移动和直角旋转也支持[整栋嵌套组](#量测和移动整栋)，可与顶层叶件混选。按当前层级检查世界坐标，仅更新被选中的顶层矩阵。子件即使共享所选叶件的几何，也保持自己的局部位置、材质、图层和 ID。一次手势只占一个历史项，事件按选择顺序列出每个顶层 ID 一次。参见[整栋对照](../tests/test_formo_model_assembly_menu.py)和[实测](../benchmarks/results/reuse/README.md#工作台移动与旋转整栋)。

复制、组内编辑、直接移动世界顶点、倾斜或缩放的摆放、包含不支持的子件或超出层级上限的树、开洞联动以及超出接口精度的移动仍由原命令处理。开洞联动可能同时更新宿主网格，不能只发送摆放变化。统一事务开始写入后失败时不会再走原命令。

`apply_material` 保持容器用料和组内面的独立材质。选择顺序和历史在[材质测试](../tests/test_formo_model_color.py)中核对。菜单选择整组上色后，事件只通知摆放 ID，不会修改材质表。需要改变全模型中的用料时，另见[修改纯色材质](#改变全模型的同名材质)。

菜单还能处理组内编辑、含面和边的混选、显式隐藏对象的批量改名、给隐藏或锁定层分配对象等情形，权限与数据范围比 v1 配方更宽。这些场景和超出协议的旧标识、长名称继续使用工作台原命令。遇到版本缺口需要重新同步。统一事务如果执行失败会回滚，工作台不会重试另一份实现。

### 将现有楼板重复摆放到其他楼层

继续使用[第二步得到的文件](#接着编辑已有轮廓)。[重复摆放楼板](../examples/model/repeat-slab.json)通过图层和名称找到二层构件，用 `make_component` 将其转为组件。接着在三层和四层各增加一个摆放，最后把活动图层切回二层。

```sh
formo run examples/model/repeat-slab.json --open slab.fm --output floors.fm
```

- 这三个 ID 指向同一份网格，原组的 ID 列在 `updated`，两个新 ID 列在 `created`。新摆放使用各自的活动图层。组材质逐件设置，面材质随定义共享。改变活动层不会移动已有楼板。
- 典型的工作台旧式组把顶点存成世界坐标。转成组件时加上单位矩阵，保留几何与位置。已有受支持矩阵的独立组保留原变换。自由边和开放面可随组保留。隐藏摆放、嵌套摆放、保留组件和散几何若已共用该网格，拒绝把它当成独立组。
- 工作台菜单选中单个支持的独立组时，沿用同一 `make_component` 和 `rename` 事务。一次命令只增加一个版本。菜单还支持超出接口长度的名称、组装件等额外情形，仍由原工作台处理。已进入统一事务的命令如果失败，直接报错并回滚。
- 已是可用组件时返回 `already_component`，遇到不支持的组返回 `not_primitive`。可在同一事务先拉伸、再转组件、再分离。分离时各定义使用拉伸后的网格。需要批量重复摆放时也可由 [Rust 插件](formo-plugin-api.md#编译和执行示例)显式启用 `promote`。

### 从共享组件分离一件

[分离柱子](../examples/model/private-columns.json)先生成 A、B、C，再分离 A 并从它摆放 A2。末尾两个查询分别得到 B 与 C、A 与 A2。分离首件时，剩余摆放按文档顺序选择新的 `prototype_id`，每个对象自身的 `id` 保持不变。调用方应按对象 ID 存储引用。批内结果对应执行到该步时的状态，提交事件还列出所有改变了原型引用的既有摆放。

`make_unique` 保留名字，相当于直接分离定义。需要改名时在同一配方追加 `rename`。旧工作台菜单的自动编号仍由其原命令处理。分离遵循与 `instance` 相同的可共享几何限制。首件分离会消耗一次既有摆放扫描，计入每批 65536 条记录的上限。要复制的顶点、边和面数量累计最多 131072。共享同一网格的可用摆放如果来源标记不一致，重选首件会返回 `definition_conflict`，避免预览与提交后的引用发生分歧。

### 两种 STEP 输出

默认 `planar` 保持当前多边形、孔洞和用户分割边。显式 `analytic_cylinder` 要求原始参数仍在，且实际顶点、每条有向边界、绕向与重建的分段圆柱逐一对应。参数过期、拟合圆柱、普通多边形和已改变拓扑的圆柱均返回错误。解析体积和分段体积存在预期差异，`inspect` 始终测量模型中的分段几何。两种输出都检查壳、重建状态、残差和体积。文件写出要求最后一步为 `export_step`。

### 按局部坐标缩放

原生 `scale` 对一个独立可写的叶对象生效。工作台 S、CLI、MCP 与[公开插件](formo-plugin-api.md#缩放一个独立对象)都走同一条命令。用 `formo run examples/model/scaled-profile.json --output my-panel.fm` 试验[斜板](../examples/model/scaled-profile.json)。

```json
{"op":"scale","target":{"ref":"panel"},"factors":[1.25,1.5,2],"anchor":[1,0,0.5]}
```

- `factors` 是沿局部 X、Y、Z 的三个有限正倍率，无单位。零跨度的方向保持不变。至少一处有跨度的方向要改变。圆柱的两个径向倍率须相等。需要反射时用 [`mirror`](#镜像摆放)。
- `anchor` 是原局部包围盒内固定点的三个比例，取值 0 到 1。0 取最小端、1 取最大端、0.5 取中点。这个例子固定 X 最大端、Y 最小端及厚度中点，4 × 2 × 0.25 m 的斜板变成 5 × 3 × 0.5 m。新原点为世界坐标 `[1,3.075,0.9]` m。
- `scale_about` 接收 `target`、`factors` 和世界坐标点 `pivot`。基点按请求单位输入，可以在包围盒外。两种方式共用同一缩放操作和精度检查。
- 缩放作用于实际局部几何。世界坐标中的固定点靠调整平移保持，方向矩阵仍为正交矩阵。结果返回同一对象。显式网格按当前图更新来源链和元素句柄。紧凑基础体沿用调整尺寸时的规则，原几何句柄失效。再次编辑前重读句柄。撤销、重做各恢复整次几何、标注和摆放。
- 保留已有有向边序、孔洞、面属性与可继续使用的推拉、洞边及分界。落盘后若坐标误差达到每轴 0.05 mm、不同坐标平面重合、翻面、闭壳反向或会丧失原有操作，整批拒绝。斜面沿不同比例拉伸时可能失去垂直支承。此时可改用等比缩放。
- `scale` 与 `scale_about` 不缩放共享定义或容器。过渡 Python 宿主不提供这些命令。已有 `resize_prism` 仍用于逐个定位直角轮廓的分割平面。见[原生回归](../rust/formo_core/tests/rotation/scaling.rs)与[跨入口对照](../tests/test_formo_model_scaling.py)。

#### 绝对倍率和重置

原生文档单独提交 `scale_exact`。输入 `target` 和三个正数 `factors`，可选用世界点 `pivot` 或包围盒比例 `anchor` 固定基点，两者互斥。独立叶对象与独立组默认固定局部包围盒中心，顶层叶组件默认固定绘图原点。独立几何的相对调整和绝对调整共用 `scale_local`。工作台按 S 以当前尺寸为参照，在精确缩放面板输入绝对倍率，点击重置提交 `[1,1,1]`。重置使用当前基点，仍保留两次操作之间的其他编辑。

组内按每个成员的局部方向分解倍率，检查每个顶点在世界坐标中的落盘位置，并验证原有共点和独立点。遇到隐藏、锁定、混合容器、共享子件或需要剪切的变换时，整笔拒绝。独立几何的倍率写入对象的 `scale_factors`，几何已经体现倍率，读取端不得再乘一次。没有该字段时按 1 倍处理。普通非单位倍率至少需要 FM 格式 6。

多个实例共享叶定义时，`scale_exact` 只改变目标的摆放与倍率，保留单一网格和其他实例。非单位 `instance_scale` 使用 FM 24，按定义坐标的 XYZ 存储。世界坐标依次应用实例倍率、刚性方向与平移。`read_meshes` 返回的实例 `axes` 已包含倍率。绘图轴仍为单位向量。定义内继续移动和推拉按所选实例的世界距离换算。其他实例跟随定义更新。解析曲线、剪切、精度损失、非等比实例内的局部旋转和偏移均拒绝。见[分组缩放回归](../rust/formo_core/tests/scale_exact.rs)。

### 定位单面纹理

原生工作台以单步 `edit_topology` 提交 `position_texture`，需要资源权限、当前修订及与原始实例路径匹配的 `expected`。字段 `face` 为原始面序号，`back` 指定背面，`material` 须与该面侧直接使用的内嵌图片材质一致。共享定义沿用编辑范围和实例计数检查。不能定位继承的整件涂装。普通 `set_attributes` 不得注入映射。

`uvw` 包含八个数，按 U、V 顺序各存三维梯度和一个偏移。以定义局部米坐标与梯度点乘后加偏移得到纹理坐标。传 `null` 恢复默认平铺。两梯度在原始面上必须线性独立。FM 12 的 `front_uv`、`back_uv` 分别保存两侧位置。缺少图片、旧版本携带位置、退化或超限都会被拒绝。恢复所有自定义位置后可移除图片。工作台 `clear_paint` 对象编辑只清除放置材质，保留定义上的边面涂装。

原生 B 工具采样时保留来源平面、放置和局部映射。跨面涂装使用 `paint_sample`，同批只允许该类操作。每个定义的 `placements` 按原始面号严格递增，每项含面号与八个局部映射系数。提交时再检查当前句柄、材质、图层、可见性和每个目标面的映射。任一失败整批回滚。共面时转换世界映射到目标局部坐标，其他平面按原图块宽高和转角重新投影。起始面所在的柔化曲面按有向面环遍历，把映射绕每条可见软边延续到邻面，核对接缝两端。预选只遍历选区内部。

### 内嵌材质图片

原生开发版的 `move_reference_image` 只允许当前工作台按当前版本单步提交，需要资源写权限和可写图层。`material` 指定底图，`delta` 是使用请求单位的三维位移，长度须大于 0.1 毫米。按四角复核显示精度，每个坐标轴的位移误差须小于 0.05 毫米。只更新原点，不改变方向、尺寸、不透明度、已有涂装或文件版本。移动和撤销重做沿用 `reference_images_changed`。

`rotate_reference_image` 使用相同的工作台、版本、资源和图层约束。`material` 指定底图，`pivot` 为请求单位的世界坐标，`axis` 为世界转轴，`degrees` 为带符号的角度。原点绕中心旋转，两条边向量跟随转动。逐角校验请求位置与显示位置，每轴误差须小于 0.05 毫米。整圈、退化轴或显示位置未变时拒绝提交。保留图块、已有面 UV、不透明度和原 FM 版本规则。

原生开发版的 `resize_reference_image` 沿用上述单步、版本、权限和图层要求。`material` 指定底图，`width` 按请求单位输入。原点和两条边的方向不变，按像素宽高比重算 `u`、`v`。两边长度须在 0.0001 到 100000 米之间，四角均须通过显示精度校验。尺寸在显示精度下未变时不建历史。贴图像素、材质的 `metres` 及旧面 UV 均不变，新的取样映射按实际边向量计算。底图尺寸与图块不匹配时，如保持原像素比例则使用 FM 34，重开需复核原像素比例。尺寸恢复后按当前内容选用较低版本。

`scale_reference_image` 沿用同一工作台授权与单步版本校验。`material` 指定图片，`anchor` 是两个 0 至 1 的局部分数，`[0.5,0.5]` 表示中心。`factors` 沿图片的两条边分别缩放，负数镜像，不能为零。原点随固定点调整。四角、边长和正交性均须通过校验。不会改变材质图块、已有 UV 或不透明度。刚完成的工作台手势可以在原锚点上替换倍率，要求历史顶端、版本和图片一致。宽高同时偏离材质图块尺寸和原像素比例的底图需要 FM 35。文件采用所有底图所需的最高版本，重开拒绝误标的版本号。

工作台的 `move_reference_images` 接受 `materials` 和 `delta`，`group_reference_images` 接受 `materials` 和可选的 `component`。按 1 至 256 个不重复的根底图材质名选取，同一次移动或建组只产生一笔历史。需要当前版本、资源写权限和单步事务。任一底图缺失、锁定、图层不可写或四角无法保持精度时整笔拒绝。图片按原叠放顺序进入定义，首图确定原点。图层不同时组放在默认层，各图保留原层。多图定义使用 **FM 38** 的 `pictures` 数组，与单图的 `picture` 互斥。解组一次还原该实例全部底图，按所有新增材质合计检查预算。

工作台的 `rotate_reference_images` 以 `materials` 指定一至 256 张散图，使用请求单位的共同世界坐标 `pivot`、`axis` 和有符号角度 `degrees`。`scale_reference_images` 要求两至 256 张，`anchor` 为选图所有角点的世界轴包围盒中的三维比例位置，`factors` 为三个非零有限倍率。单图局部缩放继续使用 `scale_reference_image`。权限、原图层、材质名唯一性、版本和事务约束与多图移动一致。某张图位于固定平面时可保持原位。若整体无可见变化、出现剪切或角点精度不足，则拒绝提交。改填缩放数值时复核原选区、修订和操作，按原包围盒重算。

工作台的 `group_reference_image` 按 `material` 选取一张未锁定的根底图，传入可选的 `component` 名称制作命名组件。新组的原点取图片原点。**FM 37** 在首个定义的 `picture` 中保留材质、图层、不透明度和局部平面，共享实例沿用同一原型。原型没有可编辑的点、边、面。图片四角参与范围和位置精度检查，不参与自动焊接。工作台的 `ungroup_reference_image` 按 `id` 把一个根层级实例还原为世界坐标下的底图，需要移除授权。如果已有底图使用同一材质，会为新底图分配独立材质名并核对贴图预算。两种操作均需当前版本、工作台资源写权限和单步事务。图层不可写、图片资源缺失或无法保持精度时拒绝提交。

`lock_reference_images` 按 `materials` 一次锁定 2 至 256 张当前可编辑的散图。名称不得重复，已锁定项不能加入。只改图片锁定状态。单张操作仍用 `set_reference_lock`。

工作台的 `remove_reference_images` 和 `explode_reference_images` 只处理确认清单 `materials` 中的 2 至 256 张未锁定根底图。名称不得重复。确认界面绑定原会话、修订、选区、图层和图片放置状态。要求单步、当前版本、资源写入及移除授权。批量操作不能解锁底图。任一图片缺失、被锁、图层不可写或转换不保真时整次拒绝。移除只改放置列表，返回保留的材质。炸开按原叠放顺序为每张图生成独立组，保留原图层、双面贴图和映射。调淡的像素按各自透明度复用或生成，累计核对贴图预算。提交只产生一次历史和事件，重做仍要求移除授权。

工作台的 `remove_reference_image` 按 `material` 标识一张底图，`unlock` 默认 false。普通确认只适用于未锁定图片。仅在明确确认“解锁并删除”后才传 true，且只接受仍处于单图锁定状态的原图片。图层必须可见、可写。提交要求原会话、当前版本、根范围、单步和资源写入及移除授权，重做检查移除授权。只从 `scene.reference_images` 移除一项。剩余图片保持顺序，面、贴图坐标、调淡材质、原像素和源文件保留。返回保留的材质，事件包含 `reference_images_changed`。撤销一次恢复原图片及单图锁。

工作台的 `explode_reference_image` 按 `material` 将一张未锁定底图替换为同名独立组。界面确认绑定会话、版本和图片。提交要求工作台根范围、当前版本、单独一步、资源写入与移除授权，重做也检查移除权限。组沿用图片图层，其网格成员位于默认层。正反面使用同一组内局部贴图坐标。若透明度低于 100%，复用取样路径按原有 Alpha 派生或复用调淡材质，不改源图块。保留其余底图顺序，`created` 与 `reference_images_changed` 在同一事件内。存储会损失位置或贴图精度时整步拒绝。

工作台的 `set_reference_lock` 以 `material` 指定单张底图，`locked` 为布尔值。要求当前版本、资源写权限、可见可写图层和单步事务。锁定时拒绝移动、旋转、缩放、改宽和调透明度。允许绘图推断和从露出的底图取样。重复设置同一状态不写历史。锁定、解锁各产生一次 `reference_images_changed`，可撤销重做。任一底图单独锁定时使用 FM 36，保存 `scene.reference_images[].locked`，未锁定时省略。全部解锁后按底图的尺寸与透明度重新选定版本。图层锁不改变图片本身的锁定状态。

原生开发版的 `set_reference_opacity` 要求当前工作台、当前版本、资源写权限和单一步骤。用 `material` 指定一张已放置的图片，`percent` 是 5 至 100 的整数。隐藏或锁定的图层拒绝修改。只有参考图的不透明度改变，原像素和既有涂装不变。底图尺寸仍匹配材质图块时，调淡使用 FM 33，`scene.reference_images[].opacity` 为整数百分比，默认 100 省略。重新取样时 `paint_sample` 可携带 `reference_opacity`，必须与原底图一致。涂刷和必要的独立贴图共同提交，仍受图片库容量限制。

原生开发版的 `Document::with_scale_figure` 以组的唯一标识记录新建时放置的比例人物。FM 40 顶层字段 `initial_figure` 必须指向文档中的朝向图片组。普通手动图片无此字段。缺失目标、指向普通网格或修改版本号均拒绝读取。`Document::prepare_model_insert` 绑定目标文档和源文档的修订。源可以是已打开项目或经校验的只读文件快照。`Document::from_insert_file` 只供插入使用，优先识别原生 FM。旧 Qt 0.x 纯几何和内嵌直立图片的受限分支从原始边恢复环，附件解码回调接收原始字节与米制尺寸，须返回相同尺寸的原像素。不能证明边界、精度、附件归属或引用完整时整次拒绝。普通打开和恢复仍用原入口。按源原点放置，仅有一个独立组时保留组本身的变换和层次。顶层初始人物不参与此次插入。普通选区复制不受影响。缺少的可用图层、材质与贴图跟随首次放置一起提交，编辑历史须具备资源权限。同名材质比较颜色、贴图像素、像素宽高和实际尺寸。冲突时在源文档材质顺序下分配带编号的名称，保留所有原始引用名，过长时按字符缩短前缀。仅改写导入副本上的对象、边、正反面与图片材质引用，同一族共用修订后的网格。普通剪贴板仍核对原材质。详见[插入模型](rust-standalone.md#插入模型)。

原生开发版的 `place_face_me_image` 在当前可写图层新建朝向相机的图片组。工作台单步请求须有当前修订和资源写权限。`origin` 按请求单位表示落脚点，`name` 是未使用的材质名，`image` 的米制宽高须符合像素比例。组和贴图同时提交，返回新对象。FM 39 的组定义使用 `picture.face_me`，组原点在底边中点，显示时以底部可见像素的横向中心对齐落脚点。镜头方向不写入组。拒绝倾倒、解组和替换已有组贴图。参见[放置始终朝向相机的图片](rust-standalone.md#放置始终朝向相机的图片)。

原生开发版的 `place_reference_image` 限当前工作台单步放置，需要当前版本和资源写权限。传入未用的 `name`、与 `set_material_texture` 一致的 `image` 以及按请求单位表示的 `origin`、`u` 和 `v`。两条边向量必须垂直，其长度与图片的米制宽高一致。当前图层必须可见且未锁定。返回材质结果，变更事件包含 `reference_images_changed`。材质和引用一起提交与撤销。像素只保存在图片库，FM 32 的 `scene.reference_images` 记录图层、材质和放置。先查[放置和限制](rust-standalone.md#放置参考图片和取样)。

`set_material_texture` 限原生工作台材质编辑器，需要资源写权限。传入 `name` 及 `image`，图片字段为宽高像素 `pixels`、以米计的铺贴宽高 `metres` 和从左上角开始逐行排列、未经预乘的 RGBA8 标准 Base64 字符串 `rgba`。铺贴尺寸每边 0.0001 至 100000 米。解码限制见[图片材质](rust-standalone.md#为面添加图片材质)。

一次编辑至多设置一张图片，允许同时定义或改色、涂装对象或写入选面属性。移除时传 `image: null`，需单独的删除授权和单一操作。颜色和面上材质引用保留。已有材质变更写入 `materials_updated`，新增材质只列入 `materials_added`。文档按名称在 `scene.material_images` 保存图像，不依赖外部路径。包含该表的非空数据时至少需要 FM 11，读取时检查重名、悬空引用、长度和尺寸。[测试](../rust/formo_core/tests/material_images.rs)覆盖撤销、重做、拒绝和重开。

### 测量文件、定位和纵断面

原生工作台以单步骤 `terrain` 事务提交，使用当前修订。下列 `edit.kind` 写入 FM 10 的 `site`，成功提交后 `changes.site_changed` 为真。空数据沿用原有格式选择。每笔操作均可预览、撤销和重做。插件不能通过普通请求提交这些工作台编辑。

- `import_survey` 接受文件名 `name`、UTF-8 文本 `csv` 及成对提供的 `zone`、`northern`。省略两者表示本地米制。表列为点号、北、东、高程和可选描述。只存文件名及测量记录，记录和地形组同笔创建。UTM 在双精度下先减原点，再按北向转入本地平面。
- `locate` 使用 `position` 和 `move_existing`，`survey_point` 使用 `position` 和 `name`。位置对象的 `mode` 可为 `local`（`values` 为请求单位 XYZ）、`wgs84`（纬度、经度，单位为度）或 `utm`（东、北，单位为米，另给分区及半球）。后两者可加米制 `altitude`，默认沿用原点高程。仅地理坐标可设原点。
- `trace` 接收位置对象数组 `points`、`closed` 和可选 `name`。返回路径 `id`。`move_node` 按路径 `id`、从零开始的 `node` 和请求单位 `xy` 修改平面位置。
- `add_profile` 以 `target` 关联独立地形根组，使用请求单位的三维 `points`，按 XY 里程采样。`Document::terrain_profile` 根据当前三角网计算端点与中间站点，间距取 1 米和总长的 1/256 中较大者。采样点不在可见三角面上时高程留空。剖面和地理路径分别用 `remove_profile` 和 `remove_path` 按 `id` 移除，两者均需删除授权，重做亦同。

详见[操作与限制](rust-standalone.md#导入测量点定位与绘制纵断面)和[回归样例](../rust/formo_core/tests/site_survey.rs)。

### 地形网格与高程

独立工作台步骤 `terrain` 的 `edit.kind` 选择下列操作。使用当前修订和请求单位。一次提交只有一条历史和一个事件。独立地形根组带有等高线显示设置，子项为常规网格。FM 9 保存等高线开关、米制间隔与分割历史。发生多重分割时，每条边或每个面最多映射到 32 项，保留原行后按追加顺序列出子项。旧版文件不能声明扩展分割历史。

|kind|输入与约束|
|---|---|
|grid|start、end、cell、relief 和 seed。以起点为高度基准，按世界 XY 的有向对角绘制。seed 决定起伏，格数取最接近的整数，半数取偶|
|deform|target、start、radius、height。世界 XY 距离按余弦权重衰减，height 为高差。原生预览通过 PickSource::terrain_brush 读取同一放置下受影响的原边，输入为米，裁剪使用工作台绘图快照的 cuts，最终提交重新校验|
|stamp、drape|target 和独立的 footprint 或 sources。平台使用绝对 height 和坡宽 slope。投影仅硬化实际切线。保留原始来源，裂分时保留双面涂装并迁移顶点尺寸|
|points、contours|sources 为外层网格选择列表，elements 为空表示整件。前者另传 guides 辅助点序号，后者传格距 cell|
|points_with_rim|同 points，另传非负的 max_side，按请求单位限制外缘的 XY 长度。0 表示不限。只从外缘逐层移去有超长外边的三角面，内部对角线不单独触发移除。剩余地形须连续且无孔，按存储精度复核。旧读端拒绝新命令，原 points 的含义不变|
|guide_height、edge_height|index 或 target 与 edge，加绝对 height。只修改指定辅助点或无面线网中相连且水平的线链|
|display|target 和 show_contours 或 spacing。间距为 0.001 至 1000000 米，显示线不改变原始边编号|

### 立体文字

原生工作台以独立步骤 `solid_text` 提交。输入 `settings` 包含单行 `text`、字体 `font`、布尔值 `bold` 和 `italic`、实际轮廓字高 `height` 与厚度 `thickness`。工作台负责字形排版。`glyphs` 按阅读顺序提供字符序号 `character` 和共用基线的 em 单位轮廓 `contours`。内核按非零填充规则生成带洞面，正厚度挤出沿本地负 Y 方向。放置点 `origin` 对应背面底边中心，可传贴附面法线 `normal`。字高、厚度和放置点遵从请求单位。

编辑时 `replace` 指定外层组 ID，保留原处姿态，不传新法线或位移。原字组须保持生成时的身份、原始拓扑、属性和位置。替换及重做替换要求删除权限。一次事件报告更新的外层组和 `members` 中移除与新建的字组 ID。原字上的尺寸和受保护引用会阻止整笔替换。不会把引用转接到同名新字。

原生 FM 格式号 8 保存外层组 `text3d` 设置、子组 ID、名称和拓扑校验值以及普通子组网格。保存坐标单位为米。单行最多 120 字符，字高 1 mm 至 1000 m，厚度 0 至 1000 m。每行最多 8192 个输入轮廓点和 8192 条成形边，每个面含洞最多 512 个角点。预览使用同一内核，无模型事件。

### 引线文字

原生工作台在文档外层使用 `edit_leader`。单独编辑时只提交这一步。混选移动或确认删除时，工作台将 `move_many` 或 `remove_many` 放在同一批几何、辅助对象操作的末尾。移动按同一世界位移换算到所选几何，保留相接合并和重叠检查。删除校验整批数量和权限。任何一步失败都不提交。放置使用 `edit.kind = "place"`、世界锚点 `anchor`、文字位置 `at` 和 `text`，使用当前可写图层。改字、移动、删除分别用 `text`、`move`、`remove` 及当前修订内的 `index`。批量移动和删除用 `move_many` 或 `remove_many` 和同一修订的 `indices`，结果 `index` 返回首个请求行。行号为空、重复、失效或任一行受保护时整批拒绝。移动量 `delta` 只作用于文字端。位置和位移遵从请求单位。删除及重做删除要求删除权限。每次提交、撤销或重做产生一个含 `labels_changed` 的事件。下次操作须在新修订重新取行号。

FM 的 `text_labels` 保留米制 `anchor`、相对位移 `offset`、多行 `text` 和可选的 `layer`。上限为 8192 条、每条 2048 个字符、合计 2 MiB UTF-8 正文。空白、失效图层、超界或精度不足时拒绝。文字与坐标固定，不创建尺寸绑定。

### 原生命名场景

原生宿主通过 [Document::with_scene_drawing](../rust/formo_core/src/model/document/display.rs) 只读访问已保存场景的绘图。先用 `bind_drawing` 绑定显示限制，再传入当前文档的场景 ID 和读取回调。回调临时借用绘图、剖切行和场景记录。几何和共享定义来自当前文档，场景的对象与图层显隐按层级应用，保留精度检查和展开后的显示上限。显示结果不能授权编辑。读取不执行 `scene_show`，不消费事件、不进历史，缩略图不写入 FM。

[edit_scene](../rust/formo_api/src/scenes.rs) 是原生工作台单步事务。新建和更新从当前文档读取显式隐藏对象、隐藏图层、截面与剖切盒的激活和框线状态。镜头使用视口原生的米、弧度、度数视角和镜头偏移，独立于建模输入单位。场景用稳定 ID，文件夹用唯一名称。删除及重做删除需要独立的 remove 授权。禁止插件从此入口改写场景。

场景表变化发送 `scenes_changed`。切换时报告受影响的顶层对象、实例定义的摆放、图层和剖切。只切镜头不产生修订，也不清空重做。移除截面或对象会在同一事务清理引用。封组或解组时保留原有成员 ID。场景表使用 `scene.named_scenes`，不占用分屏布局 `scene.views`。FM 14 的 `hidden_objects` 是按 ID 排序的唯一列表，空表清除所有显式对象隐藏标记。FM 13 场景缺少此字段时跳过对象显隐。拒绝重复、悬空和版本不符的记录。

FM 15 用 `scene.named_scenes.views[].style` 和 `scene.views.panes[].style` 分别记录场景与窗格的 [SceneStyle](../rust/formo_api/src/scenes.rs)。颜色使用 0 至 1 的 RGB 三元组，线宽 1 至 20，端点大小和长度 1 至 50，延长量 −50 至 50，X 光不透明度 20 至 80。拒绝未知字段和资源引用。工作台新建和更新场景时传入完整样式。已有场景在仅更新相机等状态且省略样式时保留原样式。仅切换视口样式不写建模事务。旧格式不接受新样式字段。

样式库应用与混合使用工作台专用的单步 `edit_scene`，类型为 `apply_style`。输入 `change` 含 0 至 3 的窗格号 `pane`、`before` 和 `after`，另传 `aids` 和可选的 `watermarks`（完整图层栈及图片，省略时保留）。内核验证两份 SceneStyle 和建模设置，同一历史项保留窗格变更和共用设置。若上述设置均未变，不记历史或事件。应用、撤销、重做成功后，工作台从该修订事件取回原窗格号和对应样式。窗格实际参数仍由工作台随保存视图交给内核，文件不依赖样式库路径或预设名称。直接调整显示面板参数沿用原有窗格行为。

开发版的尺寸样式使用工作台单步 `{"op":"edit_scene","edit":{"kind":"dimension_style","changes":{"length":"mm","precision":1,"ends":"tick","font_size":12,"color":[45,55,75],"show_unit":true,"base_step_mm":8}}}`。只传变化的字段，至少一项。精度为 0 到 6，分数显示按英寸的分母 1、4、16、32、64 取值，超过 4 时仍用 64。端点为 `arrow`、`tick` 或 `none`，字号 6 到 28 pt，颜色为三个 0 到 255 的分量。纸面基线间隔为 1 到 60 毫米，保留原始精度。每次修改保留制图标准、尺寸锚点、自定义文字和图层。标注长度单位与建模输入独立，命名场景不覆盖标注样式。文档单位命令仍可同步标注单位和精度。

编辑尺寸样式后保存 FM 22。旧 Qt 工程沿用 `scene.dimension_style`，原生工程写入 `scene.native_dimension_style`，二者互斥。原生样式不启用旧 Qt 文件兼容读取。FM 22 如果有 `scene.units`，必须通过文档单位检查。旧工程保留的单位若无法通过检查，预览和提交会拒绝样式编辑，用户可以按 Ctrl+U 明确选择支持的文档单位后重试。未编辑样式的文件沿用原版本选择规则。

开发版的文档单位使用工作台单步 `{"op":"edit_scene","edit":{"kind":"document_units","settings":{"length":"cm","precision":2,"angle":"grad","decimal":","}}}`。设置见 [DocumentUnits](../rust/formo_api/src/scenes.rs)。`length` 与 `precision` 必填。可选 `area`、`volume`、`angle` 和对应的 `_precision`，精度为 0 到 6，小数点 `decimal` 允许句点或逗号。未指定时面积和体积跟随长度，面积精度跟随长度，体积保留三位，角度用度并保留一位。毫米对应的自动体积单位是立方厘米。

更改单位或用自定义默认值初始化的文档采用 FM 21，在 `scene.units` 写一次。切换命名场景保留工程单位。导入的尺寸样式随文档单位命令更新单位和精度，撤销可恢复原来的独立设置。模型坐标、尺寸绑定和请求的 `unit` 保持原义。本机默认值只影响新建工程，不写入其他文件。工作台走一次修订和事件，未向插件或外部请求开放修改权限。

M361 在 `Layer` 中加入 `lineweight` 与 `cut_weight`，单位为纸面毫米。`Step::SetLayerPen { name, pen, mm }` 每步只改其中一项。`LayerPen::Normal` 对应 `normal`，`LayerPen::Cut` 对应 `cut`。`mm` 必填，数值范围 0.05–5，最多三位小数。显式 `null` 恢复随图纸。纯笔宽批次有效变更标记 `layer_pen_changed`，撤销重做保留标志。纯笔宽批次无净变化时不增加历史。模板覆盖同名图层时缺省字段恢复继承。

任一图层自定义线宽时保存为 FM47，`pen_content_format` 指向 1 至 46 的内部版本。清空全部笔宽后使用其他内容所需的版本。`SectionMesh::weighted_ink()` 返回可见剖切线与相对显示倍率。按图层填充时按 `clamp(cut_weight / 0.50, 0.4, 2.4)` 计算，未设置时为 1。先解析原面标签，无标签才取最近容器层或默认层。纸面线宽不改变建模视口的普通边。

M360 新增 `Layer.opacity` 和 `Step::SetLayerFaceOpacity { name, opacity }`。`opacity` 是不透明度，范围 0.1 到 1。面板输入的是透明百分比，80% 透明对应 `opacity` 为 0.2。只含这类步骤的批次在有效变化时标记 `layer_face_opacity_changed`，无净变化不新增历史或清空重做。图层颜色、打印标记、图层成员和材质保持独立。模板不提供此字段时按默认值 1 处理。

FM46 仅用于保存非默认面不透明度，`opacity_content_format` 记录内部版本 1 到 45。旧版 Qt v1 文件和模板可显式写 1.0，校验后原生重存时省略。模型插入对命名图层的已有设置逐次复核。普通跨项目粘贴与未指定图层的几何沿用接收方样式。图层不透明度不会改变图元的编辑权限。

M359 提供 `formo_api::BrickLibrary` 和 `Document::brick_library()`。项目 `bricks` 表在 FM 的 `scene` 或模板顶层保存，键为 `brick`、`hollow`、`perforated`、`cored`、`block`、`aac`。数组依次是长、宽、高和灰缝厚度，单位为毫米。横缝和竖缝分开时写五个数，先横后竖。按 `BrickSize::checked` 验证。五项中两缝恰好相等时保留原数组，按等厚绘制。非零差距小于 1e-9 的规格、未知类别、重复键和无效值会拒绝。原始图层继续保存可选覆盖。用 `resolve` 生成临时显示值。表非空才启用 FM45，`brick_content_format` 保留内部版本。空表不抬升格式门。

`ImportLayerTemplate` 仅合入表中列出的种类。如果会改变未列明图层继承的尺寸或锁定层样式，整笔拒绝。新工作台单步 `SetProjectBrick { layer, size }` 从当前修订中的图层图案确定类别，更新该类并清除同类单层尺寸覆盖。内置尺寸恢复该类默认。源图层及受影响的层须可写。预览、失败、取消及完全无变化均不写历史。提交事件用 `project_brick_changed` 标识，表变更触发 `patterns_changed`，按实际变化记录图层。跨文档复制和模型插入在同名同类且任一侧使用项目尺寸时核对生效尺寸，不符返回 `layer_bricks`。重复放置同时检查外组和源几何实际引用的图层。

M358 新增 `Step::RemoveLayer { name, into }`，仅供原生工作台在根上下文单步使用。`into` 必须是另一个可写的已有层。删除转默认层时明确传入 `DEFAULT_LAYER`。工作台确认绑定当前会话、文档、修订和这对名称。`Document::pending_layer_removal()` 暴露下一条待重做的源层和目标层，供用户重新核对。普通命令、配方、插件和缺少删除授权的请求无法借道执行。只读查询不授予编辑权限。

转移保留目标层已有成员与原场景显隐，按源层原位置、对象标识、成员槽位和网格快照生成可逆变更。辅助线、尺寸、文字、剖切和局部边面使用可选图层，默认时省略。参考图始终保留明确层名。活动层随源层转移，图层目录本身不删除。涉及受保护的成员或共享定义实例时整笔拒绝。一次确认只写一笔历史并产生一个模型事件，撤销和再次确认的重做各自产生一个事件。

M357 的原生工作台在手动新建图层且启用“在已有场景中隐藏新建图层”时，将 `{"op":"layer_add","name":"Notes","folder":"Detail","hide_in_existing_scenes":true}` 转换为 `{"op":"edit_layer_folder","edit":{"kind":"create_layer_hidden_in_scenes","name":"Notes","parent":"Detail"}}`。新层在根目录时省略目录字段。仅允许有资源写权限的原生工作台按当前 `base` 单步执行。未指定开关或值为 false 时仍走普通建层命令。偏好保存在独立的 `standalone-layer-defaults-v1.json`，不随 FM 分发。

新层在当前模型可见，不切换绘制层。已有场景的 `hidden_layers` 各增加一次新名称，保持有序。无场景时不创建场景记录。层及场景变动合为一次提交、一次事件和一次撤销。事件的 `scenes_changed` 只在确实更新场景时为真。场景回放仍使用原有图层可见性规则。模板、批处理和将选区移到新图层不读取本机偏好。

M356 提供原生 `Document::export_layer_template()` 和工作台独立步骤 `{"op":"import_layer_template","text":"…"}`。`text` 是旧 Qt 的 `ingetrazo_layers: 1` JSON 对象编码成的 UTF-8 字符串，最多 4 MiB、8192 层，目录合并后仍限制 128 个目录和 32 级祖先。`layers` 取稀疏图层字段，`folders`、`folder_parents` 保存空目录与父链，`line_types` 只带使用的自定义线型，`linetype_colors` 保存线型颜色。解析采用与 FM 共用的图层编解码及回写比对，拒绝重复、非规范字段和无法无损表达的选项。导出仅返回文本，写入新文件前要复核会话、修订、编辑范围及受保护路径。

导入要求工作台根层级、资源写权限和当前 `base`。同名层只更新外观与目录。锁定层的样式或目录不能改变。默认层仍在根。新层继承全部受支持属性。`LayerTemplateImported` 的 `added` 和 `updated` 分别统计新增和实际变化的图层，包括继承尺寸发生变化的已有图层。只新增空目录、线型颜色或未使用的项目砖尺寸时，两个数字可以都是零。成功修改只记一次历史，事件及其逆向均设置 `layer_template_changed`。同一模板再次导入且无差异时不记事件，不丢失重做。模板不能替换冲突资源或改动无关层的线色。外部 PAT 和不能按旧格式复原的线型文字均拒绝。

M355 的原生工作台在文档根层级发送单步 `{"op":"set_layer_print","layers":["Layer 0","Roof"],"printable":false}`。要求当前 `base` 和资源写权限。层名必须已存在且互异，数量为 1 至 8192。`LayerPrint.changed` 仅计实际变动的行。一次变更产生一次历史和事件，`layers_updated` 与 `layer_print_changed` 在撤销和重做时同样可用。同值操作不产生修订或事件。可见、锁定、当前层和几何写权限独立。缺省 `printable` 为真，FM 仅对假值写字段。只要有一个假值，文件采用 `igz_format=44`，`print_content_format` 指向原内容版本（1 至 43），可能继续包裹目录和剖切版本。旧 Qt 1 需先通过完整内容回写比对。无有效外层声明的原生旧版、显式真、空值、重复键及未知字段均拒绝。此命令仅供工作台使用，未开放插件、CLI 写入或图纸打印。

M354 的 Rust 只读查询 `Document::layer_usage()` 返回 `LayerUsage`。集合 `used` 含默认层和实体实际引用的层，包括隐藏、锁定、组内与保留定义。集合 `held` 是保存场景中明确隐藏的层，可与 `used` 重叠。仅当名称不在这两个集合内时，面板才将该层列为未使用。活动绘制层不自动计入使用。此查询不产生模型事件。

M353 的 `layer_folders` 查询按文档顺序返回 `items`。目录有 `name` 和可选的 `parent`，图层通过 `folder` 引用目录。名称与图层名分开管理。工作台以单独的 `edit_layer_folder` 提交 `edit.kind`，支持 `create`、`create_layer`、`rename`、`move`、`state` 和 `remove`。例如 `{"op":"edit_layer_folder","edit":{"kind":"move","layers":["Glass"],"parent":"Facade"}}` 将 Glass 移入已有的 Facade。省略父目录表示根部。移除需另有移除权限和当前确认。结构或归属变化会置 `layer_folders_changed`，仅显隐或锁定沿用图层事件。

旧 Qt 格式 1 纯 JSON 的 `layer_folders` 和 `layer_folder_parents` 与图层归属一起核验，缺省的成员目录按图层次序补入。最多 128 个目录、32 个祖先。拒绝重复、孤立、循环和默认层归档。非空目录表以 FM 43 保存（存在不打印层时作为 FM 44 的内层），`scene.native_layer_folders` 保留原序，`layer_content_format` 保留内层版本。无目录时沿用原版本规则。

M352 读取旧 Qt 格式 1 纯 JSON 的 `section_planes`、`section_boxes` 和 `section_view`。先证明原始字段可等价回写，再按原 UID 合并为按编号排列的 `scene.sections`。平面和盒共用一套正整数编号，各最多激活一项，共计最多 128 项。坐标与填充间距使用米。未写活动开关时平面关闭、盒开启。框线隐藏独立于切割。旧 Qt 默认剖面色为 `[0.35,0.37,0.41]`，先裁平面再裁盒。若盒编号排在平面之前，用盒的 `after_plane` 保存顺序。原生项目保留原顺序，避免重合切片的颜色发生改变。

当 `qt_display.section.active` 或 `qt_display.section.box` 引用具体编号，或需记录 `after_plane` 时，写入外层 **FM 42**，`content_format` 记录原生内部版本，包含非默认平面层时仍用同一外层。缺少整个 `section` 时保留当前状态，显式 `active: null` 关闭平面，缺少 `box` 关闭盒。调用时只匹配对应类型和编号，保留单项当前框线。移除剖切项时在同一事务内清理引用。保留的 Qt 场景不允许另有原生 `cuts` 记录。两种条件均不满足时按原生内容决定格式。

FM 20 保留旧 Qt 场景中的原始镜头和显示值。格式 1 工作台 JSON 必须先通过完整的再编码核对。转换把 `saved_views`、`scene_folders`、`scene_folder_parents` 和 `scene_animation` 映射到 `scene.named_scenes`。由文档命名空间与原场景名一次性派生场景 ID，重命名不重算。文件夹、图层及对象引用仅由原生表管理。`views[].qt_display` 保留原有浮点精度，与视口相机、样式和显示辅助的投影必须一致。`qt_base` 是原工程在无主窗格记录时使用的初始样式。显式更新场景替换该项快照，可撤销。转换后再次检查 64 MiB 的写入上限。仅有非默认播放设置时仍用 FM 19。支持范围见[独立版指南](rust-standalone.md)。

FM 19 在 `scene.named_scenes.animation` 保存非默认的工程播放设置。使用 `{"op":"edit_scene","edit":{"kind":"animation","settings":{"enabled":true,"transition":0.4,"pause":0.3}}}`。两个时长以秒计，均须在 0 到 60 之间。默认值为启用、2 秒转场、1 秒停留。恢复默认值后省略该字段，最低文件版本由其余内容决定。设置变更可撤销。预览与演示只读，点标签在镜头抵达后才请求调用场景。

FM 18 在 `scene.named_scenes.watermarks` 保存四个窗格的 `panes` 和按内容去重的 `images`，`views[].watermarks` 保留各自的显示开关、图层及图片引用。场景新增、更新和显示可传 `pane`（0 到 3，省略取 1）。单步 `edit_scene` 的 `kind` 为 `watermarks` 时指定 `pane` 和 [edit](../rust/formo_api/src/watermarks.rs)。`import` 接收名称和 Base64 RGBA8 PNG，`update` 传完整图层并保留原 ID 和图片键，`move` 用 ±1 调序，ID 为空表示模型行。`display` 控制整体显示，`remove` 需要删除权限。工作台原生文件选择器负责转码，消息大小限制保持不变。图片预算见[独立版指南](rust-standalone.md)。引用失效、损坏图片、超预算和降版携带新字段的文件会被拒绝。

FM 17 在 `scene.named_scenes.aids` 和 `scene.named_scenes.views[].aids` 记录当前工程及命名场景的非默认 [ModelingAids](../rust/formo_api/src/scenes.rs)，缺省值见 Default。原生工作台将面板的增量字段合并成完整设置，通过单步 `edit_scene` 的 `modeling_aids` 提交。RGB 各通道 0 至 1，剖切线宽 1 至 20。模型轴线用窗格样式 `axes`，此处不接受开启 `show_axes`。调整显示不重写图层、标记、材质、几何或辅助线。设置与场景切换、重新开启剖面或剖切盒相关的可见性变更进入对应的同一事务。旧格式拒绝携带非默认设置。

FM 16 为非默认的 `style.fog` 和 `style.shadow` 保留原始设置，包括暂时禁用时的数值。距离允许 0 至 40000 米，厚度 0.01 至 40000 米。日期按月日记录，时间为本地 24 小时制，UTC 偏移为 −12 到 +14 的整数小时或自动。阴影区亮度系数 `darkness` 为 0 至 1。保存文件不写入推导的太阳方向。共享的 [FogDisplay 和 shadow_direction](../rust/formo_core/src/model/document/environment.rs) 从显示样式、当前年份、场地经纬度及模型北向求出视口参数。闰日记录在非闰年仍可打开，该日期不投影。样式和相机记录分离，切换场景不重设场地坐标或北向。

工作台对象步骤 `unhide_objects` 的 `last` 为 true 时只清除最近一批仍隐藏的对象，为 false 时包含所有层级。命令保留图层、对象锁和单独隐藏的边面，不修改场景表。返回 `ObjectsUnhidden` 和实际恢复数量。无变化时不写历史。工作台上限和限制见[操作指南](rust-standalone.md)。测试见 [named_scenes](../rust/formo_core/tests/named_scenes.rs)。

局部边面由 `edit_topology` 的 `set_hidden` 更新。提交观察到的 `expected` 网格句柄、无重复的原始边面 `elements` 与目标 `hidden`。顶点、过期引用、状态未改变的元素和不可写目标会使整批失败。此操作保留柔化与正反面属性。见 [element_visibility](../rust/formo_core/tests/element_visibility.rs)。工作台按当前编辑路径查询仍隐藏的内容，在同一事务中组合局部编辑与对象步骤。组内使用 `set_member_visibility` 的 `path`、直接成员 `ids` 和 `hidden`，返回 `MembersVisibilityChanged`。上次隐藏依赖当前撤销历史及唯一解析，文件重开后用全部取消隐藏。

### 视口剖切状态

`edit_section` 是工作台专用的单步事务，与只读截面查询 `section` 分开。需要当前版本和原生文档。参数 `edit.kind` 可用 `place`、`box`、`face`、`reverse`、`offset`、`translate`、`rotate`、`activate`、`frame`、`rename`、`rename_box`、`fill`、`appearance`、`assign_layer`、`remove`。详见 [SectionEdit](../rust/formo_api/src/sections.rs)。距离和点按请求单位转换，盒面 0 至 5 顺序为 X−、X+、Y−、Y+、Z−、Z+。`face.value` 是对应轴的绝对坐标。每轴至少保留 10 mm，最多保存 128 个截面和盒子。删除与重做删除需要宿主的 remove 授权，插件不得调用此入口。

M349 中，原生工作台可提交 `{"op":"edit_section","edit":{"kind":"assign_layer","id":1,"layer":"Cuts","create":true}}`。只接受单个现有平面的稳定 ID，要求资源写权限和当前修订。将 `create` 改为 `false` 可移入已有图层。新建层和改层只记一次历史，已在目标层时不发事件。锁定或隐藏的源和目标均拒绝，间接停用其他受保护平面的操作也会拒绝。新放置的平面随当前绘制层，盒始终独立。

原生平面的非默认图层写入 `scene.sections[].layer`。仅含该字段的文件使用 `igz_format: 41`，`content_format` 保存原格式编号（包括人物图像的 39 或 40），原有 `scene_format` 和 `base_format` 校验继续生效。回到默认层时省略平面图层字段。缺失图层、盒上附带图层、旧版数值场景引用及未转换的 Qt 剖面表会被拒绝。

开发版 M141 在建模辅助显示 `ModelingAids` 保存 `show_section_fill` 和 `section_fill_color`。前者默认开启，后者是三个 0 至 1 的颜色分量。两个字段取原生默认值时省略。通过 `edit_scene` 的 `modeling_aids` 提交完整设置，局部填充色优先。填充开关不改变裁剪体、框线或剖切线。

开发版 M140 可用 `{"op":"edit_section","edit":{"kind":"appearance","id":1,"color":[19,88,203],"spacing":80}}`。请求单位为毫米时，线距为 80 毫米。颜色为三个 0 至 255 的整数。该操作一起替换本剖面或剖切盒的两个覆盖值，省略或置空的项恢复默认。图案由 `fill` 单独设置。FM 可选字段 `color`、`spacing` 跟随各自的 `scene.sections` 行，长度存为米，范围 0.0001 至 100000000。无覆盖时不写这两个字段。较早的原生读取器拒绝未知剖切字段。仅影响视口填充，不改变模型材质、面或拾取。

原生开发版中的 `translate` 接收剖面 `id` 和世界位移 `delta`，允许框线在面内移动。`rotate` 接收 `id`、世界轴心 `pivot`、旋转轴 `axis` 和有符号角度 `degrees`。轴可用 `"x"`、`"y"`、`"z"` 或非零方向向量。两者均只操作平面，保留激活、符号、填充及场景关联。临时绘制使用米，按当前版本预览，原始拾取和历史不变。提交使用同一内核操作。见[剖切测试](../rust/formo_core/tests/section_cuts.rs)和[场景绑定测试](../rust/formo_core/tests/named_scenes.rs)。

操作返回 `section_edited` 与当前记录的 ID，事件以 `changes.sections_changed` 提示刷新。单一历史中保存有序剖切状态，FM 含剖切记录时使用格式 7。只裁剪工作台显示数据，不改原网格、材质、标注和拓扑引用。内核在发布事务前检查裁剪后显示容量，失败时保留原状态。见[剖切回归](../rust/formo_core/tests/section_cuts.rs)。

### 替换封闭实体

原生文档的 `solid_tools` 是单步事务。传入 `operation` 和按拾取顺序排列的 `ids`。应用需要当前 `base`、写入权限及宿主针对本次替换授予的 `remove`。工作台列出将被替换的原件，只有明确确认后才提交。普通配方和插件不能自行获得此授权。成功返回 `solids` 中的 `removed` 和 `created`，只产生一条事件和一笔历史。结果均为新组，原引用不会重定向至新面。

`union`、`outer_shell` 和 `intersect` 使用 2 到 255 个不同的外层 ID。外壳填充内部空腔。其余操作需要两个实体 A、B。`subtract` 和 `trim` 得到 B 减 A，只有修剪保留 A。`split` 依次返回 B 减 A、A 减 B、交集，略去空集。差集继承被切一方的组图层。切面翻转时交换独立正反面材质。

[内核](../rust/formo_core/src/model/topology/solids.rs)使用原始面环和有向邻接裁剪。输入为封闭平面网格或叶组件。独立组内可有多个分离的封闭网格。嵌套、曲线、受保护属性、丢失标注、仍有引用的定义所有者、无法保存的交界或运算超限均原子拒绝。见[事务回归](../rust/formo_core/tests/solid_tools.rs)。

### 棱边与顶点倒角

开发版在 `edit_topology` 传入当前网格句柄和 `{"kind":"bevel","elements":[{"kind":"edge","index":0}],"options":{"size":100,"segments":4,"measure":"radius","profile":0.5}}`。单步使用一种元素类型，边或顶点。尺寸按请求单位，分段为 1 到 64。边可选 `radius`、`offset`、`width` 或 `depth`。顶点沿相邻边量距。数值轮廓介于 0 和 1 之间，0.25 是平面，0.5 是圆弧。边的 `shape` 可为 `steps`、`supports`、`cornice`、`crown` 或最多 64 项的 `[x,y,smooth]` 控制点列，从单位方框的 (1,0) 到 (0,1)。`cut` 选择切平三棱交角。

被切去的原顶点与目标棱边不再有唯一对应项。其余原边沿原方向缩短，原面保持顺序。两侧属性一致时新面继承图层和双面材质。受保护的数据、失去锚点和无法验证的接触会导致整批拒绝。见[内核测试](../rust/formo_core/tests/bevel.rs)。

### 沿路径扫掠截面

开发版 M135 允许同一 `follow_path` 的路径含多段。共面分区仍须从原平面垂直起步，保持 `closed` 为 false，后续折线按相邻两段的角平分面斜接。操作后原面引用对应底面与新端面，原边引用保持。若折回穿过邻面、原底圈在存储精度下发生移动或无法保留原控制点，整批拒绝。
开发版 M134 的 `edit_topology` 操作 `follow_path` 支持共享直边的共面分区。使用当前网格的局部坐标，`closed` 设为 false，路径只给两个点，第一点在分区平面内，第二点沿法向正向或负向。保留原底面，原面引用可解析到原面与新盖面，读新修订再对新盖面使用 `pull_face`。走斜线、从其他平面起步、邻面折起或属性受保护时拒绝写入。
开发版 M133 用 `formo.mesh.v1` 版本 10 记录斜向的垂直圆截面和先画的同心等半径路径圆线。`formo.crossing.v1` 的 wire 为 0。按当前修订读出完整路径，若圆线穿过截面内部，须包括被拆开的两条弦的尾边。用 `edit_topology` 的 `revolve` 拾取任一截面半面。预览和提交都将截面旋到最近的原路径顶点。两半面的属性必须相同。端点或交点被注销前检查绑定尺寸。原路径边保留，拆分的尾边合回原边。原曲线编号不变，重新读取已旋转的截面控制点。旧版需拒绝版本 10。
开发版 M132 对带历史的独立圆面或普通组成员使用 `edit_topology` 的 `pull_face`。沿拾取面的法向输入有符号距离，首次保留原圆周，续拉选择新面。先读当前句柄，变更后重新读取。版本 9 的 `formo.section.v1` 以带符号 height 记录新面在局部坐标系的高度，边序为底圈、新圈、柔化侧边。旧版无法读取。原始平面仍为版本 8，紧凑轮廓的 `extrude` 不适用于带历史的圆面。
开发版 M131 允许 group_elements 与同一整圈选区的保留共享边操作配对。圆面保留独立的原始边界。工作台在原处解组时只合并经过验证的圆线与圆面，保留静止对象、曲线和原顶点，不将已移走的面引用关联到新面。FM 网格版本 8 的 `formo.section.v1` 记录具备显式编辑历史的圆面，读回核对原始轮廓、面环方向和曲线角色。与版本 6 的零面圆线不可互换。
开发版 M130 对零高度光滑圆面支持单选面并确认移除，原圆线保留。选全圆周执行 copy_elements 只复制圆线。独立圆线的 `formo.section.v1` 使用网格版本 6，读回核对所有原始弦和零面。沿用 M129 的垂直同心等半径与直径端点限制，圆线与圆面相交的 `formo.crossing.v1` 以 wire 标明无圆面的路径索引，使用网格版本 7。沿原路径旋转保留两个圆的编号，全部接缝柔化。旧版无法读回这两种扩展。
开发版 M129 的交互绘制在两个轴向垂直、同心、等半径的光滑圆面具有相同直径端点时复用原物体并形成四个分区。两条圆周按创建顺序保存，直径在后。FM 网格版本 5 的 `formo.crossing.v1` 记录两个径向定义、第二个局部坐标系和旋转后保留的路径序号。工作台对其中任一截面半圆发出 `revolve`，内核要求路径覆盖另一整圈，方向可逆。两个截面分区需属性一致，成功后同时退役。静止分区、分割边、圆周及尺寸绑定保留。请按变化记录解析原始面引用。显式批处理创建两个圆面仍保持独立。旧读取器拒绝版本 5。

开发版 M128 的工作台交互合并可将已存在的完整路径圆面接入旋转球壳。要求同一编辑范围和图层，圆心和半径一致，全部顶点与边吻合，赤道外每边有两个方向相反的使用。保留路径圆面、原截面及路径的曲线编号。被吸收的物体不再可寻址，请重新读取剩余物体的句柄。尺寸只按已核对的原顶点映射转移。FM 的 `formo.mesh.v1` 取值 4，同时保存 `formo.equator.v1` 和 `formo.section.v1`。旧版拒读。显式批处理仍不自动合并。

开发版 M127 的 `revolve` 也接受独立光滑圆面。轴线在截面平面内。球体绕过圆心的轴线旋转，路径须有偶数段，截面须有两个相对顶点落在轴上，其余点关于轴线成对。圆环的圆心至轴线距离必须比截面半径大 0.1 毫米以上。相切、偏心跨轴及不能保留原圆顶点的情形整体拒绝。界面中应使用与结果分离的路径圆。与赤道重合的路径会在提交时产生合并冲突。

结果使用显式网格扩展 `formo.mesh.v1 = 3`，保留 `formo.section.v1` 的精确原圆参数和 `formo.topology.v1` 的历史。共享定义仍可使用 `formo.topology.ref.v1`。只有原圆环标记为完整径向来源，其他边按表面邻接保存。整件复制会分配独立编号，旧版读者拒绝此扩展。为保留解析圆，仍限制局部变形、缩放及涉及该来源的自动合并。

开发版 M126 增加 `edit_topology` 的 `{"kind":"revolve","face":0,"path":[[1000,0,0],[0,1000,0],[-1000,0,0],[0,-1000,0]]}`。示例为毫米，按顺序给出一整圈等角点，不重复首点。路径确定旋转轴、方向和分段数。原截面确定起始角度及实际半径。须传入当前独立网格的句柄。原生 W 只从完整圆或圆柱端圈推断旋转，普通闭合折线仍为 `follow_path`。两者沿用相同的顶点、曲线与拓扑预算。

截面须在通过轴线的平面内。允许独立单面及避开轴线的孔洞。沿轴的一整条边被消耗，两端成为每个角度共用的顶点。仅在无洞、无曲线标记且两侧边界逐段镜像时允许跨轴。原面、消耗的边和裁去的顶点没有后继。拒绝单点触轴、不对称跨轴、受保护数据和会丢失尺寸的操作。独立整圆见 M127。沿用 FM 显式拓扑和历史，调用端穷举匹配 `TopologyEdit` 时需增加 `Revolve` 分支。

开发版支持 `edit_topology` 的 `{"kind":"follow_path","face":0,"path":[[0,0,0],[0,0,1000],[2000,0,1000]],"closed":false}`。示例以毫米为单位，从 200 × 100 毫米的 XY 独立截面沿 Z 再沿 X 扫掠。使用当前网格句柄，路径为定义局部坐标，闭环不重复首点。最多 1025 个站点，站点数乘截面角点数不超过 4096，仍须满足显式网格及接触校验预算。开路径保留起始面引用，闭路径将原面记为移除，不能把它的引用转给侧壁。截面可带洞。M124 至 M125 允许当前句柄指向带显式有序弧边的独立单面，限单个未共享的编辑对象。沿每站按原方向保留弦段，起始截面保留弧编号，新增截面各有独立编号。站点数乘截面弧数最多 255。标记弧边保持硬边。普通 follow_path 拒绝紧凑整圆、纹理映射、隐藏或柔化边的截面，以及无法完整复用的原有附加边。较早版本可能拒绝读取带转角弧线和柔化边的结果。工作台根据原始路径边或面外圈解析站点，提交时沿用相同的原始修订和编辑范围。扫掠后逐边核对两侧法向，原始与存储法向点积均严格介于 0.85 和 0.99995 之间时自动柔化。开路径起始底边保持原状。

### 绕任意方向旋转

[带窗墙板与水平扶手](../examples/model/turn-axes.json)从带孔的水平轮廓开始，拉伸 250 mm 后绕 X 轴转 90°，将第二件沿 Z 镜像，再把扶手的轴线从 +Z 转向 +X。运行 `formo run examples/model/turn-axes.json --output panels.fm`。最后一步给出 1.75 m、空值、2.75 m，第二条射线同时穿过两个窗洞。

- 单件用 `{"op":"rotate","target":{"ref":"panel"},"axis":"x","degrees":90}`。从正轴看向原点，正角逆时针。支持 `x`、`y`、`z` 和三维方向。原生 `degrees` 可用正负小数，范围为 −2147483648 至 2147483647。非有限数或越界值不能写入。绑定 Python 服务仍限平行于坐标轴的方向和 90° 的整数倍。可指定世界坐标 `pivot: [x,y,z]`，单位随请求。省略时每件只转方向并保留本身原点。后续步骤仍使用世界方向。
- `axis: [dx,dy,dz]` 是世界坐标系中的有向轴，不带长度单位。三个分量须为有限数且不能全零。乘正数不改变旋转，反向相当于改变角度正负。无论角度是否为整圈，零轴都使整批失败。
- [倾斜板配方](../examples/model/directed-rotation.json)先绕 X 轴转 30°，再以板心为支点绕 `[0,-1,1.7320508075688772]` 转 37.125°，最后沿原板法向拉高 400 mm。运行 `formo run examples/model/directed-rotation.json --output slope.fm`。
- 同一批中先旋转再拉伸时，拉伸仍沿原始轮廓的局部 +Z。例如绕 X 轴转 90° 后，拉伸方向为世界 −Y。新实例继承源摆放的完整方向，旋转和镜像都不改变共享网格、用料或图层。查看[批量插件示例](formo-plugin-api.md#绕指定方向旋转一组构件)。
- 摆放记录的 `translation` 以米返回。局部 +Z 向上且只含直角与镜像时沿用 `rotation_z` 和 `mirrored`。其他朝向返回按行排列的三乘三 `frame`，省略 `rotation_z`。世界点为 `frame × 局部列向量 + translation`。`frame` 的三行是双精度正交单位向量。精确轴向的每行每列各有一个 +1 或 −1，其余为 0。例如绕 X 轴转 90° 得到 `[[1,0,0],[0,0,-1],[0,1,0]]`。若同时有 `mirrored: true`，反射已包含在 `frame` 中，不要再次翻转。
- 24 个正向和 24 个反向朝向共用原来的 FM 列优先矩阵。原生支持有限正交方向，缩放、剪切或透视变换不能作为刚性摆放读入。轴向延伸在单精度下坍缩会回滚整批。解析 STEP 导出仍逐点和逐面验证圆柱来源，并把轴线放到对应的世界方向。[实测与独立读回](../benchmarks/results/reuse/README.md#三维直角摆放)
- [斜向板件配方](../examples/model/oblique-placement.json)复制 4 × 2 米的板，旋转 37.125°，沿局部 +Z 拉高 400 mm。桌面 Q 取定中心和基线后可直接键入角度。量角器吸附时按刻度提交，自由拾取保留实际端点。Ctrl 复制和旋转一次撤销。
- 斜向摆放的范围来自定义中实际顶点的投影。仅紧凑的矩形或方盒使用外框角点。每个不可变网格保留最近计算的至多八个方向范围，平移复用同一份。当精度不足或世界坐标相对未舍入目标的累计误差达到每轴 0.05 mm 时，旋转整批拒绝。偏离直角的输入保留真实角度。参见[精度及存档用例](../rust/formo_core/tests/rotation.rs)。

### 绕竖轴旋转

[转角墙配方](../examples/model/corner-walls.json)在一根墙的端部放置第二根，逆时针转 90°，再从它创建第三根平行墙。两根平行墙间距约 2.3 m，墙 B 的 `max_x` 侧面为 12 m²。用 `formo run examples/model/corner-walls.json --output corner.fm` 保存。测量、按世界方向选面、间距、截面、特征、图像及 STEP 查询都读取对应摆放的朝向。

- 从 +Z 看向原点，正角度逆时针。请求的 `pivot` 使用本批的输入单位，返回的 `translation` 仍是以米计的世界坐标。仅局部 +Z 朝上的直角摆放采用 `rotation_z`，取 90、180 或 270，零度省略。已有工作台对象若没有受支持的矩阵，`translation` 为空，不能按零度摆放处理。
- 旋转只改变所选摆放。新实例使用源摆放当时的方向，后续旋转互不影响。旋转过的矩形或多边形仍可在同批转为组件前拉伸。使用 `rotate_z` 与绕世界 Z 轴的 `rotate` 共用角度与支点校验。
- 同批空间查询复用一次原型读取，按实际出现的方向保留投影，48 种精确轴向以外的摆放从局部原型直接投影，不从上一件的斜向结果反推。组合分析仍限制为每批最多 64 个带方向的定义。批次结束后只保留通过[局部索引校验](#空间查询的身份与边界)的已提交来源。解析圆柱仍须验证分段网格、面环和方向。圆柱完整旋转面绕自身中心轴转动后表示的几何不变。

### 镜像摆放

沿用[十层柱网](#在一次事务中摆放阵列)的 `columns-grid.fm`。[镜像配方](../examples/model/mirror-columns.json)用标高 7,400 毫米的水平面定位东区 500 根柱，以竖直平面 X = 1,000 毫米镜像这些摆放。X 坐标从 56 米变到 −54 米的那根柱仍保留自己的 ID，并与原型共享网格。

```sh
formo run examples/model/mirror-columns.json --open columns-grid.fm --output columns-reflected.fm
```

- 单件用 `{"op":"mirror","target":{"ref":"panel"},"axis":"y","at":3000}`。沿 Y 镜像时 X、Z 不变，新的 Y 为 `2 × at − Y`。X 和 Z 同理。省略 `at` 时每件各自经过摆放原点翻转。多件围绕同一平面翻转要显式给出 `at`，单位沿用本次请求。
- 没有 `frame` 且有 `mirrored: true` 时，先将局部 Y 取反，再按 `rotation_z` 绕 Z 旋转，最后按 `translation` 平移。其余朝向直接用 [`frame`](#绕任意方向旋转) 与平移。未镜像时省略 `mirrored`。继承该摆放的实例一并继承镜像方向。
- 支持具有上述精确矩阵的叶级摆放和可量测的嵌套组。源几何、各面用料、曲线和孔环保持原样。叶件的量测、选面、剖切和 STEP 使用同一方向。分析时复用 Sculta 的反射和绕向修正。解析圆柱仍校验每一条边界，拒绝损坏的来源标记。
- [原生测试](../rust/formo_core/tests/model.rs)与[跨入口对照](../tests/test_formo_model_mirror.py)检查矩阵、带窗墙体、孔洞、奇数分段圆柱、反复镜像、授权、文件与撤销重做。

### 精度和预算

长度输入单位为 `m`、`mm`、`cm`、`in` 或 `ft`，默认 m。结果采用 m、m² 和 m³。模型沿用 f32 存储精度，空间分析在局部坐标用 f64 运算。长度必须大于 0.1 mm，细分圆周还需满足相邻顶点分离条件。绝对坐标上限 10⁹ m。若位移或尺寸在保存精度下消失，返回 `precision` 或 `size`。

每批共享 8,192 个几何输入项。累加圆柱分段数、创建多边形的输入角点数、跨批成面或拉伸的原始角点数（同一线组只计一次）、已有构件首次改高时的底面顶点数、每个 `linework` 的点数与边数中的较大值，以及每份 `build_mesh` 的点数、补齐后的边数与面数中的最大值。显式重复的闭合点也占输入额度。`duplicate` 复用文档中已存在或本批已构造的网格，独立副本按点、边、面之和扣除共享的 131,072 项复制额度。该批内对副本成面和拉伸不重复扣几何输入额度。若下批再处理，则按已有对象计。涂装复制与侧壁展开另计属性字节。

请求至多 1 MiB、256 步，全批累计最多新建 8,192 个对象（包括全部子件），`edit_objects` 与 `set_component_height` 合计另有 8,192 件次编辑额度，`summarize_objects` 与 `summarize_assembly` 共用另计的 8,192 件次汇总额度。单批最多定位 64 次分析对象，双对象和重复查询均计数，汇总与整组预览时每步按几何定义和朝向的组合计数。局部投影按原型和朝向复用。同批新建或已验证编辑的规则长方体、矩形和圆柱，可按精确尺寸、分段和朝向复用只读投影。每次查询仍消耗相应的预算，顶点与面角累计工作量上限 131072。工作台只借用有关几何，常规投影限制为 8192 个点、8192 个三角形、单面合计最多 2048 个角。不支持的变换、超出层级上限的子组、受管理的开洞或过大输入会明确拒绝。随意放宽限制或将复杂对象替换成包围盒会改变业务结果。

[原生校验与事务测试](../rust/formo_core/tests/model.rs) · [跨入口和文件往返测试](../tests/test_formo_model_api.py) · [完整成本对照](../benchmarks/reuse/agent.py)
