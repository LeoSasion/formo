//! Native project structure, review and independently validated BIM delivery.
use std::{collections::BTreeMap, path::PathBuf, sync::mpsc, time::Duration};

use eframe::egui::{self, Context, Key, ScrollArea, Ui};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Workbench;
use crate::{
    api::{self, Request},
    chrome,
};

type Properties = BTreeMap<String, BTreeMap<String, String>>;

#[derive(Deserialize)]
struct SpatialSpec {
    attributes: Vec<String>,
    psets: Properties,
}

#[derive(Deserialize)]
struct ObjectSpec {
    tag_required: bool,
    #[serde(default)]
    layer_required: bool,
    predefined_types: BTreeMap<String, Vec<String>>,
    psets: Properties,
}

#[derive(Deserialize)]
struct BimObject {
    id: String,
    name: String,
    #[serde(rename = "class")]
    class_name: String,
    spec: Option<ObjectSpec>,
    data: Value,
}

#[derive(Deserialize)]
struct Check {
    key: String,
    number: u32,
    label: String,
}

#[derive(Deserialize)]
struct Outcome {
    key: String,
    status: String,
    automatic: Vec<Value>,
}

#[derive(Deserialize)]
struct Report {
    checks: Vec<Outcome>,
    issues: Vec<Value>,
    model_fingerprint: String,
}

#[derive(Deserialize)]
struct Workflow {
    revision: String,
    project: Value,
    today: String,
    nonce: String,
    forms: BTreeMap<String, Vec<(String, String, String, String)>>,
    spatial: BTreeMap<String, SpatialSpec>,
    quality: BTreeMap<String, Vec<Check>>,
    conditional_fields: Vec<String>,
    disciplines: Vec<String>,
    roles: Vec<String>,
    file_kinds: Vec<String>,
    file_types: Vec<String>,
    objects: Vec<BimObject>,
    sheets: usize,
    dependencies: Vec<String>,
    report: Report,
}

#[derive(Deserialize)]
struct Package {
    state: String,
    error: Option<String>,
}

enum Event {
    Workflow(Result<Workflow, String>),
    Validator(Option<PathBuf>),
    Package(Result<Package, String>),
    Saved(Result<Option<PathBuf>, String>),
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Page {
    #[default]
    Project,
    Spatial,
    Quality,
    Output,
    Objects,
}

pub(super) struct BimDelivery {
    open: bool,
    events: (mpsc::Sender<Event>, mpsc::Receiver<Event>),
    workflow: Option<Workflow>,
    owner: Option<String>,
    pending: bool,
    applying: bool,
    page: Page,
    project_section: String,
    node: String,
    next_id: u32,
    object: usize,
    check: usize,
    confirm_review: bool,
    validator: Option<PathBuf>,
    picking: bool,
    packaging: bool,
    package_ready: bool,
    saving: bool,
    poll_at: f64,
    status: Option<String>,
}

impl Default for BimDelivery {
    fn default() -> Self {
        Self {
            open: false,
            events: mpsc::channel(),
            workflow: None,
            owner: None,
            pending: false,
            applying: false,
            page: Page::Project,
            project_section: "project".into(),
            node: "site".into(),
            next_id: 0,
            object: 0,
            check: 0,
            confirm_review: false,
            validator: None,
            picking: false,
            packaging: false,
            package_ready: false,
            saving: false,
            poll_at: 0.0,
            status: None,
        }
    }
}

impl Workbench {
    pub(super) fn open_bim_delivery(&mut self, ctx: &Context, object: bool) {
        if self.busy || self.session.is_none() || self.bim_delivery.open {
            return;
        }
        let state = &mut self.bim_delivery;
        if state.owner != self.session {
            state.packaging = false;
            state.package_ready = false;
            state.owner = self.session.clone();
        }
        state.open = true;
        state.page = if object { Page::Objects } else { Page::Project };
        state.object = 0;
        state.check = 0;
        state.confirm_review = false;
        state.status = None;
        self.load_bim_delivery(ctx);
    }

    fn load_bim_delivery(&mut self, ctx: &Context) {
        let Some(url) = self.session_url("bim-delivery") else {
            return;
        };
        let state = &mut self.bim_delivery;
        state.pending = true;
        state.workflow = None;
        let tx = state.events.0.clone();
        let ctx = ctx.clone();
        api::fetch(Request::get(url), move |response| {
            let _ = tx.send(Event::Workflow(response.and_then(super::delivery::decode)));
            ctx.request_repaint();
        });
    }

