// SPDX-License-Identifier: GPL-3.0-or-later
//! The desktop owner of native FM documents. UI snapshots are disposable
//! presentation state. Commands, object IDs, recovery and undo all refer to
//! the same formo_core document, independent of the service transport.
use crate::{
    api::{Layer, Material, Object, OutlinerGroup, Snapshot},
    viewport::RenderScene,
};
use formo_api::{DEFAULT_LAYER, EventEntry, EventSource, Failure, Request};
use formo_core::model::{Access, Document, RequestControl, display::DrawingLimits};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

#[derive(Clone, Default)]
pub(crate) struct Projects(Arc<Mutex<HashMap<String, Project>>>);

pub(crate) struct PullProbe {
    pub normal: [f32; 3],
    pub stop: Option<formo_api::PullStop>,
    pub levels: Vec<formo_api::PullLevel>,
}

pub(crate) enum Job {
    New,
    Open {
        name: String,
        bytes: Vec<u8>,
    },
    Refresh(String),
    Command {
        session: String,
        request: Request,
    },
    CutFace {
        session: String,
        base: String,
        id: String,
        // Ordered visible stroke, not a set of face candidates.
        faces: Vec<usize>,
        ends: [([f32; 3], formo_api::SnapFeature); 2],
    },
    ConfirmedRemoval {
        session: String,
        base: String,
        ids: Vec<String>,
    },
}

struct Project {
    name: String,
    source: Option<crate::api::FileStamp>,
    document: Document,
    home: views::Home,
    // One observed editor result, never a grant or a copy of the mesh.
    last_edit: Option<(String, formo_api::MeshHandle)>,
}

// The current workbench uses flat pick and draw buffers. Count occurrences,
// not just unique definitions or compressed file bytes, before expanding them.
const DISPLAY_LIMITS: DrawingLimits = DrawingLimits {
    placements: 50_000,
    triangles: 300_000,
    edges: 450_000,
};

pub(crate) mod building;
mod commands;
mod views;
pub(crate) use commands::{command, measurement};
pub(crate) use views::Capture;
fn failure(error: Failure) -> String {
    match error.code.as_str() {
        "offset" | "offset_corner" => return "偏移后轮廓坍缩、分裂或出现不支持的尖角，请调整距离。".into(),
        "offset_scope" => return "请选择单独的平面轮廓。".into(),
        "pull_scope" => return "请选择独立面、共面分区或可继续推拉的顶面、凹底。".into(),
        "pull_contact" => return "推拉路径遇到其他边面。请减小距离，或恰好推至同一物体的平行背面。".into(),
        "hidden" => return "所选操作需要的面已隐藏，请先显示后再试。".into(),
        "opening_scope" => return "请选择能对应到平行背面的矩形内面或洞边。参数墙请在编辑面板修改洞口。".into(),
        "opening_size" => return "请让矩形位于面内或仅沿一条外边接合，宽高和其他边距都须大于 0.1 毫米。".into(),
        "boundary_depth" => return "贴边分区须一次推到背面，请输入提示的贯通距离。".into(),
        "opening_exists" => return "请先推穿已有的内面，再画下一个矩形。".into(),
        "opening_gap" => return "窗洞之间须留出大于 0.1 毫米的净距，请调整尺寸或位置。".into(),
        "pull_depth" => return "请推至背面，或让凹进深度和剩余厚度都大于 0.1 毫米。".into(),
        "object_in_use" => return "尺寸或插件记录仍引用所选构件，原文档未变。".into(),
        "protected_record" => return "工程含未声明对象引用的插件数据，无法安全改变对象或路径。".into(),
        "protected_curve" => return "此次操作可能改变圆柱的曲线编号，原文档未变。".into(),
        "dimension_span" => return "此方向没有贯穿构件的完整边。请换一个世界轴。".into(),
        "profile_planes" => return "请保留洞口类型和边界顺序。窗洞底高须大于零，门洞底部与地面齐平。".into(),
        "dimension" => return "请检查标注端点和偏距，避免与测量边重合。".into(),
        "dimension_precision" => return "当前坐标无法将标注误差控制在 0.05 毫米以内。请使用更近的局部原点。".into(),
        "dimension_limit" => return "标注数量或展开后的标注文字超过独立版显示上限。原文件未变。".into(),
        "unsupported_document" => return "独立版无法无损读取此 FM 文件。请检查文件是否完整，或使用支持该内容的版本。".into(),
        "fm_size" => return "工程重新编码后会超过 64 MiB，未更改当前文档或原文件。".into(),
        "fm_view_size" => return "独立桌面版需在 64 MiB 内为相机与分屏预留 16 KiB。当前文档和原文件未变。".into(),
        "display_limit" => return "展开实例后超过独立版显示上限（5 万个摆放、30 万个三角面或 45 万条边）。原文档未变。".into(),
        "display_precision" => return "几何离原点过远，视口顶点误差将达到 0.05 毫米。请使用更近的局部原点。原文档未变。".into(),
        "display" => return "无法完整显示该几何，原文档未变。".into(),
        _ => {}
    }
    let step = error
        .step
        .map_or_else(String::new, |i| format!(" · 第 {} 步", i + 1));
    format!("{}{} · {}", error.code, step, error.message)
}

