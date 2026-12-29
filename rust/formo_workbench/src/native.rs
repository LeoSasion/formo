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

pub(crate) struct InsertFigure {
    pub(crate) base: [f64; 3],
    pub(crate) size: [f32; 2],
    pub(crate) tile: Arc<formo_core::model::textures::Tile>,
}

pub(crate) struct ModelPreview {
    pub(crate) figures: Vec<InsertFigure>,
    pub(crate) live: Option<(String, String)>,
    pub(crate) clip: Arc<formo_core::model::GeometryClip>,
    pub(crate) mesh: Vec<[[f32; 3]; 2]>,
}

#[derive(Clone, Default)]
pub(crate) struct Projects {
    documents: Arc<Mutex<HashMap<String, Project>>>,
    settings: Arc<Mutex<HostSettings>>,
}

#[derive(Default)]
struct HostSettings {
    group_display: crate::app::GroupPreferences,
    undo_steps: Option<u16>,
    new_document_units: Option<formo_api::DocumentUnits>,
    figure: crate::app::scale_figure::Defaults,
}

impl Projects {
    pub(crate) fn set_new_document_units(&self, units: Option<formo_api::DocumentUnits>) {
        self.settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .new_document_units = units;
    }

    pub(crate) fn new_document_units(&self) -> Option<formo_api::DocumentUnits> {
        self.settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .new_document_units
            .clone()
    }

    pub(crate) fn set_figure(&self, value: crate::app::scale_figure::Defaults) {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).figure = value;
    }

    pub(crate) fn figure(&self) -> crate::app::scale_figure::Defaults {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).figure.clone()
    }

    pub(crate) fn set_group_display(&self, prefs: crate::app::GroupPreferences) {
        self.settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .group_display = prefs;
    }

    pub(crate) fn set_undo_steps(&self, steps: u16) -> Result<(), String> {
        // Use the same lock order as installation and refresh. A project being
        // opened concurrently must observe the change before its first edit.
        let mut documents = self.lock()?;
        self.settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .undo_steps = Some(steps);
        for project in documents.values_mut() {
            project.document.set_undo_limit(steps);
        }
        Ok(())
    }
}

pub(crate) struct PullProbe {
    pub normal: [f32; 3],
    pub stop: Option<formo_api::PullStop>,
    pub levels: Vec<formo_api::PullLevel>,
}

pub(crate) enum CapturePurpose {
    Clipboard,
    MemberCopy,
}

pub(crate) enum ClipMotion {
    Translate(Vec<[f64; 3]>),
    Rotate {
        axis: [f64; 3],
        pivot: [f64; 3],
        degrees: Vec<f64>,
    },
}

#[derive(Clone, Default)]
pub(crate) struct ReviewedRows {
    pub guides: Vec<usize>,
    pub dimensions: Vec<usize>,
    pub labels: Vec<usize>,
}

pub(crate) enum LayerSelection {
    Entities { geometry: formo_core::model::CopiedSelection, rows: ReviewedRows },
    Pictures(Vec<String>),
    Plane(u64),
}

pub(crate) enum RetainedRows {
    Regroup(ReviewedRows),
    GroupParts {
        path: Vec<String>,
        rows: Option<ReviewedRows>,
        hits: crate::api::SelectionHits,
    },
    Unique { geometry: formo_core::model::CopiedSelection, rows: ReviewedRows },
    UniqueMember { path: Vec<String>, geometry: formo_core::model::CopiedSelection },
    Ungroup {
        path: Vec<String>,
        geometry: formo_core::model::CopiedSelection,
        hits: crate::api::SelectionHits,
    },
    Lock {
        path: Vec<String>,
        geometry: formo_core::model::CopiedSelection,
        hits: crate::api::SelectionHits,
    },
    Copy { dimensions: Vec<usize>, labels: Vec<usize> },
    Rotation { dimensions: Vec<usize>, labels: Vec<usize> },
}

pub(crate) enum ReviewedExtras {
    Remove(ReviewedRows),
    KeepForCut(ReviewedRows),
    // Keep the original vertices for undo. Only the reviewed edges and faces are cut.
    CutCoveredCorners { hits: crate::api::SelectionHits },
    // Only these complete direct members have redundant selected corners.
    // A separate point on another member keeps its ordinary erase semantics.
    RemoveMemberCorners {
        complete: Vec<String>,
        hits: crate::api::SelectionHits,
    },
}

pub(crate) enum Job {
    New,
    Open {
        name: String,
        bytes: Vec<u8>,
    },
    Refresh(String),
    PlaceDefinition {
        session: String,
        base: String,
        id: String,
        starter: Option<&'static str>,
        origin: [f64; 3],
    },
    SplitParts {
        reviewed: Vec<String>,
        session: String,
        base: String,
        id: String,
        chinese: bool,
    },
    ImportLayerTemplate {
        session: String,
        base: String,
        text: String,
        chinese: bool,
    },
    AssignSelectionLayer {
        session: String,
        base: String,
        path: Vec<String>,
        selection: LayerSelection,
        layer: String,
        create: bool,
        chinese: bool,
    },
    ReplaceComponents {
        session: String,
        base: String,
        ids: Vec<String>,
        selection: Option<Box<crate::api::HistorySelection>>,
        source: String,
        chinese: bool,
    },
    PasteGeometry {
        inserted_source: Option<(String, String)>,
        session: String,
        base: String,
        path: Vec<String>,
        clip: Arc<formo_core::model::GeometryClip>,
        motion: ClipMotion,
        replacement: Option<(String, usize)>,
    },
    PartAction {
        session: String,
        base: String,
        from: Vec<String>,
        parent: String,
        part: Option<String>,
        visible: Option<bool>,
        chinese: bool,
    },
    SelectInstances {
        session: String,
        base: String,
        from: Vec<String>,
        to: Vec<String>,
        ids: Vec<String>,
        elsewhere: usize,
        chinese: bool,
    },
    ChangeScope {
        session: String,
        base: String,
        from: Vec<String>,
        to: Vec<String>,
    },
    ReviseProfile {
        session: String,
        path: Vec<String>,
        base: String,
        value: formo_core::model::ProfileValue,
    },
    EditWithRetainedRows {
        session: String,
        request: Request,
        rows: RetainedRows,
    },
    ScopedCommand {
        session: String,
        path: Vec<String>,
        request: Request,
    },
    Command {
        session: String,
        request: Request,
    },
    Dimension {
        session: String,
        base: String,
        ids: [String; 2],
        vertices: [usize; 2],
        axis: Option<formo_api::Axis>,
        offset: [f64; 3],
    },
    CutFace {
        path: Vec<String>,
        session: String,
        base: String,
        id: String,
        // Ordered visible stroke, not a set of face candidates.
        faces: Vec<usize>,
        ends: [([f32; 3], formo_api::SnapFeature); 2],
    },
    ConfirmedLineRemoval {
        session: String,
        base: String,
        name: String,
        layers: Vec<String>,
    },
    ReleasePicture { session: String, base: String, id: String },
    ConfirmedImageRemoval {
        session: String,
        base: String,
        materials: Vec<String>,
        unlock: bool,
    },
    ConfirmedImageExplosion {
        session: String,
        base: String,
        materials: Vec<String>,
    },
    ConfirmedTextureRemoval {
        session: String,
        base: String,
        name: String,
    },
    ConfirmedArray {
        session: String,
        path: Vec<String>,
        first: String,
        count: usize,
        request: Request,
    },
    ConfirmedGuides {
        session: String,
        base: String,
        indices: Vec<usize>,
    },
    ConfirmedEmptyGroup {
        whole: Vec<String>,
        instances: Vec<String>,
        session: String,
        base: String,
        path: Vec<String>,
        parts: std::collections::BTreeMap<String, Vec<formo_api::Element>>,
    },
    ConfirmedErase {
        reviewed: Option<Vec<String>>,
        path: Vec<String>,
        session: String,
        base: String,
        whole: Vec<String>,
        extras: ReviewedExtras,
        parts: std::collections::BTreeMap<String, Vec<formo_api::Element>>,
    },
    ReplaceLetters {
        session: String,
        base: String,
        id: String,
        settings: formo_api::TextSettings,
        glyphs: Vec<formo_api::TextGlyph>,
    },
    ConfirmedDimensions {
        session: String,
        base: String,
        indices: Vec<usize>,
    },
    ConfirmedLabel {
        session: String,
        base: String,
        indices: Vec<usize>,
    },
    ConfirmedRoute {
        session: String,
        base: String,
        id: String,
        profile: bool,
    },
    ConfirmedWatermark {
        session: String,
        base: String,
        path: Vec<String>,
        pane: usize,
        id: String,
    },
    ConfirmedLayerRemoval {
        session: String,
        document: String,
        base: String,
        name: String,
        into: String,
        redo: bool,
        chinese: bool,
    },
    ConfirmedLayerFolder {
        session: String,
        base: String,
        name: String,
    },
    ConfirmedScene {
        session: String,
        base: String,
        edit: formo_api::SceneEdit,
    },
    ConfirmedSection {
        session: String,
        base: String,
        id: u64,
    },
    ConfirmedSolid {
        session: String,
        base: String,
        operation: formo_api::SolidOperation,
        ids: Vec<String>,
    },
    ConfirmedRemoval {
        instances: Vec<String>,
        session: String,
        base: String,
        ids: Vec<String>,
    },
}

struct StoredHits {
    revision: String,
    hits: crate::api::SelectionHits,
    retain_loose: bool,
}