    pub(super) fn bim_delivery_modal(&self) -> bool {
        self.bim_delivery.open
    }

    pub(super) fn poll_bim_delivery(&mut self, ctx: &Context) {
        let state = &mut self.bim_delivery;
        while let Ok(event) = state.events.1.try_recv() {
            match event {
                Event::Workflow(result) => {
                    state.pending = false;
                    match result {
                        Ok(mut snapshot) => {
                            if !snapshot.project["spatial"]["site"].is_object() {
                                snapshot.project["spatial"]["site"] = json!({
                                    "id": format!("{}-site", snapshot.nonce),
                                    "kind": "site", "name": "",
                                });
                            }
                            if snapshot.project["review"]["date"].is_null() {
                                snapshot.project["review"]["date"] = json!(snapshot.today);
                            }
                            state.workflow = Some(snapshot);
                        }
                        Err(error) => state.status = Some(error),
                    }
                }
                Event::Validator(path) => {
                    state.picking = false;
                    if path.is_some() {
                        state.validator = path;
                    }
                }
                Event::Package(result) => match result {
                    Ok(package) => {
                        state.package_ready = package.state == "ready";
                        state.packaging = package.state == "working";
                        state.status = package.error;
                    }
                    Err(error) => {
                        state.packaging = false;
                        state.status = Some(error);
                    }
                },
                Event::Saved(result) => {
                    state.saving = false;
                    state.status = match result {
                        Ok(Some(path)) => Some(path.display().to_string()),
                        Ok(None) => None,
                        Err(error) => Some(error),
                    };
                }
            }
        }
        if state.applying && !self.busy {
            state.applying = false;
            state.status = self.error.clone();
            let changed = state
                .workflow
                .as_ref()
                .is_some_and(|data| self.modeling.revision() != Some(&data.revision));
            if changed {
                state.package_ready = false;
                state.confirm_review = false;
                self.load_bim_delivery(ctx);
            }
        }
        let state = &mut self.bim_delivery;
        if state.packaging && state.owner == self.session {
            let time = ctx.input(|input| input.time);
            if time >= state.poll_at {
                state.poll_at = time + 0.8;
                if let Some(url) = self.session_url("bim-delivery-package") {
                    self.delivery_package_request(ctx, Request::get(url));
                }
            }
            ctx.request_repaint_after(Duration::from_millis(800));
        }
    }

    fn delivery_package_request(&self, ctx: &Context, request: Request) {
        let owner = self.bim_delivery.events.0.clone();
        let ctx = ctx.clone();
        api::fetch(request, move |response| {
            let _ = owner.send(Event::Package(response.and_then(super::delivery::decode)));
            ctx.request_repaint();
        });
    }

