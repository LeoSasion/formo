// SPDX-License-Identifier: GPL-3.0-or-later
//! Convert just the camera and four pane slots. Original FM numbers are
//! authoritative for fields that did not change in the f32 viewport.
use crate::{app::PRIMARY_PANE, viewport::HomeCamera};
use formo_core::model::display::FileView;
use serde_json::{Value, json};

const BAD_VIEW: &str = "无法无损处理相机或分屏设置，原文件未变。";

#[derive(Clone)]
pub(crate) struct Capture {
    pub camera: HomeCamera,
    /// None leaves an unrecognized layout untouched.
    pub layout: Option<Value>,
}

pub(super) struct Home {
    pub camera: Option<HomeCamera>,
    pub layout: Value,
}

fn pose(raw: &Value) -> Result<HomeCamera, String> {
    let mut fields = raw.as_object().ok_or(BAD_VIEW)?.clone();
    if let Some(Value::Object(lens)) = fields.remove("lens") {
        fields.extend(lens);
    }
    let camera: HomeCamera = serde_json::from_value(Value::Object(fields)).map_err(|_| BAD_VIEW)?;
    let lens = &camera.lens;
    if !camera.storable()
        || !(-360.0..=360.0).contains(&camera.roll_deg)
        || camera
            .frame_aspect
            .is_some_and(|v| !(0.001..=1000.).contains(&v))
        || [
            lens.shift_x,
            lens.shift_y,
            lens.pan_shift_x,
            lens.pan_shift_y,
        ]
        .into_iter()
        .any(|v| !(-1.0..=1.0).contains(&v))
        || lens.clip_near.is_some_and(|v| !(0.001..=1e6).contains(&v))
        || lens.clip_far.is_some_and(|v| !(0.01..=1e6).contains(&v))
        || lens
            .clip_near
            .zip(lens.clip_far)
            .is_some_and(|(a, b)| a >= b)
        || lens
            .sensor
            .is_some_and(|s| s.into_iter().any(|n| !(1.0..=100.).contains(&n)))
        || lens.composition_turn > 7
    {
        return Err(BAD_VIEW.into());
    }
    Ok(camera)
}

impl Home {
    pub(super) fn read(view: &FileView) -> Result<Self, String> {
        let mut raw = serde_json::to_value(view).map_err(|_| BAD_VIEW)?;
        let mut camera = raw
            .get("camera")
            .filter(|v| !v.is_null())
            .map(pose)
            .transpose()?;
        let mut layout = raw["views"].take();
        if !layout.is_null() {
            for ratio in [&layout["columns"], &layout["rows"][0], &layout["rows"][1]] {
                let v = ratio.as_f64().ok_or(BAD_VIEW)? as f32;
                if !(v > 0. && v < 1.) {
                    return Err(BAD_VIEW.into());
                }
            }
        }
        if let Some(panes) = layout.get_mut("panes").and_then(Value::as_array_mut) {
            for (slot, pane) in panes.iter_mut().enumerate().filter(|(_, p)| !p.is_null()) {
                let mut current = pose(&pane["camera"])?;
                if slot == PRIMARY_PANE {
                    // The top-level home wins when present. Some valid FM
                    // files carry their only home in the primary pane.
                    current = *camera.get_or_insert(current);
                }
                pane["camera"] = json!(current);
            }
        }
        Ok(Self { camera, layout })
    }
}

// Keep even omitted fields omitted. In particular an ordinary save should
// not turn every unset lens property into a zero-valued override.
fn store_pose(original: &Value, current: Value) -> Result<Value, String> {
    let current = pose(&current)?;
    let mut saved = original.clone();
    let baseline = if original.is_null() {
        saved = json!({});
        Value::Null
    } else {
        json!(pose(original)?.after_loading())
    };
    let Value::Object(fields) = json!(current) else {
        return Err(BAD_VIEW.into());
    };
    for (key, mut value) in fields {
        if baseline.get(&key) == Some(&value) {
            continue;
        }
        if key == "target" && !baseline.is_null() {
            for i in 0..3 {
                if value[i] == baseline[&key][i] {
                    value[i] = original[&key][i].clone();
                }
            }
        }
        match key.as_str() {
            "target" | "distance" | "yaw" | "pitch" | "fov_deg" | "perspective" | "two_point" => {
                saved[key] = value;
            }
            _ if value.is_null() || value.as_f64() == Some(0.0) => {
                if let Some(lens) = saved.get_mut("lens").and_then(Value::as_object_mut) {
                    lens.remove(&key);
                }
            }
            _ => saved["lens"][key] = value,
        }
    }
    Ok(saved)
}

fn preserve_split(old: &Value, new: &mut Value) {
    if let Some((x, y)) = old.as_f64().zip(new.as_f64())
        && x as f32 == y as f32
    {
        *new = old.clone();
    }
}

impl Capture {
    pub(super) fn encode(&self, original: &FileView) -> Result<FileView, String> {
        let mut out = serde_json::to_value(original).map_err(|_| BAD_VIEW)?;
        let primary = &out["views"]["panes"][PRIMARY_PANE]["camera"];
        let top = &out["camera"];
        let source = if top.is_null() { primary } else { top };
        let unchanged = !source.is_null() && self.camera == pose(source)?.after_loading();
        if !unchanged {
            out["camera"] = store_pose(source, json!(self.camera))?;
        }
        if let Some(mut layout) = self.layout.clone() {
            let old = &out["views"];
            let panes = layout
                .get_mut("panes")
                .and_then(Value::as_array_mut)
                .ok_or(BAD_VIEW)?;
            for (slot, pane) in panes.iter_mut().enumerate().filter(|(_, v)| !v.is_null()) {
                let before = &old["panes"][slot]["camera"];
                if slot == PRIMARY_PANE
                    && unchanged
                    && !before.is_null()
                    && pose(&pane["camera"])? == self.camera
                {
                    // An older, different pane pose must survive an unrelated
                    // edit when the top-level camera supplied the live view.
                    pane["camera"] = before.clone();
                } else {
                    pane["camera"] = store_pose(before, pane["camera"].take())?;
                }
            }
            preserve_split(&old["columns"], &mut layout["columns"]);
            for i in 0..2 {
                preserve_split(&old["rows"][i], &mut layout["rows"][i]);
            }
            if let Some(styles) = old.get("pane_styles") {
                layout["pane_styles"] = styles.clone();
            }
            out["views"] = layout;
        }
        serde_json::from_value(out).map_err(|_| BAD_VIEW.to_owned())
    }
}

