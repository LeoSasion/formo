// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{EventEntry, EventSource};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

fn apply(doc: &mut Document, steps: Value, action: &str, remove: bool, ok: bool) -> Value {
    let bytes = doc.export_fm();
    let status = doc.status();
    let req = serde_json::from_value(
        json!({"version":1,"action":action,"base":status.revision,"unit":"mm","steps":steps}),
    )
    .unwrap();
    let res = doc.execute_from(
        Access {
            remove,
            ..Access::OWNER
        },
        req,
        &RequestControl::default(),
        &EventSource {
            entry: EventEntry::Workbench,
            ..Default::default()
        },
    );
    assert_eq!(res.ok, ok, "{res:?}");
    if !ok || action == "preview" {
        assert_eq!(doc.status(), status);
        assert_eq!(doc.export_fm(), bytes);
        assert!(res.events.is_empty());
    } else {
        assert_eq!(res.events.len(), 1);
    }
    json!(res)
}

fn edit(doc: &mut Document, body: Value, ok: bool) -> Value {
    apply(
        doc,
        json!([{"op":"terrain","edit":body}]),
        "apply",
        false,
        ok,
    )["events"][0]["changes"]
        .clone()
}

#[test]
fn locations_use_metres_fixed_meridian_and_atomic_station_edits() {
    use formo_api::SitePosition;
    use formo_core::model::survey::convert;
    let ll = [31.2304, 121.4737];
    let mut doc = Document::default();
    let point = json!({"mode":"wgs84","values":ll,"altitude":12.5});
    let add_mark = json!({"kind":"survey_point","name":" A ","position":point});
    edit(&mut doc, add_mark.clone(), false);
    edit(
        &mut doc,
        json!({"kind":"locate","position":point,"move_existing":false}),
        true,
    );
    let d = doc.survey_book().datum.unwrap();
    assert_eq!((d.zone, d.northern), (51, true));
    assert!(ll
        .into_iter()
        .zip(d.latlon().unwrap())
        .all(|(x, y)| (x - y).abs() < 1e-8));
    let xyz = [10., 20., 3.];
    let station = convert(SitePosition::Local { values: xyz }, Some(d), 90.).unwrap();
    let g = station.grid.unwrap();
    assert_eq!(g.origin, [d.origin[0] - 20., d.origin[1] + 10., 15.5]);
    let geo = convert(
        SitePosition::Wgs84 {
            values: station.latlon.unwrap(),
            altitude: Some(15.5),
        },
        Some(d),
        90.,
    )
    .unwrap();
    assert!(xyz
        .into_iter()
        .zip(geo.local.unwrap())
        .all(|(x, y)| (x - y).abs() < 0.001));
    edit(&mut doc, add_mark, true);
    let mark = &doc.survey_book().markers[0];
    assert_eq!(mark.name, "A");
    assert_eq!(mark.position, [0.; 3]);
    let grid = json!({"mode":"utm","values":[g.origin[0],g.origin[1]],"zone":51,"northern":true,"altitude":15.5});
    let mut trace = json!({"kind":"trace","points":[point,grid,{"mode":"local","values":[4000,0,-1000]}],"closed":false});
    trace["points"][1]["northern"] = json!(false);
    edit(&mut doc, trace.clone(), false);
    trace["points"][1]["northern"] = json!(true);
    add(&mut doc, trace);
    assert_eq!(
        doc.survey_book().routes[0].points,
        [[0.; 3], [-20., 10., 3.], [4., 0., -1.]]
    );
    let old = doc.export_fm();
    let mut doc = Document::from_fm(&old).unwrap();
    let mut locate = json!({"kind":"locate","position":grid,"move_existing":false});
    edit(&mut doc, locate.clone(), false);
    locate["move_existing"] = json!(true);
    edit(&mut doc, locate, true);
    assert_eq!(doc.survey_book().markers[0].position, [0.; 3]);
    assert_eq!(doc.survey_book().datum.unwrap().origin, g.origin);
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(doc.export_fm(), old);
    apply(&mut doc, json!([]), "redo", false, true);
    assert_eq!(doc.survey_book().datum.unwrap().origin, g.origin);
}