struct Project {
    settings: Arc<Mutex<HostSettings>>,
    name: String,
    source: Option<crate::api::FileStamp>,
    document: Document,
    home: views::Home,
    // One observed editor result, never a grant or a copy of the mesh.
    last_edit: Option<(String, formo_api::MeshHandle)>,
    // Pointer locations only. The document supplies the actual restored
    // selection and validates its parent and the original revision.
    selection_hits: std::collections::VecDeque<StoredHits>,
    scope: scope::Scope,
    // The document tracks committed definitions. Match pending previews by clip identity.
    pending_starters: Vec<(&'static str, std::sync::Weak<formo_core::model::GeometryClip>)>,
}

// The current workbench uses flat pick and draw buffers. Count occurrences,
// not just unique definitions or compressed file bytes, before expanding them.
const DISPLAY_LIMITS: DrawingLimits = DrawingLimits {
    placements: 50_000,
    triangles: 300_000,
    edges: 450_000,
};

pub(crate) mod building;
pub(crate) mod calculation;
mod commands;
pub(crate) mod scope;
mod views;
pub(crate) use commands::{array_factors, command, measurement, rectangle};
pub(crate) use views::Capture;
impl Snapshot {
    fn track_added_guides(&mut self, results: &[formo_api::Outcome]) {
        // Copies append after any confirmed array withdrawal. Use document
        // indices, which also count hidden rows omitted from the viewport.
        let count = results
            .iter()
            .filter(|r| matches!(r, formo_api::Outcome::GuideAdded { .. }))
            .count();
        if let Some(start) = self.added_guides.end.checked_sub(count) {
            self.added_guides.start = start;
        }
    }
}

fn removal_failure(error: Failure) -> String {
    match error.code.as_str() {
        "definition_conflict" => "其他实例仍使用所选定义。请选取副本或先将实例独立。".into(),
        "placement" => "请选择顶层单件或仅含独立可编辑网格的普通组。".into(),
        "locked" | "layer" => "选区含隐藏、锁定或受保护的构件或图层，未删除任何对象。".into(),
        "conflict" => "文档已更改，请重新核对选区。".into(),
        _ => failure(error),
    }
}

fn split_failure(error: Failure, chinese: bool) -> String {
    if !chinese {
        return error.message;
    }
    match error.code.as_str() {
        "one_piece" => "此对象没有可独立拆出的零件。".into(),
        "scope" => "请选中独立的顶层网格或仅含独立网格的普通组。".into(),
        "dimension_in_use" => "选区有绑定尺寸，无法安全拆分。".into(),
        "locked" => "请检查隐藏面、受保护的几何和锁定图层。".into(),
        "protected" => "请保留原成员的场景可见性、图层和编辑控制。".into(),
        "curve" => "请保留完整曲线，不能跨零件拆分。".into(),
        "seam" => "无法确认这些表面能原位组成一个闭合零件。".into(),
        "permission" | "conflict" => "请重新选择组并确认要替换的成员。".into(),
        _ => failure(error),
    }
}

fn failure(error: Failure) -> String {
    match error.code.as_str() {
        "dimension_style" => return "请检查尺寸样式的单位、精度、端点、字号和基线行距。".into(),
        "document_units" => return "请按 Ctrl+U 选择支持的文档单位和精度。".into(),
        "project_brick_locked" => return "同类图层中有受影响的隐藏层或锁定层。请先显示并解锁，再应用到整个项目。".into(),
        "layer_bricks" => return "两个项目中同类砖的尺寸不同。请核对图层自定义尺寸和项目默认值。".into(),
        "legacy_insert" => return "无法完整保留旧模型中的几何、图片附件或引用，未插入任何内容。".into(),
        "model_lettering" => return "模型还包含其他对象。请单独复制立体字组，粘贴到目标项目顶层。".into(),
        "model_terrain" => return "无法把地形嵌入外组。请单独复制未绑定测量点或纵断面的地形，粘贴到目标项目顶层。".into(),
        "model_size" => return "除初始人物外，源模型需要有 1 至 255 个顶层对象。".into(),
        "protected_model" => return "请保留原项目中的尺寸、文字、参考底图及关联数据，当前无法整组插入。".into(),
        "material_conflict" => return "两个项目中的材质、贴图和实际尺寸需要一致，请核对后再粘贴。".into(),
        "rotation_connected" => return "无法安全转动相邻面。请先分割受影响的面，沿共边转动，或三击选整个连通片。".into(),
        "move_contact" => return "移动或旋转范围内有其他几何，请调整选区、基点或距离。".into(),
        "offset" | "offset_corner" => return "偏移后轮廓坍缩、分裂或出现不支持的尖角，请调整距离。".into(),
        "shear" => return "这组倍率会使旋转过的成员发生剪切。请沿相关方向使用相同倍率。".into(),
        "offset_scope" => return "请选择单独的平面轮廓。".into(),
        "pull_scope" => return "请选择可推拉的高亮面。继续推拉已有面时请关闭保留底面。".into(),
        "empty_group" => return "请保留至少一个成员。如需删除整个组，请退出编辑后单独选择并确认。".into(),
        "member_contact" => return "副本可能接触组内其他网格。请调整位置或间距，原几何保持不变。".into(),
        "join_conflict" => return "相接处有重叠、穿面或属性冲突，未合并。需要独立建模时请先选中物体按 Ctrl+G 编组。".into(),
        "pull_contact" => return "推拉路径遇到其他边面。请减小距离，或恰好推至同一物体的平行背面。".into(),
        "hidden" => return "所选操作需要的面已隐藏，请先显示后再试。".into(),
        "parametric_detach" => return "局部拆分或删除会破坏参数实体的尺寸编辑能力。请选中整件后再操作。".into(),
        "parametric_wall" => return "反转面会使参数墙失去尺寸编辑能力。请取消选择参数墙上的面后再试。".into(),
        "opening_scope" => return "请选择能对应到平行背面的矩形内面或洞边。参数墙请在编辑面板修改洞口。".into(),
        "opening_size" => return "请让矩形位于面内或仅沿一条外边接合，宽高和其他边距都须大于 0.1 毫米。".into(),
        "circle" => return "请在可见面内画完整的圆，确认背面没有遮挡，并按提示的深度一次推穿。".into(),
        "boundary_depth" => return "贴边分区须一次推到背面，请输入提示的贯通距离。".into(),
        "opening_exists" => return "请先推穿已有的内面，再画下一个矩形。".into(),
        "opening_gap" => return "窗洞之间须留出大于 0.1 毫米的净距，请调整尺寸或位置。".into(),
        "pull_depth" => return "请减小推拉距离，保留大于 0.1 毫米的厚度。只有支持贯通的分区可推至背面。".into(),
        "duplicate_id" => return "对象 ID 重复，无法确定目标。原文档未变。".into(),
        "object_in_use" => return "尺寸或插件记录仍引用所选构件，原文档未变。".into(),
        "protected_record" => return "工程含未声明对象引用的插件数据，无法安全改变对象或路径。".into(),
        "protected_curve" => return "此次操作可能改变已有曲线编号，原文档未变。".into(),
        "curve_selection" => return "请选中完整曲线。单击任一弧段即可选中整条弧。".into(),
        "arc_pull" => return "请点选完整弧边围成的平面或它的顶面，保留原弧和整排侧面。".into(),
        "arc_partition" => return "请从可见面的外边画到外边。只穿过相连的共面分区各一次，并避开洞口。".into(),
        "wire_capacity" => return "此网格已达到 255 条独立曲线的上限。".into(),
        "wire_endpoint" => return "请保留完整连续的曲线，避免重叠或折回。".into(),
        "wire_motion" => return "请选中完整曲线再移动，避免拉弯弧段。若已选全，请缩短移动距离。".into(),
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
        self.documents
            .lock()
            .map_err(|_| "原生文档不可用，请从最近的保存恢复。".to_owned())
    }

    pub(crate) fn brick_preview(
        &self,
        session: &str,
        revision: &str,
        layer: &str,
        draft: formo_api::LayerHatch,
        denominator: u16,
    ) -> Result<Option<(RenderScene, formo_api::LayerHatch)>, String> {
        let projects = self.lock()?;
        let project = projects.get(session).ok_or("Closed document")?;
        let doc = &project.document;
        if doc.status().revision != revision || !project.scope.ids.is_empty() {
            return Err("Reopen the layer from the root of the current model.".into());
        }
        doc.with_brick_drawing(layer, draft, denominator, |drawing, sections| {
            let index = drawing
                .layers
                .iter()
                .position(|l| l.name == layer)
                .ok_or("Missing layer")?;
            if !drawing
                .clipped
                .values()
                .any(|mesh| mesh.section_caps().any(|cap| cap.layer == Some(index)))
            {
                return Ok(None);
            }
            let hatch = drawing.layers[index].hatch.ok_or("Missing brick pattern")?;
            let hatch = doc.brick_library().resolve(hatch);
            let focus = scope::Focus::locate(drawing, &[])?;
            let units = crate::app::units::UnitsSnapshot::from_native(drawing.units)?;
            let dimensions = units.dimension_format(drawing.dimension_style)?;
            Ok(Some((
                project
                    .render_drawing(drawing, sections, &dimensions, &focus)
                    .0,
                hatch,
            )))
        })
        .map_err(failure)?
    }

    pub(crate) fn section_preview(
        &self,
        session: &str,
        revision: &str,
        edit: formo_api::SectionEdit,
    ) -> Result<RenderScene, String> {
        let projects = self.lock()?;
        let project = projects.get(session).ok_or("文档已关闭")?;
        let doc = &project.document;
        if doc.status().revision != revision || !project.scope.ids.is_empty() {
            return Err("模型已更改，请重新选择剖面。".into());
        }
        doc.with_section_drawing(edit, |drawing, sections| {
            let focus = scope::Focus::locate(drawing, &[])?;
            let units = crate::app::units::UnitsSnapshot::from_native(drawing.units)?;
            let dimensions = units.dimension_format(drawing.dimension_style)?;
            Ok(project
                .render_drawing(drawing, sections, &dimensions, &focus)
                .0)
        })
        .map_err(failure)?
    }

    /// Use root display visibility even while the user is editing an occurrence.
    /// Never recall the scene or touch the in-flight selection and scope.
    pub(crate) fn saved_render(
        &self,
        session: &str,
        revision: &str,
        id: &str,
        fallback: formo_api::SceneStyle,
        site: Option<[f64; 2]>,
        year: u16,
    ) -> Result<crate::api::SavedRender, String> {
        let projects = self.lock()?;
        let project = projects.get(session).ok_or("文档已关闭")?;
        let doc = &project.document;
        if doc.status().revision != revision {
            return Err("场景已更改。".into());
        }
        doc.with_scene_drawing(id, |drawing, sections, view| {
            let focus = scope::Focus::locate(drawing, &[])?;
            let units = crate::app::units::UnitsSnapshot::from_native(drawing.units)?;
            let dimensions = units.dimension_format(drawing.dimension_style)?;
            let (mut mesh, _) = project.render_drawing(drawing, sections, &dimensions, &focus);
            let style = view.style.unwrap_or(fallback);
            let appearance = crate::app::appearance::PaneAppearance::from_style(
                style,
                site,
                drawing.north_deg,
                year,
            );
            mesh.set_saved_appearance(
                appearance.render,
                &view.watermarks,
                &doc.scenes().watermarks.images,
                style.background,
            );
            let camera = serde_json::from_value(serde_json::json!(view.camera))
                .map_err(|_| "无法读取场景相机。")?;
            Ok(crate::api::SavedRender { mesh, camera })
        })
        .map_err(failure)?
    }

    // Never wait on an import or show a different revision's rows under
    // the current filter. The panel retries when the document is ready.
    pub(crate) fn layer_usage(
        &self,
        session: &str,
        revision: &str,
    ) -> Option<formo_core::model::LayerUsage> {
        let projects = self.documents.try_lock().ok()?;
        let project = projects.get(session)?;
        (project.document.status().revision == revision).then(|| project.document.layer_usage())
    }

    /// A card shows one occurrence in the current editing context. The
    /// engine's bounded read query does not change the model or its history.
    pub(crate) fn kept_components(
        &self,
        session: &str,
        revision: &str,
    ) -> Option<Vec<(String, String, bool)>> {
        let projects = self.lock().ok()?;
        let project = projects.get(session)?;
        (project.document.status().revision == revision).then(|| {
            project
                .document
                .kept_components()
                .map(|(id, name, editable)| (id.to_owned(), name.to_owned(), editable))
                .collect()
        })
    }

    pub(crate) fn split_review(
        &self,
        session: &str,
        revision: &str,
        id: &str,
        chinese: bool,
    ) -> Result<Vec<String>, String> {
        let projects = self.lock()?;
        let project = projects.get(session).ok_or("Closed document")?;
        if !project.scope.ids.is_empty() || project.scope.family.is_some() {
            return Err(if chinese {
                "请先退出组或组件编辑。"
            } else {
                "Exit group editing first."
            }
            .into());
        }
        project
            .document
            .split_parts_review(revision, id, chinese)
            .map_err(|e| split_failure(e, chinese))
    }

    pub(crate) fn part_list(
        &self, session: &str, revision: &str, path: &[String], id: &str,
    ) -> Result<formo_core::model::display::PartList, String> {
        let projects = self.lock()?;
        let project = projects.get(session).ok_or("Closed document")?;
        if project.scope.ids != path || project.document.status().revision != revision {
            return Err("Select the group again.".into());
        }
        let drawing = project.document.window_drawing().map_err(failure)?;
        if path.last().is_none_or(|k| k != id) {
            let focus = scope::Focus::locate(&drawing, path)?;
            if !drawing.items[focus.rows].iter().any(|r| r.depth == focus.depth && r.object.id == id) {
                return Err("Select a direct member of the current group.".into());
            }
        }
        drawing.parts(id).map_err(|e| e.message)
    }

    pub(crate) fn library_preview(
        &self,
        session: &str,
        revision: &str,
        id: &str,
    ) -> Option<([f64; 3], Vec<[[f32; 3]; 2]>)> {
        let projects = self.lock().ok()?;
        let project = projects.get(session)?;
        if !project.scope.ids.is_empty()
            || project.scope.family.is_some()
            || project.document.status().revision != revision
        {
            return None;
        }
        project.document.library_preview(id).ok()
    }

    pub(crate) fn component_thumbnail(
        &self,
        session: &str,
        revision: &str,
        path: &[String],
        id: &str,
    ) -> Result<Vec<u8>, String> {
        use base64::Engine;
        use formo_api::{Action, Outcome, PreviewTargets, PreviewView, Step};
        let reply = {
            let mut projects = self.lock()?;
            let project = projects.get_mut(session).ok_or("Closed document")?;
            if project.scope.ids != path
                || project.scope.family.is_some()
                || project.document.status().revision != revision
            {
                return Err("Outdated component".into());
            }
            if path.is_empty() && project.document.is_library_source(id) {
                let png = project.document.library_thumbnail(id).map_err(failure)?;
                return base64::engine::general_purpose::STANDARD
                    .decode(png)
                    .map_err(|e| e.to_string());
            }
            let mut query = Request::new(Action::Query);
            query.base = Some(revision.into());
            query.steps.push(Step::RenderSelection {
                targets: PreviewTargets::Items(vec![project.scope.target(id)?]),
                view: PreviewView::Iso,
                size: 160,
            });
            project.document.execute(Access::READ, query)
        };
        if let Some(error) = reply.error {
            return Err(failure(error));
        }
        let [Outcome::RenderSelection { png_base64, .. }] = reply.results.as_slice() else {
            return Err("Unavailable component".into());
        };
        base64::engine::general_purpose::STANDARD
            .decode(png_base64)
            .map_err(|e| e.to_string())
    }

    pub(crate) fn material_image(
        &self,
        session: &str,
        id: &str,
    ) -> Option<Arc<formo_core::model::textures::Tile>> {
        let projects = self.lock().ok()?;
        let project = projects.get(session)?;
        project
            .document
            .textures()
            .iter()
            .find(|(_, t)| t.id == id)
            .map(|(_, t)| t.clone())
    }

    pub(crate) fn copied_selection(
        &self,
        session: &str,
        base: &str,
        first: &str,
        count: usize,
    ) -> Option<formo_core::model::CopiedSelection> {
        let mut projects = self.lock().ok()?;
        let project = projects.get_mut(session)?;
        project
            .document
            .confirmed_copy_selection(base, first, count, &project.scope.ids)
    }

    pub(crate) fn group_removal_review(
        &self,
        session: &str,
        base: &str,
        path: &[String],
        parts: &std::collections::BTreeMap<String, Vec<formo_api::Element>>,
        whole: &[String],
        instances: &[String],
    ) -> formo_core::model::GroupRemovalReview {
        if let Ok(projects) = self.lock()
            && let Some(project) = projects.get(session)
            && project.scope.ids == path
            && project.scope.family.is_none()
        {
            return project
                .document
                .group_contents_review(base, path, parts, whole, instances);
        }
        formo_core::model::GroupRemovalReview::ElementsOnly
    }

    pub(crate) fn model_insert_preview(
        &self,
        session: &str,
        base: &str,
        source: &str,
        name: String,
        chinese: bool,
    ) -> Result<ModelPreview, String> {
        let projects = self.lock()?;
        let target = projects.get(session).ok_or("Closed project")?;
        let original = projects.get(source).ok_or("Closed source project")?;
        if !original.scope.ids.is_empty() || original.scope.family.is_some() {
            return Err(if chinese { "请先退出源项目的组编辑。" } else {
                "Leave group editing in the source project first."
            }.into());
        }
        Self::prepare_insert(target, base, &original.document, Some(source), name, chinese)
    }

    pub(crate) fn starter_owner(&self, session: &str, key: &str) -> Option<String> {
        let projects = self.lock().ok()?;
        let project = projects.get(session)?;
        project.document.starter_owner(key).map(str::to_owned)
    }

    pub(crate) fn starter_instance_preview(
        &self, session: &str, base: &str, key: &str, owner: &str,
    ) -> Option<Vec<[[f32; 3]; 2]>> {
        let projects = self.lock().ok()?;
        let project = projects.get(session)?;
        if project.document.starter_owner(key)? != owner
            || !project.scope.ids.is_empty() || project.scope.family.is_some()
            || project.document.status().revision != base
        {
            return None;
        }
        project.document.starter_instance_preview(owner).ok().filter(|e| !e.is_empty())
    }

    pub(crate) fn starter_preview(
        &self, session: &str, base: &str, key: &'static str, bytes: &'static [u8],
        name: String, chinese: bool,
    ) -> Result<ModelPreview, String> {
        // No open project is needed while validating and triangulating the archive.
        let explain = |e: Failure| if chinese { failure(e) } else { e.message };
        let starter = formo_core::model::StarterModel::decode(bytes, name).map_err(explain)?;
        let mut projects = self.lock()?;
        let project = projects.get_mut(session).ok_or("Closed project")?;
        if !project.scope.ids.is_empty() || project.scope.family.is_some() {
            return Err(if chinese { "请先退出组编辑。" } else { "Leave group editing first." }.into());
        }
        let (clip, mesh) = starter.bind(&project.document, base).map_err(explain)?;
        let clip = Arc::new(clip);
        project.pending_starters.retain(|(_, p)| p.strong_count() > 0);
        project.pending_starters.push((key, Arc::downgrade(&clip)));
        Ok(ModelPreview { figures: vec![], live: None, clip, mesh })
    }

    /// Decode a read-only snapshot without registering a project, recovery
    /// owner, recent file or live source link. Do not hold the project lock
    /// while validating the file or preparing the drawing.
    pub(crate) fn file_insert_preview(
        &self, session: &str, base: &str, file: crate::api::PickedFile, chinese: bool,
    ) -> Result<ModelPreview, String> {
        let name = crate::api::document_stem(&file.name).to_owned();
        let explain = |e: Failure| if chinese { failure(e) } else { e.message };
        let mut doc = Document::from_insert_file(&file.bytes, crate::app::scale_figure::decode_insert)
            .map_err(explain)?;
        drop(file);
        doc.bind_drawing(DISPLAY_LIMITS).map_err(explain)?;
        let projects = self.lock()?;
        let target = projects.get(session).ok_or("Closed project")?;
        Self::prepare_insert(target, base, &doc, None, name, chinese)
    }

    fn prepare_insert(
        target: &Project, base: &str, doc: &Document, live: Option<&str>,
        name: String, chinese: bool,
    ) -> Result<ModelPreview, String> {
        if !target.scope.ids.is_empty() || target.scope.family.is_some() {
            return Err(if chinese { "请先退出目标项目的组编辑。" } else {
                "Leave group editing in the destination project first."
            }.into());
        }
        let revision = doc.status().revision;
        let clip = target.document.prepare_model_insert(base, doc, &revision, name)
            .map_err(|e| if chinese { failure(e) } else { e.message })?;
        let drawing = doc.window_drawing().map_err(failure)?;
        let mut edges = Vec::new();
        let skipped = doc.initial_figure();
        let mut figures = Vec::new();
        let tiles: HashMap<_,_> = drawing.textures.iter().collect();
        for item in &drawing.items {
            if Some(item.root) == skipped { continue; }
            let Some(index) = item.definition else { continue };
            let definition = &drawing.definitions[index];
            if !item.visible || !item.editable || definition.has_hidden_elements() {
                return Err(if chinese { "请先检查源模型中的隐藏或锁定几何。" } else {
                    "Check hidden or locked geometry in the source model."
                }.into());
            }
            for picture in definition.pictures.unwrap_or_default() {
                let placed = picture.placed(&item.world).map_err(failure)?;
                if picture.face_me {
                    let tile = tiles.get(&picture.material).ok_or("Missing image")?;
                    figures.push(InsertFigure {
                        base: std::array::from_fn(|i| placed.origin[i] + placed.u[i] * 0.5),
                        size: placed.size().map(|v| v as f32),
                        tile: Arc::clone(tile),
                    });
                } else {
                    let corners = placed.corners();
                    edges.extend((0..4).map(|i| [corners[i], corners[(i+1)%4]]));
                }
            }
            for (i, pair) in definition.edges().iter().enumerate() {
                if !definition.hidden(i) {
                    edges.push(pair.map(|v| item.world.transform_point(definition.points()[v]).map(|x|x as f32)));
                }
            }
        }
        if edges.is_empty() && figures.is_empty() {
            return Err(if chinese { "没有可预览的模型内容。" } else { "No model geometry to preview." }.into());
        }
        Ok(ModelPreview {
            figures,
            live: live.map(|id| (id.to_owned(), revision)),
            clip: Arc::new(clip),
            mesh: edges,
        })
    }

    // Only an explicit shortcut requests this read-only check. Disabled menu
    // rows must not resolve a full component family on every frame.
    pub(crate) fn check_family_group(
        &self, session: &str, base: &str, path: &[String], expected: usize,
        selection: formo_api::ElementSelection, chinese: bool,
    ) -> Result<(), String> {
        let stale = if chinese { "请在当前组件内重新选择。" } else { "Reselect in the open component." };
        let mut projects = self.lock()?;
        let project = projects.get_mut(session).ok_or(stale)?;
        if path != project.scope.ids || project.scope.family != Some(expected)
            || path.last() != Some(&selection.id)
        {
            return Err(stale.into());
        }
        let target = project.scope.target(&selection.id)?;
        let handle = commands::observed_handle(project, Some(base), &target).map_err(|_| stale)?;
        project.document.check_family_group(base, path, expected, &handle, &selection.elements)
            .map_err(|err| {
                if !chinese { return err.message; }
                match err.code.as_str() {
                    "conflict" | "definition_conflict" => stale,
                    "dimension_in_use" => "选区所在的组件有绑定尺寸，无法安全拆分。",
                    "locked" | "layer" => "请检查组件、上级组和图层是否隐藏或锁定。",
                    "protected_mesh" | "curve" => "请保留组件中的图片和完整曲线。",
                    "shared_geometry" => "请保留组件实例的缩放关系。",
                    "limit" => "组件的嵌套深度或几何数量超过限制。",
                    _ => "无法在保留组件几何和引用的同时拆分当前选区。",
                }.into()
            })
    }

    pub(crate) fn capture_geometry(
        &self,
        session: &str,
        base: &str,
        path: &[String],
        selection: Vec<(String, Vec<formo_api::Element>)>,
        purpose: CapturePurpose,
    ) -> Option<Arc<formo_core::model::GeometryClip>> {
        let projects = self.lock().ok()?;
        let project = projects.get(session)?;
        if project.scope.ids != path {
            return None;
        }
        let captured = if matches!(purpose, CapturePurpose::MemberCopy) {
            if project.scope.family.is_some() {
                return None;
            }
            project.document.capture_member_copy(base, path, selection)
        } else if let Some(expected) = project.scope.family {
            let (Some(occurrence), [(id, elements)]) = (path.last(), selection.as_slice()) else {
                return None;
            };
            if occurrence != id {
                return None;
            }
            project
                .document
                .capture_family_geometry(base, path, expected, elements)
        } else {
            project.document.capture_geometry(base, path, selection)
        };
        captured.ok().map(Arc::new)
    }

    pub(crate) fn transfer_clip(
        &self,
        source: &str,
        destination: &str,
        clip: &Arc<formo_core::model::GeometryClip>,
    ) -> Result<Arc<formo_core::model::GeometryClip>, String> {
        let projects = self.lock()?;
        let from = projects.get(source).ok_or("源项目已关闭。")?;
        let to = projects.get(destination).ok_or("目标项目已关闭。")?;
        if source == destination && !from.scope.ids.is_empty() {
            return from
                .document
                .prepare_member_cut(&from.scope.ids, clip)
                .map(|staged| staged.map(Arc::new).unwrap_or_else(|| Arc::clone(clip)))
                .map_err(failure);
        }
        if source == destination {
            from.document.prepare_root_cut(clip)
        } else if clip.component_selection() {
            to.document.import_component_clip(&from.document, clip)
        } else {
            to.document.import_geometry_clip(&from.document, clip)
        }
        .map(Arc::new)
        .map_err(failure)
    }

    pub(crate) fn terrain_profile(
        &self,
        session: &str,
        revision: &str,
        id: &str,
    ) -> Result<formo_core::model::survey::Profile, String> {
        let projects = self.lock()?;
        let p = projects.get(session).ok_or("文档已关闭")?;
        if p.document.status().revision != revision {
            return Err("地形已更改，请重新选择剖面。".into());
        }
        p.document.terrain_profile(id).map_err(failure)
    }

    /// Read one original occurrence. The subsequent edit is bound to this
    /// same base and path again when the workbench submits ReverseFaces.
    pub(crate) fn faces_to_orient(
        &self,
        session: &str,
        revision: &str,
        path: &[String],
        id: &str,
        seed: usize,
        layers: &[crate::api::Layer],
    ) -> Result<Vec<usize>, String> {
        use formo_api::{Action, Outcome, PreviewTargets, Step};
        let mut projects = self.lock()?;
        let project = projects.get_mut(session).ok_or("文档已关闭")?;
        if project.scope.ids != path || project.document.status().revision != revision {
            return Err("编辑范围或模型已改变，请重新选择参考面。".into());
        }
        let mut query = Request::new(Action::Query);
        query.base = Some(revision.into());
        query.steps.push(Step::ReadMeshes {
            targets: PreviewTargets::Items(vec![project.scope.target(id)?]),
            with_attributes: true,
        });
        let reply = project.document.execute(Access::READ, query);
        if let Some(error) = reply.error {
            return Err(failure(error));
        }
        let [
            Outcome::Meshes {
                instances,
                definitions,
                attributes,
            },
        ] = reply.results.as_slice()
        else {
            return Err("无法核对当前几何。".into());
        };
        let ([one], [mesh], [attrs]) = (
            instances.as_slice(),
            definitions.as_slice(),
            attributes.as_slice(),
        ) else {
            return Err("请在单个网格上选择一个参考面。".into());
        };
        let (_, faces) = mesh.orient_faces(seed, false).map_err(failure)?;
        if attrs.faces.iter().any(|a| {
            (a.face == seed || faces.binary_search(&a.face).is_ok())
                && (a.hidden
                    || a.layer.as_ref().is_some_and(|name| {
                        !layers
                            .iter()
                            .any(|l| &l.name == name && l.visible && !l.locked)
                    }))
        }) {
            return Err("待调整的面已隐藏或图层已锁定。请先显示并解锁。".into());
        }
        project.last_edit = Some((reply.revision, one.handle.clone()));
        Ok(faces)
    }

    pub(crate) fn solid_candidate(
        &self,
        session: &str,
        base: &str,
        id: &str,
    ) -> Result<bool, String> {
        let projects = self.lock()?;
        let p = projects.get(session).ok_or("文档已关闭")?;
        Ok(p.scope.ids.is_empty()
            && p.document.status().revision == base
            && p.document.solid_candidate(id))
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
        use formo_api::{Action, Outcome, Step};
        let mut projects = self.documents.try_lock().ok()?;
        let project = projects.get_mut(session)?;
        let mut request = Request::new(Action::Query);
        request.base = Some(revision.into());
        request.steps.push(Step::PullTarget {
            target: project.scope.target(id).ok()?,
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
        let mut scale_figure_fallback = false;
        let (name, mut document, source) = match job {
            Job::New => {
                let figure = self.figure();
                let units = self.new_document_units();
                let document = if figure.enabled {
                    let (document, fallback) = figure.new_document(units)?;
                    scale_figure_fallback = fallback;
                    document
                } else {
                    units.map(Document::with_units).transpose().map_err(failure)?.unwrap_or_default()
                };
                (String::from("未命名.fm"), document, None)
            }
            Job::Open { name, bytes } => (
                name,
                Document::from_fm(&bytes).map_err(failure)?,
                Some(crate::api::FileStamp::of(&bytes)),
            ),
            Job::Refresh(id) => {
                return self
                    .lock()?
                    .get_mut(&id)
                    .ok_or("文档已关闭")?
                    .snapshot(Vec::new());
            }
            Job::PlaceDefinition {
                session,
                base,
                id,
                starter,
                origin,
            } => {
                let mut projects = self.lock()?;
                let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                if !project.scope.ids.is_empty() || project.scope.family.is_some() {
                    return Err("编辑范围已改变，请重新选择。".into());
                }
                let reply = if let Some(key) = starter {
                    if project.document.starter_owner(key) != Some(id.as_str()) {
                        return Err("请重新选择内置组件。".into());
                    }
                    project.document.place_starter_instance(&base, &id, origin)
                } else {
                    project.document.place_library_component(&base, &id, origin)
                };
                if let Some(error) = reply.error {
                    return Err(failure(error));
                }
                let selection = reply
                    .events
                    .first()
                    .ok_or("组件没有放置。")?
                    .changes
                    .created
                    .clone();
                project.last_edit = None;
                return project.snapshot(selection);
            }
            Job::SplitParts { session, base, id, chinese, reviewed } => {
                let mut projects = self.lock()?;
                let project = projects.get_mut(&session).ok_or("Closed document")?;
                if !project.scope.ids.is_empty() || project.scope.family.is_some() {
                    return Err(if chinese { "请先退出组或组件编辑。" } else { "Exit group editing first." }.into());
                }
                let grant = Access { remove: !reviewed.is_empty(), ..Access::OWNER };
                let reply = project.document.split_parts_reviewed(grant, &base, &id, chinese, &reviewed);
                if let Some(error) = reply.error {
                    return Err(split_failure(error, chinese));
                }
                project.last_edit = None;
                return project.snapshot(vec![id]);
            }
            Job::ImportLayerTemplate { session, base, text, chinese } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.steps.push(formo_api::Step::ImportLayerTemplate { text });
                return self.run_editor_request(session, request, false, &[]).map_err(|error| {
                    if chinese {
                        format!("图层模板未导入。{error}")
                    } else {
                        format!("Layer template not imported. {error}")
                    }
                });
            }
            Job::AssignSelectionLayer { session, base, path, selection, layer, create, chinese } => {
                let mut projects = self.lock()?;
                let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                // Opening a different occurrence need not advance the document revision.
                let local_members = matches!(&selection, LayerSelection::Entities { geometry, rows }
                    if !geometry.parts.is_empty() && rows.guides.is_empty()
                        && rows.dimensions.is_empty() && rows.labels.is_empty());
                if project.scope.ids != path || project.scope.family.is_some()
                    || (!path.is_empty() && !local_members)
                {
                    return Err(if chinese { "编辑范围已改变，请重新选择。" } else {
                        "Editing scope changed. Select the geometry again."
                    }.into());
                }
                let plane = match &selection {
                    LayerSelection::Plane(id) => Some(*id),
                    _ => None,
                };
                let reply = match selection {
                    LayerSelection::Plane(id) => {
                        let mut request = Request::new(formo_api::Action::Apply);
                        request.base = Some(base);
                        request.steps.push(formo_api::Step::EditSection {
                            edit: formo_api::SectionEdit::AssignLayer { id, layer, create },
                        });
                        project.execute(request, Access::OWNER, None, &RequestControl::default())
                    }
                    LayerSelection::Pictures(materials) => {
                        project.document.assign_reference_layer(&base, materials, &layer, create)
                    }
                    LayerSelection::Entities { geometry, rows } => {
                        let ReviewedRows { guides, dimensions, labels } = rows;
                        if !path.is_empty() {
                            project.document.assign_member_selection_layer(
                                &base, &path, geometry, &layer, create,
                            )
                        } else if guides.is_empty() && dimensions.is_empty() && labels.is_empty() {
                            project.document.assign_selection_layer(&base, geometry, &layer, create)
                        } else {
                            project.document.assign_selection_layer_with_annotations(
                                &base, geometry, &layer, create, guides, dimensions, labels,
                            )
                        }
                    }
                };
                if let Some(error) = reply.error {
                    return Err(if chinese {
                        match error.code.as_str() {
                            "selection" | "placement" => "请重新选择可编辑的对象。".into(),
                            "reference_image" => "请重新选择可编辑的参考图片。".into(),
                            "layer" | "missing_layer" => "请选择可见且未锁定的图层。".into(),
                            "layer_exists" => "同名图层已存在。".into(),
                            _ => failure(error),
                        }
                    } else {
                        error.message
                    });
                }
                let mut snapshot = project.snapshot(Vec::new())?;
                if let [event] = reply.events.as_slice() {
                    project.last_edit = None;
                    snapshot.section_layer_pick = project.document.section_layer_pick(event, &project.scope.ids);
                    snapshot.reference_layer_pick = project.document
                        .reference_layer_materials(event, &project.scope.ids);
                    snapshot.history_selection = project.document
                        .selection_layer_rows_with_annotations(event, &project.scope.ids)
                        .map(|(geometry, guides, dimensions, labels)| Box::new(crate::api::HistorySelection {
                            geometry, guides, dimensions, labels,
                        }));
                } else {
                    // All selected rows already belonged to this layer.
                    snapshot.section_layer_pick = plane;
                    snapshot.preserves_parts = true;
                }
                return Ok(snapshot);
            }
            Job::ReplaceComponents {
                session,
                base,
                ids,
                selection,
                source,
                chinese,
            } => {
                let mut projects = self.lock()?;
                let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                if !project.scope.ids.is_empty() || project.scope.family.is_some() {
                    return Err("编辑范围已改变，请重新选择。".into());
                }
                let reply = if let Some(rows) = selection {
                    project.document.replace_components_with_selection(
                        &base, &ids, &source, rows.geometry, rows.guides, rows.dimensions, rows.labels,
                    )
                } else {
                    project.document.replace_components(&base, &ids, &source)
                };
                if let Some(error) = reply.error {
                    return Err(if chinese {
                        match error.code.as_str() {
                            "legacy_last_component" => {
                                "旧版文件不能保留未放置的组件定义。请至少保留一个原组件实例。".into()
                            }
                            "last_component" => {
                                "组件包含受保护的数据，请保留一个原组件实例。".into()
                            }
                            "dimension_in_use" => "所选实例绑定了尺寸，无法安全替换。".into(),
                            "same_component" => "请选择另一种组件。".into(),
                            _ => failure(error),
                        }
                    } else {
                        error.message
                    });
                }
                project.last_edit = None;
                let mut snapshot = project.snapshot(ids)?;
                if let [event] = reply.events.as_slice() {
                    snapshot.history_selection = project.document
                        .replacement_rows_with_annotations(event, &project.scope.ids)
                        .map(|(geometry, guides, dimensions, labels)| {
                            Box::new(crate::api::HistorySelection { geometry, guides, dimensions, labels })
                        });
                }
                return Ok(snapshot);
            }
            Job::PasteGeometry {
                inserted_source,
                session,
                base,
                path,
                clip,
                motion,
                replacement,
            } => {
                let mut projects = self.lock()?;
                if let Some((source, revision)) = inserted_source {
                    let original = projects.get(&source).ok_or("源项目已关闭。")?;
                    if source == session || !path.is_empty() || !original.scope.ids.is_empty()
                        || original.scope.family.is_some() || original.document.status().revision != revision
                    {
                        return Err("源项目已更改，请重新选择要插入的模型。".into());
                    }
                }
                let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                if project.scope.ids != path {
                    return Err("编辑范围已更改，请重新粘贴。".into());
                }
                let reviewed = replacement.as_ref().map(|(first, count)| {
                    (
                        Access {
                            remove: true,
                            ..Access::OWNER
                        },
                        first.as_str(),
                        *count,
                    )
                });
                let reply = match (motion, project.scope.family) {
                    (
                        ClipMotion::Rotate {
                            axis,
                            pivot,
                            degrees,
                        },
                        None,
                    ) => project
                        .document
                        .paste_rotation_array(&base, &path, &clip, axis, pivot, &degrees, reviewed),
                    (ClipMotion::Rotate { .. }, Some(_)) => {
                        return Err("不能将子组旋转复制到共享组件内。".into());
                    }
                    (ClipMotion::Translate(deltas), Some(expected)) => project
                        .document
                        .paste_family_array(&base, &path, expected, &clip, &deltas, reviewed),
                    (ClipMotion::Translate(deltas), None) => {
                        if let Some((access, first, count)) = reviewed {
                            project.document.replace_paste_array(
                                access, first, count, &base, &path, &clip, &deltas,
                            )
                        } else {
                            project
                                .document
                                .paste_geometry_array(&base, &path, &clip, &deltas)
                        }
                    }
                };
                if let Some(error) = reply.error {
                    return Err(failure(error));
                }
                let changes = &reply.events.first().ok_or("粘贴没有提交。")?.changes;
                // Restored neighbors in a replacement event are never new selections.
                let selection = if replacement.is_some() {
                    Vec::new()
                } else {
                    changes
                        .members
                        .as_ref()
                        .map_or(&changes.created, |m| &m.created)
                        .clone()
                };
                if let [id] = selection.as_slice()
                    && let Some((key, _)) = project.pending_starters.iter()
                        .find(|(_, pending)| std::ptr::eq(pending.as_ptr(), Arc::as_ptr(&clip)))
                    && project.document.bind_starter(*key, id)
                {
                    project.pending_starters.clear();
                }
                project.last_edit = None;
                return project.snapshot(selection);
            }
            Job::PartAction { session, base, from, parent, part, visible, chinese } => {
                let mut projects = self.lock()?;
                let project = projects.get_mut(&session).ok_or("Closed document")?;
                let invalid = if chinese { "请重新选择当前组内的零件。" } else { "Select a part in the current group." };
                let locked = if chinese { "请先显示并解锁所属组和图层，解锁所选零件。" }
                    else { "Show and unlock the parent and layers, then unlock the parts." };
                if project.scope.ids != from || project.document.status().revision != base
                    || project.scope.family.is_some() {
                    return Err(invalid.into());
                }
                let mut path = from;
                if path.last() != Some(&parent) {
                    path.push(parent.clone());
                }
                let drawing = project.document.window_drawing().map_err(failure)?;
                let focus = scope::Focus::locate(&drawing, &path).map_err(|_| locked)?;
                if focus.family.is_some() {
                    return Err(invalid.into());
                }
                let mut ids = Vec::new();
                for row in &drawing.items[focus.rows] {
                    let o = row.object;
                    if row.depth != focus.depth || part.as_ref().is_some_and(|k| *k != o.id)
                        || visible.is_some_and(|show| show != o.hidden) {
                        continue;
                    }
                    if o.locked || !o.editable || (visible != Some(true) && !row.editable)
                        || !drawing.layers.iter().any(|l| l.name == row.display_layer && l.visible && !l.locked) {
                        return Err(locked.into());
                    }
                    ids.push(o.id.clone());
                }
                if ids.is_empty() || (part.is_some() && ids.len() != 1) {
                    return Err(invalid.into());
                }
                if let Some(show) = visible {
                    let mut request = Request::new(formo_api::Action::Apply);
                    request.base = Some(base);
                    request.steps.push(formo_api::Step::SetMemberVisibility {
                        path, ids, hidden: !show,
                    });
                    let reply = project.execute(request, Access::OWNER, None, &RequestControl::default());
                    if let Some(error) = reply.error {
                        return Err(if chinese { failure(error) } else { error.message });
                    }
                    return project.snapshot(Vec::new());
                }
                if part.is_none() {
                    return Err(invalid.into());
                }
                return project.snapshot_in(ids, Some(path), None);
            }
            Job::SelectInstances { session, base, from, to, ids, elsewhere, chinese } => {
                let mut projects = self.lock()?;
                let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                if project.document.status().revision != base || project.scope.ids != from
                    || project.scope.family.is_some() || ids.is_empty()
                {
                    return Err(if chinese { "编辑范围已改变，请重新选择实例。" }
                        else { "The editing context changed. Select the instances again." }.into());
                }
                return project.snapshot_in(ids, Some(to), Some((elsewhere, chinese)));
            }
            Job::ChangeScope {
                session,
                base,
                from,
                to,
            } => {
                let mut projects = self.lock()?;
                let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                if project.document.status().revision != base
                    || project.scope.ids != from
                    || !(from.starts_with(&to)
                        || to.starts_with(&from) && to.len() == from.len() + 1)
                {
                    return Err("编辑范围已改变，请重新选择组。".into());
                }
                return project.snapshot_in(Vec::new(), Some(to), None);
            }
            Job::ReviseProfile {
                session,
                path,
                base,
                value,
            } => {
                let mut projects = self.lock()?;
                let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                if project.scope.ids != path {
                    return Err("编辑范围已改变，请重新选择。".into());
                }
                let pull = matches!(value, formo_core::model::ProfileValue::Pull(_));
                let reply = if let Some(count) = project.scope.family {
                    project.document.revise_family_profile(&base, &path, count, value)
                } else {
                    project.document.revise_profile(&base, &path, value)
                };
                if let Some(error) = reply.error {
                    return Err(failure(error));
                }
                project.last_edit = None;
                if pull && let [formo_api::Outcome::Object { .. }] = reply.results.as_slice() {
                    return project.snapshot(Vec::new());
                }
                if let [formo_api::Outcome::TopologyChanged { handle, object, .. }] =
                    reply.results.as_slice()
                {
                    project.last_edit = Some((reply.revision, handle.clone()));
                    let selected = if pull && !path.is_empty() {
                        vec![]
                    } else {
                        vec![object.id.clone()]
                    };
                    return project.revised_snapshot(selected, &reply.events);
                }
                let changes = &reply.events.first().ok_or("未更新轮廓。")?.changes;
                let selected = changes
                    .members
                    .as_ref()
                    .map_or(&changes.updated, |m| &m.updated);
                return project.revised_snapshot(selected.clone(), &reply.events);
            }
            Job::ScopedCommand {
                session,
                path,
                request,
            } => {
                let remove = request.action == formo_api::Action::Redo;
                return self.run_editor_request(session, request, remove, &path);
            }
            Job::ConfirmedLineRemoval { session, base, name, layers } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.steps.push(formo_api::Step::RemoveLin { name, layers });
                return self.run_editor_request(session, request, true, &[]);
            }
            Job::ReleasePicture { session, base, id } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.steps.push(formo_api::Step::UngroupReferenceImage { id });
                return self.run_editor_request(session, request, true, &[]);
            }
            Job::ConfirmedImageRemoval { session, base, materials, unlock } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.steps.push(match materials.as_slice() {
                    [one] => formo_api::Step::RemoveReferenceImage { material: one.clone(), unlock },
                    _ if unlock => return Err("请逐张核对并解锁图片。".into()),
                    _ => formo_api::Step::RemoveReferenceImages { materials },
                });
                let mut snapshot = self.run_editor_request(session, request, true, &[])?;
                // A locked picture's context menu can also target the face underneath.
                // Removing just the placement preserves all mesh occurrence indices.
                snapshot.preserves_parts = true;
                return Ok(snapshot);
            }
            Job::ConfirmedImageExplosion { session, base, materials } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.steps.push(match materials.as_slice() {
                    [one] => formo_api::Step::ExplodeReferenceImage { material: one.clone() },
                    _ => formo_api::Step::ExplodeReferenceImages { materials },
                });
                return self.run_editor_request(session, request, true, &[]);
            }
            Job::ConfirmedTextureRemoval {
                session,
                base,
                name,
            } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request
                    .steps
                    .push(formo_api::Step::SetMaterialTexture { name, image: None });
                return self.run_editor_request(session, request, true, &[]);
            }
            Job::EditWithRetainedRows { session, request, rows } => {
                let path = match &rows {
                    RetainedRows::GroupParts { path, .. }
                    | RetainedRows::UniqueMember { path, .. }
                    | RetainedRows::Ungroup { path, .. }
                    | RetainedRows::Lock { path, .. } => path.clone(),
                    _ => Vec::new(),
                };
                return self.run_selection_request(session, request, false, &path, Some(rows));
            }
            Job::Command { session, request } => {
                // Only a user history action can reapply a previously
                // confirmed removal. Recipes and guest grants remain separate.
                let remove = request.action == formo_api::Action::Redo;
                let detach = Self::detaches_components_only(&request);
                let mut snapshot = self.run_editor_request(session, request, remove, &[])?;
                snapshot.preserves_parts |= detach;
                return Ok(snapshot);
            }
            Job::Dimension {
                session,
                base,
                ids: [id, second],
                vertices,
                axis,
                offset,
            } => {
                let same = id == second;
                let target = formo_api::Target::Id { id };
                let binding = {
                    let mut projects = self.lock()?;
                    let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                    let expected = commands::observed_handle(project, Some(&base), &target)?;
                    if same {
                        formo_api::DimensionBinding::Vertices {
                            expected,
                            vertices,
                            axis,
                        }
                    } else {
                        let other = formo_api::Target::Id { id: second };
                        let end = commands::observed_handle(project, Some(&base), &other)?;
                        formo_api::DimensionBinding::BetweenVertices {
                            expected: [expected, end],
                            vertices,
                            axis,
                        }
                    }
                };
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.unit = formo_api::Unit::M;
                request.steps.push(formo_api::Step::AddDimension {
                    target,
                    binding,
                    offset,
                });
                return self.run_editor_request(session, request, false, &[]);
            }
            Job::CutFace {
                path,
                session,
                base,
                id,
                faces,
                ends,
            } => {
                // Read and write are bound to the same revision even if a
                // recipe commits between the two calls.
                let request = commands::cut_request(self, &session, &path, base, id, &faces, ends)?;
                return self.run_editor_request(session, request, false, &path);
            }
            Job::ConfirmedArray {
                session,
                path,
                first,
                count,
                mut request,
            } => {
                let mut projects = self.lock()?;
                let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                if project.scope.ids != path || Project::has_bound_member_component(&request) {
                    return Err("编辑范围已改变，请重新选择。".into());
                }
                if !path.is_empty() {
                    project.bind_copies(&mut request, true)?;
                }
                // Handles come from the first verified copy, before any weld.
                let reply = project.document.replace_copy_array(
                    Access {
                        remove: true,
                        ..Access::OWNER
                    },
                    &first,
                    count,
                    request,
                );
                if let Some(error) = reply.error {
                    return Err(failure(error));
                }
                let changes = &reply.events.first().ok_or("阵列没有提交。")?.changes;
                project.last_edit = None;
                // The event also lists neighbors restored by shortening the
                // array. Select only objects produced by this copy operation.
                if !path.is_empty() {
                    return project.snapshot(Vec::new());
                }
                let mut copies = Vec::new();
                let mut welded = std::collections::HashSet::new();
                for result in &reply.results {
                    match result {
                        formo_api::Outcome::Object { object } => copies.push(object.id.clone()),
                        formo_api::Outcome::TopologyChanged { object, .. } => {
                            welded.insert(&object.id);
                        }
                        _ => {}
                    }
                }
                if copies.is_empty() {
                    copies.extend(
                        changes
                            .updated
                            .iter()
                            .filter(|id| welded.contains(id))
                            .cloned(),
                    );
                }
                let mut snapshot = project.snapshot(copies)?;
                snapshot.track_added_guides(&reply.results);
                return Ok(snapshot);
            }
            Job::ConfirmedGuides {
                session,
                base,
                indices,
            } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request
                    .steps
                    .push(formo_api::Step::RemoveGuides { indices });
                return self.run_editor_request(session, request, true, &[]);
            }
            Job::ConfirmedEmptyGroup {
                whole,
                instances,
                session,
                base,
                path,
                parts,
            } => {
                let mut projects = self.lock()?;
                let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                let (group, parent) = path.split_last().ok_or("请重新核对组。")?;
                if project.scope.ids != path
                    || project.scope.family.is_some()
                    || project
                        .document
                        .group_contents_review(&base, &path, &parts, &whole, &instances)
                        != formo_core::model::GroupRemovalReview::EntireGroup
                {
                    return Err("组或选区已更改，请重新核对整个组。".into());
                }
                let access = Access {
                    remove: true,
                    ..Access::OWNER
                };
                let ids = vec![group.clone()];
                let reply = if parent.is_empty() {
                    project
                        .document
                        .remove_reviewed_groups(access, base, ids, &instances)
                } else {
                    project
                        .document
                        .remove_reviewed_children(access, base, parent, ids, &instances)
                };
                if let Some(error) = reply.error {
                    return Err(removal_failure(error));
                }
                project.last_edit = None;
                return project.snapshot_in(Vec::new(), Some(parent.to_vec()), None);
            }
            Job::ConfirmedErase {
                reviewed,
                path,
                whole,
                mut extras,
                session,
                base,
                parts,
            } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                if let ReviewedExtras::Remove(rows) = &mut extras
                    && !rows.dimensions.is_empty()
                {
                    request.steps.push(formo_api::Step::EditDimension {
                        edit: formo_api::DimensionEdit::Remove {
                            indices: std::mem::take(&mut rows.dimensions),
                        },
                    });
                }
                let scoped_groups = if whole.is_empty() {
                    None
                } else if !path.is_empty() {
                    Some(whole)
                } else {
                    request.steps.push(if parts.is_empty() {
                        formo_api::Step::RemoveObjects { ids: whole }
                    } else {
                        formo_api::Step::RemoveSelectedRoots { ids: whole }
                    });
                    None
                };
                for (id, elements) in parts {
                    request.steps.push(formo_api::Step::EditTopology {
                        target: formo_api::Target::Id { id },
                        expected: None,
                        scope: None,
                        edit: formo_api::TopologyEdit::EraseElements {
                            elements,
                            keep_shared: false,
                        },
                    });
                }
                match extras {
                    ReviewedExtras::CutCoveredCorners { hits } => {
                        let mut projects = self.lock()?;
                        let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                        if !path.is_empty()
                            || !project.scope.ids.is_empty()
                            || reviewed.is_some()
                            || !matches!(request.steps.as_slice(), [formo_api::Step::EditTopology { .. }])
                            || !commands::bind_local(project, &mut request)?
                        {
                            return Err("编辑范围已改变，请重新核对剪切范围。".into());
                        }
                        let reply = project.document.cut_reviewed_local_geometry(
                            Access { remove: true, ..Access::OWNER },
                            request,
                        );
                        if let Some(error) = reply.error {
                            return Err(removal_failure(error));
                        }
                        if let [event] = reply.events.as_slice() {
                            project.remember_selection_hits(event, hits, false);
                        }
                        project.last_edit = None;
                        return project.snapshot(Vec::new());
                    }
                    ReviewedExtras::RemoveMemberCorners { complete, hits } => {
                        let mut projects = self.lock()?;
                        let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                        let instances = reviewed.ok_or("请重新核对组内删除范围。")?;
                        if path.is_empty()
                            || project.scope.ids != path
                            || project.scope.family.is_some()
                            || complete.is_empty()
                            || !project.bind_scoped(&mut request, true)?
                        {
                            return Err("编辑范围已改变，请重新核对组内删除范围。".into());
                        }
                        let reply = project.document.remove_reviewed_member_corners(
                            Access { remove: true, ..Access::OWNER },
                            request,
                            scoped_groups.unwrap_or_default(),
                            &instances,
                            &complete,
                        );
                        if let Some(error) = reply.error {
                            return Err(removal_failure(error));
                        }
                        if let [event] = reply.events.as_slice() {
                            project.remember_selection_hits(event, hits, false);
                        }
                        project.last_edit = None;
                        return project.snapshot(Vec::new());
                    }
                    ReviewedExtras::KeepForCut(retained) => {
                        let mut projects = self.lock()?;
                        let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                        let local = !matches!(request.steps.as_slice(), [formo_api::Step::RemoveObjects { .. }]);
                        let instances = reviewed.ok_or("请重新核对剪切范围。")?;
                        if !path.is_empty() || !project.scope.ids.is_empty()
                            || local && !commands::bind_local(project, &mut request)?
                        {
                            return Err("编辑范围已改变，请重新核对剪切范围。".into());
                        }
                        let reply = project.document.cut_reviewed_geometry_with_annotations(
                            Access { remove: true, ..Access::OWNER },
                            request,
                            &instances,
                            retained.guides,
                            retained.dimensions,
                            retained.labels,
                        );
                        if let Some(error) = reply.error {
                            return Err(removal_failure(error));
                        }
                        project.last_edit = None;
                        return project.snapshot(Vec::new());
                    }
                    ReviewedExtras::Remove(rows) => {
                        if !rows.guides.is_empty() {
                            request.steps.push(formo_api::Step::RemoveGuides { indices: rows.guides });
                        }
                        if !rows.labels.is_empty() {
                            request.steps.push(formo_api::Step::EditLeader {
                                edit: formo_api::LeaderEdit::RemoveMany { indices: rows.labels },
                            });
                        }
                    }
                }
                if let Some(whole) = scoped_groups {
                    let mut projects = self.lock()?;
                    let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                    if reviewed.is_none()
                        || project.scope.ids != path
                        || project.scope.family.is_some()
                        || !request.steps.is_empty() && !project.bind_scoped(&mut request, true)?
                    {
                        return Err("编辑范围已改变，请重新核对子组。".into());
                    }
                    let access = Access {
                        remove: true,
                        ..Access::OWNER
                    };
                    let instances = reviewed.as_deref().unwrap_or_default();
                    let reply = if request.steps.is_empty() {
                        project.document.remove_reviewed_children(
                            access,
                            request.base.ok_or("请重新核对文档版本。")?,
                            &path,
                            whole,
                            instances,
                        )
                    } else {
                        project
                            .document
                            .remove_reviewed_member_selection(access, request, whole, instances)
                    };
                    if let Some(error) = reply.error {
                        return Err(removal_failure(error));
                    }
                    project.last_edit = None;
                    return project.snapshot(Vec::new());
                }
                if let Some(instances) = reviewed {
                    let mut projects = self.lock()?;
                    let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                    if !path.is_empty()
                        || !project.scope.ids.is_empty()
                        || !commands::bind_local(project, &mut request)?
                    {
                        return Err("编辑范围已改变，请重新核对选区。".into());
                    }
                    let reply = project.document.remove_reviewed_selection(
                        Access {
                            remove: true,
                            ..Access::OWNER
                        },
                        request,
                        &instances,
                    );
                    if let Some(error) = reply.error {
                        return Err(removal_failure(error));
                    }
                    project.last_edit = None;
                    return project.snapshot(Vec::new());
                }
                return self.run_editor_request(session, request, true, &path);
            }
            Job::ReplaceLetters {
                session,
                base,
                id,
                settings,
                glyphs,
            } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.steps.push(formo_api::Step::SolidText {
                    settings,
                    glyphs,
                    origin: [0.; 3],
                    normal: None,
                    replace: Some(id),
                });
                return self.run_editor_request(session, request, true, &[]);
            }
            Job::ConfirmedDimensions {
                session,
                base,
                indices,
            } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.steps.push(formo_api::Step::EditDimension {
                    edit: formo_api::DimensionEdit::Remove { indices },
                });
                return self.run_editor_request(session, request, true, &[]);
            }
            Job::ConfirmedLabel {
                session,
                base,
                indices,
            } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.steps.push(formo_api::Step::EditLeader {
                    edit: formo_api::LeaderEdit::RemoveMany { indices },
                });
                return self.run_editor_request(session, request, true, &[]);
            }
            Job::ConfirmedRoute {
                session,
                base,
                id,
                profile,
            } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.steps.push(formo_api::Step::Terrain {
                    edit: if profile {
                        formo_api::TerrainEdit::RemoveProfile { id }
                    } else {
                        formo_api::TerrainEdit::RemovePath { id }
                    },
                });
                return self.run_editor_request(session, request, true, &[]);
            }
            Job::ConfirmedWatermark {
                session,
                base,
                path,
                pane,
                id,
            } => {
                let mut request = formo_api::Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.steps.push(formo_api::Step::EditScene {
                    edit: formo_api::SceneEdit::Watermarks {
                        pane,
                        edit: formo_api::WatermarkEdit::Remove { id },
                    },
                });
                return self.run_editor_request(session, request, true, &path);
            }
            Job::ConfirmedLayerRemoval { session, document, base, name, into, redo, chinese } => {
                let mut projects = self.lock()?;
                let project = projects.get_mut(&session).ok_or(if chinese {
                    "文档已关闭。"
                } else {
                    "Project closed."
                })?;
                return project.confirmed_layer_removal(&document, base, name, into, redo, chinese);
            }
            Job::ConfirmedLayerFolder { session, base, name } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.steps.push(formo_api::Step::EditLayerFolder {
                    edit: formo_api::LayerFolderEdit::Remove { name },
                });
                return self.run_editor_request(session, request, true, &[]);
            }
            Job::ConfirmedScene {
                session,
                base,
                edit,
            } => {
                if !matches!(
                    edit,
                    formo_api::SceneEdit::Remove { .. } | formo_api::SceneEdit::RemoveFolder { .. }
                ) {
                    return Err("请重新确认要删除的场景。".into());
                }
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.steps.push(formo_api::Step::EditScene { edit });
                return self.run_editor_request(session, request, true, &[]);
            }
            Job::ConfirmedSection { session, base, id } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request.steps.push(formo_api::Step::EditSection {
                    edit: formo_api::SectionEdit::Remove { id },
                });
                return self.run_editor_request(session, request, true, &[]);
            }
            Job::ConfirmedSolid {
                session,
                base,
                operation,
                ids,
            } => {
                let mut request = Request::new(formo_api::Action::Apply);
                request.base = Some(base);
                request
                    .steps
                    .push(formo_api::Step::SolidTools { operation, ids });
                return self.run_editor_request(session, request, true, &[]);
            }
            Job::ConfirmedRemoval {
                session,
                base,
                ids,
                instances,
            } => {
                let mut projects = self.lock()?;
                let project = projects.get_mut(&session).ok_or("文档已关闭")?;
                if !project.scope.ids.is_empty() {
                    return Err("编辑范围已改变，请重新核对选区。".into());
                }
                let reply = project.document.remove_reviewed_groups(
                    Access {
                        remove: true,
                        ..Access::OWNER
                    },
                    base,
                    ids,
                    &instances,
                );
                if let Some(error) = reply.error {
                    return Err(removal_failure(error));
                }
                project.last_edit = None;
                return project.snapshot(Vec::new());
            }
        };
        // Do not install a partial project on a rejected file or failed projection.
        document.bind_drawing(DISPLAY_LIMITS).map_err(failure)?;
        let home = views::Home::read(document.file_view())?;
        let mut project = Project {
            settings: self.settings.clone(),
            scope: Default::default(),
            name,
            source,
            document,
            home,
            last_edit: None,
            selection_hits: Default::default(),
            pending_starters: Vec::new(),
        };
        let mut snapshot = project.snapshot(Vec::new())?;
        snapshot.scale_figure_fallback = scale_figure_fallback;
        if snapshot.views_home["panes"][crate::app::PRIMARY_PANE].is_null() {
            snapshot.pane_style = project
                .document
                .scenes()
                .imported_style()
                .map(|style| (crate::app::PRIMARY_PANE, style));
        }
        let mut documents = self.lock()?;
        if let Some(steps) = self
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .undo_steps
        {
            project.document.set_undo_limit(steps);
        }
        documents.insert(snapshot.session.clone(), project);
        Ok(snapshot)
    }

    // Make Unique forks definitions but keeps root occurrence IDs and all
    // loose mesh rows. Its optional final rename covers only detached roots.
    // Never infer index stability for history or a batch with any other edit.
    fn detaches_components_only(request: &Request) -> bool {
        use formo_api::{Action, EditTargets, ObjectEdit, Step, Target};
        if request.action != Action::Apply || request.base.is_none() || request.operation_id.is_some() {
            return false;
        }
        let (steps, renamed) = match request.steps.as_slice() {
            [steps @ .., Step::EditObjects {
                targets: EditTargets::Items(items),
                edit: ObjectEdit::Rename { names },
            }] if !items.is_empty() && names.len() == items.len() => (steps, items.as_slice()),
            steps => (steps, &[][..]),
        };
        !steps.is_empty()
            && steps.iter().all(|s| matches!(s, Step::MakeUnique { target: Target::Id { .. } }))
            && renamed.iter().all(|id| {
                steps.iter().any(|s| matches!(s, Step::MakeUnique { target } if target == id))
            })
    }

    fn run_editor_request(
        &self,
        session: String,
        request: Request,
        remove: bool,
        path: &[String],
    ) -> Result<Snapshot, String> {
        self.run_selection_request(session, request, remove, path, None)
    }

    fn run_selection_request(
        &self,
        session: String,
        mut request: Request,
        remove: bool,
        path: &[String],
        retained: Option<RetainedRows>,
    ) -> Result<Snapshot, String> {
        let mut projects = self.lock()?;
        let project = projects.get_mut(&session).ok_or("文档已关闭")?;
        if project.scope.ids != path || Project::has_bound_member_component(&request) {
            return Err("编辑范围已改变，请重新选择。".into());
        }
        let many_ungroup = request.steps.len() > 1
            && request.steps.iter().any(|s| matches!(s, formo_api::Step::Ungroup { .. }));
        if many_ungroup && (remove || !path.is_empty()
            || !matches!(&retained, None | Some(RetainedRows::Ungroup { .. }))
            || project.scope.family.is_some() || request.action != formo_api::Action::Apply
            || request.operation_id.is_some() || request.steps.len() > formo_api::MAX_GROUP_MEMBERS
            || request.base.as_deref() != Some(project.document.status().revision.as_str())
            || !request.steps.iter().all(|s| matches!(s, formo_api::Step::Ungroup { .. })))
        {
            return Err("请重新选择当前文档中的顶层普通组。".into());
        }
        // Do not let a stale retained selection become a root edit, a family
        // edit or a generic scoped command which drops its companion rows.
        let unique_members = if let Some(RetainedRows::UniqueMember { path: observed, geometry }) = &retained {
            if remove || observed.as_slice() != path {
                return Err("编辑范围已改变，请重新选择。".into());
            }
            Some(project.bind_unique_members(&mut request, geometry)?)
        } else if let Some(RetainedRows::GroupParts { path: observed, rows, hits }) = &retained {
            // Bind pointer hints to the exact owners before bind_scoped
            // folds the cuts into GroupMembers. Hints never supply geometry.
            let invalid = || "请重新选择当前编辑范围内要建组的几何。".to_owned();
            let Some(formo_api::Step::GroupElements { whole, selections, .. }) = request.steps.first()
                else { return Err(invalid()) };
            if remove || observed.as_slice() != path || project.scope.family.is_some()
                || !path.is_empty() && rows.is_some() || request.action != formo_api::Action::Apply
                || request.operation_id.is_some() || request.steps.len() != 1 + selections.len()
                || request.base.as_deref() != Some(project.document.status().revision.as_str())
                || selections.is_empty() || hits.len() > formo_api::MAX_GROUP_MEMBERS
                || hits.len() != whole.len() + selections.len()
            {
                return Err(invalid());
            }
            let mut pending: HashMap<_, _> = hits.iter().map(|(id, hit)| (id, hit.is_some())).collect();
            if !whole.iter().all(|id| pending.remove(id).is_some())
                || !selections.iter().all(|s| pending.remove(&s.id) == Some(true))
            {
                return Err(invalid());
            }
            None
        } else if let Some(RetainedRows::Ungroup { path: observed, geometry, .. }) = &retained {
            // Resolve only unbound steps, in the same order as the closed
            // occurrences. A scoped gesture can still release just one group.
            if remove || observed.as_slice() != path || project.scope.family.is_some()
                || request.action != formo_api::Action::Apply
                || request.steps.is_empty() || request.steps.len() != geometry.whole.len()
                || !request.steps.iter().zip(&geometry.whole).all(|(step, target)| {
                    matches!(step, formo_api::Step::Ungroup { id } if id == target)
                })
            {
                return Err("请重新选择当前编辑范围内要炸开的普通组。".into());
            }
            None
        } else if let Some(RetainedRows::Lock { path: observed, geometry, .. }) = &retained {
            use formo_api::{EditTargets, ObjectEdit, Step, Target};
            if remove || observed.as_slice() != path || project.scope.family.is_some()
                || request.action != formo_api::Action::Apply
                || !matches!(request.steps.as_slice(), [Step::EditObjects {
                    targets: EditTargets::Items(items),
                    edit: ObjectEdit::SetLocked { locked: true },
                }] if items.len() == geometry.whole.len()
                    && items.iter().zip(&geometry.whole).all(|(target, selected)| {
                        matches!(target, Target::Id { id } if id == selected)
                    }))
            {
                return Err("请重新选择当前编辑范围内要锁定的组或组件。".into());
            }
            None
        } else if retained.is_some() && !path.is_empty() {
            return Err("编辑范围已改变，请重新选择。".into());
        } else {
            None
        };
        if project.needs_layer_review(&request) {
            return Err("请在图层面板确认源图层和目标图层。".into());
        }
        if unique_members.is_none() {
            commands::prepare_visibility(project, &mut request)?;
        }
        let hid_elements = request.steps.iter().any(|s| {
            matches!(
                s,
                formo_api::Step::EditTopology {
                    edit: formo_api::TopologyEdit::SetHidden { hidden: true, .. },
                    ..
                }
            )
        });
        // Reapplying a style, including a batch of face opacities or pens, may emit no event.
        let flags_or_template = path.is_empty()
            && request.action == formo_api::Action::Apply
            && (matches!(
                request.steps.as_slice(),
                [formo_api::Step::SetLayerPrint { .. } | formo_api::Step::ImportLayerTemplate { .. }
                    | formo_api::Step::SetProjectBrick { .. }]
            ) || !request.steps.is_empty() && request.steps.iter().all(|step| {
                matches!(step, formo_api::Step::SetLayerFaceOpacity { .. } | formo_api::Step::SetLayerPen { .. })
            }));
        // Display changes belong to the project, even inside a shared definition.
        let layer_labels_only = path.is_empty()
            && request.action == formo_api::Action::Apply
            && matches!(
                request.steps.as_slice(),
                [formo_api::Step::ActivateLayer { .. } | formo_api::Step::RenameLayer { .. }]
            );
        let aids_edit = request.action == formo_api::Action::Apply
            && matches!(
                request.steps.as_slice(),
                [formo_api::Step::EditScene {
                    edit: formo_api::SceneEdit::ModelingAids { .. }
                        | formo_api::SceneEdit::DocumentUnits { .. }
                        | formo_api::SceneEdit::ApplyStyle { .. }
                        | formo_api::SceneEdit::Watermarks { .. }
                }]
            );
        let relocating = matches!(request.steps.as_slice(), [formo_api::Step::ReparentObjects { .. }]);
        let local = if let Some(ids) = &unique_members {
            if ids.len() != request.steps.len() || !request.steps.iter().zip(ids).all(|(step, target)| {
                matches!(step, formo_api::Step::MakeUniqueMember { path: scope, id, .. }
                    if scope.as_slice() == path && id == target)
            }) {
                return Err("请重新选择当前组内的共享组件。".into());
            }
            true
        } else if let [formo_api::Step::ReparentObjects { path: source, .. }] = request.steps.as_slice() {
            if project.scope.family.is_some() || (!path.is_empty() && source != path) {
                return Err("请从当前编辑组内选择要移动的对象。".into());
            }
            false
        } else if path.is_empty() || aids_edit {
            commands::bind_local(project, &mut request)?
        } else {
            project.bind_scoped(&mut request, remove)?
        };
        let scaling = matches!(request.steps.as_slice(), [formo_api::Step::ScaleExact { .. }]);
        // The context menu selects the object it just unlocked. Return only
        // the exact updated root. Members use the scoped receipt below.
        let selected_target = match request.steps.as_slice() {
            [formo_api::Step::EditObjects {
                edit: formo_api::ObjectEdit::SetLocked { locked: false },
                targets: formo_api::EditTargets::Items(targets),
            }] if path.is_empty() => match targets.as_slice() {
                [formo_api::Target::Id { id }] => Some(id.clone()),
                _ => None,
            },
            [
                formo_api::Step::SolidText {
                    replace: Some(id), ..
                },
            ] => Some(id.clone()),
            [
                formo_api::Step::ChangeAxes {
                    target: formo_api::Target::Id { id },
                    ..
                }
                | formo_api::Step::ScaleExact {
                    target: formo_api::Target::Id { id },
                    ..
                },
            ] => Some(id.clone()),
            _ => None,
        };
        let extending = matches!(
            request.steps.as_slice(),
            [formo_api::Step::EditTopology {
                edit: formo_api::TopologyEdit::ExtendPath { .. },
                ..
            }]
        );
        let regroup = many_ungroup || matches!(
            request.steps.as_slice(),
            [formo_api::Step::GroupObjects { .. }
                | formo_api::Step::Ungroup { .. }
                | formo_api::Step::GroupMembers { .. }
                | formo_api::Step::UngroupMember { .. }]
        );
        let history = matches!(
            request.action,
            formo_api::Action::Undo | formo_api::Action::Redo
        );
        let scoped_copy = matches!(
            request.steps.first(),
            Some(formo_api::Step::EditTopology {
                edit: formo_api::TopologyEdit::CopyWithin { .. }
                    | formo_api::TopologyEdit::RotateWithin { .. },
                ..
            })
        );
        let member_component = request.steps.len() == 1 && Project::has_bound_member_component(&request);
        let member_regroup = unique_members.is_some() || member_component || matches!(
            request.steps.as_slice(),
            [formo_api::Step::GroupMembers { .. } | formo_api::Step::UngroupMember { .. }]
        );
        let member_drawing = matches!(
            request.steps.last(),
            Some(formo_api::Step::PlaceMember { .. })
        );
        let member_edit = matches!(
            request.steps.first(),
            Some(
                formo_api::Step::Extrude {
                    target: formo_api::Target::Member { .. },
                    ..
                } | formo_api::Step::EditTopology {
                    target: formo_api::Target::Member { .. },
                    scope: None,
                    ..
                }
            )
        ) || matches!(request.steps.as_slice(), [formo_api::Step::DefineLayer { .. }, formo_api::Step::EditObjects {
            targets: formo_api::EditTargets::Items(items), edit: formo_api::ObjectEdit::AssignLayer { .. }
        }] | [formo_api::Step::EditObjects {
            targets: formo_api::EditTargets::Items(items), ..
        }] if matches!(items.first(), Some(formo_api::Target::Member { .. })));
        let mut original_hits = None;
        let reply = if project.scope.family.is_some() && !history && !aids_edit {
            let reply = project.document.execute_family_gesture(
                Access {
                    remove,
                    ..Access::OWNER
                },
                path,
                request,
            );
            if !reply.events.is_empty() {
                project.last_edit = None;
            }
            reply
        } else if remove
            || !path.is_empty()
                && !aids_edit
                && !scoped_copy
                && !relocating
                && !member_regroup
                && !member_drawing
                && !member_edit
        {
            project.execute(
                request,
                Access {
                    remove,
                    ..Access::OWNER
                },
                None,
                &RequestControl::default(),
            )
        } else {
            let reply = match retained {
                Some(RetainedRows::Unique { geometry, rows }) => project.document
                    .execute_make_unique_gesture(request, geometry, rows.guides, rows.dimensions, rows.labels),
                Some(RetainedRows::UniqueMember { geometry, .. }) => project.document
                    .execute_make_unique_member_gesture(request, geometry),
                Some(RetainedRows::Ungroup { geometry, hits, .. }) => {
                    original_hits = Some((hits, false));
                    project.document.execute_ungroup_gesture(request, geometry)
                }
                Some(RetainedRows::Lock { geometry, hits, .. }) => {
                    original_hits = Some((hits, true));
                    project.document.execute_lock_gesture(request, geometry)
                }
                Some(RetainedRows::GroupParts { hits, rows, .. }) => {
                    original_hits = Some((hits, false));
                    if let Some(rows) = rows {
                        project.document.execute_regroup_gesture_with_annotations(
                            request, rows.guides, rows.dimensions, rows.labels,
                        )
                    } else {
                        project.document.execute_gesture(request)
                    }
                }
                Some(RetainedRows::Regroup(rows)) => project.document.execute_regroup_gesture_with_annotations(
                    request, rows.guides, rows.dimensions, rows.labels,
                ),
                Some(RetainedRows::Rotation { dimensions, labels }) => project.document
                    .execute_rotation_gesture_with_annotations(request, dimensions, labels),
                Some(RetainedRows::Copy { dimensions, labels }) => project.document
                    .execute_copy_gesture_with_annotations(request, dimensions, labels),
                None => project.document.execute_gesture(request),
            };
            if !reply.events.is_empty() {
                project.last_edit = None;
            }
            reply
        };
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
                    "bevel" => return Err("无法完成倒角，请减小尺寸或检查所选棱边及顶点。".into()),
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
            if scaling && error.code == "shared_geometry" {
                return Err("此几何不支持单独调整实例倍率。请检查曲线、嵌套和共享范围。".into());
            }
            if selected_target.is_some() && error.code == "plane" {
                return Err("请在红轴以外另选一点确定绿轴。".into());
            }
            if relocating {
                match error.code.as_str() {
                    "precision" => return Err("移动到该组会改变世界坐标，请先移近原点。".into()),
                    "material" => return Err("目标组的材质会改变外观，请先为对象指定材质。".into()),
                    "placement" => return Err("请拖到已有普通组或文档标题。".into()),
                    "locked" | "layer" => return Err("请检查对象、父组、组件实例和图层是否可见且未锁定。".into()),
                    _ => {}
                }
            }
            if regroup && error.code == "precision" {
                return Err("解组会使构件位置超出精度限制，请先移近原点。".into());
            }
            if regroup {
                match error.code.as_str() {
                    "placement" => {
                        return Err("请选择可编辑的散几何、普通组或完整的组件实例集合。".into());
                    }
                    "definition_conflict" => {
                        return Err("无法保留全部组件关联。请检查其他实例和父组是否可编辑。".into());
                    }
                    "locked" | "layer" => {
                        return Err("请检查组、子件和图层是否可见且未锁定。".into());
                    }
                    _ => {}
                }
            }
            return Err(if remove {
                removal_failure(error)
            } else {
                failure(error)
            });
        }
        let changes = reply.events.first().map(|event| event.changes.as_ref());
        if local
            && let [formo_api::Outcome::TopologyChanged { handle, .. }] = reply.results.as_slice()
        {
            project.last_edit = Some((reply.revision.clone(), handle.clone()));
        }
        // A successful hierarchy drag finishes the open group. Keep the
        // original focus on rejection, so an unsafe drop is a no-op.
        if relocating && changes.is_some() {
            project.scope = Default::default();
        }
        let path = if relocating { &[][..] } else { path };
        let several_parents = changes.is_some_and(|c| !c.reparentings.is_empty());
        let selection = changes.map_or_else(Vec::new, |c| {
            if several_parents {
                // A common weld can consume members from multiple groups.
                // Only the document's selection receipt knows their live rows.
                return vec![];
            }
            if let Some(id) = selected_target.filter(|id| c.updated.contains(id)) {
                return vec![id];
            }
            if let Some(members) = &c.members
                && members.path == path
            {
                if let Some(ids) = unique_members {
                    return ids;
                }
                // Keep only the selected occurrence, including when a
                // partial conversion updates a source and creates a sibling.
                if member_component && let [formo_api::Outcome::Object { object }] = reply.results.as_slice() {
                    return vec![object.id.clone()];
                }
                return members
                    .created
                    .iter()
                    .chain(&members.updated)
                    .cloned()
                    .collect();
            }
            if extending
                && !path.is_empty()
                && let [formo_api::Outcome::TopologyChanged { object, .. }] =
                    reply.results.as_slice()
            {
                return vec![object.id.clone()];
            }
            if let Some(parent) = &c.reparented {
                if parent.path != path {
                    return vec![];
                }
                if parent.after.as_ref() != path.last() {
                    return parent.after.iter().cloned().collect();
                }
                // Exploding into an open group can also retire a lifted
                // member. Select only its live owner in this same parent.
                let mut seen = std::collections::HashSet::new();
                return parent
                    .moved(&c.updated)
                    .iter()
                    .map(|id| {
                        parent
                            .joined
                            .iter()
                            .find(|[old, _]| old == id)
                            .map_or(id, |[_, owner]| owner)
                    })
                    .filter(|id| !c.removed.contains(id) && seen.insert(*id))
                    .cloned()
                    .collect();
            }
            if !path.is_empty() {
                return vec![];
            }
            if !c.created.is_empty() {
                return c.created.clone();
            }
            if local
                || matches!(
                    reply.results.first(),
                    Some(formo_api::Outcome::TopologyChanged { .. })
                )
            {
                c.updated.clone()
            } else {
                c.created.clone()
            }
        });
        let mut snapshot = project.snapshot(selection)?;
        if relocating {
            snapshot.reveal_moved = changes.and_then(|c| c.reparented.as_ref())
                .and_then(|p| p.members.first()).cloned();
        }
        snapshot.hid_elements = hid_elements;
        // The snapshot can leave a deleted editing scope during history.
        // Resolve against the resulting scope while the project is locked.
        if !relocating && let [event] = reply.events.as_slice() {
            let document = &project.document;
            let scope = &project.scope.ids;
            use crate::api::HistorySelection;
            snapshot.section_layer_pick = document.section_layer_pick(event, scope);
            snapshot.reference_layer_pick = document.reference_layer_materials(event, scope);
            let detached = document.make_unique_rows_with_annotations(event, scope);
            snapshot.unique_selection = detached.is_some();
            snapshot.history_selection = detached
                .or_else(|| document.regroup_rows_with_annotations(event, scope))
                .or_else(|| document.replacement_rows_with_annotations(event, scope))
                .or_else(|| document.selection_layer_rows_with_annotations(event, scope))
                .or_else(|| document.erased_rows(event, scope))
                .or_else(|| document.history_copy_rows_with_annotations(event, scope))
                .or_else(|| document.rotation_rows_with_annotations(event, scope))
                .map(|(geometry, guides, dimensions, labels)| HistorySelection {
                    geometry, guides, dimensions, labels,
                })
                .map(Box::new);
            if several_parents && let Some(rows) = &snapshot.history_selection {
                // Keep the complete element selection for the viewport. The
                // outliner needs each live owner just once, including on undo.
                let selection = &rows.geometry;
                snapshot.selection = selection.whole.iter().chain(selection.parts.keys()).cloned().collect();
                snapshot.selected = snapshot.selection.first().cloned();
            }
            if let Some((hits, retain_loose)) = original_hits {
                project.remember_selection_hits(event, hits, retain_loose);
            }
            if snapshot.history_selection.is_some() {
                let applied = event.replay_of.as_ref().unwrap_or(&event.revision);
                if let Some(saved) = project.selection_hits.iter().rev().find(|row| &row.revision == applied) {
                    // Undo restores the entire pick. After a mixed lock only
                    // loose rows remain. Exploded children have new owners.
                    if event.action == formo_api::Action::Undo {
                        snapshot.selection_hits = Some(saved.hits.clone());
                    } else if saved.retain_loose {
                        snapshot.selection_hits = Some(saved.hits.iter()
                            .filter(|(_, hit)| hit.is_some()).cloned().collect());
                    }
                }
            }
        }
        if changes.is_some_and(|c| c.guides_changed) {
            snapshot.track_added_guides(&reply.results);
        }
        if let [formo_api::Outcome::LayerTemplateImported { added, updated }] = reply.results.as_slice() {
            snapshot.layer_template_import = Some((*added, *updated));
        }
        if let [formo_api::Outcome::LinImported { names, skipped }] = reply.results.as_slice() {
            snapshot.drafting_import = Some(crate::app::drafting::ImportSummary {
                kind: "lin".into(), count: names.len(), skipped: skipped.clone(),
            });
        }
        snapshot.pane_style = reply
            .events
            .last()
            .and_then(|event| project.document.committed_pane_style(event));
        // Creating one layer can change the saved scene masks, never the live
        // visibility of existing layers. Keep the same picks on undo and redo.
        // Exclude renames, member assignments and other document changes.
        let layer_metadata_only = flags_or_template || matches!(reply.events.as_slice(), [event] if {
            use formo_api::EventTopic::{Dimensions, DocumentData, Layers};
            let c = &event.changes;
            let creation = c.layers_updated.is_empty()
                && c.active_layer.is_none()
                && match event.action {
                    formo_api::Action::Undo => c.layers_removed.len() == 1 && c.layers_added.is_empty(),
                    _ => c.layers_added.len() == 1 && c.layers_removed.is_empty(),
                }
                && (c.scenes_changed || !c.topics.contains(&DocumentData));
            (creation || c.layer_folders_changed || c.layer_print_changed || c.layer_template_changed
                || c.project_brick_changed || c.layer_face_opacity_changed || c.layer_pen_changed)
                && c.topics.iter().all(|topic| matches!(topic, Layers | Dimensions | DocumentData))
        });
        // Undoing a transfer restores layer references without reindexing geometry.
        let restored_layer = snapshot.pending_layer_removal.is_some()
            && matches!(reply.events.as_slice(), [event] if event.action == formo_api::Action::Undo);
        snapshot.preserves_parts = restored_layer
            || layer_labels_only || layer_metadata_only || aids_edit || snapshot.pane_style.is_some();
        // The journal includes dimension invalidations for layer switches.
        // Keep this narrower than preserves_parts: a layer lock may invalidate
        // geometry picks while leaving an independent image fully editable.
        snapshot.layer_controls_only = restored_layer || flags_or_template || matches!(reply.events.as_slice(), [event] if {
            use formo_api::EventTopic::{Dimensions, Layers};
            let c = &event.changes;
            !c.reference_images_changed
                && (layer_metadata_only || (c.active_layer.is_some() || !c.layers_updated.is_empty())
                    && c.topics.iter().all(|topic| matches!(topic, Layers | Dimensions)))
        });
        if let [formo_api::Outcome::SceneEdited { id }] = reply.results.as_slice() {
            snapshot.current_view = id.clone();
        }
        if (history || relocating) && changes.is_some_and(|c| c.parent_changes().next().is_some()) {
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
        if !project.scope.ids.is_empty() {
            return Err(Failure::new(
                "scope",
                "Exit the group or component before running a document command.",
            ));
        }
        if project.needs_layer_review(&request) {
            return Err(Failure::new("permission", "Review the transfer in the Layers panel."));
        }
        if Project::has_bound_member_component(&request) {
            return Err(Failure::new(
                "permission",
                "Use Make Component or Make Unique on a selection in the open group.",
            ));
        }
        let (access, _permit) = authorize()?;
        Ok(project.execute(request, access, command, control))
    }

    fn with_template_document<T>(
        &self,
        session: &str,
        revision: &str,
        read: impl FnOnce(&Document) -> Result<T, String>,
    ) -> Result<T, String> {
        let projects = self.lock()?;
        let project = projects.get(session).ok_or("Document closed.")?;
        if !project.scope.ids.is_empty() || project.scope.family.is_some() {
            return Err("Leave group editing before exporting a layer template.".into());
        }
        if project.document.status().revision != revision {
            return Err("Project changed. Export the layer template again.".into());
        }
        read(&project.document)
    }

    pub(crate) fn export_layer_template(
        &self,
        session: &str,
        revision: &str,
    ) -> Result<String, String> {
        self.with_template_document(session, revision, |doc| {
            doc.export_layer_template().map_err(|error| error.message)
        })
    }

    // The staged file is already closed for writing. Recheck the actual model
    // under the same lock as a commit, including writes not yet seen by the UI.
    pub(crate) fn with_current_layer_template(
        &self,
        session: &str,
        revision: &str,
        publish: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        self.with_template_document(session, revision, |_| publish())
    }

    pub(crate) fn export_patterns(
        &self,
        session: &str,
        revision: &str,
        kind: &str,
    ) -> Result<String, String> {
        let projects = self.lock()?;
        let project = projects.get(session).ok_or("Document closed.")?;
        if project.document.status().revision != revision {
            return Err("Project changed. Export the patterns again.".into());
        }
        match kind {
            "lin" => project.document.export_lin(),
            "pat" => project.document.export_pat(),
            _ => return Err("Unknown pattern format.".into()),
        }.map_err(|e| e.message)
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
    // Track only original pointer hits. The document decides which rows
    // belong in the restored selection at the current scope and revision.
    fn remember_selection_hits(
        &mut self,
        event: &formo_api::Event,
        hits: crate::api::SelectionHits,
        retain_loose: bool,
    ) {
        if hits.is_empty() || hits.len() > formo_api::MAX_OBJECT_EDITS {
            return;
        }
        let cache = &mut self.selection_hits;
        let mut total = hits.len() + cache.iter().map(|row| row.hits.len()).sum::<usize>();
        while total > formo_api::MAX_OBJECT_EDITS {
            let Some(old) = cache.pop_front() else { break };
            total -= old.hits.len();
        }
        cache.push_back(StoredHits { revision: event.revision.clone(), hits, retain_loose });
    }

    // Only bind_scoped can issue these internal steps after checking the live
    // path and resolving the selection against the current document revision.
    fn has_bound_member_component(request: &Request) -> bool {
        request.steps.iter().any(|s| matches!(s,
            formo_api::Step::ComponentMembers { .. } | formo_api::Step::MakeUniqueMember { .. }
        ))
    }

    fn needs_layer_review(&self, request: &Request) -> bool {
        request.steps.iter().any(|s| matches!(s, formo_api::Step::RemoveLayer { .. }))
            || request.action == formo_api::Action::Redo
                && self.document.pending_layer_removal().is_some()
    }

    // Keep the approved endpoints, project, edit scope and revision under
    // the same lock through publication. Redo must match the actual top entry.
    fn confirmed_layer_removal(
        &mut self,
        document: &str,
        base: String,
        name: String,
        into: String,
        redo: bool,
        chinese: bool,
    ) -> Result<Snapshot, String> {
        let current = self.document.status();
        if current.document_id != document || current.revision != base
            || !self.scope.ids.is_empty() || self.scope.family.is_some()
            || redo && self.document.pending_layer_removal() != Some((name.as_str(), into.as_str()))
        {
            return Err(if chinese {
                "项目、编辑范围或重做记录已变化，请重新确认图层。"
            } else {
                "Project, edit scope or redo history changed. Review the layers again."
            }.into());
        }
        let mut request = if redo {
            Request::new(formo_api::Action::Redo)
        } else {
            let mut request = Request::new(formo_api::Action::Apply);
            request.steps.push(formo_api::Step::RemoveLayer { name, into });
            request
        };
        request.base = Some(base);
        let reply = self.execute(
            request,
            Access { remove: true, ..Access::OWNER },
            None,
            &RequestControl::default(),
        );
        if let Some(error) = reply.error {
            return Err(if !chinese {
                error.message
            } else {
                match error.code.as_str() {
                    "locked" | "layer" | "hidden" =>
                        "请先显示并解锁源图层、目标图层和受影响的对象及其父级。".into(),
                    "protected" | "protected_mesh" | "definition_conflict" =>
                        "受保护的图元或共享定义无法安全转移，图层保持不变。".into(),
                    "default_layer" | "layer_merge" | "missing_layer" =>
                        "请从非默认图层转移到另一个已有图层。".into(),
                    _ => failure(error),
                }
            });
        }
        let mut snapshot = self.snapshot(vec![])?;
        snapshot.preserves_parts = true;
        snapshot.layer_controls_only = true;
        Ok(snapshot)
    }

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

    fn render_drawing(
        &self,
        drawing: &formo_core::model::display::Drawing<'_>,
        sections: &[formo_core::model::cuts::Section],
        dimensions: &crate::app::units::LengthFormat,
        focus: &scope::Focus,
    ) -> (RenderScene, crate::app::annotations::AnnotationSnapshot) {
        let prefs = self
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .group_display;
        let mut scene = RenderScene::from_native(drawing, dimensions, focus, prefs);
        let mut annotations =
            crate::app::annotations::AnnotationSnapshot::native(sections, drawing);
        scene.bind_dimensions(&self.document, drawing, dimensions, &mut annotations);
        if drawing.aids.show_section_planes {
            scene.show_sections(sections, &annotations);
        }
        if !self.document.labels().is_empty() && (focus.frame.is_none() || !prefs.hides(false)) {
            let layers: HashMap<_, _> = drawing
                .layers
                .iter()
                .filter(|l| l.visible)
                .map(|l| (l.name.as_str(), l.locked))
                .collect();
            for (index, row) in self.document.labels().iter().enumerate() {
                let layer = row.layer.as_deref().unwrap_or(formo_api::DEFAULT_LAYER);
                let Some(&locked) = layers.get(layer) else {
                    continue;
                };
                if !drawing.cuts.contains(row.anchor.map(|v| v as f32)) {
                    continue;
                }
                let editable = focus.frame.is_none() && !locked;
                annotations.push_leader(index, &row.text, row.layer.clone(), editable);
                scene.push_leader(index, row, editable);
            }
        }
        (scene, annotations)
    }

    fn revised_snapshot(
        &mut self,
        selection: Vec<String>,
        events: &[formo_api::Event],
    ) -> Result<Snapshot, String> {
        let mut snapshot = self.snapshot(selection)?;
        if let [event] = events
            && let Some((geometry, guides, dimensions, labels)) =
                self.document.rotation_rows_with_annotations(event, &self.scope.ids)
        {
            snapshot.history_selection = Some(Box::new(crate::api::HistorySelection {
                geometry, guides, dimensions, labels,
            }));
        }
        Ok(snapshot)
    }

    fn snapshot(&mut self, selection: Vec<String>) -> Result<Snapshot, String> {
        self.snapshot_in(selection, None, None)
    }

    fn snapshot_in(
        &mut self,
        mut selection: Vec<String>,
        mut enter: Option<Vec<String>>,
        instances: Option<(usize, bool)>,
    ) -> Result<Snapshot, String> {
        let status = self.document.status();
        let drawing = self.document.window_drawing().map_err(failure)?;
        let focus = if let Some(ids) = &enter {
            scope::Focus::locate(&drawing, ids).map_err(|error| match instances {
                Some((_, true)) => "请先显示或解锁包含这些实例的父组。".to_owned(),
                Some((_, false)) => "Show or unlock the group containing the instances first.".to_owned(),
                None => error,
            })?
        } else {
            match scope::Focus::locate(&drawing, &self.scope.ids) {
                Ok(value) if value.family == self.scope.family => value,
                _ => {
                    // Undo can remove the open container or change its family.
                    enter = Some(vec![]);
                    scope::Focus::locate(&drawing, &[])?
                }
            }
        };
        // Only publish the new scope after validating every direct occurrence.
        let mut instance_counts = None;
        if let Some((elsewhere, chinese)) = instances {
            let mut requested: std::collections::HashSet<_> = selection.iter().collect();
            let mut visible = Vec::new();
            for row in &drawing.items[focus.rows.clone()] {
                if row.depth == focus.depth && row.component && row.definition.is_some()
                    && requested.remove(&row.object.id) && row.editable && row.visible && !row.object.locked
                {
                    visible.push(row.object.id.clone());
                }
            }
            if focus.family.is_some() || !requested.is_empty() {
                return Err(if chinese { "实例路径已改变，请重新选择。" }
                    else { "The instance path changed. Select the instances again." }.into());
            }
            instance_counts = Some((elsewhere, selection.len() - visible.len()));
            selection = visible;
        }
        let units = crate::app::units::UnitsSnapshot::from_native(drawing.units)?;
        let dimensions = units.dimension_format(drawing.dimension_style)?;
        let mut snapshot = Snapshot {
            can_revise_motion: self.document.can_revise_motion(),
            added_guides: drawing.guides.len()..drawing.guides.len(),
            animation: self.document.scenes().animation,
            native_watermarks: (!self.document.scenes().watermarks.empty()).then(|| {
                Box::new(std::array::from_fn(|i| {
                    self.document.scenes().watermarks.bundle(i)
                }))
            }),
            edit_ids: enter.as_ref().unwrap_or(&self.scope.ids).clone(),
            edit_path: focus.names.clone(),
            edit_instances: focus.family,
            solid_tools_available: focus.depth == 0,
            units,
            views_home: self.home.layout.clone(),
            views: self
                .document
                .scenes()
                .views
                .iter()
                .map(|v| {
                    Ok(crate::api::SavedView {
                        id: v.id.clone(),
                        name: v.name.clone(),
                        folder: v.folder.clone(),
                        style: v.style,
                        camera: Some(
                            serde_json::from_value(serde_json::json!(v.camera))
                                .map_err(|_| "无法读取场景相机。")?,
                        ),
                        #[cfg(windows)]
                        photo: None,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?,
            scene_folders: self
                .document
                .scenes()
                .folders
                .iter()
                .map(|f| crate::api::SceneFolder {
                    name: f.name.clone(),
                    parent: f.parent.clone(),
                })
                .collect(),
            session: status.document_id.clone(),
            document_id: Some(status.document_id),
            revision: Some(status.revision),
            name: self.name.clone(),
            history_state: drawing.history.state,
            can_undo: drawing.history.can_undo,
            can_redo: drawing.history.can_redo,
            pending_layer_removal: self.document.pending_layer_removal()
                .map(|(name, into)| (name.to_owned(), into.to_owned())),
            selected: selection.first().cloned(),
            selection,
            instance_counts,
            layer_folders: drawing.layer_folders.to_vec(),
            layers: drawing
                .layers
                .iter()
                .map(|l| Layer {
                    name: l.name.clone(),
                    folder: l.folder.clone(),
                    printable: l.printable,
                    opacity: l.opacity,
                    visible: l.visible,
                    locked: l.locked,
                    rgba: Some(crate::viewport::layer_color(l)),
                    custom_color: l.color.is_some(),
                    drafting: crate::app::drafting::LayerDrafting::native(l, drawing.line_types.color(l)),
                })
                .collect(),
            north_deg: drawing.north_deg,
            drafting: crate::app::drafting::Library::native(
                drawing.hatch_patterns,
                &drawing.line_types.custom,
                self.document.brick_library(),
            ),
            active_layer: drawing.active_layer.into(),
            materials: drawing
                .materials
                .iter()
                .map(|m| Material {
                    name: m.name.to_owned(),
                    color: m.color,
                    texture: drawing.textures.get(m.name).map(|t| t.id.clone()),
                })
                .collect(),
            ..Default::default()
        };
        let mut objects = Vec::new();
        snapshot.terrain.load_site(drawing.site);
        snapshot.site =
            crate::app::site::Snapshot::native(drawing.site, &snapshot.revision, drawing.north_deg);
        let mut groups = Vec::with_capacity(drawing.items.len());
        let hidden_layers: std::collections::HashSet<_> = drawing.layers.iter()
            .filter(|l| !l.visible).map(|l| l.name.as_str()).collect();
        let mut previewable = HashMap::new();
        // A definition can span several groups and the root. Count the
        // occurrences while building the tree, including invisible peers.
        // Item::editable already accounts for the complete ancestor chain.
        let writable = std::cell::LazyCell::new(|| {
            drawing.layers.iter().filter(|l| l.writable())
                .map(|l| l.name.as_str()).collect::<std::collections::HashSet<_>>()
        });
        // A snapshot is shared by all subsequent picks. Check declared
        // references only when a multi-group release is possible at the root.
        let multi_release = focus.depth == 0 && drawing.items.iter()
            .filter(|item| item.depth == 0 && !item.component && item.object.child_count > 0)
            .nth(1).is_some();
        let protected_roots = multi_release.then(|| self.document.protected_release_roots()).flatten();
        // Resolve shared hierarchies once per snapshot, only when the tree
        // actually contains a selectable top-level component with children.
        let container_edits = std::cell::LazyCell::new(|| self.document.container_action_candidates());
        let mut root_index = 0;
        let mut root_protected = false;
        let mut release_blocked = HashMap::new();
        let mut families = HashMap::new();
        let mut component_rows = Vec::new();
        for (at, item) in drawing.items.iter().enumerate() {
            let obj = item.object;
            let layer = obj.layer.as_deref().unwrap_or(DEFAULT_LAYER);
            if multi_release && item.depth == 0 {
                root_index = at;
                root_protected = protected_roots.as_ref().is_none_or(|ids| ids.contains(item.root));
            }
            if focus.family.is_none() && (multi_release || focus.depth > 0)
                && let Some(index) = item.definition.filter(|_| item.component)
            {
                let (count, editable, checked) = families.entry(index).or_insert((0usize, true, false));
                *count += 1;
                *editable &= item.editable && item.terrain.is_none() && obj.child_count == 0;
                if focus.depth == 0 {
                    // A leaf can stay inside a subgroup. Check every peer's
                    // own ancestor path, including peers outside the selection.
                    *editable &= obj.editable && !item.protected_container && !root_protected;
                    if item.depth > 0 {
                        component_rows.push((at, index));
                    }
                } else if *editable && item.depth == focus.depth && focus.rows.contains(&at) {
                    // Check mesh layers once, and only for definitions in scope.
                    if !*checked {
                        let mesh = &drawing.definitions[index];
                        *editable = mesh.pictures.is_none() && writable.contains(DEFAULT_LAYER)
                            && mesh.editable_layers(|name| writable.contains(name));
                        *checked = true;
                    }
                    component_rows.push((at, index));
                }
            }
            if item.depth == 0
                && let Some(display) = item.terrain
            {
                snapshot.terrain.add_surface(
                    &obj.id,
                    &obj.name,
                    item.visible,
                    display,
                    drawing.site,
                );
                if item.visible {
                    snapshot.site.surface(
                        &obj.id,
                        drawing.site.altitude(display.survey).unwrap_or_default(),
                    );
                }
            }
            let text_settings =
                if item.depth == 0 && obj.child_count > 0 && item.editable && item.visible {
                    self.document.text_settings(&obj.id).cloned()
                } else {
                    None
                };
            // Check each mesh once. Single releases still consult only
            // direct loose children. A complete root companion also needs
            // its own check when selected without explicit element hits.
            let direct = !item.component && (item.depth == focus.depth + 1
                || item.depth == 0 && focus.depth == 0);
            let blocked_leaf = (direct || multi_release && item.depth > 0)
                && focus.rows.contains(&at) && obj.child_count == 0 && focus.family.is_none()
                && (!item.editable || !obj.editable || item.terrain.is_some()
                    || item.definition.is_none_or(|i| *release_blocked.entry(i).or_insert_with(|| {
                        let mesh = &drawing.definitions[i];
                        mesh.pictures.is_some() || !writable.contains(DEFAULT_LAYER)
                            || !mesh.editable_layers(|name| writable.contains(name))
                            || mesh.has_hidden_elements()
                            || mesh.attributes.is_some_and(|a| {
                                a.edges.iter().any(|e| e.protected)
                                    || a.faces.iter().any(|f| f.protected)
                            })
                    })));
            let (container_unique, container_explode, container_wrap) = if focus.depth == 0 && item.depth == 0
                && item.component && obj.child_count > 0 && item.visible && item.editable
            {
                let (unique, explode, wrap) = &*container_edits;
                (unique.contains(&obj.id), explode.contains(&obj.id), wrap.contains(&obj.id))
            } else {
                (false, false, false)
            };
            groups.push(OutlinerGroup {
                definition: item.definition.filter(|_| item.component),
                member_unique: false,
                container_unique,
                container_explode,
                container_wrap,
                release_blocked: direct && blocked_leaf,
                // RenderSelection renders the complete definition. Never
                // reveal hidden subelements in a thumbnail. Test each
                // definition once, irrespective of its occurrence count.
                component_preview: item.component
                    && item.visible
                    && item.editable
                    && focus.family.is_none()
                    && item.depth == focus.depth
                    && focus.rows.contains(&at)
                    && item.definition.is_some_and(|i| {
                        *previewable.entry(i).or_insert_with(|| {
                            let d = &drawing.definitions[i];
                            !d.has_hidden_elements() && d.attributes.is_none_or(|attrs| {
                                !attrs.edges.iter().any(|e| e.layer.as_ref().is_some_and(|l| hidden_layers.contains(l.as_str())))
                                    && !attrs.faces.iter().any(|f| f.layer.as_ref().is_some_and(|l| hidden_layers.contains(l.as_str())))
                            })
                        })
                    }),
                nested_source: focus.depth == 0 && item.depth > 0 && item.component
                    && obj.child_count == 0 && item.visible && item.editable,
                component_pin: (item.depth == 0 && item.component && obj.child_count == 0
                    && item.visible && item.editable).then(|| {
                    let offset = obj.drawing_axes.as_deref().map_or([0.; 3], |axes| {
                        item.world.frame.apply(axes.origin)
                    });
                    Box::new((item.drawing_frame().origin, offset))
                }),
                id: obj.id.clone(),
                name: obj.name.clone(),
                parent: item.parent.map(String::from),
                depth: item.depth,
                hidden: obj.hidden,
                locked: obj.locked,
                component: item.component,
                painted: obj.material.is_some(),
                picture: item.definition.is_some_and(|i| drawing.definitions[i].pictures.is_some()),
                billboard: item.definition.is_some_and(|i| drawing.definitions[i].pictures
                    .is_some_and(|rows| rows.iter().any(|row| row.face_me))),
                solid_text: text_settings.is_some(),
                protected_text: item.depth == 0 && obj.child_count > 0
                    && text_settings.is_none() && self.document.has_text_record(&obj.id),
                text_settings,
                layer: layer.into(),
                material: obj.material.clone(),
            });
            // Keep stricter descendant and plugin gates on the outer group.
            // The single-wrapper gesture never uses its own release flag.
            if multi_release && (item.depth > 0 || obj.child_count > 0) {
                groups[root_index].release_blocked |= root_protected || item.protected_container
                    || !item.editable || !obj.editable || item.terrain.is_some() || blocked_leaf;
            }
            if focus.rows.contains(&at) && item.depth == focus.depth {
                let loose = !item.component || focus.family.is_some();
                let leaf = item
                    .definition
                    .filter(|_| obj.child_count == 0)
                    .map(|i| &drawing.definitions[i]);
                objects.push(Object {
                    placement: leaf
                        .filter(|_| loose && item.editable && item.visible)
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
                                && (focus.frame.is_none()
                                    || !item.component && !drawing.definitions[i].can_offset())
                                && loose
                                && drawing.definitions[i].profile
                        })
                        .map(|_| item.world.frame.apply([0., 0., 1.])),
                    id: obj.id.clone(),
                    name: obj.name.clone(),
                    kind: "group".into(),
                    material: obj.material.clone(),
                    bounds: item.bounds.map(|bb| bb.map(|p| p.map(|c| c as f32))),
                    scale: item.absolute_scale(),
                    texture_sides: leaf.map_or([false; 2], |d| {
                        d.texture_sides(item.material, drawing.textures)
                    }),
                    depth: 0,
                    layer: layer.into(),
                    hidden: !item.visible,
                    locked: obj.locked,
                    editable: item.editable,
                });
            }
        }
        for (row, definition) in component_rows {
            let (count, editable, _) = families[&definition];
            if focus.depth == 0 {
                groups[row].release_blocked |= !editable || count > formo_api::MAX_OBJECT_EDITS;
            } else {
                groups[row].member_unique = editable && count > 1;
            }
        }
        let (mut scene, annotations) =
            self.render_drawing(&drawing, self.document.sections(), &dimensions, &focus);
        snapshot.annotations = annotations;
        scene.camera_home = self.home.camera;
        snapshot.mesh = Some(scene);
        snapshot.objects = Some(objects);
        let has_hidden = groups.iter().any(|g| g.hidden)
            || drawing.definitions.iter().any(|d| d.has_hidden_elements());
        snapshot.can_unhide_all = has_hidden
            && self
                .document
                .hidden_selection(&snapshot.edit_ids, false)
                .is_ok_and(|s| !s.is_empty());
        snapshot.can_unhide_last = snapshot.can_unhide_all
            && self
                .document
                .hidden_selection(&snapshot.edit_ids, true)
                .is_ok_and(|s| !s.is_empty());
        snapshot.outliner_groups = Some(groups);
        if let Some(ids) = enter {
            self.scope = focus.scope(ids);
            self.last_edit = None;
        }
        Ok(snapshot)
    }
}
