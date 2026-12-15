// SPDX-License-Identifier: GPL-3.0-or-later
//! Isolated upstream release costs, not FORMO speedups. Raw whole-run samples
//! in nanoseconds. Setup/verification and diagnostic JSON stay out of timings.
use sculta_core::{
    bvh4::Bvh4,
    export, features, import,
    instancing::Trs,
    math::{Aabb, Vec3},
    primitives, render, spatial, uv, FaceSelector, MeshInvariants, PolyMesh, Scene, Unit,
};
use sculta_lang::{eval_script, Dialect};
use serde_json::{json, Value};
use std::sync::Arc;
#[path = "../../../reuse/common.rs"]
mod common;

fn sample<T>(name: &str, run: impl FnMut() -> T, verify: impl Fn(&T) -> Value) {
    // Sub-microsecond operations may quantize to 0 ns on Windows. Report
    // the entire fixed block, without converting to a per-call average.
    let calls = if name.starts_with("contact_")
        || name.starts_with("clearance_")
        || name.starts_with("wall_")
        || name.starts_with("open_")
        || name.ends_with("_selector")
        || name == "bvh_query_5000"
        || matches!(name, "make_box" | "make_extrude")
    {
        128
    } else {
        1
    };
    common::sample(name, calls, run, verify);
}

fn facts(mesh: &PolyMesh) -> Value {
    let i = MeshInvariants::compute(mesh);
    json!({"verts":i.verts,"faces":i.faces,"edges":i.edges,"volume":i.volume,
           "watertight":i.watertight,"winding":i.consistent_winding,
           "surfaces":mesh.surfaces.len(),"area":i.surface_area})
}

fn placements() -> Scene {
    let mut scene = Scene::new();
    let moves = (0..5000)
        .map(|i| {
            Trs::from_translation(Vec3::new(
                (i % 25) as f64 * 3.,
                (i / 25 % 20) as f64 * 4.,
                (i / 500) as f64 * 3.5,
            ))
        })
        .collect();
    scene
        .add_instances(
            "column",
            primitives::make_box(0.4, 0.4, 3.0, 1),
            moves,
            Some("Frame".into()),
        )
        .unwrap();
    scene.add_box("wall", 4., 0.2, 3., Vec3::ZERO).unwrap();
    scene
}

fn scene_cases() {
    sample("5000_instances_10_levels", placements, |s| {
        json!(s.total_instance_count())
    });
    let mut s = placements();
    let original = Arc::clone(s.get_part("wall").unwrap());
    sample(
        "5000_instances_checkpoint_local_edit_abort",
        || {
            let tx = s.begin_transaction();
            let edit = s
                .transform("wall", Vec3::X, Vec3::ZERO, Vec3::new(1., 1., 1.))
                .unwrap();
            s.abort_transaction(tx);
            (
                edit.bbox_min,
                Arc::ptr_eq(&original, s.get_part("wall").unwrap()),
                s.total_instance_count(),
            )
        },
        |result| json!(result),
    );
    let mut tx_scene = placements();
    tx_scene.checkpoint("before");
    tx_scene.add_box("extra", 1., 1., 1., Vec3::Y).unwrap();
    let restored = tx_scene.rollback("before").is_ok() && tx_scene.get_part("extra").is_err();
    let node_edit = tx_scene
        .transform("column_1", Vec3::X, Vec3::ZERO, Vec3::new(1., 1., 1.))
        .is_ok();
    println!(
        "{}",
        json!({"case":"named_checkpoint","restored":restored,"individual_instance_edit":node_edit})
    );
    let script = (0..128)
        .map(|i| format!("wall{i} = box(4, 0.2, 3)\n"))
        .collect::<String>();
    sample(
        "pipe_128_boxes",
        || {
            let mut s = Scene::new();
            let ok = eval_script(&mut s, Dialect::Pipe, &script).is_ok();
            (ok, s.part_names().len(), s.revision())
        },
        |r| json!(r),
    );
    let rejected = format!("{script}bad = box(-1, 2, 3)\n");
    sample(
        "pipe_128_boxes_reject_last",
        || {
            let mut s = Scene::new();
            let failed = eval_script(&mut s, Dialect::Pipe, &rejected).is_err();
            (failed, s.part_names().len(), s.revision())
        },
        |r| json!(r),
    );
}

