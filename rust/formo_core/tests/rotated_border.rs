// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{
    Action, DimensionInfo, MeshInstance, MeshTopology, Placement, Request, Step, TopologyEdit,
};
use formo_core::model::{
    Access, Document,
    display::{DrawingCache, rectangle_edit, rotated_rectangle_inset},
};
use serde_json::{Value, json};

type Point = [f64; 3];

fn run(doc: &mut Document, action: &str, steps: Value) -> Value {
    let request = serde_json::from_value(json!({
        "version":1,"action":action,"unit":"m","base":doc.status().revision,"steps":steps
    }))
    .unwrap();
    let reply = doc.execute(Access::OWNER, request);
    assert!(reply.ok, "{reply:?}");
    json!(reply)
}

fn read(doc: &mut Document, target: &Value) -> Value {
    run(
        doc,
        "query",
        json!([{"op":"read_meshes","targets":[target],"with_attributes":true}]),
    )["results"][0]
        .clone()
}

fn dimension(doc: &mut Document) -> DimensionInfo {
    let rows = run(doc, "query", json!([{"op":"list_dimensions","limit":10}]));
    let result = &rows["results"][0];
    assert_eq!(result["total"], 1);
    serde_json::from_value(result["items"][0].clone()).unwrap()
}

fn request(doc: &Document, before: &Value, local: [Point; 4], normal: Point) -> Request {
    let item: MeshInstance = serde_json::from_value(before["instances"][0].clone()).unwrap();
    let placement = Placement {
        origin: item.object.translation.unwrap_or_default(),
        frame: item.axes,
    };
    let world = local.map(|p| placement.transform_point(p));
    let support = placement.frame.apply(normal);
    let display = |p: Point| p.map(|v| f64::from(v as f32));
    let lengths = [1, 3].map(|j| {
        Some(
            (0..3)
                .map(|i| (local[j][i] - local[0][i]).powi(2))
                .sum::<f64>()
                .sqrt(),
        )
    });
    let outline = rotated_rectangle_inset(
        world.map(display),
        lengths,
        display(support),
        world[0],
        support,
    )
    .unwrap()
    .unwrap();
    let edit = rectangle_edit(&placement, 0, outline);
    assert!(matches!(
        edit,
        TopologyEdit::InsetRectangle {
            join_boundary: true,
            ..
        }
    ));
    let mut request = Request::new(Action::Apply);
    request.base = Some(doc.status().revision);
    request.steps.push(Step::EditTopology {
        target: item.handle.target().unwrap(),
        expected: Some(item.handle),
        scope: None,
        edit,
    });
    request
}

fn vertex(mesh: &MeshTopology, p: Point) -> usize {
    let mut hits = mesh
        .points
        .iter()
        .enumerate()
        .filter(|(_, q)| (0..3).all(|i| (q[i] - p[i]).abs() < 0.00005));
    let (id, _) = hits.next().expect("missing original junction");
    assert!(hits.next().is_none());
    id
}

