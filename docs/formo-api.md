# FORMO 建模接口 v1

[命令定义](../rust/formo_api/src/lib.rs) · [事务执行](../rust/formo_core/src/model/mod.rs) · [Rust 插件](formo-plugin-api.md) · [复用目录](rust-open-source-reuse.md)

工作台、CLI、MCP 和插件共用结构化 JSON 命令。配方表示有序步骤和事务边界，算法与控制流程由调用方或 [Rust 插件](formo-plugin-api.md#公开-sdk-的验收顺序)承担。项目不开发独立脚本语言，也不把执行 Python 作为扩展接口。

## 从一个可运行的文件开始

原生 CLI 直接链接 `formo_core`。本地新建文档无需 Python、窗口或显卡。以下命令在仓库根目录运行，输出文件须使用新路径。

```sh
cargo build --locked --manifest-path rust/Cargo.toml -p formo --release
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- schema
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/wall.json --output wall.fm
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/check-wall.json --open wall.fm
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/cylinder.json --output cylinder.step
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/courtyard.json --output courtyard.fm
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/shared-columns.json --output columns.fm
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- --licenses
```

`formo run` 也接受标准输入。单次 `run` 在自己的空文档或 `--open` 私有副本中可以省略 `apply` 的 `base`。返回结果始终包括 `document_id`、`revision` 和 `ok`。以进程退出码识别执行失败，读取结构化错误定位命令。输出路径错误走标准错误。原生文件导出支持新建的无附件 `.fm`、`.igz`、单实体 `.step`、`.stp`、[资源包 `.iglib`](#插件资源库与资源包)以及[几何预览 `.png`](#多构件预览)。

### 用原生 Rust 打开工作台文件

`run`、`stdio`、`mcp` 的 `--open` 支持两类不带附件的格式 1 文件，最大 64 MiB。

- 原生编码器的规范快照必须能逐字节重建。手工改过快照的排版也会被拒绝。
- 当前工作台的自动格式 JSON 和显式 JSON 可以有不同的排版、字段顺序和等值的数值写法。读取时验证四段数字版本、标注样式和每个数组的有序内容。逐个核对面环、曲线编号、平滑边、几何坐标、资源引用和插件数据。重复键、无法保留的字段或不符的几何会使整个文件读取失败。另存保留来源版本、布局标记、单位和标注偏好。默认视角、镜头、分屏比例和四个相机槽位也随文件保留，独立窗格样式暂不支持。

可编辑的对象包括顶层[纯线组](#自由边与三维折线)、矩形、长方体、带孔或无孔的局部水平轮廓和直棱柱、带参数圆柱及共享原型。支持平移、[绕世界坐标轴整直角旋转](#绕三条坐标轴旋转)、[坐标平面镜像](#镜像摆放)、纯色材质、普通图层、活动层、[插件公开记录](#随文档保存插件数据)和[资源库](#插件资源库与资源包)。工作台已有的私有插件字段若通过完整文件核验，会作为原有 JSON 随文件保存。公开记录的额度和读写接口不包含这些字段。模型内部仍使用米。显示单位不会改变配方单位。

原生模式还能[按路径读取嵌套组](#读取嵌套组和世界坐标)。带散落在根层的自由边、线面混合组、超出支持范围的嵌套、非直角旋转、非坐标轴对齐的摆放、纹理、已保存场景或归档附件的工程，请用 `--workbench` 绑定已经打开的文档。两种模式互斥。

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
- 原生读取器核对每条边的顺序和方向，保留共享组件关系。仅接受普通无附加标记的纯线组。有独立边材质、图层、隐藏、柔化或曲线数据时请在工作台操作。见[跨入口回归](../tests/test_formo_model_linework.py)和[轴网插件](formo-plugin-api.md#绘制楼层轴线)。

## 显式批量构建

[带洞立面示例](../examples/model/build-mesh.json)用 `build_mesh` 生成竖直面和一条独立的横线。横线穿过面和孔洞，保持为一条自由边。下边界保留用户添加的中点。示例回读 11 个点、10 条边、1 个面，净面积 11 平方米。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/build-mesh.json
```

* Rust 插件可直接构造 `Step::BuildMesh` 和 `MeshTopology`。使用请求单位给出局部 XYZ `points` 与摆放 `origin`。用 `as` 供同批引用。读取结果一律以米计，不能把米值直接放进毫米配方。
* `edges` 和 `faces` 均可省略一项。使用零基下标。有向端点顺序保留，反向重复边也会被拒绝。每个面先写外环，再写孔环。各环自动闭合，不重复起点。孔环须与外环方向相反，严格在外环内，不得相交、接触或嵌套。保留顺向共线角点，拒绝折返、自交、重合点、面内重复索引和未使用的顶点。
* 先保留指定边，再按面、环、角点次序补上缺少的边。复用跨面的共同边，允许无邻面、开放边或三面及以上共边。不会自动求交、拆分、合面或从线框生成面。程序化轮廓仍用 `polygon`，纯线框成面走 `fill_profile`。显式网格不接受专用于棱柱或轮廓的调高和拉伸。
* `soft` 与 `hidden` 是补边完成后的边下标。曲线分组缺少解析来源时不能靠 `curved` 还原，当前拒绝非空列表。按边首次使用顺序重新编号顶点。以同批 [read_meshes](#读取原始网格) 返回的图为准。
* 使用模型存储精度和既有焊接容差。所有环与外环平面的偏差须在 0.1 mm 以内。每面总共至多 512 个角点和 32 个孔。每份网格最多 8,192 个点、边、面和等价三角形，另受整批额度限制。
* 可选的 [attributes](#原始边和面属性) 指定边和面的图层、正背面及边材质、隐藏面和双面显示。
* 文件使用现有点、边和面环，在组的扩展字典保留 `formo.mesh.v1` 标记。缺失创建插件也可读取图形。原生读回核对边、面、属性和完整文档，不把损坏的旧棱柱降级为网格。参见[双向重开与历史回归](../tests/test_formo_model_build_mesh.py)。

## 线框成面

[中庭线框配方](../examples/model/fill-profile.json)先把 9 条方向混合的边显式连成一个外环和一个天井，再以 `{"op":"fill_profile","target":{"ref":"slab"}}` 原地成面。净面积为 20 m²，拉伸 250 mm 后体积为 5 m³。若用已有组，改用 `{"id":"组的稳定 ID"}`。既可成面后保存，也可在同一事务中继续拉伸。

- 输入为局部 Z 全为 0 的独立普通线组，最多 512 个点和 512 条边。每个点连接两条边。允许先绘制孔、逆向或打乱边，外环需包含其余全部环，最多 32 个孔。
- 保留原组 ID、摆放、组材质、组图层、共线分段、边顺序和方向。与 `polygon` 共用自交、相切、嵌套和孔检查。拒绝开放、分支、多个外环、带逐边属性或子组的线框、锁定组及共享几何。纯线组仍可独立存在。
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

### 改变已有构件的高度

[带孔楼板配方](../examples/model/resize-height.json)把 4 m × 3 m、带一个 1 m² 孔的楼板从 150 mm 调到 300 mm。体积从 1.65 m³ 变为 3.30 m³，仍然是原来的楼板和一个带孔的顶面。运行 `formo run examples/model/resize-height.json --output resized.fm`。

```json
{"op":"set_height","target":{"id":"<已有对象 ID>"},"height":300}
```

- `height` 是请求单位下的绝对高度。底面固定在构件局部 Z = 0，顶面沿局部 +Z 移动。摆放、图层、组材质、有向边、孔洞、曲线编号与圆柱分段保留。倾斜和镜像后按实际摆放方向解释局部高度。高度按模型的单精度存储，须大于 0.1 mm。
- 适用于独立长方体、按有序轮廓拉伸的直棱柱、带核实来源的圆柱。可用同批引用，或上次提交、打开文件后取得的稳定 ID。可在同批改高后转为组件并重复摆放。对组件调用 `set_height` 返回 `shared_geometry`，请显式[改变整个组件定义的高度](#改变整个组件定义的高度)。
- 工作台逐一核对原有分段、顶点顺序、每条边的方向、面环、孔环和软边。仅接受独立、未受管理的顶层对象。额外边、局部涂装、受管理构件、过期的圆柱参数等会被拒绝。自由面推拉使用现有专用命令。
- 成功返回同一对象。后续量测、面选取和分析读取新几何。对同一 ID 连续改高只记录一次对象更新，失败时整批回滚，撤销和重做各一步。可用 [Rust 插件批量调整](formo-plugin-api.md#批量调整已有构件的高度)。

[几何识别](../rust/formo_core/src/model/prism.rs) · [文件与历史对照](../tests/test_formo_model_height.py) · [跨入口性能](../benchmarks/results/reuse/README.md#已有构件改高)

### 改变整个组件定义的高度

```json
{"op":"set_component_height","target":{"id":"<任一摆放 ID>"},"expected":3,"height":3250}
```

- 此操作改变当前定义的**所有摆放**。用任意一件的 `id` 或批内 `ref` 定位。必填 `expected`，含首件。先用 `find_objects` 的 `instances_of` 取得总数，并提供同一版本的 `base`。数量不符返回 `count_mismatch`，隐藏或锁定的同源摆放返回 `locked`，有无法纳入的共享引用时拒绝整个操作。
- 沿用独立构件的局部 +Z、单位、孔洞和分段校验。每件保留原 ID、名字、图层、组材质、变换和朝向。工作台还会检查非组件共享、嵌套使用、保留定义和来源一致性。组内逐面或逐边涂装等尚不能保持的数据会使整批失败。
- 没有楼内共享时，只改某一件可在同一个批次先对它调用 `make_unique`，再用 `expected` 为 1 改高。先改高再分离时，分离出的定义保留当时的高度。[三根柱示例](../examples/model/component-height.json)中有两根高 3.25 m，一根高 4 m，三件共用两份几何。
- 结果 `kind` 为 `edited`，带 `count`、`first_id`、`last_id`，顺序与文档一致。事件中的 `updated` 覆盖所有受影响的既有摆放，同批新建的对象只计入 `created`。整批失败保留历史和重做，一次撤销或重做恢复所有摆放及共享关系。可追加 [`summarize_objects`](#汇总选中构件) 复核工程量。

[共享改高事务](../rust/formo_core/src/model/batch/definition.rs) · [跨宿主回归](../tests/test_formo_model_component_height.py) · [Rust 插件](formo-plugin-api.md#调整完整组件定义)

## 多步会话和授权

| 入口 | 会话与授权 |
|---|---|
| Rust 宿主 | 通过 [Document](../rust/formo_core/src/model/document.rs) 的 `execute` 或 `execute_json` 调用。宿主传 `Access`，请求不能赋予自己权限 |
| `formo stdio` | 默认每行一个 v1 请求和回复。指定 `--command` 后每行传该插件命令的调用参数。单进程持有一份原生文档。可附加 `--workbench` 绑定本机已授权的工作台 |
| `formo mcp` | 标准输入输出 JSON-RPC。通过 `tools/list` 发现 `formo_model` 和显式加载的插件命令。默认只读，启动参数 `--allow-modeling` 放开本机写入。绑定模式还要工作台允许建模 |
| 工作台 | “建模配方”接受 JSON，省略 `base` 时使用当前显示的版本。保留显式传入的旧版本以检测冲突。工作台服务的会话路由为 `/api/session/{session}/model` 和 `/model-schema` |
| 绑定现有文档 | 显式启用本机桥，按工作台提供的会话配置运行 `formo mcp --workbench`。仅连接已启用的本机回环地址。建模与保存分开授权，保存排队或执行期间禁止桥写入。凭据只在受信宿主内传递。禁止写到配方、日志和版本库 |
| Rust 插件 | 由宿主显式[注册多个 WASM 插件](formo-plugin-api.md#多插件会话)，按入口、命令声明和宿主授权共同限制。返回有类型的步骤，全部交给同一个事务执行器 |

### 按需查询操作与插件参数

`formo schema` 和默认的 `formo mcp` 继续列出完整定义。只需查一项时，启动已经编译的原生 CLI。例如要在现场查询前确认楼栋汇总的参数，可以运行以下命令。

```sh
formo schema --compact
formo schema --op summarize_assembly
formo schema --op place_assembly
formo schema --plugin rust/target/wasm32-unknown-unknown/release/formo_inspector.wasm --command formo.inspect.totals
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
- 编码上限为 64 MiB，超限返回 `limit`。其他写入失败返回 `save_failed`。未成功写出时可以重试，已有文件始终保留。新文件在目标目录临时写完并同步后，才以禁止覆盖的方式发布。文件系统在断电或进程异常退出时的恢复保证因平台而异。
- [工作台绑定](#连接正在编辑的文档)使用单独的保存服务。绑定时禁止指定 `--output`，保存仍由工作台确认自己的当前文件与授权。原生与绑定入口可通过 `tools/list` 查询各自的参数。

[实现](../rust/formo_cli/src/session.rs) · [跨进程回归](../tests/test_formo_native_save.py) · [保存实测](../benchmarks/results/reuse/README.md#无界面-mcp-保存)

### 连接正在编辑的文档

用 [Desktop 构建脚本](../scripts/build_formo_workbench.ps1)构建时，`formo` 与 `formo_workbench` 在同一目录。桌面复制的连接配置使用旁边的 `formo mcp --workbench`。单独构建界面、缺少此程序的开发环境仍可使用服务提供的启动命令。配置含会话凭据，只交给受信的本机客户端。工作台换文档、停止桥或会话过期后，原连接失效。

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

组已明确分层时，未单独标层的边或面仍依赖 `Layer 0`。只有所有相关摆放及边面都已显式分层，依赖结果才可省略默认层。拓扑编辑同时检查原层与目标层，清空标记也要通过默认层的可见和未锁定检查。仅调整边面用料或层标记的提交、撤销和重做也会发布 `materials` 或 `layers` 主题。主题表示有关联的修改，资源表是否变化仍以事件中的具体键为准。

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

`affected` 内任一字段的任一键命中即可，与外层 `topics`、`actions`、`origins`、`ids` 和 `definitions` 仍取交集。若要接收间接改色，避免额外限定 `ids`。也可单独传入非空的资源键集合。空对象、重复键、控制字符、空白键和超限请求会失败。观察器返回整笔事务，间接使用者不会被添加到 `updated`，也不会扩充提交日志。

读取范围包括目标的整棵子树和到达目标的祖先摆放，不展开兄弟分支。工作台另读所选网格的面、反面及边的命名材质与图层。一个请求步骤内的共享网格只查一次，延迟加载文件直接读取属性表，未使用的旧条目可能触发保守刷新。原生文件只接受可无损复写的范围。此查询不产生几何、不输出内部指针，也不把保守依赖当作精确的可见性或最终着色。

显式传 1 至 64 个 ID、批内引用或 1 至 32 层的已有子件路径。每字段最多 256 个不同键，ID 最多 256 字节，资源名最多 1,024 字节。每批累计最多 512 KiB 键文本，工作台属性表及已展开网格最多读取 1,048,576 行，同时遵守分页、树和路径扫描额度。遇到不支持的受管理节点或超限时缩小选择。预览返回的临时身份不可用于长期订阅。

**刷新流程**。用查询回复的文档和修订保存当前选择及其依赖。收到提示后从已处理游标续读。命中后按当前修订重新读取选择及依赖，从同一修订接续。执行批内修改后需要权威订阅快照时，把查询放到相关写入之后。撤销重做沿用原变更记录。丢失连续历史、切换文档、重开文件或更换范围时重新取得授权快照。见[工作台与原生测试](../tests/test_formo_model_dependencies.py)和[实测](../benchmarks/results/reuse/sdk-dependencies-1/README.md)。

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
| `topics` | `objects` 顶层对象、`geometry` 几何、`topology` 连接关系、`definitions` 共享定义、`placements` 摆放和状态、`materials` 材质、`layers` 图层、`document_data` 公开记录、`resources` 资源库。保守提示见[生成逻辑](../rust/formo_core/src/model/journal.rs) |
| `actions` | `apply`、`undo`、`redo`。撤销和重做的主题与原变更一致，新增和移除按实际方向列出 |
| `origins` | `model` 是统一建模调用，`menu` 是接入该记录的工作台菜单。由宿主确定，调用者不能指定提交来源。来源描述入口，不标识用户或插件 |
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
| `rectangle`、`box` | 以 `origin` 为最小角点，按 `size` 新建独立 XY 面或正向实体。原点默认 [0,0,0] |
| `cylinder` | [圆柱示例](../examples/model/cylinder.json)以底圆心为原点，沿 +Z，半径 `radius`、高度 `height`、分段 `segments`。上下圈保留曲线，侧壁接缝平滑。每个圆柱 3 至 2048 段，计入[共享几何预算](#精度和预算) |
| `read_meshes` | 按范围读取[原始图、实例变换和句柄](#读取原始网格) |
| `edit_topology`、`resolve_elements` | [局部编辑与引用追踪](#局部拓扑编辑与引用)，支持拆边、拆合面、移点和翻面 |
| `build_mesh` | 按局部顶点、边与带孔面环[显式批量构建](#显式批量构建)，保留指定的连接关系 |
| `linework` | 新建无面的[三维线组](#自由边与三维折线)，按点序或明确给出的端点索引连线 |
| `polygon` | 以 `origin` 为局部原点，使用 XY 外环 `vertices` 和可选的 `holes` 新建一个[带孔轮廓](#带孔轮廓)或普通多边形面。允许凹多边形，单个轮廓最多 512 个输入角点和 32 个孔 |
| `fill_profile` | 把已有或批内新建的普通闭合线组[原地成面](#线框成面)，返回同一个组 |
| `extrude` | 沿 +Z 拉伸本批新建的矩形或多边形，也支持[已有的独立轮廓](#接着编辑已有轮廓)。保留原对象 ID 和每一条孔边。任意面推拉继续由现有工作台命令负责 |
| `set_component_height` | 按已核对的件数[改变整个组件定义的高度](#改变整个组件定义的高度)，一次提交覆盖所有摆放 |
| `set_height` | 按局部 +Z [调整已有独立构件的绝对高度](#改变已有构件的高度)，保留底面、对象 ID 和孔边 |
| `make_component` | 把本批新建或[已有的独立组](#将现有楼板重复摆放到其他楼层)转为组件，保留 ID、材质和位置。拉伸须在这一步前完成 |
| `instance` | 引用已有的可编辑组件 `target`，按绝对 `origin` 新建共享相同几何的实例。可给 `name` 和批内别名 `as`。继承所选摆放的朝向，外层材质初始为空，使用当前活动层 |
| `edit_objects` | [按引用或条件编辑一组构件](#编辑一组构件)。支持平移、直角转动、镜像、改层、赋材质、逐件改名和[隐藏与锁定](#隐藏与锁定单个摆放)。所有步骤共享事务 |
| `place_instances` | 在一个步骤内按 `origins` 或 `grid` [摆放多件共享实例](#在一次事务中摆放阵列)。可为两端指定批内引用，按提交事件返回有序 ID |
| `place_assembly` | 从一个或多个现有组件[创建嵌套组](#从组件创建嵌套组)，返回可编辑的根，保留有序的楼层、稳定子件 ID 与共享网格 |
| `make_unique` | 将可编辑的共享摆放 `target` 转为一个独立组件定义。保留对象 ID、名字、图层、外层材质与摆放。不会把组件拆成普通组 |
| `translate`、`rename` | 分别指定 `delta` 或 `name`。平移支持可编辑且能精确表示当前变换的叶件与[整个嵌套组](#量测和移动整栋)。保留共享原型和其他实例。锁定状态和当前新建图层由宿主判定 |
| `mirror` | 沿世界坐标 `axis`（`x`、`y` 或 `z`）[镜像摆放](#镜像摆放)，可指定世界坐标 `at`。保留图层、组材质与网格 |
| `rotate` | [绕三条坐标轴旋转](#绕三条坐标轴旋转)。给出世界轴 `axis`、整数 `degrees`，可选三维支点 `pivot` |
| `rotate_z` | 使用整数 `degrees` 绕竖轴旋转，支持 90° 的正负整数倍，可选世界坐标 `pivot: [x, y]`。省略时绕本次摆放的原点转动。得到原对象的新位置与朝向 |
| `define_material`、`paint` | 以唯一名称和 0 至 255 的 RGB 新建材质。使用 `material` 名称给组着色，保留各面的独立用料。不会覆盖已有材质 |
| `set_material_color` | [修改已有纯色材质](#改变全模型的同名材质)。填写 `name`、`rgb` 三个整数通道，提交需资源写权限 |
| `define_layer`、`activate_layer` | 提供 `name`，分别创建可见且未锁定的层，或把已有层设为后续创建的目标。两项写入均需资源写权限。不会改变已有对象的分层 |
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
| `cast_rays` | [用射线拾取面](#用射线拾取面)。按输入顺序返回最近命中或空值，支持带孔面与共享实例 |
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
- `local` 相对直接父级，`world` 则从根逐级合成。两者都有米制 `origin` 和按行排列的三阶矩阵 `frame`，允许 48 种坐标轴置换与正负方向组合。点的变换为 `frame × 点 + origin`。示例中第二层第三根柱的世界原点是 `[11,15,6.5]` 米。跨批翻页建议带 `base`，遇到版本冲突重新读取。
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
- `get` 给出该摆放的世界位置、朝向和自身属性。子件始终只读，`editable` 为 `false`，不提供可编辑的顶层原型引用。需要局部坐标和组件标记可用 `list_children`。`measure` 可以量测单件或从这个节点向下的整组。两者都会使用本批前面步骤暂存的根变换。
- `inspect`、`features`、`section`、`select_faces`、`list_edges`、`export_step` 和 `render` 接受可分析的叶件。双对象净距、`check_clearances`、`cast_rays`、`trace_rays`、`nearest_surfaces`、`classify_points`、`feature_reports`、`intersect_elements`、`intersect_planes`、`snap_points`、`render_selection` 和 `summarize_objects` 可在显式列表中混用顶层对象和子件。筛选条件仍只查顶层，分析额度、几何和来源校验仍然生效。
- 写入子件、通过子件复制或修改定义会被拒绝。路径失效时撤回整批，保留版本、选择与历史。参见[原生测试](../rust/formo_core/tests/members.rs)、[工作台和插件测试](../tests/test_formo_model_members.py)、[五入口计时](../benchmarks/results/reuse/README.md#按路径检查楼层和子件)。

### 量测和移动整栋

运行[整组变换示例](../examples/model/move-assembly.json)。配方对[双层工程](../examples/model/assembly.fm)先量测、再平移、绕 X 轴转 90°，最后沿 Y 方向镜像。第二层第三根柱的世界原点从 `[11,15,6.5]` 经 `[13,12,7.5]` 变到 `[13,9.5,12]` 米。末步用 `bounds` 选中变换后的甲座。请使用新的输出文件名。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/move-assembly.json --open examples/model/assembly.fm --output moved-assembly.fm
```

- 顶层组有子件时，`get` 与清单返回直接子件数 `child_count`，有可用变换时同时给出父组摆放。`measure` 合并每一级的实际几何及其世界范围。共享摆放各算一次，包含隐藏、锁定的子件。父组自带的网格也计一次，允许空容器。示例的六根柱合计 48 个顶点、72 条边、36 个面。
- `translate`、`rotate`、`rotate_z`、`mirror` 与相应的 `edit_objects` 使用顶层权限，只改父组矩阵。子件的局部矩阵、图层、材质、标记和网格引用保持原样。同一批后续量测、`list_children`、`filter.bounds` 立即使用暂存的新位置。上述配方只有一条更新事件和一个撤销项。
- 每批整组量测和变换校验累计最多访问 65,536 个摆放，含父组和每次重复访问。轴向改动在单精度下消失、叶网格为空、图片、受管理的开洞或地形、外部链接、BIM 等有额外语义的子件均会使整批失败。检查实体、选面、分离几何和导出 STEP 仍以受支持的叶件为目标。见[跨入口计时](../benchmarks/results/reuse/README.md#嵌套组的量测与变换)及[测试](../tests/test_formo_model_hierarchy.py)。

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

[这条查询](../examples/model/read-meshes.json)按完整路径读取一个叶件。一次 `read_meshes` 接收 1 至 64 个不同摆放，`targets` 可用已有 ID、批内别名、嵌套路径或带预期件数的筛选。每个摆放消耗一次分析额度。同一步的共享来源只传一份网格。子件路径只读，不能用其末级 ID 代替完整路径。

* `instances` 按选择顺序返回 `object`、`axes` 与指向 `definitions` 的下标 `definition`。局部顶点经矩阵左乘后加 `object.translation` 得世界坐标，缺省平移为零，长度为米。Rust 可调用 `MeshInstance::world_point`。
* 每份定义的 `points` 是原始局部点，`edges` 是按建模顺序排列的两个端点下标，`faces` 每面首环为外轮廓，随后为各孔洞。相邻点和首尾点构成有向边。可按无向边汇总邻接面，允许没有邻面、一面或多于两面。可选的 `soft`、`hidden`、`curved` 均为边下标列表。
* 下标从零开始，仅在当前版本和结果范围内有效。定义上限为 8,192 点、32,768 边、8,192 面及 32,768 个面环顶点。每批按点数加两倍边数再加面环顶点数累计，最多 131,072。超过额度返回 `limit`，不会截断或提交前面的步骤。
* 这里没有三角化或强制补面。返回对象级图层和材质引用，`handle` 可用于[编辑与追踪局部引用](#局部拓扑编辑与引用)。按需读取[原始边和面属性](#原始边和面属性)。逐角点 UV 和解析参数尚待补全。参见[回归](../tests/test_formo_model_topology.py)和[插件内自主诊断](formo-plugin-api.md#让插件读取拓扑并返回诊断)。

[事件游标](#按版本读取已提交的变更)与几何查询共用当前文档修订。[视口原位图像契约](viewport-presentation.md)另设视图版本，模型请求不能取得捕获、展示或联网授权。

### 原始边和面属性

[可运行配方](../examples/model/mesh-attributes.json)构建一块 1.2 × 2.4 米的板，在底边指定封边层和陶土材质，正反面分别用陶土与灰泥。沿对角线拆开后，只把第二个面的两侧改成灰泥。整批成功一次撤销。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/mesh-attributes.json
```

在 `read_meshes` 显式指定 `with_attributes: true`。回复中 `attributes` 与 `definitions` 一一对应。没有属性的定义对应 `{}`，共享件沿用 `instances[].definition`，同一定义只传一份。省略开关时没有这张表。使用返回的完整实例句柄、修订和局部序号定位，不从显示网格取下标。

| 表 | 输入和返回 |
|---|---|
| `edges` | `edge` 为补边后的原始序号。可设 `material` 和 `layer`。软边和隐藏边仍在拓扑图上 |
| `faces` | `face` 为面序号。可设 `layer`、正面 `material`、`hidden`，背面可选择单独的 `back_material` 或 `double_sided: true` 跟随正面 |
| 只读字段 | `protected: true` 表示有当前写入路径无法保留的数据。工作台可返回 `texture` 和 `back_texture` 中有效的 `sw`、`sh`（米）、原始 `rot` 和可选的八个 `uvw` 系数。这里只提供局部贴图映射，不包含文件地址、附件内容、业务私有字段或逐角点 UV |

* 按序号严格递增传行，允许稀疏。只写已登记且颜色可用 8 位 RGB 无损表达的纯色材质和可写的普通图层。使用默认层时省略 `layer`。同批定义的资源可以直接引用。属性行的保守编码估算在整批内累计限 2 MiB，仍须满足当前入口的消息上限。
* `build_mesh` 将 `attributes` 放在与 `mesh` 同一级，每行至少设置一项。局部写入用 `edit_topology` 的 `edit: {"kind":"set_attributes","attributes":{"faces":[{"face":0}]}}`。只替换列出的**整行**。仅给序号清空该行，不列出的行保持原样。没有实际变化返回 `unchanged`。旧层和新层都要可写，不能通过清空绕过锁定。
* 拆边、拆面时两个结果继承原来的行。新对角线无附加属性。翻面保留正反面各自字段。合面要求两面的行相同且公共边没有独立属性，否则返回 `attribute_conflict`。合并后其余行与原始边面一起重排。存在只读数据时整份网格拒绝此类编辑，返回 `protected_mesh`。
* 通过 [read_dependencies](#读取摆放的间接依赖) 获取同批可见的图层及正面、背面、边材质键。改色后按修订重新读取。支持显式网格的纯色属性随 FM 保存和重开。独立原生文档仍拒绝需要纹理附件的文件。见[建模与恢复回归](../tests/test_formo_model_attributes.py)、[原生 FM 校验](../rust/formo_core/tests/fm_attributes.rs)和[公开插件](formo-plugin-api.md#让插件读取拓扑并返回诊断)。

### 局部拓扑编辑与引用

[完整配方](../examples/model/edit-topology.json)在 4 m × 2 m 矩形上拆面，再拆两面共用的对角线。提交后有 5 个点、6 条边、2 个面，面积仍是 8 m²。两次编辑和创建合并为一次撤销。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/edit-topology.json
```

先用 `read_meshes` 取得实例的 `handle` 和局部定义。保存元素引用时，记录该句柄以及 `{"kind":"face","index":0}` 这样的局部定位。支持 `vertex`、`edge`、`face`。句柄包括根组到当前摆放的完整 `path`、由文件身份和来源限定的 `owner`、有序图及最近一次编辑的 `stamp`。把这三个字段视为整体。打开同一文件后，可用新会话复核引用。写入仍要传当前会话的 `base`。预览中创建的临时标识不能用于正式提交。

`edit_topology` 接收 `target`、`expected`、`edit`，组件还需指定 [`scope`](#编辑单个实例或整份定义)。编辑存量对象要把当前 `handle` 原样填到 `expected`，同批新建组可按别名省略。后续编辑以最新图为准，可从上一步预览结果取得下一份句柄。支持可编辑的顶层叶组，修改后使用显式网格保存。组级材质、图层、变换和对象 ID 保留。嵌套子件、受管构件、解析圆柱、不能保留的面属性和边图层等暂时拒绝。工作台可保留[顶点尺寸](#保留尺寸端点)。命令不会猜测未知属性如何分配。

| `edit.kind` | 调用约定 |
|---|---|
| `set_attributes` | `attributes` 按[稀疏行](#原始边和面属性)替换指定边或面的附加属性 |
| `split_edge` | `edge` 是原始边序号，`parameter` 是沿该边的开区间 (0, 1) 参数。更新使用该边的每个外环和孔环，保留软边及隐藏标志。孤边和多面共边也可拆分 |
| `split_face` | `face` 与 `vertices:[a,b]` 指定外环两点，插入面内对角线。完整孔环归入相应子面。接触边界中途的顶点、切孔、穿出凹面或重复已有边都会失败 |
| `merge_faces` | `edge` 必须由且仅由两个共面外环反向使用。只消去指定的公共边 |
| `move_vertices` | `positions:[{"vertex":0,"point":[0,500,0]}]` 用请求单位指定局部绝对位置。先同时移动，再校验结果，拒绝重合点、破坏平面或环形的变更 |
| `reverse_faces` | `faces:[1,2]` 一次反转指定面的所有环，固定各环首点。参考[方向修复插件](formo-plugin-api.md#基于相邻关系的局部修复) |

成功返回 `topology_changed`，包含对象、更新后的句柄和 `change`。其中 `input`、`output` 依次是点、边、面数量。`relations` 记录原元素到目标序号的变化，包括由边首次使用次序引起的点重排。未列出的元素沿用原序号。一次批次中的选择、编辑与关系记录共用工作量预算。

用 `resolve_elements` 的 `target`、`from`（原句柄）、`elements`（1 至 256 个定位）回查。返回顺序和输入一致。只有 `unique` 可以直接确定目标。`ambiguous` 给出多个候选并要求选择，`removed` 表示没有后继，`stale` 表示无法证明来源。拆出的两面再次合并后，原面的多个候选会收敛。撤销、重做恢复对应版本的几何和关系。文件键 `formo.topology.v1` 为每份显式图保留最近至多 64 次变更和总计 8,192 条关系，超过时按最旧的完整变更移出。缺失的链路不按坐标补猜。详见[跨入口与历史用例](../tests/test_formo_model_edit_topology.py)。

### 保留尺寸端点

工作台的既有尺寸可以随 `set_height`、`set_component_height`、`make_unique` 和支持的 `edit_topology` 编辑更新。直接调用和绑定该文档的 MCP、Rust 插件共用这条路径。插件不传入尺寸对象、内存指针或顶点替代名单。独立原生文档当前只支持标注样式。包含实际尺寸的文档不能经独立 CLI 或独立 MCP 无损改写，读取会拒绝。

- 改高前核对原始顶点、边序和环序。复制保持原顶点顺序。显式编辑按变更关系组合本批全部顶点重排，每个最终定义单独传递。组件分离后，端点跟随原来的摆放，其他成员仍共享其定义。标注传递与 64 步公开查询历史分开，过期查询仍返回 `stale`。
- 同一批次发布前准备两侧的实际引用。预览和校验不换引用。失败恢复几何、端点、历史候选和坐标缓存。成功只占一笔历史。暂时无法证明对应关系的带锚点线框成面和轮廓拉伸，整批返回 `protected_mesh`。
- 新建或编辑后的工作台 FM 文件在 `dimensions[].anchors` 写入版本 1 和两个独立端点。静态端点写 `null`。活动端点保留完整摆放路径、文件内原型、原有向边与端点侧、局部坐标和随文档命名空间计算的核对值。空路径限定散几何。原型和边序号只对这份快照有效。核对值用于发现错配，不提供鉴权。
- 读回时逐层查找唯一成员，并核对局部与世界坐标、原型和实际顶点。路径冲突、版本未知或记录损坏时记录警告，冻结受影响端点的世界位置，禁止吸附到附近或重合对象。整个字段缺失才沿用旧文档的首次坐标绑定。未编辑的旧文件保留原写法，原记录缺失的历史身份无法还原。

见[工作台事务与插件](../tests/test_formo_model_dimension_anchors.py)、[文件往返](../tests/test_formo_model_dimension_files.py)和[整次计时](../benchmarks/results/reuse/sdk-anchors-1/README.md)。

### 编辑单个实例或整份定义

[三块板的配方](../examples/model/component-topology.json)先用对角线拆开共享面，再只合并中间板。运行 `formo run examples/model/component-topology.json`。最后的 `read_meshes` 返回两份定义，三个摆放依次引用 0、1、0，面数依次为 2、1、2。整批只需撤销一步。

对组件的 `edit_topology` 必须明确选择写范围。顶层的 `expected` 是刚读取的目标句柄，即使使用同一网格，也不能换成另一摆放的句柄。只有几何来源完全在当前批次创建时才可省略。给已有定义新建摆放仍要提供该摆放的句柄，应先提交摆放，再按真实 ID 读取。预览生成的临时 ID 不能用于后续提交。

| `scope` | 修改效果 | 保护条件 |
|---|---|---|
| 省略 | 只编辑普通独立组 | 组件报 `shared_geometry`，不能默认扩大修改范围 |
| `{"kind":"instance"}` | 将选中的顶层组件独立化，保留其 ID、摆放与容器属性，其余实例保持原几何 | 直接写入嵌套路径会报 `read_only`。允许保留其他嵌套使用者 |
| `{"kind":"definition","expected":3}` | 修改一份共享定义，所有受影响的 ID 都在事件中列出 | 内层 `expected` 是当前应有的实例总数，计入每批 8,192 件额度。数量不符、不可写、嵌套使用或来源冲突时整批拒绝 |

从非首件分离时，`change.fork` 记录该摆放的来源变更。不要手写或解释该值。分离第一件时，其余组件会选出新的定义拥有者，事件也列出这些重新归属的 ID。若旧句柄无法证明归属，`resolve_elements` 返回 `stale`，须重新读取。可追踪的拆面仍报告多候选，重合坐标不构成证明。FM 对同一组件的历史只存一份，重开时核对来源。参见[实例与定义测试](../tests/test_formo_model_component_topology.py)、[方向修复插件](formo-plugin-api.md#基于相邻关系的局部修复)和[5,000 个实例的开销](../benchmarks/results/reuse/sdk-components-1/README.md)。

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

需要复核时传 `with_handles: true`，成功时每个目标都带与 [read_meshes](#读取原始网格)一致的 `stamp`。Rust 侧用 `SurfaceTarget::mesh_handle()` 取回句柄。必须同时保存文档、版本与步骤上下文，跨版本再用 [resolve_elements](#局部拓扑编辑与引用) 核实。默认省略印记，目标表索引不跨步骤复用。开启句柄额外消耗拓扑预算，每步按不同定义读取，缺少有效拓扑时整批拒绝。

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

**现有返回值。** [射线](#用射线拾取面)和[捕捉](#捕捉原始边和顶点)支持[嵌套叶件](#按路径检查楼层和子件)。`RayHit` 和 `SnapHit` 返回摆放 ID 及当前步骤的面、边或顶点序号。调用方要保留输入的根与完整路径，并且只能在能唯一关联该输入时使用命中。需要后续编辑时，在同一修订和相同几何状态下用 [read_meshes](#读取原始网格) 取得句柄，几何改变后用 [resolve_elements](#局部拓扑编辑与引用) 复核。不能用子件 ID、首件 ID 或渲染三角形下标代替完整引用。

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

- 输入为已有材质的准确名称和 0 至 255 的三个整数通道。颜色按 8 位 RGB 比较，同色请求保留原有高精度值。找不到材质时返回 `missing_material`。贴图和无色材质返回 `material_color`。后续步骤看到更新后的颜色，任一失败会中止整批。
- 修改资源会影响所有使用它的摆放，包括隐藏或锁定的摆放。组和图层本身的保护状态保持原样。工作台同时更新散面、已放置组内的面、组和边。正面与单独指定的背面分别按名称匹配，保留背面其他字段、透明度、局部贴图坐标和未摆放定义的处理范围。涉及替换贴图、改名、透明度或选区着色的菜单编辑继续由专用编辑器处理。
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

旋转菜单的 `rotate` 在相同选择范围内接入 `edit_objects` 的 `rotate`。支持沿正或负 X、Y、Z 轴的 ±90°、±180°、±270°。提交前核对每个摆放在原变换工具中的正向和逆向位置。只要一个位置在单精度运算中不同，整组继续使用原变换工具。支持的操作保持原共享网格、材质和图层。[矩阵和计时对照](../benchmarks/results/reuse/README.md#工作台整组旋转)也包括小数旋转中心和较大坐标。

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

### 绕三条坐标轴旋转

[带窗墙板与水平扶手](../examples/model/turn-axes.json)从带孔的水平轮廓开始，拉伸 250 mm 后绕 X 轴转 90°，将第二件沿 Z 镜像，再把扶手的轴线从 +Z 转向 +X。运行 `formo run examples/model/turn-axes.json --output panels.fm`。最后一步给出 1.75 m、空值、2.75 m，第二条射线同时穿过两个窗洞。

- 单件用 `{"op":"rotate","target":{"ref":"panel"},"axis":"x","degrees":90}`。从正轴看向原点，正角逆时针。支持 `x`、`y`、`z` 和 90° 的整数倍。可指定世界坐标 `pivot: [x,y,z]`，单位随请求。省略时每件只转方向并保留本身原点。后续继续沿世界轴旋转。
- 同一批中先旋转再拉伸时，拉伸仍沿原始轮廓的局部 +Z。例如绕 X 轴转 90° 后，拉伸方向为世界 −Y。新实例继承源摆放的完整方向，旋转和镜像都不改变共享网格、用料或图层。查看[批量插件示例](formo-plugin-api.md#绕世界坐标轴旋转一组构件)。
- 摆放记录的 `translation` 以米返回。局部 +Z 仍向上时沿用 `rotation_z` 和 `mirrored`。其他朝向返回按行排列的三乘三 `frame`，省略 `rotation_z`。世界点为 `frame × 局部列向量 + translation`。每行每列各有一个 +1 或 −1，其余为 0。例如绕 X 轴转 90° 得到 `[[1,0,0],[0,0,-1],[0,1,0]]`。若同时有 `mirrored: true`，反射已包含在 `frame` 中，不要再次翻转。
- 24 个正向和 24 个反向朝向共用原来的 FM 列优先矩阵。缩放、剪切、非直角旋转或透视变换不会被强行对齐坐标轴。轴向延伸在单精度下坍缩会回滚整批。解析 STEP 导出仍逐点和逐面验证圆柱来源，并把轴线放到对应的世界方向。[实测与独立读回](../benchmarks/results/reuse/README.md#三维直角摆放)

### 绕竖轴旋转

[转角墙配方](../examples/model/corner-walls.json)在一根墙的端部放置第二根，逆时针转 90°，再从它创建第三根平行墙。两根平行墙间距约 2.3 m，墙 B 的 `max_x` 侧面为 12 m²。用 `formo run examples/model/corner-walls.json --output corner.fm` 保存。测量、按世界方向选面、间距、截面、特征、图像及 STEP 查询都读取对应摆放的朝向。

- 从 +Z 看向原点，正角度逆时针。请求的 `pivot` 使用本批的输入单位，返回的 `translation` 仍是以米计的世界坐标。局部 +Z 朝上的对象使用 `rotation_z`，取 90、180 或 270，零度省略。已有工作台对象若没有受支持的矩阵，`translation` 为空，不能按零度摆放处理。
- 旋转只改变所选摆放。新实例使用源摆放当时的方向，后续旋转互不影响。旋转过的矩形或多边形仍可在同批转为组件前拉伸。非直角整数返回 `rotation`，有小数的度数字段不符合 v1 请求模式。工作台中已有的剪切、非单位缩放或斜角矩阵不会被近似到最近的 90°。
- 同批空间查询复用一次原型读取，按实际出现的方向保留投影，包括镜像在内最多 48 种。批次结束后只保留通过[局部索引校验](#空间查询的身份与边界)的已提交来源。解析圆柱仍须验证分段网格、面环和方向。圆柱完整旋转面绕自身中心轴转动后表示的几何不变。

### 镜像摆放

沿用[十层柱网](#在一次事务中摆放阵列)的 `columns-grid.fm`。[镜像配方](../examples/model/mirror-columns.json)用标高 7,400 毫米的水平面定位东区 500 根柱，以竖直平面 X = 1,000 毫米镜像这些摆放。X 坐标从 56 米变到 −54 米的那根柱仍保留自己的 ID，并与原型共享网格。

```sh
formo run examples/model/mirror-columns.json --open columns-grid.fm --output columns-reflected.fm
```

- 单件用 `{"op":"mirror","target":{"ref":"panel"},"axis":"y","at":3000}`。沿 Y 镜像时 X、Z 不变，新的 Y 为 `2 × at − Y`。X 和 Z 同理。省略 `at` 时每件各自经过摆放原点翻转。多件围绕同一平面翻转要显式给出 `at`，单位沿用本次请求。
- 局部 +Z 朝上且有 `mirrored: true` 时，先将局部 Y 取反，再按 `rotation_z` 绕 Z 旋转，最后按 `translation` 平移。其余朝向直接用 [`frame`](#绕三条坐标轴旋转) 与平移。未镜像时省略 `mirrored`。继承该摆放的实例一并继承镜像方向。
- 支持具有上述精确矩阵的叶级摆放和可量测的嵌套组。源几何、各面用料、曲线和孔环保持原样。叶件的量测、选面、剖切和 STEP 使用同一方向。分析时复用 Sculta 的反射和绕向修正。解析圆柱仍校验每一条边界，拒绝损坏的来源标记。
- [原生测试](../rust/formo_core/tests/model.rs)与[跨入口对照](../tests/test_formo_model_mirror.py)检查矩阵、带窗墙体、孔洞、奇数分段圆柱、反复镜像、授权、文件与撤销重做。

### 精度和预算

长度输入单位为 `m`、`mm`、`cm`、`in` 或 `ft`，默认 m。结果采用 m、m² 和 m³。模型沿用 f32 存储精度，空间分析在局部坐标用 f64 运算。长度必须大于 0.1 mm，细分圆周还需满足相邻顶点分离条件。绝对坐标上限 10⁹ m。若位移或尺寸在保存精度下消失，返回 `precision` 或 `size`。

每批共享 8,192 个几何输入项。累加圆柱分段数、创建多边形的输入角点数、跨批成面或拉伸的原始角点数（同一线组只计一次）、已有构件首次改高时的底面顶点数、每个 `linework` 的点数与边数中的较大值，以及每份 `build_mesh` 的点数、补齐后的边数与面数中的最大值。显式重复的闭合点也占输入额度。

请求至多 1 MiB、256 步，全批累计最多新建 8,192 个对象（包括全部子件），`edit_objects` 与 `set_component_height` 合计另有 8,192 件次编辑额度，`summarize_objects` 与 `summarize_assembly` 共用另计的 8,192 件次汇总额度。单批最多定位 64 次分析对象，双对象和重复查询均计数，汇总与整组预览时每步按几何定义和朝向的组合计数。局部投影按原型和朝向复用。同批新建或已验证编辑的规则长方体、矩形和圆柱，可按精确尺寸、分段和朝向复用只读投影。每次查询仍消耗相应的预算，顶点与面角累计工作量上限 131072。工作台只借用有关几何，常规投影限制为 8192 个点、8192 个三角形、单面合计最多 2048 个角。不支持的变换、超出层级上限的子组、受管理的开洞或过大输入会明确拒绝。随意放宽限制或将复杂对象替换成包围盒会改变业务结果。

[原生校验与事务测试](../rust/formo_core/tests/model.rs) · [跨入口和文件往返测试](../tests/test_formo_model_api.py) · [完整成本对照](../benchmarks/reuse/agent.py)