#[cfg(test)]
#[test]
fn spiral_rotation_and_flips_survive_home_and_pane_capture() {
    let mut camera = pose(&json!({
        "target":[0.,0.,0.], "distance":8., "yaw":1., "pitch":0.5,
        "fov_deg":45., "perspective":true, "composition_guide":"spiral"
    }))
    .unwrap();
    for turn in 4..=8 {
        camera.lens.composition_turn = turn;
        let capture = Capture {
            camera,
            layout: Some(json!({
                "layout":"single", "columns":0.5, "rows":[0.5,0.5],
                "panes":[null,{"camera":camera,"locked":false},null,null]
            })),
        };
        let encoded = capture.encode(&FileView::default());
        if turn == 8 {
            assert!(encoded.is_err());
            continue;
        }
        let saved = encoded.unwrap();
        let raw = serde_json::to_value(&saved).unwrap();
        assert_eq!(raw["camera"]["lens"]["composition_turn"], turn);
        assert_eq!(
            raw["views"]["panes"][1]["camera"]["lens"]["composition_turn"],
            turn
        );
        assert_eq!(Home::read(&saved).unwrap().camera, Some(camera));
    }
}

#[cfg(test)]
#[test]
fn the_primary_pane_supplies_a_missing_home_and_preserves_both_original_poses() {
    let pane = json!({"target":[7.125000000012,4.0,3.],"distance":8.000000002,"yaw":1.5,
        "pitch":0.625,"fov_deg":48.0,"perspective":false});
    let mut top = pane.clone();
    top["target"][0] = json!(19.5);
    for camera in [Value::Null, top] {
        let original = json!({"camera":camera,"views":{"layout":"single","columns":0.5,
            "rows":[0.5,0.5],"panes":[null,{"camera":pane,"locked":true},null,null]}});
        let file: FileView = serde_json::from_value(original.clone()).unwrap();
        let view = Home::read(&file).unwrap();
        let current = view.camera.unwrap().after_loading();
        assert_eq!(
            current.target[0],
            if camera.is_null() { 7.125 } else { 19.5 }
        );
        let mut layout = view.layout;
        layout["panes"][PRIMARY_PANE]["camera"] = json!(current);
        let saved = Capture {
            camera: current,
            layout: Some(layout),
        }
        .encode(&file)
        .unwrap();
        assert_eq!(serde_json::to_value(saved).unwrap(), original);
    }
    let narrow: FileView = serde_json::from_value(json!({"views":{"layout":"two",
        "columns":0.99999999999,"rows":[0.5,0.5]}}))
    .unwrap();
    assert!(Home::read(&narrow).is_err());
}

#[cfg(test)]
#[test]
fn opening_then_changing_one_coordinate_keeps_file_precision_for_every_other_field() {
    use super::{Job, Projects};
    let original = json!({
        "target":[1.100000000123,2.200000000111,3.30000000009],"distance":11.300001112,
        "yaw":0.1234567891,"pitch":0.66,"fov_deg":43.123456701,"perspective":true,
        "lens":{"shift_y":-0.2753000111,"clip_far":250.00000000023,"roll_deg":26.616173}
    });
    let mut file: Value =
        serde_json::from_slice(include_bytes!("../../../../examples/model/measured.fm")).unwrap();
    let view = json!({"layout":"two","columns":0.555555555555,"rows":[0.5,0.678912345],
        "panes":[null,{"camera":original,"locked":true},null,null],"pane_styles":{}});
    file["scene"]["camera"] = original.clone();
    file["scene"]["views"] = view.clone();
    let host = Projects::default();
    let doc = host
        .run(Job::Open {
            name: "camera.fm".into(),
            bytes: serde_json::to_vec(&file).unwrap(),
        })
        .unwrap();
    let mut current = doc.mesh.unwrap().camera_home.unwrap().after_loading();
    let mut layout = doc.views_home;
    layout["columns"] = json!(0.555555555555_f64 as f32);
    layout["rows"][1] = json!(0.678912345_f64 as f32);
    layout["panes"][1]["camera"] = json!(current);
    layout.as_object_mut().unwrap().remove("pane_styles");
    let write = |camera| {
        let v = Capture {
            camera,
            layout: Some(layout.clone()),
        };
        let bytes = host
            .save(&doc.session, doc.revision.as_deref().unwrap(), Some(&v))
            .unwrap();
        let saved: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved["scene"]["views"], view);
        saved["scene"]["camera"].clone()
    };
    assert_eq!(write(current), original);
    current.target[1] = 7.5;
    let mut expected = original.clone();
    expected["target"][1] = json!(7.5);
    assert_eq!(write(current), expected);
    current.lens.shift_y = 0.;
    current.lens.clip_far = None;
    expected["lens"].as_object_mut().unwrap().remove("shift_y");
    expected["lens"].as_object_mut().unwrap().remove("clip_far");
    assert_eq!(write(current), expected);
}