impl Projects {
    #[cfg(any(test, all(feature = "standalone", feature = "qa-benchmark")))]
    pub(crate) fn while_busy(&self, work: impl FnOnce()) {
        let _guard = self.lock().unwrap();
        work();
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, Project>>, String> {
        self.0
            .lock()
            .map_err(|_| "原生文档不可用，请从最近的保存恢复。".to_owned())
    }

    /// One optional hint on the first pick. Never wait behind a save or
    /// feed an entire mesh to the viewport to find reference faces.
    pub(crate) fn pull_probe(
        &self,
        session: &str,
        revision: &str,
        id: &str,
        face: usize,
    ) -> Option<PullProbe> {
        use formo_api::{Action, Outcome, Step, Target};
        let mut projects = self.0.try_lock().ok()?;
        let project = projects.get_mut(session)?;
        let mut request = Request::new(Action::Query);
        request.base = Some(revision.into());
        request.steps.push(Step::PullTarget {
            target: Target::Id { id: id.into() },
            face,
            axis_only: false,
            expected: None,
        });
        let reply = project.document.execute(Access::READ, request);
        let [Outcome::PullTarget { handle, axis, stop, levels, .. }]: [Outcome; 1] =
            reply.results.try_into().ok()?
        else {
            return None;
        };
        project.last_edit = Some((reply.revision, handle));
        Some(PullProbe { normal: axis.map(|v| v as f32), stop, levels })
    }

    pub(crate) fn run(&self, job: Job) -> Result<Snapshot, String> {
        let (name, mut document, source) = match job {
            Job::New => (String::from("未命名.fm"), Document::default(), None),
            Job::Open { name, bytes } => (
                name,
                Document::from_fm(&bytes).map_err(failure)?,
                Some(crate::api::FileStamp::of(&bytes)),
            ),
            Job::Refresh(id) => {
                return self
                    .lock()?
                    .get(&id)
                    .ok_or("文档已关闭")?
                    .snapshot(Vec::new());
            }
            Job::Command { session, request } => {
                // Only a user history action can reapply a previously
                // confirmed removal. Recipes and guest grants remain separate.
                let remove = request.action == formo_api::Action::Redo;
                return self.run_editor_request(session, request, remove);
            }
            Job::CutFace {
                session,
                base,
                id,
                faces,
                ends,
            } => {
                // Read and write are bound to the same revision even if a
                // recipe commits between the two calls.
                let request = commands::cut_request(self, &session, base, id, &faces, ends)?;
                return self.run_editor_request(session, request, false);
            }
            Job::ConfirmedRemoval { session, base, ids } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.steps.push(formo_api::Step::RemoveObjects { ids });
                return self.run_editor_request(session, request, true);
            }
        };
        // Do not install a partial project on a rejected file or failed projection.
        document.bind_drawing(DISPLAY_LIMITS).map_err(failure)?;
        let home = views::Home::read(document.file_view())?;
        let project = Project {
            name,
            source,
            document,
            home,
            last_edit: None,
        };
        let snapshot = project.snapshot(Vec::new())?;
        self.lock()?.insert(snapshot.session.clone(), project);
        Ok(snapshot)
    }