    pub(super) fn bim_delivery_dialog(&mut self, ctx: &Context) {
        if !self.bim_delivery.open {
            return;
        }
        let zh = self.t("en", "zh-CN") == "zh-CN";
        let l = |en, cn| if zh { cn } else { en };
        let title = l("Project & Delivery", "项目与交付");
        let token = self.private_desktop_token().map(str::to_owned);
        let private = token.is_some();
        let state = &mut self.bim_delivery;
        let mut finish = false;
        let mut apply = None;
        let mut pick = false;
        let mut build = false;
        let mut save = false;
        chrome::modal(ctx, "bim-delivery", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 800.0));
            chrome::dialog_title(
                ui,
                if state.page == Page::Objects {
                    l("Türkiye Object Data", "Türkiye 对象资料")
                } else {
                    title
                },
            );
            ui.label(&self.document_name);
            if state.page != Page::Objects {
                ui.horizontal_wrapped(|ui| {
                    for (page, label, glyph) in [
                        (
                            Page::Project,
                            l("Project information", "项目信息"),
                            "panel_bim",
                        ),
                        (
                            Page::Spatial,
                            l("Spatial hierarchy", "空间层级"),
                            "layers_order",
                        ),
                        (
                            Page::Quality,
                            l("Quality review", "质量审查"),
                            "sheet_items",
                        ),
                        (Page::Output, l("Delivery package", "交付包"), "sheet_pages"),
                    ] {
                        let (_, rect) = ui.allocate_space(egui::vec2(42.0, 42.0));
                        let response = chrome::sidebar_tab(
                            ui,
                            rect,
                            ui.id().with(page as u8),
                            self.icons.image(glyph, 22.0),
                            label,
                            state.page == page,
                            None,
                        );
                        if chrome::sidebar_hint(response, label, true).clicked() {
                            state.page = page;
                        }
                    }
                });
            }
            ui.separator();
            ui.add_enabled_ui(!state.applying && !state.packaging && !state.picking, |ui| {
                ScrollArea::vertical().id_salt(state.page as u8)
                    .max_height((ctx.content_rect().height() - 210.0).clamp(180.0, 430.0))
                    .min_scrolled_height((ctx.content_rect().height() - 240.0).clamp(140.0, 310.0))
                    .show(ui, |ui| {
                        match (&mut state.workflow, state.page) {
                            (Some(data), Page::Project) => project_form(ui, data, &mut state.project_section, zh),
                            (Some(data), Page::Spatial) => spatial_form(ui, data, &mut state.node, &mut state.next_id, zh),
                            (Some(data), Page::Quality) => {
                                if quality_form(ui, data, &self.document_name, &mut state.check,
                                                &mut state.confirm_review, zh)
                                {
                                    apply = Some(json!({"op": "delivery_project_set", "expected": data.revision,
                                                       "project": data.project, "confirm": true}));
                                }
                            }
                            (Some(data), Page::Objects) => object_form(ui, data, &mut state.object, zh),
                            (Some(data), Page::Output) => {
                                ui.label(format!("{} {}", data.sheets, l("model-linked sheets", "张模型关联图纸")));
                                ui.label(l("IFC4X3_ADD2, source FORMO project, PDF/A-1b sheets, quality reports and hash manifest.",
                                           "包含 IFC4X3_ADD2、FORMO 源工程、PDF/A-1b 图纸、质量报告和哈希清单。"));
                                ui.label(l("The package uses the project data applied to the current document.",
                                           "交付包使用已应用到当前文档的项目资料。"));
                                if !data.dependencies.is_empty() {
                                    ui.label(format!("{} {}", l("Install delivery dependencies", "请安装交付依赖"),
                                                     data.dependencies.join(", ")));
                                }
                                if !private {
                                    ui.label(l("Open the packaged desktop app to run the selected validator.",
                                               "请使用已打包的桌面应用运行所选验证器。"));
                                }
                                ui.horizontal_wrapped(|ui| {
                                    pick = ui.add_enabled(private, egui::Button::new(
                                        l("Choose veraPDF CLI…", "选择 veraPDF CLI…"))).clicked();
                                    if let Some(path) = &state.validator {
                                        ui.label(path.display().to_string());
                                    }
                                });
                                let current = self.modeling.revision() == Some(&data.revision);
                                build = ui.add_enabled(
                                    private && current && data.dependencies.is_empty() && data.sheets > 0
                                        && state.validator.is_some(),
                                    egui::Button::new(l("Validate and build ZIP", "验证并生成 ZIP")),
                                ).clicked();
                                save = ui.add_enabled(state.package_ready && !state.saving, egui::Button::new(
                                    l("Save verified ZIP…", "保存已验证的 ZIP…"))).clicked();
                                ui.separator();
                                ui.heading(l("Preflight", "预检结果"));
                                for issue in &data.report.issues {
                                    ui.label(detail(issue));
                                }
                            }
                            (None, _) if state.pending => { ui.spinner(); }
                            (None, _) => {}
                        }
                    });
            });
            if state.packaging {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(l(
                        "Validating the IFC and archival sheets…",
                        "正在验证 IFC 和归档图纸…",
                    ));
                });
            }
            if let Some(message) = &state.status {
                ui.label(message);
            }
            let blocked = state.applying || state.packaging || state.picking || state.saving;
            chrome::dialog_actions(ui, |ui| {
                finish = ui
                    .add_enabled(!blocked, egui::Button::new(l("Close", "关闭")))
                    .clicked();
                if let Some(data) = &state.workflow
                    && state.page != Page::Output
                    && ui
                        .add_enabled(
                            !blocked && !self.busy,
                            egui::Button::new(l("Apply", "应用")),
                        )
                        .clicked()
                {
                    apply = if state.page == Page::Objects {
                        data.objects.get(state.object).filter(|obj| obj.spec.is_some()).map(|obj|
                            json!({"op": "delivery_object_set", "expected": data.revision, "id": obj.id, "data": obj.data}))
                    } else {
                        Some(
                            json!({"op": "delivery_project_set", "expected": data.revision, "project": data.project}),
                        )
                    };
                }
            });
            finish |= !blocked && ctx.input(|input| input.key_pressed(Key::Escape));
        });
        if finish {
            self.bim_delivery.open = false;
            self.bim_delivery.workflow = None;
        } else if let Some(args) = apply {
            self.bim_delivery.applying = true;
            self.bim_delivery.status = None;
            self.edit(ctx, args);
        } else if pick {
            self.bim_delivery.picking = true;
            let tx = self.bim_delivery.events.0.clone();
            let ctx = ctx.clone();
            api::pick_local_path(
                l("Choose veraPDF CLI", "选择 veraPDF CLI"),
                "veraPDF CLI",
                &["jar", "exe"],
                move |path| {
                    let _ = tx.send(Event::Validator(path));
                    ctx.request_repaint();
                },
            );
        } else if build && let Some(url) = self.session_url("bim-delivery-package") {
            let state = &mut self.bim_delivery;
            let data = state.workflow.as_ref().unwrap();
            state.packaging = true;
            state.package_ready = false;
            state.poll_at = ctx.input(|input| input.time) + 1.0;
            let request = api::json_request(
                url,
                json!({
                    "expected": data.revision, "validator": state.validator, "language": l("en", "zh-CN"),
                    "token": token,
                }),
            );
            self.delivery_package_request(ctx, request);
        } else if save && let Some(url) = self.session_url("bim-delivery-zip") {
            self.bim_delivery.saving = true;
            let tx = self.bim_delivery.events.0.clone();
            let ctx = ctx.clone();
            let name = format!(
                "{} - Delivery.zip",
                std::path::Path::new(&self.document_name)
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or("FORMO")
            );
            let protected = self.export_protected_paths();
            api::fetch(Request::get(url), move |response| {
                let done = move |result| {
                    let _ = tx.send(Event::Saved(result));
                    ctx.request_repaint();
                };
                match response {
                    Ok(bytes) => api::save_artifact(name, None, "ZIP", "zip", bytes, protected, done),
                    Err(error) => done(Err(error)),
                }
            });
        }
    }
}

fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("; "),
        other => other.to_string(),
    }
}

fn choice(ui: &mut Ui, id: &str, label: &str, value: &mut Value, options: Vec<(Value, String)>) {
    let selected = options
        .iter()
        .find(|(key, _)| key == value)
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| value_text(value));
    ui.label(label);
    chrome::combo_box(id)
        .width(300.0)
        .selected_text(selected)
        .show_ui(ui, |ui| {
            for (key, name) in options {
                chrome::combo_option(ui, value, key, name);
            }
        });
}

fn codes(values: &[String]) -> Vec<(Value, String)> {
    std::iter::once((Value::Null, "—".into()))
        .chain(values.iter().map(|value| (json!(value), value.clone())))
        .collect()
}

fn field(ui: &mut Ui, key: &str, label: &str, value: &mut Value, kind: &str, zh: bool) {
    ui.push_id(key, |ui| {
        if matches!(kind, "IfcBoolean" | "bool" | "boolean") {
            choice(
                ui,
                "bool",
                label,
                value,
                vec![
                    (Value::Null, "—".into()),
                    (json!(true), if zh { "是" } else { "Yes" }.into()),
                    (json!(false), if zh { "否" } else { "No" }.into()),
                ],
            );
        } else {
            ui.label(label);
            let mut text = value_text(value);
            if ui
                .add(
                    egui::TextEdit::singleline(&mut text)
                        .id_salt(key)
                        .desired_width(ui.available_width())
                        .char_limit(4000),
                )
                .changed()
            {
                *value = json!(text);
            }
        }
    });
}

fn project_form(ui: &mut Ui, data: &mut Workflow, section: &mut String, zh: bool) {
    let names = [
        ("project", "Project", "项目"),
        ("application", "Application", "申请"),
        ("applicability", "Applicability", "适用性"),
        ("author", "Participants", "参与方"),
        ("crs", "Coordinates", "坐标系"),
        ("filename", "File naming", "文件命名"),
        ("survey", "Survey", "测绘"),
    ];
    ui.horizontal_wrapped(|ui| {
        for (key, en, cn) in names {
            if ui
                .selectable_label(section == key, if zh { cn } else { en })
                .clicked()
            {
                *section = key.into();
            }
        }
    });
    let target = if section == "project" {
        &mut data.project
    } else {
        &mut data.project[section.as_str()]
    };
    for (key, en, _, kind) in &data.forms[section.as_str()] {
        let label = if zh {
            chinese_field(key).unwrap_or(en)
        } else {
            en
        };
        let set = match key.as_str() {
            "discipline" => Some(&data.disciplines),
            "role" | "organization_role" => Some(&data.roles),
            "kind" => Some(&data.file_kinds),
            "type" => Some(&data.file_types),
            _ => None,
        };
        if let Some(set) = set {
            choice(ui, key, label, &mut target[key], codes(set));
        } else {
            field(ui, key, label, &mut target[key], kind, zh);
        }
    }
}

