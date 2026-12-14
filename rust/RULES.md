# Port rules

Behavior the port must keep exactly, learned from corrections. Every agent prompt rust-anything writes includes these rules. Edit them by hand, or add one with `rust-anything rules --add`.

- 切换活动图层只影响此后绘制的新对象，已有面、边和组的图层归属在切换、撤销、重做和保存重开后均应保持不变。
- 全局材质编辑或重做中途失败时，恢复材质登记表及原有次序、所有已改的面、边和组的原属性及贴图引用，保留原撤销与重做位置。
- 批量删除边时，已经合并出来且仍在网格中的面必须按当前边界参与后续删除，撤销恢复删除前的网格，重做得到与首次删除一致的几何。
- 删除完全重合的面所共用的边时，保留的原面仍然是有效面，继续删相邻边时按实际边界删除它，撤销和重做都不得留下缺边的面。
- 工作台离屏文字预览后复制或剪切只能更新文档剪贴板，保留粘贴、撤销和重做，不向离屏 Qt 剪贴板发布对象，不改动窗口版的系统剪贴板行为。
- 进入和退出带变换的共享组件时，面边与独立边在世界和局部坐标间转换后仍保留原图层，撤销、重做和保存重开也要保留。
