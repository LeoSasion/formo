// SPDX-License-Identifier: GPL-3.0-or-later
//! Only the host writes these packets. Keep identity, state and all other
//! outcomes in the usual JSON. A mesh batch follows for every Meshes outcome.
//! No implicit host layouts or machine-width integer bytes cross the boundary.
use super::{Call, MeshTopology, Outcome};
use serde::{Deserialize, Serialize};
use std::io::Write;

const PREFIX: &[u8] = b"FMG1";

// Positional postcard records require even the empty edge-flag lists.
// MeshTopology itself is a JSON type and can omit those fields.
#[derive(Serialize, Deserialize)]
#[serde(remote = "MeshTopology")]
struct Graph {
    points: Vec<[f64; 3]>,
    edges: Vec<[usize; 2]>,
    faces: Vec<Vec<Vec<usize>>>,
    soft: Vec<usize>,
    hidden: Vec<usize>,
    curved: Vec<usize>,
}

#[derive(Serialize, Deserialize)]
struct Record(#[serde(with = "Graph")] MeshTopology);

/// The writer in the host enforces a single limit across header and payload.
#[doc(hidden)]
pub fn write_call(mut call: Call, mut writer: impl Write) -> std::io::Result<()> {
    let mut batches = Vec::new();
    if let Call::Resume { snapshot, .. } = &mut call {
        for outcome in &mut snapshot.results {
            if let Outcome::Meshes { definitions, .. } = outcome {
                let rows: Vec<_> = std::mem::take(definitions)
                    .into_iter()
                    .map(Record)
                    .collect();
                batches.push(rows);
            }
        }
    }
    if batches.is_empty() {
        return Ok(serde_json::to_writer(writer, &call)?);
    }
    writer.write_all(PREFIX)?;
    serde_json::to_writer(&mut writer, &call)?;
    writer.write_all(b"\n")?;
    for batch in batches {
        postcard::to_io(&batch, &mut writer).map_err(|_| std::io::ErrorKind::InvalidData)?;
    }
    Ok(())
}

pub(super) fn read_call(bytes: &[u8]) -> Option<Call> {
    let Some(body) = bytes.strip_prefix(PREFIX) else {
        return serde_json::from_slice(bytes).ok();
    };
    let split = body.iter().position(|&x| x == b'\n')?;
    let mut call: Call = serde_json::from_slice(&body[..split]).ok()?;
    let Call::Resume { snapshot, .. } = &mut call else {
        return None;
    };
    let mut rest = &body[split + 1..];
    let mut found = false;
    for outcome in &mut snapshot.results {
        if let Outcome::Meshes { definitions, .. } = outcome {
            if !definitions.is_empty() {
                return None;
            }
            let (batch, next) = postcard::take_from_bytes::<Vec<Record>>(rest).ok()?;
            *definitions = batch.into_iter().map(|row| row.0).collect();
            rest = next;
            found = true;
        }
    }
    (found && rest.is_empty()).then_some(call)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Context, Entry, Snapshot};
    use serde_json::json;

    fn fixture() -> Call {
        let graph = MeshTopology {
            points: vec![
                [0.125, std::f64::consts::PI, -0.0],
                [0.1, 3., 1e-6],
                [1., 1., 0.],
            ],
            edges: vec![[0, 1], [1, 2], [2, 0]],
            faces: vec![vec![vec![0, 1, 2]]],
            hidden: vec![2],
            ..Default::default()
        };
        Call::Resume {
            context: Context {
                entry: Entry::Cli,
                action: Action::Query,
            },
            state: json!({"工件":"A\nB"}),
            command: "inspect".to_owned(),
            snapshot: Snapshot {
                document_id: "doc".into(),
                revision: "rev".into(),
                results: vec![
                    Outcome::Meshes {
                        instances: vec![],
                        definitions: vec![graph.clone(), graph.clone()],
                        attributes: vec![
                            Default::default(),
                            formo_api::MeshAttributes {
                                edges: vec![formo_api::EdgeAttributes {
                                    edge: 0,
                                    layer: Some("结构".into()),
                                    ..Default::default()
                                }],
                                ..Default::default()
                            },
                        ],
                    },
                    Outcome::Meshes {
                        instances: vec![],
                        definitions: vec![graph],
                        attributes: vec![],
                    },
                ],
            },
        }
    }

    #[test]
    fn mesh_records_preserve_order_empty_flags_and_every_coordinate_bit() {
        let mut bytes = vec![];
        write_call(fixture(), &mut bytes).unwrap();
        assert!(bytes.starts_with(PREFIX));
        let restored = read_call(&bytes).unwrap();
        assert_eq!(
            serde_json::to_vec(&restored).unwrap(),
            serde_json::to_vec(&fixture()).unwrap()
        );
        assert!(read_call(&bytes[..bytes.len() - 1]).is_none());
        bytes.push(1);
        assert!(read_call(&bytes).is_none());
        assert!(read_call(b"FMG1{\"kind\":\"describe\"}\n").is_none());
        assert!(read_call(b"FMG1").is_none());
        assert!(read_call(b"FMG2").is_none());
    }

    #[test]
    fn unchanged_json_when_no_mesh_data_is_requested() {
        let mut bytes = vec![];
        write_call(Call::Describe, &mut bytes).unwrap();
        assert_eq!(bytes, br#"{"kind":"describe"}"#);
        assert!(matches!(read_call(&bytes), Some(Call::Describe)));
    }
}
