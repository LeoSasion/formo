// SPDX-License-Identifier: GPL-3.0-or-later
//! A small, reconstructible cache per open document. Access is checked
//! before lookup. Never store a placement, a reply or a pointer to a guest.
use super::{Arc, Orientation, Surface};
use std::collections::VecDeque;
use std::sync::Mutex;

const MAX_ENTRIES: usize = 8;
const MAX_WORK: usize = 65_536; // projected vertices plus face corners
const MIN_WORK: usize = 512;

struct Entry<K> {
    owner: String,
    proof: K,
    data: Arc<Surface>,
}

pub(in crate::model) struct Reuse<K>(Mutex<VecDeque<Entry<K>>>);

impl<K> Default for Reuse<K> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<K> Reuse<K> {
    pub(in crate::model) fn find(
        &self,
        owner: &str,
        orientation: Orientation,
        matches: impl FnOnce(&K) -> bool,
    ) -> Option<Arc<Surface>> {
        let mut entries = self.0.lock().ok()?;
        let i = entries
            .iter()
            .position(|e| e.owner == owner && e.data.orientation == orientation)?;
        if !matches(&entries[i].proof) {
            return None;
        }
        let entry = entries.remove(i)?;
        let surface = Arc::clone(&entry.data);
        entries.push_front(entry);
        Some(surface)
    }

    pub(in crate::model) fn insert(
        &self,
        owner: &str,
        data: &Arc<Surface>,
        proof: impl FnOnce() -> K,
    ) {
        if !(MIN_WORK..=MAX_WORK).contains(&data.work) {
            return;
        }
        let Ok(mut entries) = self.0.lock() else {
            return;
        };
        entries.retain(|e| e.owner != owner || e.data.orientation != data.orientation);
        let mut work = data.work;
        let keep = entries
            .iter()
            .take(MAX_ENTRIES - 1)
            .take_while(|e| {
                work += e.data.work;
                work <= MAX_WORK
            })
            .count();
        entries.truncate(keep);
        entries.push_front(Entry {
            owner: owner.to_owned(),
            proof: proof(),
            data: Arc::clone(data),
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
