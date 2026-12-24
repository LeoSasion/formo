// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(d: &mut Document, action: &str, steps: Value, access: Access, ok: bool) {
    let before = (d.status(), d.export_fm());
    let request = serde_json::from_value(
        json!({"version":1,"action":action,"base":before.0.revision,"unit":"m","steps":steps}),
    )
    .unwrap();
    let r = d.execute(access, request);
    assert_eq!(r.ok, ok, "{r:?}");
    if action == "preview" || !ok {
        assert_eq!((d.status(), d.export_fm()), before);
        assert!(r.events.is_empty());
    } else {
        assert_eq!(r.events.len(), 1);
    }
}
fn set(kind: &str) -> Value {
    json!({"op":"set_layer_linetype","name":"Layer 0","linetype":kind})
}
fn fm(d: &Document) -> Value {
    serde_json::from_slice(&d.export_fm()).unwrap()
}
#[test]
fn line_types_keep_pat_and_shared_definitions() {
    let mut d = Document::default();
    run(
        &mut d,
        "apply",
        json!([
        {"op":"define_layer","name":"Other"},
        {"op":"rectangle","as":"panel","origin":[0,0,0],"size":[2,1]},
        {"op":"make_component","target":{"ref":"panel"}},
        {"op":"instance","target":{"ref":"panel"},"origin":[4,0,0],"as":"copy"},
        {"op":"assign_layer","target":{"ref":"copy"},"layer":"Other"},
        {"op":"import_pat","text":"*Dots\n0,0,0,1,2,0,-1"},
        {"op":"set_layer_pat","name":"Layer 0","pat":"Dots","hatch":{"pattern":"pat","on_paper":false}}
        ]),
        Access::OWNER,
        true,
    );
    let initial = fm(&d);
    assert_eq!(initial["igz_format"], 26);
    let steps = json!([set("dashed")]);
    run(&mut d, "preview", steps.clone(), Access::OWNER, true);
    run(
        &mut d,
        "apply",
        steps,
        Access {
            resources: false,
            ..Access::OWNER
        },
        false,
    );
    for kind in [
        "dashed",
        "dashed_short",
        "dashed_long",
        "dotted",
        "dashdot",
        "dashdotdot",
        "center",
        "phantom",
        "border",
        "continuous",
    ] {
        let before = fm(&d);
        run(&mut d, "apply", json!([set(kind)]), Access::OWNER, true);
        let mut expected = initial.clone();
        if kind != "continuous" {
            expected["igz_format"] = json!(27);
            expected["scene"]["layers"][0]["linetype"] = json!(kind);
        }
        assert_eq!(fm(&d), expected);
        run(&mut d, "undo", json!([]), Access::OWNER, true);
        assert_eq!(fm(&d), before);
        run(&mut d, "redo", json!([]), Access::OWNER, true);
        d = Document::from_fm(&d.export_fm()).unwrap();
        assert_eq!(fm(&d), expected);
    }
    for state in [json!({"locked":true}), json!({"visible":false})] {
        let mut step = state;
        step["op"] = json!("set_layer_state");
        step["name"] = json!("Other");
        run(
            &mut d,
            "apply",
            json!([step,set("dashed"),{"op":"set_layer_linetype","name":"Other","linetype":"center"}]),
            Access::OWNER,
            false,
        );
    }
}

