// SPDX-License-Identifier: GPL-3.0-or-later
use super::{fail, placed, Batch, Creation, GeometryEdit, Host, Outcome, Point, Result};
use crate::model::{geometry::precise_point, guides, hierarchy::Container, terrain, topology};
use formo_api::{
    Element, ElementKind, ElementSelection, Failure, MemberChange, Placement, Target, TerrainEdit,
    TopologyEdit, VertexPosition,
};

impl<H: Host> Batch<'_, H> {
    pub(super) fn terrain(&mut self, edit: TerrainEdit) -> Result<Outcome> {
        use TerrainEdit::*;
        let scale = self.scale;
        let metres = |p: Point| p.map(|x| x * scale);
        let mut display = terrain::Display::default();
        let mut name = None;
        let site = || {
            self.host
                .site()
                .cloned()
                .ok_or_else(|| Failure::new("unsupported", "Use a native document for site data."))
        };
        let max_side = match &edit {
            PointsWithRim { max_side, .. } => *max_side * scale,
            _ => 0.,
        };
        let profile_removal = matches!(edit, RemoveProfile { .. });
        let surface = match edit {
            ImportSurvey {
                name: file,
                csv,
                zone,
                northern,
            } => {
                let mut book = site()?;
                let (mesh, settings, label) = book.import(
                    file,
                    &csv,
                    zone,
                    northern,
                    self.host.context().north_deg.unwrap_or_default(),
                )?;
                self.patch.site = Some(book);
                name = Some(label);
                display = settings;
                mesh
            }
            AddProfile { target, points } => {
                let mut book = site()?;
                self.writable(Target::Id { id: target.clone() })?;
                let root = self.host.scale_group(&target)?;
                let id = book.add(Some(target), points, None, false, scale)?;
                let result = book.profile(root, book.routes.last().unwrap(), |layer| {
                    !self.can_edit_layer(layer)
                })?;
                if !result.samples.iter().any(|s| s.elevation.is_some()) {
                    return fail("terrain", "The profile does not cross visible terrain.");
                }
                self.patch.site = Some(book);
                return Ok(Outcome::SiteRouteEdited { id });
            }
            RemoveProfile { id } | RemovePath { id } => {
                let mut book = site()?;
                let i = book
                    .routes
                    .iter()
                    .position(|r| r.id == id && r.terrain_id.is_some() == profile_removal)
                    .ok_or_else(|| Failure::new("path", "Choose a current path or profile."))?;
                if let Some(id) = book.routes[i].terrain_id.clone() {
                    self.writable(Target::Id { id })?;
                }
                book.routes.remove(i);
                self.patch.site = Some(book);
                self.patch.removes_route = true;
                return Ok(Outcome::SiteRouteEdited { id });
            }
            Locate {
                position,
                move_existing,
            } => {
                let mut book = site()?;
                if book.locate(position, move_existing)? {
                    self.patch.site = Some(book);
                }
                return Ok(Outcome::SiteLocated);
            }
            SurveyPoint { position, name } => {
                let mut book = site()?;
                let p = book.station(
                    position,
                    scale,
                    self.host.context().north_deg.unwrap_or_default(),
                )?;
                let index = book.mark(name, p)?;
                self.patch.site = Some(book);
                return Ok(Outcome::SurveyPointAdded { index });
            }
            Trace {
                points,
                closed,
                name,
            } => {
                if points.len() > 1000 {
                    return fail("limit", "Use up to 1000 path points.");
                }
                let mut book = site()?;
                let north = self.host.context().north_deg.unwrap_or_default();
                let points = points
                    .into_iter()
                    .map(|p| book.station(p, scale, north))
                    .collect::<Result<_>>()?;
                let id = book.add(
                    None,
                    points,
                    name.filter(|s| !s.trim().is_empty()),
                    closed,
                    1.,
                )?;
                self.patch.site = Some(book);
                return Ok(Outcome::SiteRouteEdited { id });
            }
            MoveNode { id, node, xy } => {
                let mut book = site()?;
                if book.move_node(&id, node, xy.map(|x| x * scale))? {
                    self.patch.site = Some(book);
                }
                return Ok(Outcome::SiteRouteEdited { id });
            }
            Grid {
                start,
                end,
                cell,
                relief,
                seed,
            } => {
                let [start, end] = [start, end].map(metres);
                for p in [start, end] {
                    precise_point(p, "The grid corner loses precision.")?;
                }
                terrain::grid(start, end, cell * scale, relief * scale, seed)?
            }
            Deform {
                target,
                start,
                radius,
                height,
            } => {
                let start = metres(start);
                precise_point(start, "The brush centre loses precision.")?;
                let radius = radius * scale;
                if !radius.is_finite() || radius < 0.001 {
                    return fail("terrain", "Use a radius of at least 1 mm.");
                }
                return self.lift_terrain(target, None, |world| {
                    terrain::brush_height(world, start, radius, height * scale)
                });
            }
            Display {
                target,
                show_contours,
                spacing,
            } => {
                let object = self.writable(Target::Id { id: target.clone() })?;
                let root = self.host.scale_group(&target)?;
                let mut container = root
                    .container
                    .clone()
                    .filter(|c| c.terrain.is_some())
                    .ok_or_else(|| Failure::new("terrain", "Select a terrain group."))?;
                let display = container.terrain.as_mut().unwrap();
                let old = *display;
                if let Some(v) = show_contours {
                    display.show_contours = v;
                }
                if let Some(v) = spacing {
                    display.spacing = v * scale;
                }
                if !display.valid() {
                    return fail(
                        "terrain",
                        "Use a contour interval between 1 mm and 1000 km.",
                    );
                }
                if *display == old {
                    return fail("unchanged", "The contour settings have not changed.");
                }
                self.patch.replaced_group = Some(container);
                self.update(object.clone(), object.clone(), false);
                return Ok(Outcome::Object { object });
            }
            Stamp {
                target,
                footprint,
                height,
                slope,
            } => {
                self.writable(Target::Id {
                    id: footprint.clone(),
                })?;
                let profile = self.host.scale_group(&footprint)?;
                let err = || {
                    Failure::new(
                        "terrain",
                        "Choose one separate horizontal face without holes.",
                    )
                };
                let mesh = profile
                    .mesh
                    .as_ref()
                    .filter(|_| profile.container.is_none() && profile.source_id().is_none())
                    .ok_or_else(err)?;
                self.check_mesh_labels(mesh)?;
                if mesh
                    .attributes()
                    .is_some_and(|a| a.faces.iter().any(|f| f.hidden || f.protected))
                {
                    return Err(err());
                }
                let g = topology::Snapshot::new(mesh)?.graph;
                if g.faces.len() != 1
                    || g.faces[0].len() != 1
                    || g.edges.len() != g.faces[0][0].len()
                    || !g.hidden.is_empty()
                {
                    return Err(err());
                }
                let pose = Placement::from(profile.pose());
                let ring = &g.faces[0][0];
                let segments = crate::model::explicit::boundary(ring)
                    .map(|e| e.map(|k| pose.transform_point(g.points[k])))
                    .collect::<Vec<_>>();
                if segments.iter().any(|[a, b]| a[2] != b[2]) || !slope.is_finite() || slope < 0. {
                    return Err(err());
                }
                let cut = topology::imprint::Cut {
                    segments,
                    stamp: Some((height * scale, slope * scale)),
                };
                return self.lift_terrain(target, Some(cut), |p| p[2]);
            }
            Drape { target, sources } => {
                let mut segments = vec![];
                self.terrain_sources(sources, &mut vec![], &mut segments, false)?;
                let cut = topology::imprint::Cut {
                    segments,
                    stamp: None,
                };
                return self.lift_terrain(target, Some(cut), |p| p[2]);
            }
            GuideHeight { index, height } => {
                return self.transform_guide(index, false, |g| {
                    if g.direction.is_some() {
                        return fail("guide", "Select a guide point.");
                    }
                    let dz = height * scale - g.point[2];
                    guides::translated(g, [0., 0., dz])
                })
            }
            EdgeHeight {
                target,
                edge,
                height,
            } => return self.contour_height(target, edge, height * scale),
            Points { sources, guides } | PointsWithRim { sources, guides, .. } => {
                let mut points = vec![];
                self.terrain_sources(sources, &mut points, &mut vec![], true)?;
                let rows = self.host.guides().unwrap_or_default();
                if guides.is_empty() && points.is_empty() {
                    points.extend(
                        rows.iter()
                            .filter(|g| {
                                g.direction.is_none() && self.can_edit_layer(g.layer.as_deref())
                            })
                            .map(|g| g.point),
                    );
                } else {
                    if guides.len() > guides::MAX_ROWS {
                        return fail("limit", "Too many survey points.");
                    }
                    for i in guides {
                        let g = rows
                            .get(i)
                            .filter(|g| {
                                g.direction.is_none() && self.can_edit_layer(g.layer.as_deref())
                            })
                            .ok_or_else(|| Failure::new("guide", "Select visible guide points."))?;
                        points.push(g.point);
                    }
                }
                terrain::survey(points)?.limit_rim(max_side)?
            }
            Contours { sources, cell } => {
                let mut segments = vec![];
                self.terrain_sources(sources, &mut vec![], &mut segments, false)?;
                terrain::contours(segments, cell * scale)?
            }
        };
        self.require_default_layer()?;
        let id = self.new_root_id(None)?;
        let origin = surface
            .points
            .first()
            .ok_or_else(|| Failure::new("terrain", "Choose a larger terrain."))?
            .map(|x| x / scale);
        let mut root = self.placement_record(id, name, origin, "Terrain", None)?;
        root.child_count = 1;
        let mesh = surface.mesh(root.translation.unwrap(), max_side)?;
        self.charge_copies(&mesh.local(), 1)?;
        placed(mesh.extent(), root.translation.unwrap(), (&root).into())?;
        let id = self.child_id()?;
        let mut object = self.placement_record(id, None, [0.; 3], "Surface", None)?;
        object.layer = None;
        Ok(self
            .add_root(Creation {
                object: root,
                mesh: None,
                container: Some(Box::new(Container {
                    source: None,
                    text: None,
                    terrain: Some(display),
                    children: vec![Creation {
                        object,
                        mesh: Some(mesh),
                        container: None,
                    }],
                })),
            })
            .outcome())
    }

    fn terrain_sources(
        &mut self,
        sources: Vec<ElementSelection>,
        points: &mut Vec<Point>,
        segments: &mut Vec<[Point; 2]>,
        survey: bool,
    ) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        for src in sources {
            self.control.check()?;
            if !seen.insert(src.id.clone()) {
                return fail("terrain", "Use each source once.");
            }
            self.writable(Target::Id { id: src.id.clone() })?;
            let root = self.host.scale_group(&src.id)?;
            let mesh = root
                .mesh
                .as_ref()
                .filter(|_| root.container.is_none())
                .ok_or_else(|| Failure::new("terrain", "Select independent loose source edges."))?;
            self.check_mesh_labels(mesh)?;
            let frame = Placement::from(root.pose());
            let snapshot = topology::Snapshot::new(mesh)?;
            if let Some(h) = src.expected {
                if h != topology::handle(
                    &self.host.context().namespace,
                    &root.object,
                    None,
                    snapshot.stamp(),
                ) {
                    return fail("conflict", "Select the current source edges.");
                }
            }
            let g = snapshot.graph;
            let all = src.elements.is_empty();
            let mut vertices = vec![all && survey; g.points.len()];
            let mut edges = vec![all; g.edges.len()];
            for e in src.elements {
                let slot = match e.kind {
                    ElementKind::Vertex if survey => vertices.get_mut(e.index),
                    ElementKind::Edge => edges.get_mut(e.index),
                    _ => None,
                };
                *slot.ok_or_else(|| {
                    Failure::new("terrain", "Select source edges or survey points.")
                })? = true;
            }
            for i in g.soft.iter().chain(&g.hidden) {
                if !all && edges[*i] {
                    return fail("terrain", "Use visible hard edges.");
                }
                edges[*i] = false;
            }
            for ([a, b], use_edge) in g.edges.into_iter().zip(edges) {
                if !use_edge {
                    continue;
                }
                if survey {
                    vertices[a] = true;
                    vertices[b] = true;
                } else {
                    segments.push([a, b].map(|k| frame.transform_point(g.points[k])));
                }
            }
            for (p, take) in g.points.into_iter().zip(vertices) {
                if take {
                    points.push(frame.transform_point(p));
                }
            }
            if points.len() + segments.len() > 8192 {
                return fail("limit", "Use at most 8192 source items.");
            }
        }
        Ok(())
    }

    fn contour_height(&mut self, id: String, edge: usize, height: f64) -> Result<Outcome> {
        let target = Target::Id { id: id.clone() };
        let object = self.writable(target.clone())?;
        let root = self.host.scale_group(&id)?;
        let mesh = root
            .mesh
            .as_ref()
            .filter(|_| root.container.is_none())
            .ok_or_else(|| Failure::new("terrain", "Choose a loose contour line."))?;
        let snapshot = topology::Snapshot::new(mesh)?;
        let g = &snapshot.graph;
        let seed = g
            .edges
            .get(edge)
            .filter(|_| g.faces.is_empty() && g.hidden.is_empty() && g.curved.is_empty())
            .ok_or_else(|| {
                Failure::new(
                    "terrain",
                    "Choose an independent contour chain without attached faces.",
                )
            })?;
        let connected =
            topology::connected_vertices(g.points.len(), &g.edges, std::iter::empty(), seed);
        let pose = Placement::from(root.pose());
        let z = pose.transform_point(g.points[seed[0]])[2];
        if g.points
            .iter()
            .zip(connected)
            .any(|(&p, take)| take && pose.transform_point(p)[2] != z)
        {
            return fail("terrain", "Choose a level contour chain.");
        }
        let dz = height - z;
        precise_point([0., 0., height], "The elevation loses precision.")?;
        let delta = pose
            .frame
            .transposed()
            .apply([0., 0., dz])
            .map(|x| x / self.scale);
        let handle = topology::handle(
            &self.host.context().namespace,
            &object,
            None,
            snapshot.stamp(),
        );
        self.edit_geometry(
            target,
            GeometryEdit::Topology(
                Some(handle),
                TopologyEdit::MoveConnected {
                    element: Element {
                        kind: ElementKind::Edge,
                        index: edge,
                    },
                    delta,
                },
            ),
        )
    }

    fn lift_terrain(
        &mut self,
        id: String,
        cut: Option<topology::imprint::Cut>,
        level: impl Fn(Point) -> f64,
    ) -> Result<Outcome> {
        let object = self.writable(Target::Id { id: id.clone() })?;
        let root = self.host.scale_group(&id)?;
        let [original] = root.children() else {
            return fail("terrain", "Choose one independent terrain group.");
        };
        if root.mesh.is_some()
            || root.source_id().is_some()
            || root.container.as_ref().unwrap().text.is_some()
            || original.container.is_some()
            || original.source_id().is_some()
            || [&id, &original.object.id]
                .iter()
                .any(|v| self.host.has_nested_instances(v))
        {
            return fail("terrain", "Choose one independent terrain group.");
        }
        if !self.allowed(&(&original.object).into()) {
            return fail("locked", "The terrain surface is locked or hidden.");
        }
        let pose = root.pose().child(original.pose())?;
        let frame = Placement::from(pose);
        if !terrain::upright(&frame) {
            return fail("terrain", "Keep the terrain upright.");
        }
        let mut container = root.container.clone().unwrap();
        let child = &mut container.children[0];
        let mesh = child
            .mesh
            .as_mut()
            .ok_or_else(|| Failure::new("terrain", "Choose a terrain surface."))?;
        self.check_mesh_labels(mesh)?;
        let g = topology::Snapshot::new(mesh)?.graph;
        terrain::check_plan(&g)?;
        if mesh.attributes().is_some_and(terrain::protected) {
            return fail(
                "protected_mesh",
                "Keep protected, hidden and textured terrain faces intact.",
            );
        }
        let mutation = if let Some(mut cut) = cut {
            self.require_default_layer()?;
            for p in cut.segments.iter_mut().flatten() {
                *p = frame.local_point(*p);
            }
            if let Some((height, _)) = &mut cut.stamp {
                precise_point([0., 0., *height], "The stamp height loses precision.")?;
                *height -= frame.origin[2];
            }
            topology::Mutation::Imprint(cut)
        } else {
            let mut positions = vec![];
            for (vertex, &p) in g.points.iter().enumerate() {
                let world = frame.transform_point(p);
                let z = level(world);
                if z == world[2] {
                    continue;
                }
                let point = terrain::at_height(&frame, p, z)?;
                if point != p {
                    positions.push(VertexPosition { vertex, point });
                }
            }
            if positions.is_empty() {
                return fail(
                    "unchanged",
                    "No terrain vertex changed. Check the brush radius and height.",
                );
            }
            topology::Mutation::Edit(TopologyEdit::MoveVertices { positions })
        };
        let member = child.object.id.clone();
        let (_, change, topics) = topology::apply(
            mesh,
            (
                &self.host.context().namespace,
                &child.object,
                Some(vec![id.clone(), member.clone()]),
            ),
            None,
            None,
            mutation,
            1.,
            (&mut self.topology_left, &mut self.attribute_bytes),
        )?;
        if self.host.context().has_dimensions {
            topology::transfer_vertices(
                self.patch.vertex_maps.entry(member.clone()).or_default(),
                &change,
            )?;
        }
        let stored = topology::Snapshot::new(mesh)?.graph;
        terrain::check_plan(&stored)?;
        for p in &stored.points {
            precise_point(
                frame.transform_point(*p),
                "The placed terrain loses precision.",
            )?;
        }
        placed(mesh.extent(), pose.origin, pose.orientation)?;
        self.patch.attribute_topics.include(topics);
        self.patch.group_change = Some(MemberChange {
            path: vec![id],
            updated: vec![member],
            ..Default::default()
        });
        self.patch.replaced_group = Some(container);
        self.update(object.clone(), object.clone(), false);
        Ok(Outcome::Object { object })
    }
}
