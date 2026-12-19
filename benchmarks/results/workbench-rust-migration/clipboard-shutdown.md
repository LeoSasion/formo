# 工作台服务的离屏剪贴板与进程退出

在 Windows 上用 `QT_QPA_PLATFORM=offscreen` 启动本机 `WorkbenchServer`。浏览器、桌面界面和物理剪贴板均未参与。每个子进程使用同一台服务依次处理实际 HTTP 请求。每次运行结束都等待进程返回。

| 输入 | 原版 A | 迁移中 E133c、末版 N143k |
|---|---|---|
| 只复制矩形 | 正常 | 正常 |
| 只预览“庭院”文字并绘制矩形 | 正常 | 正常 |
| 预览文字，再复制矩形 | 服务已关闭，退出码 0xC0000005 | 同左 |
| 同上，退出前按测试环境释放离屏剪贴板 | 正常 | 正常 |

带复制的场景还请求粘贴预览、放置副本，并撤销和重做。预览返回四条边，三个编辑回复的三角形数分别为 4、2、4。HTTP 请求成功和服务关闭都早于进程退出异常。

[字体后端](../../../scripts/workbench_solid_text.py)首次请求可用字体时会创建离屏应用。文档内复制通过 [ClipboardMixin](../../../views/viewport/clipboard.py) 调用 [publish](../../../formats/clip.py)，如果应用已创建，Qt 剪贴板会持有 Python 对象 `ClipMime`。对照组按[测试清理](../../../tests/conftest.py)在退出前调用 `clip.flush()` 并清空隔离进程中的测试剪贴板。所有进程都限制为离屏平台。

证据包中 `clipboard_shutdown.py` 用于定位这条路径。`reports/clipboard-before.jsonl` 和 `reports/clipboard-end.jsonl` 逐进程保留服务结束、剪贴板持有状态和真实退出码。只需查看原始记录即可核对，重新运行复现程序可能触发原版进程异常。此问题与粘贴后的选择顺序无关。