#[test]
fn default_layer_line_type_is_explicit_and_legacy_upgrade_proves_every_field() {
    let mut d = Document::default();
    let blank = d.export_fm();
    run(
        &mut d,
        "apply",
        json!([set("phantom")]),
        Access::OWNER,
        true,
    );
    let mut old = fm(&d);
    assert_eq!(old["igz_format"], 27);
    assert_eq!(old["scene"]["layers"][0]["linetype"], "phantom");
    assert_eq!(
        Document::from_fm(&d.export_fm()).unwrap().export_fm(),
        d.export_fm()
    );
    run(&mut d, "undo", json!([]), Access::OWNER, true);
    assert_eq!(d.export_fm(), blank);
    old["igz_format"] = old["base_format"].take();
    old.as_object_mut().unwrap().remove("base_format");
    assert!(Document::from_fm(&serde_json::to_vec(&old).unwrap()).is_err());
    for key in ["groups", "protos"] {
        old["scene"].as_object_mut().unwrap().remove(key);
    }
    old["app_version"] = json!("0.6.3.2");
    old["scene"]["dimension_style"] = json!({"decimals":2,"units":"m","font_size":9,
        "color":[45,55,75],"norma":"iso","base_step_mm":8.0,"ends":"tick","show_unit":true});
    let imported = Document::from_fm(&serde_json::to_vec(&old).unwrap()).unwrap();
    assert_eq!(fm(&imported)["igz_format"], 27);
    assert_eq!(fm(&imported)["scene"], old["scene"]);
    old["scene"]["line_types"] = json!({"Tiny":{"label":"Fine","pattern":[0.,-0.25,0.5,-0.25]}});
    old["scene"]["layers"][0]["linetype"] = json!("lin:Tiny");
    let custom = Document::from_fm(&serde_json::to_vec(&old).unwrap()).unwrap();
    assert_eq!(fm(&custom)["igz_format"], 28);
    assert_eq!(fm(&custom)["scene"], old["scene"]);
    let mut stale = fm(&custom);
    stale["igz_format"] = json!(27);
    assert!(Document::from_fm(&serde_json::to_vec(&stale).unwrap()).is_err());
    old["scene"]["line_types"]["Tiny"]["color"] = json!([0.125, 0.25, 0.5]);
    old["scene"]["linetype_colors"] = json!({"continuous":[1.,0.125,0.375]});
    let painted = Document::from_fm(&serde_json::to_vec(&old).unwrap()).unwrap();
    assert_eq!(fm(&painted)["igz_format"], 29);
    assert_eq!(fm(&painted)["scene"], old["scene"]);
    let mut qt_label = old.clone();
    let def = &mut qt_label["scene"]["line_types"]["Tiny"];
    def["text"] = json!("细");
    def["text_size"] = json!(1.25);
    def["text_at"] = json!(3);
    let imported = Document::from_fm(&serde_json::to_vec(&qt_label).unwrap()).unwrap();
    assert_eq!(fm(&imported)["igz_format"], 30);
    assert_eq!(fm(&imported)["scene"], qt_label["scene"]);
    qt_label["scene"]["line_types"]["Tiny"]["text_at"] = json!(2);
    assert!(Document::from_fm(&serde_json::to_vec(&qt_label).unwrap()).is_err());
    let mut invalid = old.clone();
    invalid["scene"]["linetype_colors"]["continuous"] = json!([0., 1.001, 0.]);
    assert!(Document::from_fm(&serde_json::to_vec(&invalid).unwrap()).is_err());
    old["scene"]["layers"][0]["linetype"] = json!("lin:missing");
    assert!(Document::from_fm(&serde_json::to_vec(&old).unwrap()).is_err());
}

fn custom(layer: &str, key: &str) -> Value {
    json!({"op":"set_layer_lin","name":layer,"lin":key})
}
fn import(text: &str) -> Value {
    json!({"op":"import_lin","text":text})
}
fn define(key: &str) -> Value {
    json!({"op":"define_lin","name":key,"pieces":[7.,-0.125,2.,-0.25,0.,-1.5,1.,-0.375]})
}

