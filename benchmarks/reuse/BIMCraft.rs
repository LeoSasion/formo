// SPDX-License-Identifier: GPL-3.0-or-later
//! Floor arrangements in mm, with a 26×26 centre-line case matching FORMO's
//! touching IfcSpace grid in plan. An inferred region is not an IFC audit.
mod common;
use bimcraft_core::{
    engine::Session,
    ifc,
    model::{Element, Model, RoomArea},
    render,
    rooms::Rooms,
};
use common::{prepared, sample};
use serde_json::{Value, json};
use std::sync::Arc;

fn cmd(s: &mut Session, k: &str, p: Value) -> Value {
    s.execute(k, &p).unwrap_or_else(|e| panic!("{k} {p}: {e}"))
}
fn grid(n: u64, floors: usize, step: u64) -> (Session, u64) {
    let mut s = Session::new();
    let mut interior = 0;
    let levels = s
        .model
        .levels()
        .iter()
        .map(|(id, _)| *id)
        .take(floors)
        .collect::<Vec<_>>();
    assert_eq!(levels.len(), floors);
    let extent = n * step;
    for (floor, level) in levels.into_iter().enumerate() {
        for i in 0..=n {
            let t = i * step;
            for (dir, points) in [[[t, 0], [t, extent]], [[0, t], [extent, t]]]
                .into_iter()
                .enumerate()
            {
                let v = cmd(
                    &mut s,
                    "wall",
                    json!({"points":points,"level":level,"type":"Exterior - 300mm","height":2800}),
                );
                if floor == 0 && i == 1 && dir == 0 {
                    interior = v["ids"][0].as_u64().unwrap();
                }
            }
        }
        for y in 0..n {
            for x in 0..n {
                cmd(
                    &mut s,
                    "room",
                    json!({"point":[x*step+step/2,y*step+step/2],"name":format!("室 {floor}/{x}/{y}"),"level":level}),
                );
            }
        }
    }
    (s, interior)
}
fn areas(m: &Model, at: RoomArea, share: bool) -> Vec<i64> {
    let lookup = Rooms::new(m);
    m.elements
        .iter()
        .filter_map(|(_, e)| {
            if let Element::Room(r) = e {
                let region = if share {
                    lookup.region_at(r, at)
                } else {
                    m.room_region_at(r, at)
                };
                Some(region.map_or(-1, |s| s.area().round() as i64))
            } else {
                None
            }
        })
        .collect()
}
fn describe(v: &[i64]) -> Value {
    let mut by_area = std::collections::BTreeMap::new();
    for &a in v {
        *by_area.entry(a).or_insert(0) += 1;
    }
    json!({"rooms":v.len(),"mm2":by_area})
}
fn attach(m: &Arc<Model>) -> Session {
    let mut s = Session::new();
    s.model = Arc::clone(m);
    s
}
fn main() {
    for (n, floors, step) in [(6u64, 2usize, 4000u64), (26, 1, 1000)] {
        let label = format!("{floors}x{n}x{n}");
        if n == 6 {
            sample(
                "commands.2x6x6",
                1,
                || grid(n, floors, step),
                |(s, _)| describe(&areas(&s.model, RoomArea::Centre, true)),
            );
        }
        let (mut s, wall) = grid(n, floors, step);
        let m = Arc::clone(&s.model);
        let count = (n * n) as usize * floors;
        let original = areas(&m, RoomArea::Centre, true);
        assert_eq!(original, vec![(step * step) as i64; count]);
        for at in [RoomArea::Centre, RoomArea::Finish] {
            let expected = areas(&m, at, true);
            assert_eq!(expected, areas(&m, at, false));
            let verify = |v: &Vec<i64>| {
                assert_eq!(v, &expected);
                describe(v)
            };
            for share in [true, false] {
                prepared(
                    &format!("{label}.{at:?}.cold.shared_{share}"),
                    1,
                    || {
                        let mut copy = (*m).clone();
                        copy.derived = Default::default();
                        copy
                    },
                    |copy| areas(copy, at, share),
                    verify,
                );
            }
            sample(
                &format!("{label}.{at:?}.warm"),
                1,
                || areas(&m, at, true),
                verify,
            );
        }
        let moved = |s: &mut Session| {
            cmd(s, "move", json!({"ids":[wall],"by":[100,0]}));
            areas(&s.model, RoomArea::Centre, true)
        };
        prepared(
            &format!("{label}.move_and_recompute"),
            1,
            || {
                let a = attach(&m);
                assert_eq!(areas(&a.model, RoomArea::Centre, true), original);
                a
            },
            moved,
            |v| describe(v),
        );
        prepared(
            &format!("{label}.move_undo_redo"),
            1,
            || attach(&m),
            |s| {
                let a = moved(s);
                cmd(s, "undo", json!({}));
                let b = areas(&s.model, RoomArea::Centre, true);
                cmd(s, "redo", json!({}));
                (a, b, areas(&s.model, RoomArea::Centre, true))
            },
            |(a, b, c)| json!({"changed":a.iter().zip(&original).filter(|(i,j)|i!=j).count(),"restore":b==&original,"redo":a==c}),
        );
        if n == 6 {
            let level = m.levels()[0].0;
            prepared(
                "dimension.command_plan_undo",
                1,
                || attach(&m),
                |s| {
                    let id = cmd(
                        s,
                        "dimension",
                        json!({"refs":[[0,0],[step,0]],"at":[2000,-1000]}),
                    )["id"]
                        .as_u64()
                        .unwrap();
                    let d = render::plan(&s.model, level, 1280, 720);
                    cmd(s, "undo", json!({}));
                    (
                        d.owners.iter().filter(|e| **e == Some(id)).count(),
                        d.prims.len(),
                        s.model.elements.len() == m.elements.len(),
                    )
                },
                |v| json!(v),
            );
            cmd(&mut s, "door", json!({"at":[2000,0]}));
            cmd(&mut s, "window", json!({"at":[6000,0]}));
            sample(
                "ifc.hosted",
                1,
                || ifc::export(&s.model),
                |v| {
                    json!({
                "rooms":v.matches("IFCSPACE(").count(),"walls":v.matches("IFCWALL(").count()+v.matches("IFCWALLSTANDARDCASE(").count(),
                "doors":v.matches("IFCDOOR(").count(),"windows":v.matches("IFCWINDOW(").count(),
                "voids":v.matches("IFCRELVOIDSELEMENT(").count(),"fills":v.matches("IFCRELFILLSELEMENT(").count(),
                "bytes":v.len()})
                },
            );
        }
    }
}