#[test]
fn rotated_border_crossing_wire_is_connected_twice_or_refused_atomically() {
    let mut doc = Document::default();
    let made = run(
        &mut doc,
        "apply",
        json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[6,0,0],[6,4,0],[0,4,0],[0.5,1,0],[5.5,1,0]],
            "edges":[[0,1],[1,2],[2,3],[3,0],[4,5]],"faces":[[[0,1,2,3]]]
        }}]),
    );
    let target = json!({"id":made["events"][0]["changes"]["created"][0]});
    let before = read(&mut doc, &target);
    let status = doc.status();
    let saved = doc.export_fm();
    let draw = request(
        &doc,
        &before,
        [[1., 0., 0.], [5., 0., 0.], [5., 2., 0.], [1., 2., 0.]],
        [0., 0., 1.],
    );
    let reply = doc.execute_gesture(draw);
    if !reply.ok {
        assert!(reply.events.is_empty() && reply.results.is_empty());
        assert_eq!(doc.status(), status);
        assert_eq!(doc.export_fm(), saved);
        return;
    }
    assert_eq!(reply.events.len(), 1);
    let after = read(&mut doc, &target);
    let mesh: MeshTopology = serde_json::from_value(after["definitions"][0].clone()).unwrap();
    assert_eq!(mesh.faces.len(), 2);
    for x in [1., 5.] {
        let joint = vertex(&mesh, [x, 1., 0.]);
        assert_eq!(mesh.edges.iter().filter(|e| e.contains(&joint)).count(), 4);
        assert!(mesh.faces.iter().all(|face| face[0].contains(&joint)));
    }
    let resolved = run(
        &mut doc,
        "query",
        json!([{"op":"resolve_elements","target":target,
        "from":before["instances"][0]["handle"],"elements":[{"kind":"edge","index":4}]}]),
    );
    assert_eq!(
        resolved["results"][0]["matches"][0]["targets"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

fn sheet(vertical: bool) -> (Document, Value) {
    let mut doc = Document::default();
    let points = if vertical {
        [
            [0, 0, 0],
            [3, 0, 0],
            [6, 0, 0],
            [6, 0, 4],
            [0, 0, 4],
            [0, -2, 0],
            [6, -2, 0],
        ]
    } else {
        [
            [0, 0, 0],
            [3, 0, 0],
            [6, 0, 0],
            [6, 4, 0],
            [0, 4, 0],
            [0, 0, -2],
            [6, 0, -2],
        ]
    };
    let edges = if vertical {
        [[2, 1], [1, 0]]
    } else {
        [[0, 1], [1, 2]]
    };
    let made = run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"Face","rgb":[120,30,40]},
            {"op":"define_material","name":"Rear","rgb":[40,120,20]},
            {"op":"define_layer","name":"Frame"},
            {"op":"build_mesh","as":"sheet","mesh":{"points":points,"edges":edges,
                "faces":[[[0,1,2,3,4]],[[2,1,0,5,6]]]},
             "attributes":{"faces":[{"face":0,"material":"Face","back_material":"Rear","layer":"Frame"}],
                "edges":[{"edge":0,"material":"Rear"},{"edge":1,"material":"Rear"}]}},
            {"op":"rotate","target":{"ref":"sheet"},"axis":"z","degrees":30,"pivot":[0,0,0]}
        ]),
    );
    let target = json!({"id":made["events"][0]["changes"]["created"][0]});
    (doc, target)
}

