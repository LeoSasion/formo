// SPDX-License-Identifier: GPL-3.0-or-later
//! Geometry-only AP214. Reconstruct the requested solid in memory. No command
//! can choose a server path or implicitly export other objects.
use super::{analysis::HoledFace, fail, geometry::Cylinder, Mesh, Result};
use formo_api::{Failure, Outcome, StepRepresentation};
use meshbrep::{
    measure, reconstruct, validate, write_step, Options, StepOptions, Surface, TaggedMesh,
};
use sculta_core::{math::Vec3, PolyMesh};
use std::collections::{HashMap, HashSet};

const MM: f64 = 1000.;
const RESIDUAL_MM: f64 = 1e-6;
const MAX_STEP: usize = 2 * 1024 * 1024;

fn geometry() -> Failure {
    Failure::new(
        "step_geometry",
        "The shell could not be reconstructed and verified at STEP precision.",
    )
}

fn source() -> Failure {
    Failure::new(
        "surface_source",
        "An intact cylinder with matching, recorded parameters is required.",
    )
}

// Ignore face order and the choice of a ring's starting vertex. Preserve winding.
fn ring(mut indices: Vec<usize>) -> Vec<usize> {
    if let Some((start, _)) = indices.iter().enumerate().min_by_key(|(_, i)| **i) {
        indices.rotate_left(start);
    }
    indices
}

fn key(p: Vec3) -> [u64; 3] {
    p.to_array().map(|v| if v == 0. { 0 } else { v.to_bits() })
}

fn cylinder(
    mesh: &PolyMesh,
    origin: Vec3,
    offset: Vec3,
    (c, orientation): (Cylinder, super::geometry::Orientation),
) -> Result<(TaggedMesh, f64)> {
    // Treat saved metadata as untrusted. Check every stored vertex and complete
    // oriented boundary, not just the AABB, radius, count or a fitted surface.
    let expected = Mesh::cylinder(c.radius, c.height, c.segments).map_err(|_| source())?;
    let wire = expected.wire();
    if expected.source() != Some(c)
        || mesh.verts.len() != wire.points.len()
        || mesh.faces.len() != wire.faces.len()
    {
        return Err(source());
    }
    let mut ids: HashMap<_, _> = wire
        .points
        .iter()
        .enumerate()
        .map(|(i, p)| (key(Vec3::from_array(orientation.apply(*p)) - origin), i))
        .collect();
    let map = mesh
        .verts
        .iter()
        .map(|&p| ids.remove(&key(p)).ok_or_else(source))
        .collect::<Result<Vec<_>>>()?;
    let mut faces: HashSet<_> = wire.faces.iter().cloned().map(ring).collect();
    for f in &mesh.faces {
        let mut indices: Vec<_> = f.verts.iter().map(|&i| map[i]).collect();
        if orientation.mirrored {
            // Undo only the reflection's known winding reversal before
            // checking against the original local cylinder definition.
            indices.reverse();
        }
        if !faces.remove(&ring(indices)) {
            return Err(source());
        }
    }
    let volume = std::f64::consts::PI * c.radius * c.radius * c.height;
    // A complete analytic cylinder is invariant to the angle of its radial
    // seam. The faceted source above must still match the actual orientation.
    Ok((
        c.tagged((offset - origin).to_array(), MM, orientation),
        volume,
    ))
}

fn planar(
    mesh: &PolyMesh,
    offset: Vec3,
    holes: &HashMap<u32, HoledFace>,
) -> Result<(TaggedMesh, f64)> {
    // A single source face can be represented by many triangles around holes.
    // Separate source faces keep distinct tags, including coplanar user splits.
    let mut shared = HashMap::new();
    let mut out = TaggedMesh {
        positions: mesh
            .verts
            .iter()
            .map(|&v| ((v + offset) * MM).to_array())
            .collect(),
        ..Default::default()
    };
    for (i, face) in mesh.faces.iter().enumerate() {
        let tag = if let Some(&id) = shared.get(&face.op_id) {
            id
        } else {
            let id = out.surfaces.len() as u32;
            let normal = mesh.face_normal(i);
            if !normal.is_finite() || normal.dot(normal) < 0.99 {
                return Err(geometry());
            }
            out.surfaces.push(Surface::Plane {
                origin: out.positions[face.verts[0]],
                normal: normal.to_array(),
            });
            if holes.contains_key(&face.op_id) {
                shared.insert(face.op_id, id);
            }
            id
        };
        let Surface::Plane { origin, normal } = &out.surfaces[tag as usize] else {
            return Err(geometry());
        };
        let (p, n) = (Vec3::from_array(*origin), Vec3::from_array(*normal));
        if face
            .verts
            .iter()
            .any(|&v| (Vec3::from_array(out.positions[v]) - p).dot(n).abs() > RESIDUAL_MM)
        {
            return Err(geometry());
        }
        let tris = mesh.triangulate_face(i);
        if tris.len() + 2 != face.verts.len() {
            return Err(geometry());
        }
        for tri in tris {
            out.triangles.push(tri.map(|v| v as u32));
            out.triangle_surface.push(tag);
        }
    }
    Ok((out, mesh.signed_volume()))
}

pub(super) fn export(
    id: String,
    mesh: &PolyMesh,
    offset: Vec3,
    origin: Vec3,
    holes: &HashMap<u32, HoledFace>,
    params: Option<(Cylinder, super::geometry::Orientation)>,
    representation: StepRepresentation,
) -> Result<Outcome> {
    let (tagged, expected) = match representation {
        StepRepresentation::Planar => planar(mesh, offset, holes)?,
        StepRepresentation::AnalyticCylinder => {
            cylinder(mesh, origin, offset, params.ok_or_else(source)?)?
        }
    };
    let model = reconstruct(&tagged, &Options::default()).map_err(|_| geometry())?;
    if model.shells.len() != 1
        || model.faces.iter().any(|face| face.faceted)
        || !validate(&model, RESIDUAL_MM).is_valid()
    {
        return Err(geometry());
    }
    let volume_m3 = measure(&model).map_err(|_| geometry())?.volume / 1e9;
    if !expected.is_finite()
        || expected <= 0.
        || !volume_m3.is_finite()
        || (volume_m3 - expected).abs() > expected * 1e-7
    {
        return Err(geometry());
    }
    let text = write_step(
        &model,
        &StepOptions {
            product_name: "FORMO".into(),
            description: "Geometry only, in millimetres".into(),
            ..Default::default()
        },
    );
    if text.len() > MAX_STEP {
        return fail("limit", "This STEP solid exceeds 2 MiB.");
    }
    Ok(Outcome::StepFile {
        id,
        representation,
        geometry_only: true,
        faces: model.faces.len(),
        volume_m3,
        text,
    })
}