fn exports(mesh: &PolyMesh) {
    for (name, mode) in [("step_analytic", 0), ("step_planar", 1)] {
        let mut source = mesh.clone();
        if mode == 1 {
            source.surfaces.clear();
            for face in &mut source.faces {
                face.surface = None;
            }
        }
        if let Some(dir) = std::env::var_os("FORMO_AUDIT_STEP") {
            let path = std::path::Path::new(&dir).join(format!("sculta_{name}.step"));
            std::fs::write(
                path,
                export::write_step_bytes_with_unit(&source, Unit::Meter).unwrap(),
            )
            .unwrap();
        }
        sample(
            name,
            || export::write_step_bytes_with_unit(&source, Unit::Meter).unwrap(),
            |b| {
                let text = String::from_utf8_lossy(b);
                json!({"bytes":b.len(),"analytic_cylinders":text.matches("CYLINDRICAL_SURFACE(").count(),
                "advanced_faces":text.matches("ADVANCED_FACE(").count(),
                "faces":text.matches("=FACE(").count(),"faceted":text.contains("FACETED_BREP("),
                "manifold":text.contains("MANIFOLD_SOLID_BREP(")})
            },
        );
    }
    sample(
        "glb_roundtrip",
        || import::read_glb_bytes(&export::write_glb_bytes(mesh, true).unwrap()).unwrap(),
        facts,
    );
    sample(
        "obj_roundtrip",
        || import::read_obj_bytes(&export::write_obj_bytes(mesh).unwrap()).unwrap(),
        facts,
    );
    sample(
        "stl_roundtrip",
        || import::read_stl_bytes(&export::write_stl_binary_bytes(mesh).unwrap()).unwrap(),
        facts,
    );
    sample(
        "unwrap_lscm",
        || {
            let mut copy = mesh.clone();
            uv::unwrap_lscm(&mut copy, 60., 0.01).unwrap()
        },
        |result| json!(result),
    );
    sample(
        "quad_preview_256",
        || render::render_quad_png_bytes(mesh, 256).unwrap(),
        |bytes| {
            json!({"valid_png":bytes.starts_with(b"\x89PNG\r\n\x1a\n"),"bytes":bytes.len(),
          "width":u32::from_be_bytes(bytes[16..20].try_into().unwrap()),
          "height":u32::from_be_bytes(bytes[20..24].try_into().unwrap())})
        },
    );
}

fn main() {
    let wall = primitives::make_box(4., 0.2, 3., 1);
    sample("make_box", || primitives::make_box(4., 0.2, 3., 1), facts);
    sample(
        "make_extrude",
        || {
            primitives::make_extrude_2d(&[(0., 0.), (4., 0.), (4., 0.2), (0., 0.2)], 0., 3., 1)
                .unwrap()
        },
        facts,
    );
    sample(
        "make_cylinder_768",
        || primitives::make_cylinder(1., 2., 768, 1),
        facts,
    );
    let cyl = primitives::make_cylinder(1., 2., 96, 1);
    let mut free = wall.clone();
    free.faces.pop();
    for (name, mesh) in [("wall", &wall), ("open", &free), ("cylinder", &cyl)] {
        sample(
            &format!("{name}_invariants"),
            || MeshInvariants::compute(mesh),
            |i| json!(i),
        );
        sample(
            &format!("{name}_features"),
            || features::extract_features(mesh),
            |f| json!({"planes":f.planes.len(),"cylinders":f.cylinders,"thickness":f.wall_thickness,"area":f.surface_area}),
        );
        sample(
            &format!("{name}_selector"),
            || FaceSelector::Top.select(mesh),
            |r| json!(r),
        );
        sample(
            &format!("{name}_section"),
            || spatial::section_z(mesh, 0.0),
            |r| json!(r),
        );
    }
    for (name, dx) in [
        ("gap", 4.001),
        ("touch", 4.),
        ("thin_overlap", 3.99995),
        ("overlap", 3.9),
        ("coincident", 0.),
    ] {
        let mut other = wall.clone();
        other.translate(Vec3::new(dx, 0., 0.));
        sample(
            &format!("clearance_{name}"),
            || spatial::clearance(&wall, &other),
            |v| json!(v),
        );
        sample(
            &format!("contact_{name}"),
            || spatial::classify_contact(&wall, &other, 0., Some(0.0001)),
            |v| json!(v),
        );
    }
    let bounds: Vec<_> = (0..5000)
        .map(|i| {
            let p = Vec3::new(
                (i % 25) as f64 * 3.,
                (i / 25 % 20) as f64 * 4.,
                (i / 500) as f64 * 3.5,
            );
            Aabb {
                min: p,
                max: p + Vec3::new(0.4, 0.4, 3.),
            }
        })
        .collect();
    let query = Aabb {
        min: Vec3::ZERO,
        max: Vec3::new(9.3, 8.2, 4.),
    };
    let build = || Bvh4::build(bounds.len(), |i| bounds[i], |i| bounds[i].center());
    sample("bvh_build_5000", build, |b| json!(b.is_empty()));
    let bvh = build();
    sample(
        "bvh_query_5000",
        || {
            let mut hits = vec![];
            bvh.query_aabb(&query, 0., &mut hits);
            hits
        },
        |v| {
            let mut actual: Vec<_> = v
                .iter()
                .map(|&v| v as usize)
                .filter(|&i| bounds[i].overlaps(&query, 0.))
                .collect();
            actual.sort_unstable();
            let expected: Vec<_> = (0..bounds.len())
                .filter(|&i| bounds[i].overlaps(&query, 0.))
                .collect();
            json!({"candidates":v.len(),"hits":actual.len(),"correct":actual==expected})
        },
    );
    scene_cases();
    exports(&cyl);
}