#[test]
fn layer_rows_preserve_untouched_color_channels_at_file_precision() {
    let mut d = Document::default();
    run(
        &mut d,
        "apply",
        json!([
            {"op":"define_layer","name":"Glass"},
            {"op":"set_layer_color","name":"Glass","rgba":[17,77,88,43]},
            {"op":"set_layer_color","name":"Layer 0","rgba":[48,2,238,102]}
        ]),
        Access::OWNER,
        true,
    );
    let mut original = fm(&d);
    original["scene"]["layers"][0]["color"] = json!([0.0123456789, 0.123456789, 0.987654321, 0.4]);
    original["scene"]["layers"][1]["color"] = json!([0.31, 0.71, 0.25, 0.23456789]);
    let mut d = Document::from_fm(&serde_json::to_vec(&original).unwrap()).unwrap();
    let before = d.export_fm();
    let change = json!([
        {"op":"set_layer_opacity","name":"Layer 0","fallback_rgb":[22,33,44],"alpha":51},
        {"op":"set_layer_rgb","name":"Glass","rgb":[0,255,102]}
    ]);
    run(
        &mut d,
        "apply",
        change.clone(),
        Access {
            resources: false,
            ..Access::OWNER
        },
        false,
    );
    run(&mut d, "apply", change, Access::OWNER, true);
    let after = d.export_fm();
    let layers = &fm(&d)["scene"]["layers"];
    assert_eq!(
        layers[0]["color"],
        json!([0.0123456789, 0.123456789, 0.987654321, 0.2])
    );
    assert_eq!(layers[1]["color"], json!([0., 1., 0.4, 0.23456789]));
    run(&mut d, "undo", json!([]), Access::OWNER, true);
    assert_eq!(d.export_fm(), before);
    run(&mut d, "redo", json!([]), Access::OWNER, true);
    assert_eq!(
        Document::from_fm(&after).unwrap().export_fm(),
        d.export_fm()
    );
}

#[test]
fn removing_a_line_type_requires_confirmation_of_exact_layers_and_one_history_entry() {
    let mut d = Document::default();
    let access = Access {
        remove: true,
        ..Access::OWNER
    };
    let create = json!([
        {"op":"define_layer","name":"B"},{"op":"define_layer","name":"C"},
        {"op":"define_lin","name":"Pipe","pieces":[3.,-8.],"lettering":{"text":"GAS","size":2.5,"at":1}},
        define("Spare"),custom("Layer 0","Pipe"),custom("B","Pipe"),custom("C","Spare"),
        {"op":"set_line_type_color","name":"B","rgb":[1.,0.25,0.5]},
        {"op":"set_layer_hatch","name":"Layer 0","hatch":{"pattern":"grid"}}]);
    run(&mut d, "apply", create, Access::OWNER, true);
    let before = d.export_fm();
    let remove = json!({"op":"remove_lin","name":"Pipe","layers":["Layer 0","B"]});
    for grant in [
        Access::OWNER,
        Access {
            resources: false,
            ..access
        },
    ] {
        run(&mut d, "apply", json!([remove]), grant, false);
    }
    for wrong in [
        json!(["B"]),
        json!(["Layer 0", "C"]),
        json!(["Layer 0", "Layer 0"]),
        json!([]),
    ] {
        let mut mismatch = remove.clone();
        mismatch["layers"] = wrong;
        run(&mut d, "apply", json!([mismatch]), access, false);
    }
    for mut state in [json!({"locked":true}), json!({"visible":false})] {
        state["op"] = json!("set_layer_state");
        state["name"] = json!("B");
        run(&mut d, "apply", json!([state]), access, true);
        run(&mut d, "apply", json!([remove]), access, false);
        run(&mut d, "undo", json!([]), access, true);
    }
    run(
        &mut d,
        "apply",
        json!([remove, define("Spare")]),
        access,
        false,
    );
    run(&mut d, "preview", json!([remove]), access, true);
    run(&mut d, "apply", json!([remove]), access, true);
    let after = d.export_fm();
    let mut expected: Value = serde_json::from_slice(&before).unwrap();
    expected["igz_format"] = json!(28);
    expected["scene"]["line_types"]
        .as_object_mut()
        .unwrap()
        .remove("Pipe");
    for i in [0, 1] {
        expected["scene"]["layers"][i]
            .as_object_mut()
            .unwrap()
            .remove("linetype");
    }
    assert_eq!(fm(&d), expected);
    run(&mut d, "undo", json!([]), Access::OWNER, true);
    assert_eq!(d.export_fm(), before);
    run(&mut d, "redo", json!([]), Access::OWNER, false);
    run(&mut d, "redo", json!([]), access, true);
    assert_eq!(d.export_fm(), after);
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
}