fn spatial_form(
    ui: &mut Ui,
    data: &mut Workflow,
    selected: &mut String,
    next_id: &mut u32,
    zh: bool,
) {
    let l = |en, cn| if zh { cn } else { en };
    let spatial = &mut data.project["spatial"];
    let collections = [
        (
            "buildings",
            "building",
            l("Buildings", "建筑"),
            l("Add building", "添加建筑"),
        ),
        (
            "storeys",
            "storey",
            l("Storeys", "楼层"),
            l("Add storey", "添加楼层"),
        ),
    ];
    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_label(selected == "site", l("Site", "场地"))
            .clicked()
        {
            *selected = "site".into();
        }
        for (group, kind, _, add) in collections {
            if ui.button(add).clicked() {
                if !spatial[group].is_array() {
                    spatial[group] = json!([]);
                }
                *next_id += 1;
                *selected = format!("{}-{}", data.nonce, next_id);
                spatial[group]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id": selected, "kind": kind, "name": ""}));
            }
        }
    });
    let mut current = None;
    let mut buildings = vec![(Value::Null, "—".into())];
    for (group, kind, title, _) in collections {
        if let Some(nodes) = spatial[group].as_array() {
            ui.horizontal_wrapped(|ui| {
                ui.label(title);
                for (index, node) in nodes.iter().enumerate() {
                    let id = node["id"].as_str().unwrap_or_default();
                    let text = node["name"]
                        .as_str()
                        .filter(|name| !name.is_empty())
                        .unwrap_or(id);
                    let text = if text == id {
                        format!("{} {}", title, index + 1)
                    } else {
                        text.into()
                    };
                    if kind == "building" {
                        buildings.push((node["id"].clone(), text.clone()));
                    }
                    if ui.selectable_label(selected == id, text).clicked() {
                        *selected = id.to_owned();
                    }
                    if selected == id {
                        current = Some((group, kind, index));
                    }
                }
            });
        }
    }
    let (kind, node) = if let Some((group, kind, index)) = current {
        if ui.button(l("Remove selected", "移除当前项")).clicked() {
            spatial[group].as_array_mut().unwrap().remove(index);
            *selected = "site".into();
            return;
        }
        (kind, &mut spatial[group][index])
    } else {
        ("site", &mut spatial["site"])
    };
    let schema = &data.spatial[kind];
    let mut fields = schema.attributes.clone();
    for name in ["long_name", "object_type"] {
        if !fields.iter().any(|field| field == name) {
            fields.push(name.into());
        }
    }
    if kind == "storey" {
        fields.push("code".into());
        choice(
            ui,
            "building",
            l("Parent building", "所属建筑"),
            &mut node["building_id"],
            buildings,
        );
    }
    for key in fields {
        let label = if key == "name" {
            l("Name", "名称")
        } else if zh {
            chinese_field(&key).unwrap_or(&key)
        } else {
            &key
        };
        let typ = if key.ends_with("elevation") {
            "float"
        } else {
            "text"
        };
        field(ui, &key, label, &mut node[&key], typ, zh);
    }
    psets(ui, node, &schema.psets, &data.conditional_fields, zh);
}

fn psets(ui: &mut Ui, node: &mut Value, properties: &Properties, conditional: &[String], zh: bool) {
    for (pset, properties) in properties {
        chrome::section(ui, ("bim-pset", pset), pset, false, |ui| {
            for (key, kind) in properties {
                field(ui, key, key, &mut node["psets"][pset][key], kind, zh);
                let exception = format!("{pset}.{key}");
                if conditional.contains(&exception) {
                    field(
                        ui,
                        &exception,
                        if zh {
                            "例外说明"
                        } else {
                            "Exception evidence"
                        },
                        &mut node["exceptions"][&exception],
                        "text",
                        zh,
                    );
                }
            }
        });
    }
}

fn detail(item: &Value) -> String {
    if let Some(text) = item.as_str() {
        return text.to_owned();
    }
    let scope = ["object", "field", "message"]
        .iter()
        .filter_map(|key| item[*key].as_str())
        .filter(|text| !text.is_empty());
    scope.collect::<Vec<_>>().join(" · ")
}

