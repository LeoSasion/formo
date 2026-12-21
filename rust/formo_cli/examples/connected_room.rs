// SPDX-License-Identifier: GPL-3.0-or-later
//! Record a small standalone sample with the public modeling protocol.
//! The private scratch document is never saved. Probe the current mesh
//! before each edit and replay the resulting recipe once in an empty file.
use formo_api::{
    Action, ModelRay, Outcome, PreviewTargets, Reply, Request, SnapFeature, Step, Target,
    TopologyEdit, Unit,
};
use formo_core::model::{Access, Document};
use std::error::Error;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn run(doc: &mut Document, action: Action, step: Step) -> Result<Reply> {
    let request = Request {
        base: Some(doc.status().revision),
        unit: Unit::Mm,
        steps: vec![step],
        ..Request::new(action)
    };
    let reply = doc.execute(Access::OWNER, request);
    if let Some(err) = &reply.error {
        return Err(format!("{}: {}", err.code, err.message).into());
    }
    Ok(reply)
}

fn record() -> Result<Request> {
    use TopologyEdit::{InsetRectangle, MoveOpeningEdge, OffsetFace, PullFace};
    let mut doc = Document::default();
    let first = Step::Rectangle {
        plane: None,
        alias: Some("room".into()),
        name: Some("周边墙与地面".into()),
        origin: [0.; 3],
        size: [8000., 6000.],
    };
    let created = run(&mut doc, Action::Apply, first.clone())?;
    let target = Target::Id {
        id: created.events[0].changes.created[0].clone(),
    };
    let local = Target::Ref {
        alias: "room".into(),
    };
    let mut steps = vec![first];
    let selection = || PreviewTargets::Items(vec![target.clone()]);
    let mut edit_at = |probe, update: &dyn Fn(usize) -> TopologyEdit| -> Result<()> {
        let result = run(&mut doc, Action::Query, probe)?;
        let (index, expected) = match result.results.as_slice() {
            [Outcome::RayHits { items, targets }] => {
                let hit = items[0].as_ref().ok_or("Expected a visible face")?;
                (
                    hit.face,
                    targets[hit.target.ok_or("Missing occurrence")?].mesh_handle(),
                )
            }
            [Outcome::Snaps { items, targets }] => {
                let hit = items[0].as_ref().ok_or("Expected an authored edge")?;
                (
                    hit.edge,
                    Some(targets[hit.target.ok_or("Missing occurrence")?].clone()),
                )
            }
            _ => return Err("Missing pick".into()),
        };
        let edit = update(index);
        run(
            &mut doc,
            Action::Apply,
            Step::EditTopology {
                target: target.clone(),
                scope: None,
                expected: Some(expected.ok_or("Missing mesh stamp")?),
                edit: edit.clone(),
            },
        )?;
        // Only the batch-local alias travels to other documents. The IDs
        // and handles of this scratch document must never leave it.
        steps.push(Step::EditTopology {
            target: local.clone(),
            scope: None,
            expected: None,
            edit,
        });
        Ok(())
    };
    let ray = |origin, direction| Step::CastRays {
        targets: selection(),
        rays: vec![ModelRay {
            origin,
            direction,
            max_distance: Some(1000.),
        }],
        with_handles: true,
    };
    let floor = ray([100., 3000., 500.], [0., 0., -1.]);
    edit_at(floor.clone(), &|face| OffsetFace {
        face,
        distance: 200.,
    })?;
    edit_at(floor, &|face| PullFace {
        face,
        distance: 3000.,
        keep_base: false,
    })?;
    for (pick, corners) in [
        (
            ray([2000., -200., 1500.], [0., 1., 0.]),
            [[1400., 0., 900.], [2600., 0., 2400.]],
        ),
        (
            ray([8200., 1650., 1050.], [-1., 0., 0.]),
            [[8000., 1200., 0.], [8000., 2100., 2100.]],
        ),
    ] {
        edit_at(pick.clone(), &|face| InsetRectangle {
            face,
            corners,
            join_boundary: true,
        })?;
        edit_at(pick, &|face| PullFace {
            face,
            distance: -200.,
            keep_base: false,
        })?;
    }
    for (point, distance) in [([2600., 0., 1500.], 300.), ([8000., 2100., 1500.], 100.)] {
        let pick = Step::SnapPoints {
            targets: selection(),
            points: vec![point],
            feature: Some(SnapFeature::Edge),
            tolerance: 0.05,
            include_hidden: false,
            with_handles: true,
        };
        edit_at(pick, &|edge| MoveOpeningEdge { edge, distance })?;
    }
    steps.push(Step::Inspect { target: local });
    Ok(Request {
        unit: Unit::Mm,
        steps,
        ..Request::new(Action::Apply)
    })
}

fn main() -> Result<()> {
    let recipe = record()?;
    let file = std::env::args_os()
        .nth(1)
        .ok_or("Choose a new recipe file")?;
    serde_json::to_writer_pretty(std::fs::File::create_new(file)?, &recipe)?;
    Ok(())
}

#[test]
fn recorded_picks_replay_as_one_batch() {
    let recipe = record().unwrap();
    let mut doc = Document::default();
    let result = doc.execute(
        Access::OWNER,
        Request {
            base: Some(doc.status().revision),
            ..recipe
        },
    );
    assert!(result.ok, "{:?}", result.error);
    assert_eq!(result.events.len(), 1);
    assert_eq!(result.events[0].changes.created.len(), 1);
    let last = serde_json::to_value(result.results.last().unwrap()).unwrap();
    let topology = &last["topology"];
    assert_eq!(topology["boundary_edges"], 1);
    assert_eq!(topology["non_manifold_edges"], 5);
    assert!((topology["area_m2"].as_f64().unwrap() - 209.98).abs() < 0.001);
}