#[test]
fn rotated_border_crosses_an_authored_split_and_preserves_both_incident_loops() {
    for vertical in [false, true] {
        let (mut doc, target) = sheet(vertical);
        let source = read(&mut doc, &target);
        let mesh: MeshTopology = serde_json::from_value(source["definitions"][0].clone()).unwrap();
        // The authored midpoint leaves the host's outer ring, but survives
        // on the adjacent face and the panel. Its anchor must follow it.
        let anchors = [[3., 0., 0.], [6., 0., 0.]];
        let ends = anchors.map(|p| vertex(&mesh, p));
        run(
            &mut doc,
            "apply",
            json!([{"op":"add_dimension","target":target,
            "binding":{"kind":"vertices","expected":source["instances"][0]["handle"],"vertices":ends},
            "offset":[0,0,0.5]}]),
        );
        let measured = dimension(&mut doc);
        let instance: MeshInstance =
            serde_json::from_value(source["instances"][0].clone()).unwrap();
        assert_eq!(
            measured.paths,
            anchors.map(|_| Some(instance.handle.path.clone()))
        );
        assert!((measured.length_m - 3.).abs() < 0.00005);
        for (actual, local) in measured.anchors_m.into_iter().zip(anchors) {
            let expected = instance.world_point(local);
            assert!((0..3).all(|k| (actual[k] - expected[k]).abs() < 0.00005));
        }
        let before = read(&mut doc, &target);
        let bytes = doc.export_fm();
        let (outline, normal) = if vertical {
            (
                [[5., 0., 0.], [1., 0., 0.], [1., 0., 2.], [5., 0., 2.]],
                [0., -1., 0.],
            )
        } else {
            (
                [[1., 0., 0.], [5., 0., 0.], [5., 2., 0.], [1., 2., 0.]],
                [0., 0., 1.],
            )
        };
        let draw = request(&doc, &before, outline, normal);
        let reply = doc.execute_gesture(draw);
        assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
        let changes = &reply.events[0].changes;
        assert_eq!(json!(changes.updated), json!([target["id"]]));
        assert!(changes.created.is_empty() && changes.removed.is_empty());
        let after = read(&mut doc, &target);
        assert_eq!(dimension(&mut doc), measured);
        let mesh: MeshTopology = serde_json::from_value(after["definitions"][0].clone()).unwrap();
        assert_eq!(
            [mesh.points.len(), mesh.edges.len(), mesh.faces.len()],
            [11, 13, 3]
        );
        let base = [0., 1., 3., 5., 6.].map(|x| vertex(&mesh, [x, 0., 0.]));
        let adjacent = &mesh.faces[1][0];
        let panel = &mesh.faces[2][0];
        assert!(base.iter().all(|i| adjacent.contains(i)));
        assert!(base[1..4].iter().all(|i| panel.contains(i)));
        assert!(!mesh.faces[0][0].contains(&base[2]));
        for span in base.windows(2) {
            assert_eq!(
                mesh.edges
                    .iter()
                    .filter(|pair| span.iter().all(|v| pair.contains(v)))
                    .count(),
                1
            );
        }
        let attrs = &after["attributes"][0];
        for index in [0, 2] {
            let row = attrs["faces"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["face"] == index)
                .unwrap();
            assert_eq!(row["material"], "Face");
            assert_eq!(row["back_material"], "Rear");
            assert_eq!(row["layer"], "Frame");
        }
        let resolved = run(
            &mut doc,
            "query",
            json!([{"op":"resolve_elements","target":target,
            "from":before["instances"][0]["handle"],"elements":[
                {"kind":"edge","index":0},{"kind":"edge","index":1},{"kind":"face","index":0}
            ]}]),
        );
        let matches = resolved["results"][0]["matches"].as_array().unwrap();
        assert_eq!(matches.len(), 3);
        for row in matches {
            assert_eq!(row["state"], "ambiguous");
            assert_eq!(row["targets"].as_array().unwrap().len(), 2);
        }
        for edge in &matches[..2] {
            for id in edge["targets"].as_array().unwrap() {
                assert!(
                    attrs["edges"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|a| a["edge"] == *id && a["material"] == "Rear")
                );
            }
        }
        let saved = doc.export_fm();
        for (action, expected) in [("undo", &bytes), ("redo", &saved)] {
            let history = run(&mut doc, action, json!([]));
            assert_eq!(history["events"].as_array().unwrap().len(), 1);
            assert_eq!(&doc.export_fm(), expected);
            assert_eq!(dimension(&mut doc), measured);
        }
        let mut reopened = Document::from_fm(&saved).unwrap();
        assert_eq!(reopened.export_fm(), saved);
        assert_eq!(read(&mut reopened, &target), after);
        assert_eq!(dimension(&mut reopened), measured);
    }
}

#[test]
fn rotated_border_query_recovers_the_local_chain_and_rejects_a_rounded_bearing() {
    let (doc, target) = sheet(false);
    let saved = doc.export_fm();
    let reopened = Document::from_fm(&saved).unwrap();
    let bearing = |degrees: f64| {
        let (s, c) = degrees.to_radians().sin_cos();
        [c, s, 0.]
    };
    let display = |p: Point| p.map(|v| f64::from(v as f32));
    for current in [&doc, &reopened] {
        let drawing = current.drawing(&mut DrawingCache::default()).unwrap();
        let [item] = drawing.items.as_slice() else {
            panic!("expected one rotated sheet");
        };
        assert_eq!(item.object.id, target["id"].as_str().unwrap());
        let source = drawing.definitions[item.definition.unwrap()].pick_source(&item.world);
        let (_, normal) = source.face_view(0).unwrap();
        // Cross the authored point in one query and reuse it as the first
        // corner in the other. Both use the horizontal dial in world space.
        for (from, to) in [(1., 5.), (3., 4.5)] {
            let local = [[from, 0., 0.], [to, 0., 0.], [to, 1., 0.], [from, 1., 0.]];
            let world = local.map(|p| item.world.transform_point(p));
            let preview = world.map(display);
            let outline = rotated_rectangle_inset(
                preview,
                [Some(to - from), Some(1.)],
                display(normal),
                world[0],
                normal,
            )
            .unwrap()
            .unwrap();
            let query = |axis| source.rotated_border(0, outline, preview, Some(axis));
            let rim = query(bearing(30.)).unwrap().unwrap();
            assert_eq!(
                query(item.world.frame.apply([1., 0., 0.])).unwrap(),
                Some(rim)
            );
            for (point, expected) in rim.into_iter().zip(local) {
                let actual = item.world.local_point(point);
                assert!((0..3).all(|k| (actual[k] - expected[k]).abs() < 0.00005));
            }
            // The tiny turn rounds to the same displayed endpoint. Only
            // the user's original bearing distinguishes it from the edge.
            for angle in [30. - 1e-9, 30. + 1e-9] {
                let axis = bearing(angle);
                let end = std::array::from_fn(|k| world[0][k] + (to - from) * axis[k]);
                assert_eq!(display(end), preview[1]);
                assert_eq!(query(axis).unwrap_err().code, "precision");
            }
        }
        assert_eq!(current.export_fm(), saved);
    }
}

