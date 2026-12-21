// SPDX-License-Identifier: GPL-3.0-or-later
//! A small, reconstructible cache per open document. Access is checked
//! before lookup. Never store a placement, a reply or a pointer to a guest.
use super::{Arc, Orientation, Surface};
use std::collections::VecDeque;
use std::sync::Mutex;

const MAX_ENTRIES: usize = 8;
const MAX_WORK: usize = 65_536; // per cache, in the projection's input units
const MIN_WORK: usize = 512;

struct Entry<K, V> {
    owner: String,
    proof: K,
    orientation: Orientation,
    work: usize,
    data: Arc<V>,
}

pub(in crate::model) struct Reuse<K, V = Surface>(Mutex<VecDeque<Entry<K, V>>>);

impl<K, V> Default for Reuse<K, V> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<K> Reuse<K> {
    pub(in crate::model) fn insert(
        &self,
        owner: &str,
        data: &Arc<Surface>,
        proof: impl FnOnce() -> K,
    ) {
        self.insert_with(owner, data.orientation, data.work, || {
            (proof(), Arc::clone(data))
        });
    }
}

impl<K, V> Reuse<K, V> {
    pub(in crate::model) fn find(
        &self,
        owner: &str,
        orientation: Orientation,
        matches: impl FnOnce(&K) -> bool,
    ) -> Option<Arc<V>> {
        let mut entries = self.0.lock().ok()?;
        let i = entries
            .iter()
            .position(|e| e.owner == owner && e.orientation == orientation)?;
        if !matches(&entries[i].proof) {
            return None;
        }
        let entry = entries.remove(i)?;
        let data = Arc::clone(&entry.data);
        entries.push_front(entry);
        Some(data)
    }

    pub(in crate::model) fn insert_with(
        &self,
        owner: &str,
        orientation: Orientation,
        cost: usize,
        create: impl FnOnce() -> (K, Arc<V>),
    ) {
        if !(MIN_WORK..=MAX_WORK).contains(&cost) {
            return;
        }
        let Ok(mut entries) = self.0.lock() else {
            return;
        };
        entries.retain(|e| e.owner != owner || e.orientation != orientation);
        let mut work = cost;
        let keep = entries
            .iter()
            .take(MAX_ENTRIES - 1)
            .take_while(|e| {
                work += e.work;
                work <= MAX_WORK
            })
            .count();
        entries.truncate(keep);
        let (proof, data) = create();
        entries.push_front(Entry {
            owner: owner.to_owned(),
            proof,
            orientation,
            work: cost,
            data,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Mesh;

    #[test]
    fn retained_weak_key_cannot_alias_a_mutated_wire() {
        let mut mesh = Mesh::cylinder(1., 2., 128).unwrap();
        let source = mesh.projection_source().unwrap();
        mesh.set_height(3.).unwrap();
        assert!(!source.ptr_eq(&mesh.projection_source().unwrap()));
        assert!(source.upgrade().is_none());
    }

    #[test]
    fn property_history_shares_only_the_projection_and_geometry_changes_invalidate_it() {
        use crate::model::{Access, Document, Host};
        use formo_api::Outcome;
        use serde_json::{json, Value};

        let mut doc = Document::default();
        let send = |doc: &mut Document, action: &str, steps: Value| {
            let body =
                json!({"version":1,"base":doc.status().revision,"action":action,"steps":steps});
            let answer = doc.execute_json(Access::OWNER, &serde_json::to_vec(&body).unwrap());
            assert!(answer.ok, "{:?}", answer.error);
            answer
        };
        let points: Vec<_> = (0..=128).flat_map(|x| [[x, 0, 0], [x, 1, 0]]).collect();
        let faces: Vec<_> = (0..256)
            .step_by(2)
            .map(|i| [[i, i + 2, i + 3, i + 1]])
            .collect();
        let create = send(
            &mut doc,
            "apply",
            json!([
                {"op":"build_mesh","mesh":{"points":points,"faces":faces},"as":"wall"},
                {"op":"read_meshes","targets":[{"ref":"wall"}]}
            ]),
        );
        let id = &create.events[0].changes.created[0];
        let Outcome::Meshes { instances, .. } = &create.results[1] else {
            panic!()
        };
        let before = &instances[0].handle;
        let surface = |d: &Document| d.surface(id, Orientation::default(), None).unwrap();
        let original = surface(&doc);
        assert!(Arc::ptr_eq(&original, &surface(&doc)));
        let painted = send(
            &mut doc,
            "apply",
            json!([{"op":"edit_topology","target":{"id":id},
            "expected":before,"edit":{"kind":"set_attributes","attributes":{"faces":[{"face":0,"hidden":true}]}}}]),
        );
        let Outcome::TopologyChanged { handle, .. } = &painted.results[0] else {
            panic!()
        };
        assert_ne!(before, handle);
        assert!(Arc::ptr_eq(&original, &surface(&doc)));
        for action in ["undo", "redo"] {
            send(&mut doc, action, json!([]));
            let attrs = doc.mesh_attributes(id, None).unwrap();
            assert_eq!(!attrs.is_empty(), action == "redo");
            assert!(Arc::ptr_eq(&original, &surface(&doc)));
        }
        send(
            &mut doc,
            "apply",
            json!([{"op":"edit_topology","target":{"id":id},
            "expected":handle,"edit":{"kind":"split_edge","edge":0,"parameter":0.5}}]),
        );
        assert!(!Arc::ptr_eq(&original, &surface(&doc)));
    }

    #[test]
    fn bounded_placements_match_shape_and_orientation_and_expire() {
        let cache = Reuse::<usize>::default();
        let face = |n| {
            Surface::primitive(&Mesh::cylinder(1., 2., n).unwrap()).oriented(Orientation::default())
        };
        let (small, medium, dense) = (face(8), face(128), face(2048));
        let save = |i, data: &Arc<Surface>| cache.insert(&format!("obj{i}"), data, || i);
        let read = |i| cache.find(&format!("obj{i}"), Orientation::default(), |key| *key == i);
        save(0, &small);
        assert!(read(0).is_none());
        for i in 1..=MAX_ENTRIES {
            save(i, &medium);
        }
        assert!(cache
            .find("obj1", Orientation::default(), |key| *key == 0)
            .is_none());
        assert!(cache
            .find(
                "obj1",
                Orientation {
                    mirrored: true,
                    ..Default::default()
                },
                |_| true
            )
            .is_none());
        assert!(Arc::ptr_eq(&read(1).unwrap(), &medium));
        save(MAX_ENTRIES + 1, &medium);
        assert!(read(1).is_some() && read(2).is_none());
        for i in 1..=MAX_ENTRIES {
            save(i, &dense);
        }
        assert!(read(1).is_none());
        assert!(Arc::ptr_eq(&read(MAX_ENTRIES).unwrap(), &dense));
        assert!(
            cache
                .0
                .lock()
                .unwrap()
                .iter()
                .map(|e| e.data.work)
                .sum::<usize>()
                <= MAX_WORK
        );
        drop(cache);
        assert_eq!(Arc::strong_count(&dense), 1);
    }
}