fn survey(csv: &str) -> Value {
    json!({"kind":"import_survey","name":"folder/site.csv","csv":csv})
}
const LOCAL:&str="\u{feff}Point,Northing,Easting,Elevation\nP1,0,20,0\nP2,0,80,12\nP3,60,80,18\nP4,60,20,6\nP5,30,50,9,\"hill, top\"\n";
fn add(doc: &mut Document, body: Value) -> String {
    apply(
        doc,
        json!([{"op":"terrain","edit":body}]),
        "apply",
        false,
        true,
    )["results"][0]["id"]
        .as_str()
        .unwrap()
        .into()
}

#[test]
fn local_survey_stations_reopen_resample_and_protect() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    apply(
        &mut doc,
        json!([{"op":"terrain","edit":survey(LOCAL)}]),
        "preview",
        false,
        true,
    );
    let id = edit(&mut doc, survey(LOCAL), true)["created"][0].clone();
    let loaded = doc.export_fm();
    assert_eq!(
        doc.survey_book().surveys[0].points[4].description,
        "hill, top"
    );
    assert_eq!(doc.survey_book().surveys[0].source, "site.csv");
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(empty, doc.export_fm());
    apply(&mut doc, json!([]), "redo", false, true);
    assert_eq!(loaded, doc.export_fm());
    let profile = add(
        &mut doc,
        json!({"kind":"add_profile","target":id,"points":[[25000,30000,0],[75000,30000,0]]}),
    );
    let sampled = doc.terrain_profile(&profile).unwrap();
    assert_eq!(sampled.name, "A–A′");
    assert_eq!(sampled.length, 50.);
    assert_eq!(sampled.samples.len(), 51);
    for (i, v) in [(0, 4.), (25, 9.), (50, 14.)] {
        assert!((sampled.samples[i].elevation.unwrap() - v).abs() < 1e-9);
    }
    let csv = sampled.csv();
    assert!(csv.contains("heights are relative") && csv.ends_with("50.000,75.000,30.000,14.000\n"));
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    assert_eq!(doc.terrain_profile(&profile).unwrap().csv(), csv);
    edit(
        &mut doc,
        json!({"kind":"deform","target":id,"start":[50000,30000,9000],"height":1000,"radius":3000}),
        true,
    );
    assert_eq!(
        doc.terrain_profile(&profile).unwrap().samples[25].elevation,
        Some(10.)
    );
    assert_eq!(
        doc.survey_book().surveys[0].points[4].east_north_height[2],
        9.
    );
    apply(
        &mut doc,
        json!([{"op":"remove_objects","ids":[id]}]),
        "apply",
        true,
        false,
    );
    let remove = json!([{"op":"terrain","edit":{"kind":"remove_profile","id":profile}}]);
    apply(&mut doc, remove.clone(), "apply", false, false);
    apply(&mut doc, remove, "apply", true, true);
    assert!(doc.terrain_profile(&profile).is_err());
    apply(&mut doc, json!([]), "undo", false, true);
    apply(&mut doc, json!([]), "redo", false, false);
    apply(&mut doc, json!([]), "redo", true, true);
}

#[test]
fn profile_queries_follow_the_route_id_after_earlier_and_selected_deletions() {
    let mut doc = Document::default();
    let surface = edit(&mut doc, survey(LOCAL), true)["created"][0].clone();
    let [a, b, c] = [10000, 30000, 50000].map(|y| {
        add(
            &mut doc,
            json!({"kind":"add_profile","target":surface,"points":[[25000,y,0],[75000,y,0]]}),
        )
    });
    let expected = doc.terrain_profile(&b).unwrap().csv();
    let neighbour = doc.terrain_profile(&c).unwrap().csv();
    assert_ne!(expected, neighbour);
    let remove = |id: &str| json!([{"op":"terrain","edit":{"kind":"remove_profile","id":id}}]);
    apply(&mut doc, remove(&a), "apply", true, true);
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    assert_eq!(doc.terrain_profile(&b).unwrap().csv(), expected);
    apply(&mut doc, remove(&b), "apply", true, true);
    assert!(doc.terrain_profile(&b).is_err());
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(doc.terrain_profile(&b).unwrap().csv(), expected);
    apply(&mut doc, json!([]), "redo", true, true);
    let doc = Document::from_fm(&doc.export_fm()).unwrap();
    assert!(doc.terrain_profile(&b).is_err());
    assert_eq!(doc.terrain_profile(&c).unwrap().csv(), neighbour);
}