    fn run_editor_request(
        &self,
        session: String,
        mut request: Request,
        remove: bool,
    ) -> Result<Snapshot, String> {
        let mut projects = self.lock()?;
        let project = projects.get_mut(&session).ok_or("文档已关闭")?;
        let local = commands::bind_local(project, &mut request)?;
        let extending = matches!(
            request.steps.as_slice(),
            [formo_api::Step::EditTopology {
                edit: formo_api::TopologyEdit::ExtendPath { .. },
                ..
            }]
        );
        let regroup = matches!(
            request.steps.as_slice(),
            [formo_api::Step::GroupObjects { .. } | formo_api::Step::Ungroup { .. }]
        );
        let history = matches!(
            request.action,
            formo_api::Action::Undo | formo_api::Action::Redo
        );
        let reply = project.execute(
            request,
            Access {
                remove,
                ..Access::OWNER
            },
            None,
            &RequestControl::default(),
        );
        if let Some(error) = reply.error {
            if local {
                match error.code.as_str() {
                    "precision" => {
                        return Err("该点超出建模精度，请将局部原点移近轮廓。".into());
                    }
                    "size" if extending => {
                        return Err("折线端点与已有顶点过近，请换个位置或点击起点闭合。".into());
                    }
                    "size" => return Err("请给出大于 0.1 毫米的有效距离。".into()),
                    "layer" => return Err("请先检查面和边使用的图层是否可见且未锁定。".into()),
                    "path" => return Err("请选择按绘制顺序相连的开放折线。".into()),
                    "crossing" => {
                        return Err("分割线与已有边接触，无法可靠合并。请避开隐藏边、其他面边和重叠段。".into());
                    }
                    "opening_controls" => {
                        return Err("此处切开后将无法继续推拉洞口或移动洞边，请避开洞口侧面和边界。".into());
                    }
                    "diagonal" => {
                        return Err("分割线必须在面内，不能穿孔、越界或沿用已有边。".into());
                    }
                    "edge" => return Err("请在同一面的外轮廓上选择两个不同的边。".into()),
                    "non_planar" => return Err("无法成面，请使折线各点处于同一平面。".into()),
                    "polygon" | "hole" | "holes" => {
                        return Err("请检查轮廓，避免自交或与孔洞相交、重合。".into());
                    }
                    _ => {}
                }
            }
            if regroup && error.code == "precision" {
                return Err("解组会使构件位置超出精度限制，请先移近原点。".into());
            }
            if regroup {
                match error.code.as_str() {
                    "placement" => {
                        return Err("只能编组独立单件，或解开不含自有几何和组件的单层组。".into());
                    }
                    "locked" | "layer" => {
                        return Err("请检查组、子件和图层是否可见且未锁定。".into());
                    }
                    _ => {}
                }
            }
            if remove {
                match error.code.as_str() {
                    "definition_conflict" => {
                        return Err("其他实例仍使用所选定义。请选取副本或先将实例独立。".into());
                    }
                    "placement" => {
                        return Err("只支持删除顶层单件，不能直接删除装配或子件。".into());
                    }
                    "locked" | "layer" => {
                        return Err("选区含隐藏、锁定或受保护的构件或图层，未删除任何对象。".into());
                    }
                    "conflict" => return Err("文档已更改，请重新核对选区。".into()),
                    _ => {}
                }
            }
            return Err(failure(error));
        }
        let changes = reply.events.first().map(|event| event.changes.as_ref());
        if local
            && let [formo_api::Outcome::TopologyChanged { handle, .. }] = reply.results.as_slice()
        {
            project.last_edit = Some((reply.revision.clone(), handle.clone()));
        }
        let selection = changes.map_or_else(Vec::new, |c| {
            if local
                || c.reparented
                    .as_ref()
                    .is_some_and(|parent| parent.after.is_none())
            {
                c.updated.clone()
            } else {
                c.created.clone()
            }
        });
        let mut snapshot = project.snapshot(selection)?;
        if history && changes.is_some_and(|c| c.reparented.is_some()) {
            snapshot.outliner_selection = Some(snapshot.selection.clone());
        }
        Ok(snapshot)
    }

    /// Recipe workers never hold this lock while executing guest code.
    /// The session is the open document ID, fresh even on reopening the same FM.
    pub(crate) fn execute<T>(
        &self,
        session: &str,
        request: Request,
        command: Option<&str>,
        control: &RequestControl,
        authorize: impl FnOnce() -> Result<(Access, T), Failure>,
    ) -> Result<formo_api::Reply, Failure> {
        control.check()?;
        let mut projects = self.lock().map_err(|e| Failure::new("workbench", &e))?;
        let project = projects
            .get_mut(session)
            .ok_or_else(|| Failure::new("closed", "The bound document is closed."))?;
        // Waiting for a save must not keep an old plugin grant alive. No
        // guest code runs under this lock. The permit covers publication.
        control.check()?;
        let (access, _permit) = authorize()?;
        Ok(project.execute(request, access, command, control))
    }

