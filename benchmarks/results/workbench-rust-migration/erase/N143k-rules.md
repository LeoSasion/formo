# Port rules

Behavior the port must keep exactly, learned from corrections. Every agent prompt rust-anything writes includes these rules. Edit them by hand, or add one with `rust-anything rules --add`.

- 切换活动图层只影响此后绘制的新对象，已有面、边和组的图层归属在切换、撤销、重做和保存重开后均应保持不变。
- 全局材质编辑或重做中途失败时，恢复材质登记表及原有次序、所有已改的面、边和组的原属性及贴图引用，保留原撤销与重做位置。