#[test]
fn rotated_border_contact_proves_only_the_visible_shared_edge_intervals() {
    let (doc, _) = sheet(false);
    let drawing = doc.drawing(&mut DrawingCache::default()).unwrap();
    let item = &drawing.items[0];
    let def = &drawing.definitions[item.definition.unwrap()];
    let source = def.pick_source(&item.world);
    let world = |p| item.world.transform_point(p);
    let display = |p: Point| p.map(|v| v as f32);
    for (x, end) in [(1., 5.), (3., 4.5), (5., 2.), (4.5, 3.)] {
        let rim = [[x, 0., 0.], [end, 0., 0.], [end, 1., 0.], [x, 1., 0.]].map(world);
        let contact = source.border_contact(0, rim).unwrap();
        let mut intervals = [Vec::new(), Vec::new()];
        for (i, tri) in def.triangles.iter().enumerate() {
            let mut shown = tri.vertices.map(|v| display(world(def.points()[v])));
            let Some((host, interval)) = contact.triangle(i, shown) else {
                continue;
            };
            assert_eq!(host, tri.face == 0);
            let local = tri.vertices.map(|v| def.points()[v]);
            let mut values = local
                .into_iter()
                .filter(|p| p[1] == 0. && p[2] == 0.)
                .map(|p| (p[0] - x) / (end - x));
            let (u, v) = (values.next().unwrap(), values.next().unwrap());
            assert_eq!(interval, [u.min(v).max(0.), u.max(v).min(1.)]);
            intervals[tri.face].push(interval);
            shown.swap(1, 2);
            assert_eq!(contact.triangle(i, shown), Some((host, interval)));
            // A clipped fragment retains its triangle number but cannot
            // certify coverage of the entire original edge.
            shown[1] = std::array::from_fn(|k| (shown[0][k] + shown[1][k]) * 0.5);
            assert_eq!(contact.triangle(i, shown), None);
        }
        for mut pieces in intervals {
            pieces.sort_by(|a, b| a[0].total_cmp(&b[0]));
            assert_eq!(pieces[0][0], 0.);
            assert_eq!(pieces.last().unwrap()[1], 1.);
            assert!(pieces.windows(2).all(|w| w[0][1] == w[1][0]));
        }
        assert_eq!(contact.triangle(usize::MAX, [[0.; 3]; 3]), None);
        let [a, b, c, d] = rim;
        assert!(source.border_contact(0, [b, c, d, a]).is_none());
    }
}

#[test]
fn rotated_border_contact_rejects_a_third_use_only_on_the_queried_span() {
    let mut doc = Document::default();
    run(
        &mut doc,
        "apply",
        json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[3,0,0],[6,0,0],[6,4,0],[0,4,0],
                      [0,0,-2],[6,0,-2],[0,0,1]],
            "faces":[[[0,1,2,3,4]],[[2,1,0,5,6]],[[1,0,7]]]
        }}]),
    );
    let drawing = doc.drawing(&mut DrawingCache::default()).unwrap();
    let item = &drawing.items[0];
    let def = &drawing.definitions[item.definition.unwrap()];
    let source = def.pick_source(&item.world);
    let contact =
        |x| source.border_contact(0, [[x, 0., 0.], [5., 0., 0.], [5., 1., 0.], [x, 1., 0.]]);
    assert!(contact(1.).is_none());
    let half = contact(3.).unwrap();
    let mut hits = [false; 3];
    for (i, tri) in def.triangles.iter().enumerate() {
        let shown = tri.vertices.map(|v| {
            item.world
                .transform_point(def.points()[v])
                .map(|v| v as f32)
        });
        if half.triangle(i, shown).is_some() {
            hits[tri.face] = true;
        }
    }
    assert_eq!(hits, [true, true, false]);
}

