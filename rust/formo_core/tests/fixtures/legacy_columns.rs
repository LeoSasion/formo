// SPDX-License-Identifier: GPL-3.0-or-later
use serde_json::{json, Value};

// The Qt example's original shared floor is deliberately not editable.
// Keep one floor as an ordinary group, with the original linked columns.
// Two top-level peers refer to a distinct (but geometrically identical)
// prototype so switching membership cannot be inferred from shape or name.
pub(super) fn legacy_column_file() -> Value {
    let mut file: Value =
        serde_json::from_slice(include_bytes!("../../../../examples/model/assembly.fm")).unwrap();
    let scene = &mut file["scene"];
    let groups = scene["groups"].as_array_mut().unwrap();
    let floors = groups[0]["children"].as_array_mut().unwrap();
    floors.truncate(1);
    floors[0]["component"] = json!(false);
    let columns = &mut floors[0]["children"];
    columns[1].as_object_mut().unwrap().remove("hidden");
    let mut target = columns[1].clone();
    target["proto"] = json!(3);
    target["uid"] = json!("0401000000000001");
    groups.push(target.clone());
    target["uid"] = json!("0401000000000002");
    target["xform"][12] = json!(8.);
    groups.push(target);
    let protos = scene["protos"].as_array_mut().unwrap();
    protos.push(protos[2].clone());
    file
}
