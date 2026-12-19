// SPDX-License-Identifier: GPL-3.0-or-later
//! Real FORMO rings are loaded once. Keep kernel and B-rep reconstruction separate.
mod common;
use common::{prepared, sample};
use sawhorse_inference::{
    bvh::Bvh,
    geom::Aabb,
    infer::{InferQuery, infer},
    pick::{PickQuery, pick},
    scene::Scene,
};
use sawhorse_kernel::{
    DVec2, DVec3, Document, Op,
    boolean::{BoolOp, default_engine, polys_tri_solid},
    meshbuild::{Built, ImportItem, build_item},
    object::Object,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn import(item: &ImportItem) -> Result<Built, String> {
    build_item(item).map_err(|e| e.to_string())
}

fn imported(r: &Result<Built, String>) -> Value {
    match r {
        Ok(b) => {
            json!({"solids":b.solids.len(),"stored_sources":b.face_sources.iter().flatten().filter(|i|i.is_some()).count(),
            "loose":b.loose.as_ref().map(|m|json!({"faces":m.faces.len(),"lines":m.lines.len(),"flags":m.edge_flags.len()})),
            "flags":b.solids.iter().map(|o|o.brep().edges().filter(|(_,e)|e.user).count()).sum::<usize>(),
            "notes":b.notes})
        }
        Err(e) => json!({"refusal":e}),
    }
}

fn facts(o: &Object) -> Value {
    let t = o.validate().unwrap();
    let p = o.brep().to_polys();
    let mut ids = p.faces.iter().filter_map(|f| f.id).collect::<Vec<_>>();
    ids.sort();
    ids.dedup();
    json!({"volume":o.volume(),"area":o.surface_area(),"shells":t.shells.len(),"faces":t.faces,"holes":t.holes,
        "user_edges":p.user_edges.len(),"unique_ids":ids.len(),"first_ids":&ids[..ids.len().min(16)]})
}

fn cut(wall: &Object, tools: &[Object]) -> Result<Option<Object>, String> {
    let Some((first, rest)) = tools.split_first() else {
        return Err("no solid tools".into());
    };
    let mut result = wall
        .combine(first, BoolOp::Difference)
        .map_err(|e| e.to_string())?;
    for t in rest {
        let Some(ref current) = result else { break };
        result = current
            .combine(t, BoolOp::Difference)
            .map_err(|e| e.to_string())?;
    }
    Ok(result)
}

fn inspect_cut(r: &Result<Option<Object>, String>) -> Value {
    match r {
        Ok(Some(o)) => facts(o),
        Ok(None) => json!({"empty":true}),
        Err(e) => json!({"refusal":e}),
    }
}

fn inputs() {
    let cases: BTreeMap<String, [ImportItem; 2]> =
        serde_json::from_slice(&std::fs::read("fixtures/formo.json").unwrap()).unwrap();
    for (name, [wall, tool]) in cases {
        sample(&format!("import_{name}"), 1, || import(&wall), imported);
        let (Ok(a), Ok(b)) = (import(&wall), import(&tool)) else {
            continue;
        };
        if a.solids.len() != 1 || b.solids.is_empty() || a.loose.is_some() || b.loose.is_some() {
            println!(
                "{}",
                json!({"case":format!("exclude_{name}"),"reason":"mixed or loose geometry"})
            );
            continue;
        }
        let w = &a.solids[0];
        if b.solids.len() == 1 {
            let engine = default_engine().unwrap();
            let pa = w.brep().to_polys();
            let pb = b.solids[0].brep().to_polys();
            if let (Ok(left), Ok(right)) = (
                polys_tri_solid(&pa, 0),
                polys_tri_solid(&pb, pa.faces.len() as u32),
            ) {
                sample(
                    &format!("mesh64_boolean_{name}"),
                    1,
                    || engine.run(&left, &right, BoolOp::Difference),
                    |r| match r {
                        Ok(m) => {
                            json!({"triangles":m.triangles.len(),"source_ids":m.face_ids.len(),
                        "out_of_range": m.face_ids.iter().filter(|&&id|id as usize>=pa.faces.len()+pb.faces.len()).count(),
                        "volume":m.volume()})
                        }
                        Err(e) => json!({"refusal":e.to_string()}),
                    },
                );
            }
        }
        sample(
            &format!("polygon_boolean_{name}"),
            1,
            || cut(w, &b.solids),
            inspect_cut,
        );
        if b.solids.len() > 1 {
            let mut tools = b.solids;
            tools.reverse();
            sample(
                &format!("reverse_order_{name}"),
                1,
                || cut(w, &tools),
                inspect_cut,
            );
        }
    }
}

fn model() {
    let base = Document::with_ground_sketch();
    let shape = Op::Batch {
        ops: vec![
            Op::AddRectangle {
                sketch: 1,
                x: 0.,
                y: 0.,
                w: 4.,
                h: 0.2,
            },
            Op::Extrude {
                sketch: 1,
                region: 1,
                distance: 3.,
            },
        ],
    };
    let create = || {
        let mut d = base.clone();
        d.apply(&shape).unwrap();
        d
    };
    sample("command_wall", 1, create, |d| {
        facts(d.model().object(1).unwrap())
    });
    let mut d = create();
    let empty = base.hash();
    let base_hash = d.hash();
    d.undo().unwrap();
    assert_eq!(d.hash(), empty);
    d.redo().unwrap();
    assert_eq!(d.hash(), base_hash);
    let split = Op::SplitFace {
        object: 1,
        face: 2,
        path: vec![[2., 0., 3.], [2., 0.2, 3.]],
    };
    d.apply(&split).unwrap();
    let split_hash = d.hash();
    let split_facts = facts(d.model().object(1).unwrap());
    let push = Op::PushPull {
        object: 1,
        face: 2,
        distance: 0.5,
    };
    prepared(
        "split_face_push_undo_redo",
        1,
        || d.clone(),
        |state| {
            state.apply(&push).unwrap();
            let hash = state.hash();
            state.undo().unwrap();
            assert_eq!(state.hash(), split_hash);
            state.redo().unwrap();
            assert_eq!(state.hash(), hash);
            (state.depth(), hash)
        },
        |r| json!({"depth":r.0,"hash":r.1,"split":split_facts}),
    );
    let bad = Op::Batch {
        ops: vec![
            push,
            Op::PushPull {
                object: 1,
                face: 999999,
                distance: 1.,
            },
        ],
    };
    prepared(
        "failed_second_edit",
        1,
        || d.clone(),
        |state| {
            let rejected = state.apply(&bad).is_err();
            (rejected, state.hash(), state.depth())
        },
        |r| json!({"refused":r.0,"same_model":r.1==split_hash,"same_history":r.2==d.depth()}),
    );
    let other = import(
        &serde_json::from_value::<ImportItem>(json!({"name":"side tool",
            "positions":[[3,-1,1],[3,1,1],[5,1,1],[5,-1,1],[3,-1,2],[3,1,2],[5,1,2],[5,-1,2]],
            "faces":[[[0,1,2,3]],[[7,6,5,4]],[[0,4,5,1]],[[1,5,6,2]],[[2,6,7,3]],[[3,7,4,0]]]
        }))
        .unwrap(),
    )
    .unwrap();
    sample(
        "preserve_user_split_cut",
        1,
        || cut(d.model().object(1).unwrap(), &other.solids),
        inspect_cut,
    );
    let query = json!({"origin":[0.001,0.001,8.],"dir":[0,0,-1],
        "px":{"ortho":true,"scale":0.001,"eye":[0,0,8],"forward":[0,0,-1]}});
    let q: InferQuery = serde_json::from_value(query.clone()).unwrap();
    let pick_q: PickQuery = serde_json::from_value(query).unwrap();
    sample(
        "inference_scene",
        1,
        || Scene::build(d.model()),
        |s| json!({"heap":s.heap_bytes()}),
    );
    let scene = Scene::build(d.model());
    sample(
        "point_snap",
        128,
        || infer(&scene, &q),
        |v| json!(v.as_ref().map(|s| (&s.kind, s.point))),
    );
    sample("point_pick", 128, || pick(&scene, &pick_q), |v| json!(v));
}

fn main() {
    model();
    let outer = vec![
        DVec2::new(0., 0.),
        DVec2::new(10., 0.),
        DVec2::new(10., 3.),
        DVec2::new(0., 3.),
    ];
    let holes = vec![vec![
        DVec2::new(3., 1.),
        DVec2::new(3., 2.),
        DVec2::new(5., 2.),
        DVec2::new(5., 1.),
    ]];
    sample(
        "triangulate_holed_wall",
        128,
        || sawhorse_tessellate::triangulate(&outer, &holes).unwrap(),
        |v| json!(v),
    );
    let boxes = (0..5000)
        .map(|i| {
            let min = DVec3::new(
                (i % 25) as f64 * 3.,
                (i / 25 % 20) as f64 * 4.,
                (i / 500) as f64 * 3.5,
            );
            Aabb {
                min,
                max: min + DVec3::new(2., 3., 3.),
            }
        })
        .collect::<Vec<_>>();
    sample(
        "bvh_5000",
        1,
        || Bvh::build(&boxes),
        |b| json!({"nodes":b.node_count(),"heap":b.heap_bytes()}),
    );
    let b = Bvh::build(&boxes);
    let include = |r: &Aabb| {
        r.max.x >= 7.
            && r.min.x <= 13.
            && r.max.y >= 6.
            && r.min.y <= 13.
            && r.max.z >= 1.
            && r.min.z <= 5.
    };
    let expected = boxes.iter().filter(|r| include(r)).count();
    sample(
        "bvh_window",
        128,
        || {
            let mut n = 0;
            b.query(include, |i| n += usize::from(include(&boxes[i])));
            n
        },
        |&v| {
            assert_eq!(v, expected);
            json!(v)
        },
    );
    inputs();
}