fn quality_form(
    ui: &mut Ui,
    data: &mut Workflow,
    document: &str,
    selected: &mut usize,
    confirmed: &mut bool,
    zh: bool,
) -> bool {
    let l = |en, cn| if zh { cn } else { en };
    let report = &data.report;
    let issues = |spatial| {
        report.issues.iter().any(|item| {
            let field = item["field"].as_str().unwrap_or_default();
            let is_spatial = field.starts_with("spatial") || field.contains("storey");
            (is_spatial == spatial) && item["class"] == "IfcProject"
        })
    };
    let matches = data.project["review"]["model_fingerprint"].as_str()
        == Some(report.model_fingerprint.as_str());
    let project_complete = !issues(false);
    let spatial_complete = !issues(true);
    let summary = |ui: &mut Ui| {
        ui.heading(l("Preflight", "检查结果"));
        for (index, (label, complete)) in [
            (l("Project information", "项目资料"), project_complete),
            (l("Buildings and storeys", "建筑与楼层"), spatial_complete),
            (l("Model quality review", "模型质量复核"), matches),
        ]
        .into_iter()
        .enumerate()
        {
            ui.push_id(index, |ui| {
                let (_, rect) = super::inspector::collection_row(ui, label, index == 2, 0.0, false);
                super::inspector::row_text(ui, rect, label, 11.0, chrome::colors(ui).ink);
                let status = if complete {
                    l("Recorded", "已填写")
                } else {
                    l("Pending", "待确认")
                };
                ui.painter().text(
                    rect.right_center() - egui::vec2(11.0, 0.0),
                    egui::Align2::RIGHT_CENTER,
                    status,
                    egui::FontId::proportional(14.0),
                    chrome::colors(ui).muted,
                );
            });
        }
        ui.separator();
        ui.heading(l("Current model", "当前模型"));
        ui.label(document);
    };
    if ui.available_width() >= 620.0 {
        ui.columns(2, |columns| {
            summary(&mut columns[0]);
            quality_review(&mut columns[1], data, selected, confirmed, zh)
        })
    } else {
        summary(ui);
        ui.separator();
        quality_review(ui, data, selected, confirmed, zh)
    }
}

fn quality_review(
    ui: &mut Ui,
    data: &mut Workflow,
    selected: &mut usize,
    confirmed: &mut bool,
    zh: bool,
) -> bool {
    let l = |en, cn| if zh { cn } else { en };
    let family = if data.project["filename"]["discipline"] == "MM" {
        "MM"
    } else {
        "OTHER"
    };
    let review = &mut data.project["review"];
    let matches =
        review["model_fingerprint"].as_str() == Some(data.report.model_fingerprint.as_str());
    ui.heading(l("Quality review", "质量复核"));
    ui.label(if matches {
        l(
            "Saved review matches the checked model.",
            "已保存的审查与预检模型一致。",
        )
    } else {
        l(
            "Review confirmation is needed for this model revision.",
            "此模型版本需要确认审查。",
        )
    });
    field(
        ui,
        "reviewer",
        l("Reviewer", "审查人"),
        &mut review["reviewer"],
        "text",
        zh,
    );
    field(
        ui,
        "date",
        l("Review date (YYYY-MM-DD)", "审查日期 (YYYY-MM-DD)"),
        &mut review["date"],
        "text",
        zh,
    );
    let rows = &data.quality[family];
    *selected = (*selected).min(rows.len().saturating_sub(1));
    chrome::combo_box("checks")
        .width(ui.available_width().min(320.0))
        .selected_text(
            rows.get(*selected)
                .map(|row| check_label(row, zh))
                .unwrap_or_default(),
        )
        .show_ui(ui, |ui| {
            for (index, row) in rows.iter().enumerate() {
                chrome::combo_option(ui, selected, index, check_label(row, zh));
            }
        });
    if let Some(row) = rows.get(*selected) {
        if let Some(result) = data
            .report
            .checks
            .iter()
            .find(|result| result.key == row.key)
        {
            ui.label(match result.status.as_str() {
                "pass" => l("Saved preflight passed", "已保存的预检通过"),
                "fail" => l("Saved preflight needs changes", "已保存的预检需要修改"),
                _ => l("Saved preflight pending", "已保存的预检待确认"),
            });
            for item in &result.automatic {
                ui.label(detail(item));
            }
        }
        let answer = &mut review["answers"][&row.key];
        choice(
            ui,
            "answer",
            l("Review answer", "审查结论"),
            &mut answer["answer"],
            vec![
                (Value::Null, l("Pending", "待审查").into()),
                (json!("yes"), l("Yes", "通过").into()),
                (json!("no"), l("No", "不通过").into()),
                (json!("na"), l("Not applicable", "不适用").into()),
            ],
        );
        field(
            ui,
            "evidence",
            l("Evidence / reference", "证据 / 参考"),
            &mut answer["evidence"],
            "text",
            zh,
        );
    }
    ui.checkbox(
        confirmed,
        l("I have reviewed the current model.", "已完成当前模型复核"),
    );
    ui.add_enabled(
        *confirmed,
        egui::Button::new(l("Confirm review for current model", "确认当前模型的审查")),
    )
    .clicked()
}

