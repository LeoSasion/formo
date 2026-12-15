// SPDX-License-Identifier: GPL-3.0-or-later
//! Never treat the render graph or a partially reconstructed file as the
//! editable document. Check all three surfaces independently.
mod common;
use common::{prepared, sample};
use openskp::{
    Instance, ParseOptions, SkpFile, SkpModel, SkpParseError, build_instanced_scene, open_existing,
    parse_skp,
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path};

fn mirrored(i: &Instance) -> bool {
    let x = &i.matrix;
    if x.len() < 12 {
        return false;
    }
    let scale = x.get(12).copied().filter(|s| *s != 0.).unwrap_or(1.);
    scale
        * (x[0] * (x[4] * x[8] - x[5] * x[7]) - x[1] * (x[3] * x[8] - x[5] * x[6])
            + x[2] * (x[3] * x[7] - x[4] * x[6]))
        < 0.
}

fn span(items: impl Iterator<Item = [f64; 3]>) -> Vec<[f64; 2]> {
    let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
    for p in items {
        for d in 0..3 {
            bounds[d][0] = bounds[d][0].min(p[d]);
            bounds[d][1] = bounds[d][1].max(p[d]);
        }
    }
    if !bounds[0][0].is_finite() {
        return vec![];
    }
    bounds
        .map(|span| span.map(|v| (v * 1e8).round() / 1e8))
        .to_vec()
}
fn summary(m: &SkpModel) -> Value {
    let defs: Vec<_> = std::iter::once(m.root())
        .chain(m.definitions.values())
        .collect();
    let faces: Vec<_> = defs.iter().flat_map(|d| d.faces.values()).collect();
    let holders: Vec<_> = defs.iter().flat_map(|d| &d.instances).collect();
    let mats: Vec<_> = m
        .materials
        .iter()
        .filter_map(|m| m.texture.as_ref())
        .collect();
    let loose: usize = defs
        .iter()
        .map(|d| {
            let used: BTreeSet<_> = d
                .faces
                .values()
                .flat_map(|f| f.loops.iter().flatten().map(|e| e.edge_id))
                .collect();
            d.edges.keys().filter(|k| !used.contains(*k)).count()
        })
        .sum();
    let mut tags: Vec<_> = m.layers.iter().map(|l| &l.name).collect();
    tags.sort();
    let vertices = defs
        .iter()
        .flat_map(|d| d.vertices.values().map(|v| [v.x, v.y, v.z]));
    let origins = holders.iter().filter_map(|i| {
        let scale = i.matrix.get(12).copied().filter(|s| *s != 0.).unwrap_or(1.);
        (i.matrix.len() >= 12).then(|| std::array::from_fn(|d| i.matrix[d + 9] * scale))
    });
    json!({"definitions":m.definitions.len(),"groups":m.definitions.values().filter(|d|d.is_group).count(),
        "vertices":defs.iter().map(|d|d.vertices.len()).sum::<usize>(),"faces":faces.len(),
        "local_inches":span(vertices),"origin_inches":span(origins),
        "edges":defs.iter().map(|d|d.edges.len()).sum::<usize>(),"loose":loose,
        "holes":faces.iter().map(|f|f.loops.len().saturating_sub(1)).sum::<usize>(),
        "instances":holders.len(),"mirrored":holders.iter().filter(|i|mirrored(i)).count(),
        "hidden_instances":holders.iter().filter(|i|i.hidden).count(),
        "texts":defs.iter().map(|d|d.texts.len()).sum::<usize>(),"dimensions":m.dimensions.len(),
        "owned_dimensions":defs.iter().map(|d|d.dimensions.len()).sum::<usize>(),
        "tags":tags, "hidden_tags":m.layers.iter().filter(|l|l.hidden).count(),
        "face_tags":faces.iter().map(|f|&f.layer).collect::<BTreeSet<_>>(),
        "materials":m.materials.len(),"textures":mats.len(),
        "texture_bytes":mats.iter().map(|t|t.data.as_ref().map_or(0,Vec::len)).sum::<usize>(),
        "pages":m.pages.iter().map(|p|&p.name).collect::<Vec<_>>(),"units":m.units,
        "painted":faces.iter().filter(|f|f.material_id.is_some()).count(),
        "back_painted":faces.iter().filter(|f|f.back_material_id.is_some()).count(),
        "uv":faces.iter().filter(|f|f.uv_transform.is_some()||f.uv_transform_back.is_some()).count(),
        "soft":defs.iter().flat_map(|d|d.edges.values()).filter(|e|e.soft).count(),
        "unread_root":m.unread_root_entities})
}
fn failure(e: &SkpParseError) -> Value {
    json!({"error":"SkpParseError","stage":format!("{:?}",e.stage()),"offset":e.offset()})
}
fn stats(m: &Result<SkpModel, SkpParseError>) -> Value {
    match m {
        Ok(x) => summary(x),
        Err(e) => failure(e),
    }
}