    pub(crate) fn save(
        &self,
        session: &str,
        revision: &str,
        capture: Option<&Capture>,
    ) -> Result<Vec<u8>, String> {
        let projects = self.lock()?;
        let project = projects.get(session).ok_or("文档已关闭")?;
        if project.document.status().revision != revision {
            return Err("保存时文档已更新，请刷新后重试。".into());
        }
        let mut bytes = Vec::new();
        let original = project.document.file_view();
        let current = capture.map(|v| v.encode(original)).transpose()?;
        project
            .document
            .write_fm_with_view(&mut bytes, current.as_ref().unwrap_or(original))
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::FileTooLarge => {
                    "文件超过当前原生 FM 读取上限 64 MiB，未覆盖原文件。".into()
                }
                _ => e.to_string(),
            })?;
        Ok(bytes)
    }

    pub(crate) fn source(&self, session: &str) -> Option<crate::api::FileStamp> {
        self.lock().ok()?.get(session)?.source
    }

    pub(crate) fn saved(&self, session: &str, stamp: Option<crate::api::FileStamp>) {
        if let Ok(mut projects) = self.lock()
            && let Some(project) = projects.get_mut(session)
        {
            project.source = stamp;
        }
    }

    pub(crate) fn close(&self, session: &str) {
        if let Ok(mut projects) = self.lock() {
            projects.remove(session);
        }
    }
}

#[cfg(test)]
mod tests;

impl Project {
    fn execute(
        &mut self,
        request: Request,
        access: Access,
        command: Option<&str>,
        control: &RequestControl,
    ) -> formo_api::Reply {
        let reply = self.document.execute_from(
            access,
            request,
            control,
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: command.map(str::to_owned),
            },
        );
        if !reply.events.is_empty() {
            self.last_edit = None;
        }
        reply
    }

    fn snapshot(&self, selection: Vec<String>) -> Result<Snapshot, String> {
        let status = self.document.status();
        let drawing = self.document.window_drawing().map_err(failure)?;
        let units = crate::app::units::UnitsSnapshot::from_native(drawing.units)?;
        let dimensions = units.dimension_format(drawing.dimension_style)?;
        let mut snapshot = Snapshot {
            units,
            views_home: self.home.layout.clone(),
            session: status.document_id.clone(),
            document_id: Some(status.document_id),
            revision: Some(status.revision),
            name: self.name.clone(),
            history_state: drawing.history.state,
            can_undo: drawing.history.can_undo,
            can_redo: drawing.history.can_redo,
            selected: selection.first().cloned(),
            selection,
            layers: drawing
                .layers
                .iter()
                .map(|l| Layer {
                    name: l.name.clone(),
                    visible: l.visible,
                    locked: l.locked,
                    rgba: None,
                    custom_color: false,
                    drafting: Default::default(),
                })
                .collect(),
            active_layer: drawing.active_layer.into(),
            materials: drawing
                .materials
                .iter()
                .map(|m| Material {
                    name: m.name.to_owned(),
                    color: m.color,
                    texture: None,
                })
                .collect(),
            ..Default::default()
        };
        let mut objects = Vec::new();
        let mut groups = Vec::with_capacity(drawing.items.len());
        for item in &drawing.items {
            let obj = item.object;
            let layer = obj.layer.as_deref().unwrap_or(DEFAULT_LAYER);
            groups.push(OutlinerGroup {
                id: obj.id.clone(),
                name: obj.name.clone(),
                parent: item.parent.map(String::from),
                depth: item.depth,
                hidden: obj.hidden,
                locked: obj.locked,
                component: item.component,
                painted: obj.material.is_some(),
                billboard: false,
                solid_text: false,
                layer: layer.into(),
                material: obj.material.clone(),
            });
            if item.parent.is_none() {
                let leaf = item
                    .definition
                    .filter(|_| obj.child_count == 0)
                    .map(|i| &drawing.definitions[i]);
                objects.push(Object {
                    placement: leaf
                        .filter(|_| !item.component && item.editable && item.visible)
                        .map(|_| item.world.clone()),
                    local_height_mm: leaf
                        .and_then(|d| d.local_height)
                        .map(|z| z / formo_api::Unit::Mm.metres()),
                    wall: leaf
                        .filter(|_| !item.component && item.editable)
                        .and_then(|d| building::Wall::read(d, &item.world))
                        .map(Box::new),
                    profile_axis: item
                        .definition
                        .filter(|&i| {
                            obj.child_count == 0
                                && !item.component
                                && drawing.definitions[i].profile
                        })
                        .map(|_| item.world.frame.apply([0., 0., 1.])),
                    id: obj.id.clone(),
                    name: obj.name.clone(),
                    kind: "group".into(),
                    material: obj.material.clone(),
                    bounds: item.bounds.map(|bb| bb.map(|p| p.map(|c| c as f32))),
                    scale: None,
                    texture_sides: [false; 2],
                    depth: 0,
                    layer: layer.into(),
                    hidden: !item.visible,
                    locked: obj.locked,
                    editable: item.editable,
                });
            }
        }
        let mut scene = RenderScene::from_native(&drawing, &dimensions);
        scene.camera_home = self.home.camera;
        snapshot.mesh = Some(scene);
        snapshot.objects = Some(objects);
        snapshot.outliner_groups = Some(groups);
        Ok(snapshot)
    }
}