fn object_form(ui: &mut Ui, data: &mut Workflow, selected: &mut usize, zh: bool) {
    let l = |en, cn| if zh { cn } else { en };
    if data.objects.is_empty() {
        ui.label(l(
            "Classify a BIM object in the BIM panel first.",
            "请先在 BIM 面板分类对象。",
        ));
        return;
    }
    *selected = (*selected).min(data.objects.len() - 1);
    chrome::combo_box("objects")
        .width(400.0)
        .selected_text(&data.objects[*selected].name)
        .show_ui(ui, |ui| {
            for (index, object) in data.objects.iter().enumerate() {
                chrome::combo_option(
                    ui,
                    selected,
                    index,
                    format!("{} · {}", object.class_name, object.name),
                );
            }
        });
    let mut spaces = vec![(Value::Null, "—".into())];
    spaces.extend(
        data.objects
            .iter()
            .filter(|obj| obj.class_name == "IfcSpace")
            .map(|obj| (json!(obj.id), obj.name.clone())),
    );
    let object = &mut data.objects[*selected];
    let Some(schema) = &object.spec else {
        ui.label(l(
            "The release profile has no verified category for this class.",
            "交付档案未包含此 IFC 类别。",
        ));
        return;
    };
    let current = &mut object.data;
    let mut storeys = vec![(Value::Null, "—".into())];
    if let Some(nodes) = data.project["spatial"]["storeys"].as_array() {
        storeys.extend(
            nodes
                .iter()
                .map(|node| (node["id"].clone(), value_text(&node["name"]))),
        );
    }
    choice(
        ui,
        "storey",
        l("Assigned storey", "所属楼层"),
        &mut current["storey_id"],
        storeys,
    );
    if object.class_name == "IfcSpace" {
        field(
            ui,
            "room",
            l("Room number", "房间编号"),
            &mut current["room_number"],
            "text",
            zh,
        );
    } else {
        choice(
            ui,
            "space",
            l("Assigned space", "所属空间"),
            &mut current["space_id"],
            spaces,
        );
        field(
            ui,
            "material",
            l("Material and strength", "材料与强度"),
            &mut current["material"],
            "text",
            zh,
        );
    }
    choice(
        ui,
        "discipline",
        l("Discipline", "专业"),
        &mut current["discipline"],
        codes(&data.disciplines),
    );
    choice(
        ui,
        "separator",
        l("Description separators", "描述分隔符"),
        &mut current["separator"],
        vec![
            (Value::Null, "EK-5 (_)".into()),
            (json!("annex5"), "EK-5 (_)".into()),
            (json!("article11"), "Article 11 (-)".into()),
        ],
    );
    field(
        ui,
        "description",
        l("Description tokens", "描述字段"),
        &mut current["description"],
        "text",
        zh,
    );
    if let Some(types) = schema.predefined_types.get("IFC4X3_ADD2") {
        choice(
            ui,
            "predefined",
            "PredefinedType",
            &mut current["predefined_type"],
            codes(types),
        );
    }
    field(
        ui,
        "object_type",
        "ObjectType",
        &mut current["object_type"],
        "text",
        zh,
    );
    if schema.tag_required {
        field(ui, "tag", "Tag", &mut current["tag"], "text", zh);
    }
    if schema.layer_required {
        chrome::section(ui, "bim-layers", l("Material layers", "材料层"), false, |ui| {
            for (key, label) in [
                ("thickness", l("Thickness (m)", "厚度 (m)")),
                ("offset", l("Offset (m)", "偏移 (m)")),
            ] {
                field(ui, key, label, &mut current["layer"][key], "float", zh);
            }
            choice(
                ui,
                "axis",
                l("Layer direction", "层方向"),
                &mut current["layer"]["axis"],
                codes(&["AXIS1".into(), "AXIS2".into(), "AXIS3".into()]),
            );
            choice(
                ui,
                "sense",
                l("Direction sense", "方向正负"),
                &mut current["layer"]["sense"],
                codes(&["POSITIVE".into(), "NEGATIVE".into()]),
            );
            if !current["layers"].is_array() {
                current["layers"] = json!([]);
            }
            let layers = current["layers"].as_array_mut().unwrap();
            let mut remove = None;
            for (index, layer) in layers.iter_mut().enumerate() {
                ui.push_id(index, |ui| {
                    field(
                        ui,
                        "material",
                        l("Material", "材料"),
                        &mut layer["material"],
                        "text",
                        zh,
                    );
                    field(
                        ui,
                        "thickness",
                        l("Thickness (m)", "厚度 (m)"),
                        &mut layer["thickness"],
                        "float",
                        zh,
                    );
                    if ui.button(l("Remove layer", "移除材料层")).clicked() {
                        remove = Some(index);
                    }
                });
            }
            if let Some(index) = remove {
                layers.remove(index);
            }
            if ui
                .add_enabled(
                    layers.len() < 100,
                    egui::Button::new(l("Add layer", "添加材料层")),
                )
                .clicked()
            {
                layers.push(json!({}));
            }
        });
    }
    psets(ui, current, &schema.psets, &[], zh);
}

