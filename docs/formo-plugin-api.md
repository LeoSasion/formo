# FORMO Rust 插件接口 v1

[建模接口](formo-api.md) · [SDK](../rust/formo_plugin_api/src/lib.rs) · [WASM 示例](../rust/plugins/wall/src/lib.rs) · [宿主](../rust/formo_cli/src/guest.rs) · [旧插件能力清单](plugins.md)

正式插件开发语言为 Rust。当前可交付的扩展是按入口注册的命令。第三方代码编译为 WASM，返回结构化建模步骤，由宿主执行。旧插件继续随已有宿主运行，迁移按实际功能验收，不承诺 Python API、类继承、monkey patch 或动态替换兼容。前端交互与视觉实现由工作台设计线程负责。

## 编译和执行示例

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked --manifest-path rust/Cargo.toml --release -p formo
cargo build --locked --manifest-path rust/Cargo.toml --release -p formo_wall --target wasm32-unknown-unknown
```

以下示例假定使用 Cargo 默认的 `rust/target` 目录。自定义构建目录时相应调整路径。Windows 下可在 PowerShell 执行。

```powershell
$cli = 'rust/target/release/formo.exe'
$guest = 'rust/target/wasm32-unknown-unknown/release/formo_wall.wasm'
& $cli schema --plugin $guest
'{"action":"apply","arguments":{"length_mm":4000,"thickness_mm":200,"height_mm":3000}}' |
    & $cli run --plugin $guest --command formo.example.wall --output wall-plugin.fm
'{"action":"query","arguments":{"name":"Wall"}}' |
    & $cli run --open wall-plugin.fm --plugin $guest --command formo.example.inspect_named
& $cli mcp --open wall-plugin.fm --plugin $guest --allow-modeling
```

第二个插件命令 `formo.example.inspect_named` 只需 `model_read`。它用同一配方查找名称唯一的组、量测和检查几何。无匹配或重名时拒绝选择。即使宿主允许写入，这个命令仍然只读。

另一个写命令 `formo.example.place_instances` 接收一件已有组件的 `source_id` 和 1 至 256 个绝对坐标 `origins_mm`。下面的命令创建[三根柱子](../examples/model/shared-columns.json)，再用第三根的 ID 通过插件放置两根。后一次写入只生成一个历史项，任一新位置无效时整批不落地。

```powershell
$created = & $cli run examples/model/shared-columns.json --output columns.fm | ConvertFrom-Json
$body = @{
    action = 'apply'
    arguments = @{
        source_id = $created.events[0].changes.created[2]
        origins_mm = @(@(0,0,6000), @(4000,0,6000))
    }
}
$body | ConvertTo-Json -Depth 6 -Compress |
    & $cli run --open columns.fm --plugin $guest --command formo.example.place_instances --output placed.fm