#[test]
fn lin_words_preserve_gap_position_size_color_and_reopen() {
    let mut d = Document::default();
    let text="*Gas,Gas route\nA,6,-2,[\"GAS\",STANDARD,S=2.5,R=0,X=-2.55,Y=-1.25],-6,1,-10\n*Wire\nA,.5,-.15,[\"电\",STANDARD,S=.1],-.15\n*Shape\nA,5,-4,[X,test.shx],-4";
    let ops = json!([import(text),custom("Layer 0","Gas"),
        {"op":"set_line_type_color","name":"Layer 0","rgb":[0.75,0.25,0.125]}]);
    run(&mut d, "preview", ops.clone(), Access::OWNER, true);
    run(&mut d, "apply", ops, Access::OWNER, true);
    let saved = fm(&d);
    assert_eq!(saved["igz_format"], 30);
    let lib = &saved["scene"]["line_types"];
    assert_eq!(lib.as_object().unwrap().len(), 2);
    assert_eq!(
        lib["Gas"],
        json!({"label":"Gas route","pattern":[6.,-8.,1.,-10.],"text":"GAS","text_size":2.5,"text_at":1,"color":[0.75,0.25,0.125]})
    );
    assert_eq!(
        lib["Wire"],
        json!({"label":"Wire","pattern":[12.7,-7.62],"text":"电","text_size":2.54,"text_at":1})
    );
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    assert_eq!(fm(&d), saved);
    let export = d.export_lin().unwrap();
    let mut back = Document::default();
    run(
        &mut back,
        "apply",
        json!([import(&export)]),
        Access::OWNER,
        true,
    );
    let mut expected = lib.clone();
    expected["Gas"].as_object_mut().unwrap().remove("color");
    assert_eq!(fm(&back)["scene"]["line_types"], expected);
    let mut stale = saved.clone();
    stale["igz_format"] = json!(29);
    assert!(Document::from_fm(&serde_json::to_vec(&stale).unwrap()).is_err());
    let def = json!({"op":"define_lin","name":"Gas","pieces":[3.,-7.,2.,-8.],"lettering":{"text":"供水","size":1.25,"at":3}});
    let mut bad = def.clone();
    bad["lettering"]["at"] = json!(2);
    run(&mut d, "apply", json!([bad]), Access::OWNER, false);
    run(&mut d, "apply", json!([def]), Access::OWNER, true);
    assert_eq!(fm(&d)["scene"]["line_types"]["Gas"]["text"], "供水");
    assert_eq!(
        fm(&d)["scene"]["line_types"]["Gas"]["color"],
        lib["Gas"]["color"]
    );
    run(&mut d, "undo", json!([]), Access::OWNER, true);
    assert_eq!(fm(&d), saved);
    run(&mut d, "redo", json!([]), Access::OWNER, true);
    let reopened = Document::from_fm(&d.export_fm()).unwrap();
    assert_eq!(reopened.export_fm(), d.export_fm());
}

