// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve each physical column once, before cutting any of its incident
//! walls. All end points in this module have already passed the sweep.
use super::{Contact, Height, Join, MeshAttributes, Result};
use crate::model::{explicit::pair, profile, topology::edit};
use formo_api::{Failure, MeshTopology, Relation};
use std::collections::HashMap;

pub(super) fn lost() -> Failure {
    Failure::new("pull_scope", "Cannot certify the complete shared corner.")
}

pub(in crate::model::topology::pull) struct Attach {
    at: usize,
    ends: Vec<(usize, usize)>,
    contacts: Vec<Contact>,
    pub(super) height: Height,
    level: f64,
}

#[derive(Default, Clone, Copy)]
pub(in crate::model::topology::pull) enum Side {
    #[default]
    Full,
    Covered,
    Upper([usize; 2]),
}

#[derive(Default, Clone)]
pub(in crate::model::topology::pull) struct Stitch {
    pub tip: Option<usize>,
    pub side: Side,
    pub below: Vec<usize>,
}

impl Stitch {
    /// Existing stations between a new wall's lower and upper edges.
    pub fn inside(&self, from: usize) -> impl DoubleEndedIterator<Item = usize> + '_ {
        let first = self
            .below
            .iter()
            .position(|&v| v == from)
            .map_or(0, |i| i + 1);
        self.below[first..].iter().copied()
    }
}

#[derive(Default, Clone)]
pub(super) struct Column {
    pub(super) foot: Option<usize>,
    pub(super) stations: Vec<(f64, usize, Height)>,
}

impl Attach {
    pub(super) fn columns(joins: &[Self], n: usize) -> Result<Vec<Column>> {
        let mut columns = vec![Column::default(); n];
        for j in joins {
            for (k, &(foot, tip)) in j.ends.iter().enumerate() {
                let col = &mut columns[(j.at + k) % n];
                if col.foot.replace(foot).is_some_and(|v| v != foot) {
                    return Err(lost());
                }
                col.stations.push((j.level, tip, j.height));
            }
        }
        for col in &mut columns {
            let stations = &mut col.stations;
            stations.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            if stations
                .windows(2)
                .any(|s| s[0].1 == s[1].1 && s[0].2 != s[1].2)
            {
                return Err(lost());
            }
            stations.dedup_by_key(|v| v.1);
        }
        Ok(columns)
    }

    pub(super) fn new(join: &Join, height: Height) -> Self {
        Self {
            at: join.at,
            ends: join
                .seam
                .iter()
                .copied()
                .zip(join.ledge.iter().copied())
                .collect(),
            contacts: join.contacts.clone(),
            level: join.peer_level,
            height,
        }
    }

    pub(in crate::model::topology::pull) fn split_count(&self) -> usize {
        self.contacts
            .iter()
            .filter(|c| c.step.is_none() && self.height == Height::Below)
            .count()
    }

    pub(in crate::model::topology::pull) fn install(
        joins: &[Self],
        mesh: &mut MeshTopology,
        attrs: &mut MeshAttributes,
        face: usize,
        cap: &[[f64; 3]],
    ) -> Result<(Vec<Stitch>, Vec<Relation>)> {
        let mut changes = Vec::new();
        if joins.is_empty() {
            return Ok((Vec::new(), changes));
        }
        let n = mesh.faces[face][0].len();
        let columns = Self::columns(joins, n)?;
        let mut joints = vec![Stitch::default(); n];
        let edges: HashMap<_, _> = mesh
            .edges
            .iter()
            .enumerate()
            .map(|(i, &e)| (pair(e), i))
            .collect();
        for (i, col) in columns.iter().enumerate() {
            let Some(foot) = col.foot else { continue };
            let stations = &col.stations;
            let at = stations.partition_point(|&(_, _, role)| role == Height::Above);
            let joint = &mut joints[i];
            joint.below.extend(stations[..at].iter().map(|s| s.1));
            let tip = match stations.get(at) {
                Some(&(_, v, Height::Flush)) => v,
                Some(&(_, v, Height::Below)) => {
                    let a = joint.below.last().copied().unwrap_or(foot);
                    let edge = *edges.get(&pair([a, v])).ok_or_else(lost)?;
                    let id = mesh.points.len();
                    changes.push(edit::split_at(mesh, edge, cap[i], attrs)?.0);
                    id
                }
                None => {
                    let id = mesh.points.len();
                    mesh.points.push(cap[i]);
                    id
                }
                _ => return Err(lost()),
            };
            joint.tip = Some(tip);
            for &(_, v, h) in &stations[at..] {
                if h == Height::Flush && v == tip {
                    continue;
                }
                if h != Height::Below {
                    return Err(lost());
                }
            }
        }
        for j in joins {
            for (i, contact) in j.contacts.iter().enumerate() {
                if contact.step.is_some() {
                    continue;
                }
                let at = [(j.at + i) % n, (j.at + i + 1) % n];
                let previous = [j.ends[i].1, j.ends[i + 1].1];
                let next = [
                    joints[at[0]].tip.ok_or_else(lost)?,
                    joints[at[1]].tip.ok_or_else(lost)?,
                ];
                if j.height == Height::Below {
                    let wall = contact.wall;
                    changes.extend(edit::divide_wall(mesh, attrs, wall, next)?);
                    if contact.flip {
                        let upper = [wall, mesh.faces.len() - 1]
                            .into_iter()
                            .find(|&f| previous.iter().all(|v| mesh.faces[f][0].contains(v)))
                            .ok_or_else(lost)?;
                        mesh.faces[upper][0].reverse();
                        if let Ok(i) = attrs.faces.binary_search_by_key(&upper, |f| f.face) {
                            profile::flip_base_paint(&mut attrs.faces[i]);
                        }
                    }
                }
                joints[at[0]].side = if j.height == Height::Above {
                    Side::Upper(previous)
                } else {
                    Side::Covered
                };
            }
        }
        Ok((joints, changes))
    }
}