```

在 `arguments` 中增加 `"independent": true` 时，插件为每个新摆放生成一次 `instance` 和一次 `make_unique`，共用同一次提交。每批最多 128 个独立摆放，还需满足[复制预算](formo-api.md#从共享组件分离一件)。默认继续共享定义，最多 256 个摆放。只有 `model_read` 的命令不能返回这些写步骤。

第一个示例最后一条命令以已有快照启动持续的 MCP 服务。通过 `tools/list` 查看该入口已登记的工具。调用 `formo_model` 查询版本，再以 `base`、`action`、`arguments` 调用 `formo.example.wall`。默认 MCP 只读，允许验证和预览。只有明确要写入时才启用建模。若连接工作台，将 `--open wall-plugin.fm` 改为 `--workbench` 并从已授权的本机桥取得会话配置。绑定工作台的 CLI 和 MCP 仍按各自入口校验权限。桌面界面内直接安装和打开插件面板尚未交付。

## 插件作者的约定

- 使用 [示例清单](../rust/plugins/wall/Cargo.toml) 创建 `cdylib`。参数类型实现 `Deserialize` 和 `JsonSchema`，用 `deny_unknown_fields` 拦截拼错的参数。
- 实现 `Command`，声明名称、说明、开放入口和最小权限。通过 `export_plugin!` 导出清单与配方生成器。模块 ID 和命令名各最多 48 字节，按点分段，每段仅含 ASCII 字母、数字、下划线或连字符。一个清单内至多 32 个命令，名称不得重复。
- `plan` 只接收参数，并返回 `Recipe { unit, steps }` 或结构化错误。宿主决定文档、版本、操作和授权。插件不能通过配方直接发起撤销、重做或写入服务器文件。
- 所有命令都需 `model_read`。返回编辑步骤还需 `model_write`，新建材质、建层或改变活动层再需 `resource_write`。用 `assign_layer` 给单个对象分配已有可写层只需建模读写授权。声明只是权限上限。客户端请求、正在使用的宿主和工作台会话均可能进一步收窄权限。
- 显式指定一个 `--plugin`，不扫描或自动下载模块。宿主读取清单并检查入口和配方，SDK 对参数做类型反序列化。当前宿主不执行完整的通用 JSON Schema 解释，插件清单不能替代内核的尺寸、引用和权限检查。

### 运行时边界

ABI v1 使用 UTF-8 JSON，WASM 导出 `memory`、`formo_input_v1` 和 `formo_call_v1`。输入函数按字节数提供写入位置。调用结果的高 32 位是地址，低 32 位是字节数。宿主只传 `Describe` 或 `Plan`，响应限定为清单、配方或失败。没有文档指针、内部 Rust 内存布局或动态库 ABI 暴露给第三方。

[wasmi 宿主](../rust/formo_cli/src/guest.rs)拒绝导入，单次调用新建实例。模块不超过 8 MiB，JSON 输入及输出各不超过 1 MiB。每次调用最多 16 MiB 线性内存、1 个表、16384 个表元素、2000 万执行燃料。燃料约束插件解释执行，宿主自身的建模成本另由命令预算约束。命令失败、越权、运行时错误或不合法的响应不能提交已生成的部分步骤。

## 按旧功能推进

下表按[原宿主源码](../views/extension_api.py)核对业务需求。未实现的名称和交互仍由后续版本设计，不应据此调用尚未发布的接口。

| 能力与原入口 | Rust 现状 | 下一步与验收重点 |
|---|---|---|
| 工具、`setup`、命令和脚本 | 已有类型化命令、输入模式、CLI/MCP 注册、预览和原子提交 | 加入工具状态和取消事件。相同参数在工作台和无界面运行产生相同对象及历史 |
| 菜单、工具栏、面板、上下文菜单、对象树 | 尚未接入。原入口见 [218 至 385 行](../views/extension_api.py#L218) | 声明命令、可见条件和面板字段。宿主管理布局、快捷键冲突和可访问性 |
| 工作空间和多文档 | 原生一进程一文档，桥按已启用文档隔离 | 对照 [enter_workspace](../views/extension_api.py#L503) 和关闭事件。切换后旧回调不能写入新文档 |
| 视口绘制、图纸、世界转屏幕 | 已有 CPU 几何四视图。叠加层和标注另见 [386 至 433 行](../views/extension_api.py#L386) | 受限的绘制指令与投影批次。核对相机、单位、图纸比例和后端 |
| 捕捉、拾取、选择 | 支持按对象 ID 和几何方向查询。实时提供器未接入 | 对照 [434 至 475 行](../views/extension_api.py#L434)，按帧缓存候选、优先级、撤销和失效。删除仍需用户对具体动作确认 |
| 文件格式、导入导出 | 原生 CLI 可新建 FM，按请求导出 STEP | 对照 [add_file_opener](../views/extension_api.py#L476)。仅传宿主授权的数据流。格式转换先校验再提交，报告缺失字段和损失 |
| 文档数据、资源类型与资源包 | 已有材质与图层的查询、创建和引用 | 对照 [119 至 217 行](../views/extension_api.py#L119)。按插件命名空间隔离，资源去重，明确冲突策略，保证文件往返和历史回滚 |
| 文档变更与关闭 | 响应已有批次事件、变更 ID 和版本 | 对照 [147 至 170 行](../views/extension_api.py#L147)。增量订阅须处理断线、重开、切页与关闭，不复用过期引用 |

优先扩展共享的命令、资源和事件协议。若后续需要更丰富的跨组件调用，再按实测评估 WIT。当前没有引入第二个插件宿主、外部 CAD 会话或动态原生第三方插件。