// A fresh VFF writer and legacy open_existing have different contracts.
// Exercise both fresh encoders, then cross-read the exact bytes in FORMO.
fn create_sample(vff: bool, count: usize) -> Result<Vec<u8>, openskp::SkpWriteError> {
    use openskp::create::{DefinitionOptions, FaceOptions, InstanceOptions, create};
    use openskp::create_vff::{VffCreateOptions, create_vff};
    let inch = 1. / 0.0254;
    let points = [
        [0., 0., 0.],
        [3. * inch, 0., 0.],
        [3. * inch, inch, 0.],
        [0., inch, 0.],
    ];
    let line = [[0.; 3], [0., 0., 3. * inch]];
    let leader = [inch, inch, 0.];
    let opt = |i: usize| InstanceOptions {
        name: Some(format!("柱 {}", i + 1)),
        translation: [5. * (i % 64) as f64 * inch, 2. * (i / 64) as f64 * inch, 0.],
        matrix3x3: (i % 2 == 1).then_some([-1., 0., 0., 0., 1., 0., 0., 0., 1.]),
        ..Default::default()
    };
    if vff {
        let mut b = create_vff(VffCreateOptions {
            guid_seed: Some(49192),
            save_time: Some(1700000000),
            definition_time: Some(1700000000),
            ..Default::default()
        })?;
        let layer = Some(b.add_layer("结构", None, false, &[])?);
        let material = Some(b.add_material("砖红", &[188, 73, 52], None, &[])?);
        let mut def = b.add_component_definition("墙", &DefinitionOptions::default())?;
        def.add_face(
            &points,
            &FaceOptions {
                layer,
                material,
                ..Default::default()
            },
        )?;
        let handle = def.close()?;
        for i in 0..count {
            b.add_instance(&handle, &opt(i))?;
        }
        b.add_polyline(&line, &Default::default())?;
        b.add_dimension(points[0], points[1], &Default::default())?;
        b.add_text("房间", line[1], leader, &Default::default())?;
        b.add_scene("立面", [100., -100., 80.], [0.; 3], &Default::default())?;
        b.to_bytes()
    } else {
        let mut b = create();
        // Classic requires all materials before the first layer.
        let material = Some(b.add_material("砖红", [188, 73, 52], None)?);
        let layer = Some(b.add_layer("结构", &Default::default())?);
        let mut def = b.add_component_definition("墙", &DefinitionOptions::default())?;
        def.add_face(
            &points,
            &FaceOptions {
                layer,
                material,
                ..Default::default()
            },
        )?;
        let handle = def.close()?;
        for i in 0..count {
            b.add_instance(handle, &opt(i))?;
        }
        b.add_polyline(&line, &Default::default())?;
        b.add_dimension(points[0], points[1], 10.)?;
        b.add_text("房间", line[1], leader)?;
        b.to_bytes()
    }
}

fn fresh() {
    let folder = Path::new("results/skp");
    fs::create_dir_all(folder).unwrap();
    for n in [3, 4096] {
        for vff in [false, true] {
            let name = format!("new_{}_{n}", if vff { "vff" } else { "classic" });
            sample(
                &format!("{name}.write_new"),
                1,
                || create_sample(vff, n),
                |data| match data {
                    Err(e) => json!({"error":e.to_string()}),
                    Ok(bytes) => {
                        json!({"size":bytes.len(),"integrity":vff.then(||openskp::create_vff::check_integrity(bytes).ok()),
                    "readback":stats(&parse_skp(bytes,&ParseOptions::default()))})
                    }
                },
            );
            if let Ok(bytes) = create_sample(vff, n) {
                fs::write(folder.join(format!("{name}.skp")), bytes).unwrap();
            }
        }
    }
}

fn main() {
    let cases: Value = serde_json::from_slice(&fs::read("fixtures/skp.json").unwrap()).unwrap();
    let options = ParseOptions::default();
    let select = std::env::args().skip(1).collect::<Vec<_>>();
    if select.is_empty() || select.iter().any(|s| s == "fresh") {
        fresh();
    }
    // Process high water belongs to the whole run. Select a single case to isolate it.
    let mut sources = cases.as_object().unwrap().iter().collect::<Vec<_>>();
    sources.sort_by_key(|(_, v)| v["size"].as_u64().unwrap());
    for (name, spec) in sources {
        if !select.is_empty() && !select.contains(name) {
            continue;
        }
        let path = Path::new(spec["path"].as_str().unwrap());
        let bytes = fs::read(path).unwrap();
        assert_eq!(bytes.len() as u64, spec["size"].as_u64().unwrap());
        sample(
            &format!("{name}.read"),
            1,
            || SkpFile::open(path).unwrap().parse(&options),
            stats,
        );
        sample(
            &format!("{name}.decode"),
            1,
            || parse_skp(&bytes, &options),
            stats,
        );
        if name == "truncated" {
            continue;
        }
        sample(
            &format!("{name}.instanced"),
            1,
            || build_instanced_scene(&bytes, &options),
            |r| match r {
                Ok(x) => {
                    json!({"meshes":x.mesh_resources.len(),"curves":x.curve_resources.len(),"materials":x.gltf_materials.len(),
                          "pages":x.pages.len(),"textures":x.textures.len(),"unread_root":x.unread_root_entities})
                }
                Err(e) => failure(e),
            },
        );
        let reopen = || open_existing(path);
        prepared(
            &format!("{name}.write"),
            1,
            reopen,
            |r| r.as_mut().ok().map(|o| o.builder.to_bytes()),
            |r| match r {
                None => json!({"error":"open_existing"}),
                Some(Err(_)) => json!({"error":"write"}),
                Some(Ok(buf)) => stats(&parse_skp(buf, &options)),
            },
        );
        sample(
            &format!("{name}.roundtrip"),
            1,
            || {
                let mut w = open_existing(path).map_err(|_| "open_existing")?;
                let out = w.builder.to_bytes().map_err(|_| "write")?;
                let m = parse_skp(&out, &options).map_err(|_| "readback")?;
                Ok::<_, &str>((m, w.warnings))
            },
            |r| match r {
                Ok((m, w)) => json!({"readback":summary(m),"warnings":w.len()}),
                Err(stage) => json!({"error":stage}),
            },
        );
    }
}