#[test]
fn shared_line_colors_are_project_styles_and_guard_every_reference() {
    let mut doc = Document::default();
    let color = json!({"op":"set_line_type_color","name":"Layer 0","rgb":[0.012345678901,0.25,1.]});
    let reset = json!({"op":"reset_line_type_color","name":"Layer 0"});
    let rgb = &color["rgb"];
    for custom_style in [false, true] {
        let layers = if custom_style {
            json!([
                define("Site"),
                custom("Layer 0", "Site"),
                custom("B", "Site")
            ])
        } else {
            json!([{"op":"define_layer","name":"B"},set("dashed"),
                {"op":"set_layer_linetype","name":"B","linetype":"dashed"}])
        };
        run(&mut doc, "apply", layers, Access::OWNER, true);
        let before = doc.export_fm();
        let apply = json!([color]);
        run(&mut doc, "preview", apply.clone(), Access::OWNER, true);
        run(
            &mut doc,
            "apply",
            apply.clone(),
            Access {
                resources: false,
                ..Access::OWNER
            },
            false,
        );
        for state in [json!({"locked":true}), json!({"visible":false})] {
            let mut change = state;
            change["op"] = json!("set_layer_state");
            change["name"] = json!("B");
            run(
                &mut doc,
                "apply",
                json!([change, color]),
                Access::OWNER,
                false,
            );
        }
        run(&mut doc, "apply", apply, Access::OWNER, true);
        let mut expected: Value = serde_json::from_slice(&before).unwrap();
        expected["igz_format"] = json!(29);
        if custom_style {
            expected["scene"]["line_types"]["Site"]["color"] = rgb.clone();
        } else {
            expected["scene"]["linetype_colors"] = json!({"dashed":rgb});
        }
        assert_eq!(fm(&doc), expected);
        let stored = doc.export_fm();
        run(&mut doc, "undo", json!([]), Access::OWNER, true);
        assert_eq!(doc.export_fm(), before);
        run(&mut doc, "redo", json!([]), Access::OWNER, true);
        assert_eq!(doc.export_fm(), stored);
        doc = Document::from_fm(&stored).unwrap();
        assert_eq!(doc.export_fm(), stored);
        if custom_style {
            let lin = doc.export_lin().unwrap();
            assert!(lin.contains("*Site,Site"));
            run(
                &mut doc,
                "apply",
                json!([import("*Site,Updated\nA,6,-2")]),
                Access::OWNER,
                true,
            );
            assert_eq!(fm(&doc)["scene"]["line_types"]["Site"]["color"], *rgb);
            run(&mut doc, "undo", json!([]), Access::OWNER, true);
        }
        run(&mut doc, "apply", json!([reset]), Access::OWNER, true);
        assert_eq!(doc.export_fm(), before);
        expected["igz_format"] = json!(if custom_style { 28 } else { 27 });
        assert!(Document::from_fm(&serde_json::to_vec(&expected).unwrap()).is_err());
    }
    run(
        &mut doc,
        "apply",
        json!([{"op":"set_line_type_color","name":"Layer 0","rgb":[0.,1.000000001,0.]}]),
        Access::OWNER,
        false,
    );
}