#[test]
fn utm_uses_first_anchor_and_preserves_vertical_reference() {
    let mut doc = Document::default();
    let mut source=survey("P1;8600000;500000;1250\nP2;8600000;500020;1260\nP3;8600020;500020;1260\nP4;8600020;500000;1250,0");
    source["zone"] = json!(18);
    source["northern"] = json!(false);
    let id = edit(&mut doc, source.clone(), true)["created"][0].clone();
    let route = add(
        &mut doc,
        json!({"kind":"add_profile","target":id,"points":[[2000,10000,0],[18000,10000,0]]}),
    );
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    edit(
        &mut doc,
        json!({"kind":"locate","position":{"mode":"wgs84","values":[-12.,-75.]},"move_existing":true}),
        false,
    );
    let profile = doc.terrain_profile(&route).unwrap();
    assert_eq!(profile.samples[0].elevation, Some(1251.));
    assert!(profile
        .csv()
        .contains("vertical reference of the source CSV"));
    assert!(profile.csv().contains("scene Z=0 is at 1250.000 m"));
    source["zone"] = json!(19);
    edit(&mut doc, source.clone(), false);
    source["zone"] = json!(18);
    source["northern"] = json!(true);
    edit(&mut doc, source.clone(), false);
    source["northern"] = json!(false);
    source["csv"] = json!("A 8600005 500005 1200\nB 8600005 500020 1201\nC 8600010 500006 1300");
    edit(&mut doc, source, true);
    let book = doc.survey_book();
    let s = &book.surveys[1];
    assert_eq!(s.local(&s.points[0], book.datum), [5., 5., -50.]);
    let mut saved: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    saved["igz_format"] = json!(9);
    assert!(Document::from_fm(&serde_json::to_vec(&saved).unwrap()).is_err());
}

#[test]
fn partial_route_leaves_gaps_and_tracing_keeps_z() {
    let mut doc = Document::default();
    let terrain = edit(&mut doc, survey(LOCAL), true)["created"][0].clone();
    let route = add(
        &mut doc,
        json!({"kind":"add_profile","target":terrain,"points":[[10000,0,0],[50000,0,0]]}),
    );
    let samples = doc.terrain_profile(&route).unwrap();
    assert!(samples.samples[0].elevation.is_none());
    assert_eq!(samples.samples[10].elevation, Some(0.));
    let trace = add(
        &mut doc,
        json!({"kind":"trace","points":[{"mode":"local","values":[0,0,0]},{"mode":"local","values":[1000,1000,7000]},{"mode":"local","values":[3000,4000,0]}],"closed":true}),
    );
    for id in [&route, &trace] {
        edit(
            &mut doc,
            json!({"kind":"move_node","id":id,"node":1,"xy":[0,0]}),
            false,
        );
    }
    let old = doc.export_fm();
    edit(
        &mut doc,
        json!({"kind":"move_node","id":trace,"node":1,"xy":[4000,2000]}),
        true,
    );
    assert_eq!(doc.survey_book().routes[1].points[1], [4., 2., 7.]);
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(old, doc.export_fm());
    for (kind, id) in [("remove_path", &route), ("remove_profile", &trace)] {
        apply(
            &mut doc,
            json!([{"op":"terrain","edit":{"kind":kind,"id":id}}]),
            "apply",
            true,
            false,
        );
    }
    let remove = json!([{"op":"terrain","edit":{"kind":"remove_path","id":trace}}]);
    apply(&mut doc, remove.clone(), "apply", false, false);
    apply(&mut doc, remove, "apply", true, true);
    assert_eq!(doc.survey_book().routes.len(), 1);
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(old, doc.export_fm());
    apply(&mut doc, json!([]), "redo", false, false);
    edit(
        &mut doc,
        survey("P,0,0,5\nQ,0,2,3\nR,3,3,4\nBAD,3,x,1"),
        false,
    );
}