fn check_label(row: &Check, zh: bool) -> String {
    let label: (&str, &str) = match row.key.as_str() {
        "project" => ("Project information", "项目信息"),
        "hierarchy" => ("Spatial hierarchy", "空间层级"),
        "storeys" => ("Building storeys", "建筑楼层"),
        "classes" => ("IFC classification", "IFC 分类"),
        "properties" => ("Object properties", "对象属性"),
        "psets" => ("Property sets", "属性集"),
        "object_names" => ("Object names", "对象名称"),
        "space_names" => ("Space numbers", "空间编号"),
        "geometry" => ("Model geometry", "模型几何"),
        "filename" => ("Delivery file name", "交付文件名"),
        "file_size" => ("File size", "文件大小"),
        "schema" => ("Independent IFC schema validation", "独立 IFC 架构校验"),
        "pdf_model" => ("Model-linked PDF/A", "模型关联 PDF/A"),
        "crs" => ("Coordinate reference system", "坐标参考系统"),
        "version" => ("IFC version", "IFC 版本"),
        _ => (&row.label, &row.label),
    };
    format!("{}. {}", row.number, if zh { label.1 } else { label.0 })
}

fn chinese_field(key: &str) -> Option<&'static str> {
    Some(match key {
        "name" => "项目编号",
        "project_type" => "项目类型",
        "description" => "说明",
        "long_name" => "完整名称",
        "phase" => "项目阶段",
        "authority_reference" => "主管机关参考编号",
        "year" => "申请年份",
        "province" => "省",
        "district" => "区",
        "neighborhood" => "街区",
        "block" => "地块编号",
        "parcel" => "宗地编号",
        "status" => "申请状态",
        "use" => "用途",
        "decision" => "适用结论",
        "area" => "面积",
        "province_population" => "省人口",
        "municipality_population" => "市人口",
        "storeys_above_ground" => "地上楼层数",
        "detached" => "独立建筑",
        "agricultural_exempt" => "农业豁免",
        "preexisting_application" => "既有申请",
        "person_id" => "执业注册编号",
        "given_name" => "名",
        "family_name" => "姓",
        "organization_id" => "机构编号",
        "organization" => "机构",
        "address" => "地址",
        "town" => "市镇",
        "region" => "地区",
        "country" => "国家",
        "role" => "人员角色",
        "organization_role" => "机构角色",
        "geodetic_datum" => "大地基准",
        "vertical_datum" => "高程基准",
        "projection" => "投影",
        "zone" => "分带",
        "eastings" => "东向坐标",
        "northings" => "北向坐标",
        "height" => "高程",
        "x_abscissa" => "X 轴横坐标",
        "x_ordinate" => "X 轴纵坐标",
        "scale" => "比例",
        "precision" => "精度",
        "building" => "建筑代码",
        "discipline" => "专业代码",
        "subdiscipline" => "子专业代码",
        "kind" => "文件种类",
        "type" => "文件类型",
        "location" => "位置代码",
        "sequence" => "顺序号",
        "revision" => "修订号",
        "max_size_mb" => "文件上限 (MB)",
        "code" => "楼层代码",
        "object_type" => "对象类型",
        "elevation" | "ref_elevation" => "高程 (m)",
        _ => return None,
    })
}