#[test]
fn rotated_border_contact_does_not_exempt_coplanar_or_detached_faces() {
    let mut doc = Document::default();
    run(
        &mut doc,
        "apply",
        json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[6,0,0],[6,4,0],[0,4,0],[0,-2,0],[6,-2,0],
                      [1,0,0],[5,0,0],[1,0,1]],
            "faces":[[[0,1,2,3]],[[1,0,4,5]],[[6,7,8]]]
        }}]),
    );
    let drawing = doc.drawing(&mut DrawingCache::default()).unwrap();
    let item = &drawing.items[0];
    let def = &drawing.definitions[item.definition.unwrap()];
    let source = def.pick_source(&item.world);
    let contact = source
        .border_contact(0, [[1., 0., 0.], [5., 0., 0.], [5., 1., 0.], [1., 1., 0.]])
        .unwrap();
    for (i, tri) in def
        .triangles
        .iter()
        .enumerate()
        .filter(|(_, t)| t.face != 0)
    {
        let shown = tri.vertices.map(|v| {
            item.world
                .transform_point(def.points()[v])
                .map(|v| v as f32)
        });
        assert_eq!(contact.triangle(i, shown), None);
    }
}

#[test]
fn rotated_border_rejects_overruns_and_second_sides_without_an_event() {
    let (mut doc, target) = sheet(false);
    let before = read(&mut doc, &target);
    let status = doc.status();
    let saved = doc.export_fm();
    for (end, depth) in [(6.5, 2.), (5., 4.), (5., 4.5)] {
        let draw = request(
            &doc,
            &before,
            [
                [1., 0., 0.],
                [end, 0., 0.],
                [end, depth, 0.],
                [1., depth, 0.],
            ],
            [0., 0., 1.],
        );
        let reply = doc.execute_gesture(draw);
        assert!(
            !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
            "{reply:?}"
        );
        assert_eq!(doc.status(), status);
        assert_eq!(doc.export_fm(), saved);
    }
}

#[test]
fn rotated_border_shared_endpoint_does_not_excuse_a_collinear_overlap() {
    let mut doc = Document::default();
    let made = run(
        &mut doc,
        "apply",
        json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[3,0,0],[6,0,0],[6,4,0],[0,4,0],[3,1,0]],
            "edges":[[1,5]],"faces":[[[0,1,2,3,4]]]
        }}]),
    );
    let target = json!({"id":made["events"][0]["changes"]["created"][0]});
    let before = read(&mut doc, &target);
    let status = doc.status();
    let saved = doc.export_fm();
    let draw = request(
        &doc,
        &before,
        [[3., 0., 0.], [5., 0., 0.], [5., 2., 0.], [3., 2., 0.]],
        [0., 0., 1.],
    );
    let reply = doc.execute_gesture(draw);
    assert!(!reply.ok && reply.events.is_empty(), "{reply:?}");
    assert_eq!(doc.status(), status);
    assert_eq!(doc.export_fm(), saved);
}

#[test]
fn rotated_border_checks_the_return_before_and_after_rounding() {
    // Each wire crosses z=0 exactly once, at the requested depth in the first
    // case and at the rounded depth in the second. Neither wire lies in z=0.
    let depth = 2. + 2_f64.powi(-24);
    let h = 2_f64.powi(-10);
    for [a, b] in [
        [[3., 2., -h], [3., 2. + h, 16. - h]],
        [[3., 1., -1.], [3., 3., 1.]],
    ] {
        let mut doc = Document::default();
        let made = run(
            &mut doc,
            "apply",
            json!([{"op":"build_mesh","mesh":{
                "points":[[0,0,0],[6,0,0],[6,4,0],[0,4,0],a,b],
                "edges":[[4,5]],"faces":[[[0,1,2,3]]]
            }}]),
        );
        let target = json!({"id":made["events"][0]["changes"]["created"][0]});
        let before = read(&mut doc, &target);
        let status = doc.status();
        let saved = doc.export_fm();
        let draw = request(
            &doc,
            &before,
            [[1., 0., 0.], [5., 0., 0.], [5., depth, 0.], [1., depth, 0.]],
            [0., 0., 1.],
        );
        let reply = doc.execute_gesture(draw);
        assert!(!reply.ok && reply.events.is_empty(), "{reply:?}");
        assert_eq!(reply.error.unwrap().code, "crossing");
        assert_eq!(doc.status(), status);
        assert_eq!(doc.export_fm(), saved);
    }
}
