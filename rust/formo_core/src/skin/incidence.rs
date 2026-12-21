// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Original edge order, live skin incidence and raw connectivity. Partitions
//! do not count towards skin valence, but still connect orientation islands.

#[derive(Default)]
pub(crate) struct EdgeIssues {
    pub loose: Vec<usize>,
    pub boundary: Vec<usize>,
    pub non_manifold: Vec<usize>,
}

impl EdgeIssues {
    pub fn record(&mut self, edge: usize, live: usize) {
        match live {
            0 => self.loose.push(edge),
            1 => self.boundary.push(edge),
            2 => (),
            _ => self.non_manifold.push(edge),
        }
    }

    #[cfg(feature = "python")]
    pub fn watertight(&self, faces: usize) -> bool {
        faces != 0
            && self.loose.is_empty()
            && self.boundary.is_empty()
            && self.non_manifold.is_empty()
    }
}

/// The representative of each component is its first mesh row.
pub(crate) struct Components(Vec<usize>);

impl Components {
    pub fn new(count: usize) -> Self {
        Self((0..count).collect())
    }

    fn root(&mut self, mut row: usize) -> usize {
        while self.0[row] != row {
            self.0[row] = self.0[self.0[row]];
            row = self.0[row];
        }
        row
    }

    pub fn connect(&mut self, first: &mut Option<usize>, row: usize) {
        if let Some(other) = *first {
            let a = self.root(other);
            let b = self.root(row);
            self.0[a.max(b)] = a.min(b);
        } else {
            *first = Some(row);
        }
    }

    pub fn labels(mut self) -> Vec<usize> {
        for row in 0..self.0.len() {
            self.0[row] = self.root(row);
        }
        self.0
    }
}

/// Scan a live mesh once. Raw edges with fewer than two incident faces
/// make the orientation pass inapplicable even if there are other shells.
#[cfg(feature = "python")]
pub(crate) struct Inspection {
    pub issues: EdgeIssues,
    pub components: Option<Components>,
}

#[cfg(feature = "python")]
impl Inspection {
    pub fn new(faces: usize) -> Self {
        Self {
            issues: EdgeIssues::default(),
            components: (faces != 0).then(|| Components::new(faces)),
        }
    }

    pub fn edge<E>(
        &mut self,
        index: usize,
        incident: impl ExactSizeIterator<Item = Result<(bool, Option<usize>), E>>,
    ) -> Result<(), E> {
        if incident.len() < 2 {
            self.components = None;
        }
        let mut first = None;
        let mut live = 0;
        for item in incident {
            let (on_skin, row) = item?;
            live += usize::from(on_skin);
            // Foreign incidences still count for diagnosis. They cannot
            // become members of a component of this mesh.
            if let (Some(parts), Some(i)) = (&mut self.components, row) {
                parts.connect(&mut first, i);
            }
        }
        self.issues.record(index, live);
        Ok(())
    }
}
