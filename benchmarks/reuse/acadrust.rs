// SPDX-License-Identifier: GPL-3.0-or-later
//! Compare editable entities and transfer loss, not just counts or bytes.
mod common;
use acadrust::{
    CadDocument, DwgReader, DwgWriter, DxfReader, DxfWriter, EntityType as E, ReadOutcome,
    objects::ObjectType,
};
use common::{prepared, sample};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, io::Cursor, path::Path};

fn read(path: &Path, dwg: bool) -> acadrust::Result<ReadOutcome> {
    if dwg {
        DwgReader::from_file(path)?.read_with_stats()
    } else {
        DxfReader::from_file(path)?.read_with_stats()
    }
}
fn decode(buf: Vec<u8>, dwg: bool) -> acadrust::Result<ReadOutcome> {
    let stream = Cursor::new(buf);
    if dwg {
        DwgReader::from_stream(stream).read_with_stats()
    } else {
        DxfReader::from_reader(stream)?.read_with_stats()
    }
}
fn write(doc: &CadDocument, dwg: bool) -> acadrust::Result<Vec<u8>> {
    if dwg {
        DwgWriter::write_to_vec(doc)
    } else {
        DxfWriter::new(doc).write_to_vec()
    }
}
fn short(v: &mut Vec<f64>) {
    for x in v.iter_mut() {
        *x = (*x * 1e6).round() / 1e6;
    }
    v.sort_by(f64::total_cmp);
    v.truncate(6);
}
fn metrics(doc: &CadDocument) -> Value {
    let mut model = BTreeMap::new();
    let mut texts = vec![];
    let mut lengths = vec![];
    let mut radii = vec![];
    let mut layouts = doc
        .objects
        .values()
        .filter_map(|o| {
            if let ObjectType::Layout(l) = o {
                Some(&l.name)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    layouts.sort();
    for e in doc.model_space_entities() {
        *model.entry(e.as_entity().entity_type()).or_insert(0) += 1;
        match e {
            E::Text(t) => texts.push(t.value.as_str()),
            E::MText(t) => texts.push(t.value.as_str()),
            E::Line(l) => lengths.push(
                (l.end.x - l.start.x)
                    .hypot(l.end.y - l.start.y)
                    .hypot(l.end.z - l.start.z),
            ),
            E::Circle(c) => radii.push(c.radius),
            _ => {}
        }
    }
    short(&mut lengths);
    short(&mut radii);
    let inserts = doc
        .entities()
        .filter_map(|e| if let E::Insert(i) = e { Some(i) } else { None })
        .collect::<Vec<_>>();
    json!({"units":doc.header.insertion_units,"layers":doc.layers.len(),
        "cn_layer":doc.layers.names().any(|n|n=="结构"),"layouts":layouts,"model":model,
        "inserts":inserts.len(),"mirrored":inserts.iter().filter(|i|i.x_scale()*i.y_scale()*i.z_scale()<0.).count(),
        "nested":doc.entities_in_block("Floor1").filter(|x|matches!(x,E::Insert(_))).count(),
        "hatches":doc.entities().filter(|x|matches!(x,E::Hatch(_))).count(),
        "cn_texts":texts.iter().filter(|s|s.chars().any(|x|('一'..='鿿').contains(&x))).count(),
        "exact_texts":texts.iter().filter(|s| matches!(**s,"方墨 测试 甲"|"二层 平面")).count(),
        "model_texts":texts.len(),"lengths":lengths,"radii":radii,
        "proxy_graphics":doc.entities().filter(|e|e.proxy_graphics_bytes().is_some()).count(),
        "unknown":doc.entities().filter(|e|matches!(e,E::Unknown(_))).count()})
}
fn describe(read: &acadrust::Result<ReadOutcome>) -> Value {
    match read {
        Ok(ReadOutcome {
            document, stats, ..
        }) => {
            let mut codes = BTreeMap::new();
            for err in &stats.diagnostics {
                *codes.entry(&err.code).or_insert(0) += 1;
            }
            json!({"document":metrics(document),"source":stats.source_version,"complete":stats.stream_completed,
            "skipped":stats.skipped_source_records,"ignored":stats.ignored_source_records,
            "recovered":stats.recovered_errors,"codes":codes})
        }
        Err(e) => json!({"error":e.to_string().chars().take(125).collect::<String>()}),
    }
}
// Diagnostic only. Compare byte contents without redistributing the files.
fn proxy_check(source: &CadDocument, name: &str, folder: &Path) {
    use acadrust::entities::ExtendedEntityData;
    let payloads = |doc: &CadDocument| {
        let mut graphics = Vec::new();
        let mut unknown = Vec::new();
        let mut proxies = Vec::new();
        for entity in doc.model_space_entities() {
            if let Some(bytes) = entity.proxy_graphics_bytes() {
                graphics.push(bytes);
            }
            match entity {
                E::Unknown(record) => {
                    if let Some(raw) = &record.raw_dwg_data {
                        unknown.push(raw.clone());
                    }
                }
                E::Extended(record) => {
                    if let ExtendedEntityData::Proxy(p) = &record.data {
                        proxies.push((p.class_id, p.payload.data(), p.text_payload.data()));
                    }
                }
                _ => {}
            }
        }
        graphics.sort();
        unknown.sort();
        proxies.sort();
        (graphics, unknown, proxies)
    };
    let (graphics, unknown, proxies) = payloads(source);
    assert_eq!(graphics.len(), 2);
    for fmt in ["dxf", "dwg"] {
        let saved = read(&folder.join(format!("{name}.{fmt}")), fmt == "dwg").unwrap();
        let (out, raw, data) = payloads(&saved.document);
        println!(
            "{}",
            json!({"case":format!("{name}.{fmt}"),"values":{
                "graphics":graphics.len(),"same_graphics":graphics==out,
                "unknown_bytes":unknown.iter().map(Vec::len).sum::<usize>(),
                "retained_unknown_bytes":raw.iter().map(Vec::len).sum::<usize>(),
                "same_unknown_dwg": unknown==raw,
                "proxies":proxies.len(),"output_proxies":data.len(),
                "same_proxy_classes_and_data":proxies==data
            }})
        );
    }
}

fn main() {
    let cases: Value =
        serde_json::from_slice(&fs::read("fixtures/drawings.json").unwrap()).unwrap();
    let mut cases = cases.as_object().unwrap().iter().collect::<Vec<_>>();
    cases.sort_by_key(|(_, v)| v["size"].as_u64().unwrap());
    let out = Path::new("results/acad");
    fs::create_dir_all(out).unwrap();
    let select = std::env::args().skip(1).collect::<Vec<_>>();
    if select == ["--audit-proxies"] {
        for (name, spec) in cases {
            if matches!(name.as_str(), "oda_r13" | "oda_r14") {
                let source = read(Path::new(spec["path"].as_str().unwrap()), true).unwrap();
                proxy_check(&source.document, name, out);
            }
        }
        return;
    }
    for (name, spec) in cases {
        if !select.is_empty() && !select.contains(name) {
            continue;
        }
        let path = Path::new(spec["path"].as_str().unwrap());
        let dwg = path.extension().unwrap() == "dwg";
        let bytes = fs::read(path).unwrap();
        assert_eq!(bytes.len() as u64, spec["size"].as_u64().unwrap());
        sample(&format!("{name}.read"), 1, || read(path, dwg), describe);
        prepared(
            &format!("{name}.decode"),
            1,
            || bytes.clone(),
            |v| decode(std::mem::take(v), dwg),
            describe,
        );
        let Ok(parsed) = read(path, dwg) else {
            continue;
        };
        if name == "short_header" {
            continue;
        }
        let doc = &parsed.document;
        for (fmt, binary) in [("dxf", false), ("dwg", true)] {
            sample(
                &format!("{name}.write_{fmt}"),
                1,
                || write(doc, binary),
                |buf| match buf {
                    Ok(data) => describe(&decode(data.clone(), binary)),
                    Err(_) => json!({"error":"write"}),
                },
            );
            sample(
                &format!("{name}.roundtrip_{fmt}"),
                1,
                || {
                    let source = read(path, dwg)?;
                    let bytes = write(&source.document, binary)?;
                    decode(bytes, binary)
                },
                describe,
            );
            if let Ok(data) = write(doc, binary) {
                fs::write(out.join(format!("{name}.{fmt}")), data).unwrap();
            }
        }
    }
}