#[test]
fn custom_lin_import_replace_reopen_and_undo() {
    let mut d = Document::default();
    let blank = d.export_fm();
    let ops = json!([import(";notes\n*G, Grid\nA,3,-1,0,-1\n*空,毫米\nA,.5,-.125\n*Ignored\nA,2,-1,[X,test.shx],-2"),
  {"op":"define_layer","name":"Site"},custom("Site","G"),custom("Layer 0","G"),
  {"op":"import_pat","text":"*H\n0,0,0,0,1"},
  {"op":"set_layer_pat","name":"Layer 0","pat":"H","hatch":{"pattern":"pat"}}]);
    run(
        &mut d,
        "apply",
        ops.clone(),
        Access {
            resources: false,
            ..Access::OWNER
        },
        false,
    );
    run(&mut d, "preview", ops.clone(), Access::OWNER, true);
    run(&mut d, "apply", ops, Access::OWNER, true);
    let saved = fm(&d);
    assert_eq!(saved["igz_format"], 28);
    assert_eq!(
        saved["scene"]["line_types"]["空"]["pattern"],
        json!([12.7, -3.175])
    );
    assert_eq!(saved["scene"]["line_types"].as_object().unwrap().len(), 2);
    assert_eq!(saved["scene"]["layers"][0]["linetype"], "lin:G");
    assert_eq!(saved["scene"]["layers"][1]["linetype"], "lin:G");
    run(&mut d, "undo", json!([]), Access::OWNER, true);
    assert_eq!(d.export_fm(), blank);
    run(&mut d, "redo", json!([]), Access::OWNER, true);
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    assert_eq!(fm(&d), saved);
    for state in [json!({"locked":true}), json!({"visible":false})] {
        let mut s = state;
        s["op"] = json!("set_layer_state");
        s["name"] = json!("Site");
        run(&mut d, "apply", json!([s]), Access::OWNER, true);
        run(&mut d, "apply", json!([define("G")]), Access::OWNER, false);
        run(
            &mut d,
            "apply",
            json!([import("*Other\nA,4,-1\n*G\nA,2,-1")]),
            Access::OWNER,
            false,
        );
        run(&mut d, "undo", json!([]), Access::OWNER, true);
    }
    run(
        &mut d,
        "apply",
        json!([define("G"), custom("Layer 0", "G")]),
        Access::OWNER,
        true,
    );
    let changed = fm(&d);
    assert_eq!(changed["scene"]["line_types"]["G"]["label"], "Grid");
    assert_eq!(
        changed["scene"]["line_types"]["G"]["pattern"],
        define("G")["pieces"]
    );
    assert_eq!(changed["scene"]["layers"], saved["scene"]["layers"]);
    run(&mut d, "undo", json!([]), Access::OWNER, true);
    assert_eq!(fm(&d), saved);
    run(&mut d, "apply", json!([set("dashed")]), Access::OWNER, true);
    assert_eq!(fm(&d)["scene"]["layers"][0]["linetype"], "dashed");
    assert_eq!(fm(&d)["scene"]["line_types"], saved["scene"]["line_types"]);
}
#[test]
fn lin_export_round_trips_signed_pieces_and_short_mm_rows() {
    let mut d = Document::default();
    for step in [
        define("bad,key"),
        import("*L\nA,1000,-1e-12"),
        import("*L\nA,4,,0,-1"),
        import(&format!("*Long\nA,{}-2", "2,-1,".repeat(16))),
        import("*Only\nA,2,-1,[X,test.shx],-2"),
        import("*Only\nA,2,-1,[\"GAS\",STANDARD,S=2,R=90],-2"),
        import("*Two\nA,2,-2,[\"A\",STANDARD,S=2],-1,3,-1,[\"B\",STANDARD,S=1],-1"),
        import("*Wrong\nA,2,2,[\"A\",STANDARD,S=2],-3"),
        import("*Big\nA,2,-2,[\"A\",STANDARD,S=25],-3"),
        import("*NaN\nA,2,-2,[\"A\",STANDARD,S=NaN],-3"),
        custom("Layer 0", "missing"),
        import("*Bad\nA,2,3"),
        import("*Gap\nA,-4,-1"),
        import("*Z\nA,0,-0.00001"),
        import("*A\nA,1,-2000"),
    ] {
        run(&mut d, "apply", json!([step]), Access::OWNER, false);
    }
    run(
        &mut d,
        "apply",
        json!([define("站台"),{"op":"define_lin","name":"Tiny","pieces":[0.,-0.25,0.5,-0.25]}]),
        Access::OWNER,
        true,
    );
    let before = (d.status(), d.export_fm());
    let text = d.export_lin().unwrap();
    assert_eq!(before, (d.status(), d.export_fm()));
    let mut r = Document::default();
    run(&mut r, "apply", json!([import(&text)]), Access::OWNER, true);
    assert_eq!(fm(&r)["scene"]["line_types"], fm(&d)["scene"]["line_types"]);
    assert_eq!(
        Document::from_fm(&r.export_fm())
            .unwrap()
            .export_lin()
            .unwrap(),
        text
    );
    run(
        &mut r,
        "apply",
        json!([custom("Layer 0", "Tiny")]),
        Access::OWNER,
        true,
    );
    let mut malformed = fm(&r);
    malformed["scene"]["layers"][0]["linetype"] = json!("lin:missing");
    assert!(Document::from_fm(&serde_json::to_vec(&malformed).unwrap()).is_err());
}
