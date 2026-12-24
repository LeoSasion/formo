// SPDX-License-Identifier: GPL-3.0-or-later
//! Survey originals and annotations stay distinct from editable terrain.
//! The first UTM station fixes the grid origin. Subtract in f64 before
//! converting to model precision, including on later imports into that grid.
use super::{
    fail,
    geometry::{precise_point, Point},
    terrain, topology, Creation, Host, Result,
};
use formo_api::{Failure, Placement, SitePosition};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fmt::Write, sync::Arc};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Datum {
    pub zone: u8,
    pub northern: bool,
    pub origin: Point,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Station {
    pub name: String,
    pub description: String,
    pub east_north_height: Point,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Survey {
    pub source: String,
    pub utm: bool,
    pub north: f64,
    pub points: Vec<Station>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub id: String,
    pub name: String,
    pub terrain_id: Option<String>,
    pub points: Vec<Point>,
    pub closed: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub name: String,
    pub position: Point,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Book {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<Arc<Marker>>,
    pub datum: Option<Datum>,
    pub surveys: Vec<Arc<Survey>>,
    pub routes: Vec<Arc<Route>>,
}

fn invalid() -> Failure {
    Failure::new(
        "survey",
        "Invalid survey coordinates, zone or source record.",
    )
}
fn valid_text(s: &str, n: usize) -> bool {
    s.chars().count() <= n && !s.chars().any(char::is_control)
}

fn fields(line: &str) -> Result<Vec<String>> {
    let mut quoted = false;
    let mut delimiter = None;
    for c in line.chars() {
        if c == '"' {
            quoted = !quoted;
        }
        if !quoted && matches!(c, ';' | '\t') {
            delimiter = Some(c);
            break;
        }
        if !quoted && c == ',' {
            delimiter = Some(c);
        }
    }
    let Some(d) = delimiter else {
        return Ok(line.split_whitespace().map(str::to_owned).collect());
    };
    let mut out = vec![];
    let mut cell = String::new();
    let mut iter = line.chars().peekable();
    quoted = false;
    while let Some(c) = iter.next() {
        if c == '"' {
            if quoted && iter.peek() == Some(&'"') {
                iter.next();
                cell.push('"');
            } else {
                quoted = !quoted;
            }
        } else if c == d && !quoted {
            out.push(cell.trim().to_owned());
            cell.clear();
        } else {
            cell.push(c);
        }
    }
    if quoted {
        return Err(invalid());
    }
    out.push(cell.trim().to_owned());
    Ok(out)
}

fn parse(text: &str) -> Result<Vec<Station>> {
    if text.len() > 1_048_576 {
        return fail("limit", "Use a survey CSV of at most 1 MiB.");
    }
    let mut points = vec![];
    let mut first = true;
    for (line, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let raw = raw.trim();
        if raw.is_empty() || raw.starts_with('#') {
            continue;
        }
        if raw.len() > 4096 {
            return Err(invalid());
        }
        let cells = fields(raw)?;
        let num = |i: usize| cells.get(i)?.replace(',', ".").parse::<f64>().ok();
        let coords = [num(2), num(1), num(3)];
        if first && cells.len() >= 4 && coords.iter().all(Option::is_none) {
            first = false;
            if cells[1].to_lowercase().starts_with('e') || cells[1].starts_with('东') {
                return fail("survey", "Place northing before easting in the CSV.");
            }
            continue;
        }
        first = false;
        let [Some(e), Some(n), Some(z)] = coords else {
            return fail(
                "survey",
                &format!(
                    "Invalid survey row {}. Use point, northing, easting, elevation.",
                    line + 1
                ),
            );
        };
        points.push(Station {
            name: cells[0].clone(),
            description: cells[4..].join(","),
            east_north_height: [e, n, z],
        });
        if points.len() > 8192 {
            return fail("limit", "Use up to 8192 survey rows.");
        }
    }
    if points.len() < 3 {
        return fail("survey", "Use three or more valid survey stations.");
    }
    Ok(points)
}

impl Datum {
    pub fn local(&self, point: Point, north: f64) -> Point {
        let [e, n, z] = std::array::from_fn(|i| point[i] - self.origin[i]);
        let (s, c) = north.to_radians().sin_cos();
        [e * c + n * s, n * c - e * s, z]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Coordinates {
    pub grid: Option<Datum>,
    pub local: Option<Point>,
    pub latlon: Option<[f64; 2]>,
}

impl Datum {
    fn check(self) -> Result<()> {
        let [e, n, z] = self.origin;
        if !(1..=60).contains(&self.zone)
            || !(100000. ..=900000.).contains(&e)
            || !(0. ..=1e7).contains(&n)
            || !(-1e5..=1e5).contains(&z)
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn latlon(self) -> Option<[f64; 2]> {
        let [e, n, _] = self.origin;
        crate::datum::inverse([e, n], self.zone, self.northern)
    }
}

/// UI preview and commit share the same frozen grid. Local inputs here are metres.
pub fn convert(position: SitePosition, datum: Option<Datum>, north: f64) -> Result<Coordinates> {
    if !north.is_finite() {
        return Err(invalid());
    }
    if let Some(d) = datum {
        d.check()?
    }
    let altitude = |v: Option<f64>| v.unwrap_or_else(|| datum.map_or(0., |d| d.origin[2]));
    let grid = match position {
        SitePosition::Local { values: [x, y, z] } => {
            let local = Some([x, y, z]);
            if ![x, y, z].iter().all(|x| x.is_finite()) {
                return Err(invalid());
            }
            let grid = datum.map(|mut d| {
                let (s, c) = north.to_radians().sin_cos();
                d.origin[0] += x * c - y * s;
                d.origin[1] += x * s + y * c;
                d.origin[2] += z;
                d
            });
            if let Some(g) = grid {
                g.check()?
            }
            return Ok(Coordinates {
                local,
                grid,
                latlon: grid.and_then(Datum::latlon),
            });
        }
        SitePosition::Wgs84 {
            values,
            altitude: z,
        } => {
            let zone = datum.map_or_else(
                || (((values[1] + 180.) / 6.).floor() + 1.).clamp(1., 60.) as u8,
                |d| d.zone,
            );
            let [e, n] = crate::datum::forward(values, zone).ok_or_else(invalid)?;
            Datum {
                zone,
                northern: values[0] >= 0.,
                origin: [e, n, altitude(z)],
            }
        }
        SitePosition::Utm {
            zone,
            northern,
            values: [e, n],
            altitude: z,
        } => Datum {
            zone,
            northern,
            origin: [e, n, altitude(z)],
        },
    };
    grid.check()?;
    if datum.is_some_and(|d| d.zone != grid.zone || d.northern != grid.northern) {
        return fail("datum", "Use the project's UTM zone and hemisphere.");
    }
    Ok(Coordinates {
        local: datum.map(|d| d.local(grid.origin, north)),
        grid: Some(grid),
        latlon: grid.latlon(),
    })
}

impl Survey {
    pub fn local(&self, p: &Station, datum: Option<Datum>) -> Point {
        if self.utm {
            if let Some(d) = datum {
                return d.local(p.east_north_height, self.north);
            }
        }
        p.east_north_height
    }
    fn check(&self, datum: Option<Datum>) -> Result<()> {
        if self.source.is_empty()
            || self.source.contains(['\\', '/'])
            || !valid_text(&self.source, 240)
            || !(3..=8192).contains(&self.points.len())
            || self.utm && datum.is_none()
            || !self.north.is_finite()
            || self.north.abs() > 180.
        {
            return Err(invalid());
        }
        for p in &self.points {
            let [e, n, _] = p.east_north_height;
            if !valid_text(&p.name, 120)
                || !valid_text(&p.description, 1024)
                || !p.east_north_height.iter().all(|v| v.abs() <= 1e8)
                || self.utm
                    && (!(100000. ..=900000.).contains(&e) || !(0. ..=10000000.).contains(&n))
            {
                return Err(invalid());
            }
            precise_point(
                self.local(p, datum),
                "The survey extends too far from the local origin.",
            )?;
        }
        Ok(())
    }
}

impl Route {
    fn check(&self) -> Result<()> {
        let profile = self.terrain_id.is_some();
        let n = self.points.len();
        if !valid_text(&self.name, 120)
            || self.name.trim().is_empty()
            || self.id.len() != 32
            || !self.id.bytes().all(|b| b.is_ascii_hexdigit())
            || self.closed && profile
            || n < if self.closed { 3 } else { 2 }
            || n > if profile { 100 } else { 1000 }
        {
            return fail(
                "path",
                "Choose a valid route with distinct adjacent stations.",
            );
        }
        for (i, &p) in self.points.iter().enumerate() {
            if precise_point(p, "The station loses precision.")? != p {
                return Err(invalid());
            }
            if (i > 0 || self.closed) && terrain::length(p, self.points[(i + n - 1) % n]) < 0.0001 {
                return fail("path", "Keep adjacent path points distinct in plan.");
            }
        }
        Ok(())
    }
}

impl Book {
    pub(super) fn empty(&self) -> bool {
        self.markers.is_empty()
            && self.surveys.is_empty()
            && self.routes.is_empty()
            && self.datum.is_none()
    }
    pub fn altitude(&self, source: Option<usize>) -> Option<f64> {
        self.surveys
            .get(source?)?
            .utm
            .then_some(self.datum?.origin[2])
    }
    fn limits(&self) -> Result<()> {
        if self.markers.len() > 8192
            || self.surveys.len() > 64
            || self.routes.len() > 512
            || self.surveys.iter().map(|s| s.points.len()).sum::<usize>() > 32768
            || self.routes.iter().map(|s| s.points.len()).sum::<usize>() > 32768
        {
            return fail("limit", "Reduce the number of surveys, paths or stations.");
        }
        Ok(())
    }
    pub(super) fn validate(&self) -> Result<()> {
        self.limits()?;
        if let Some(d) = self.datum {
            d.check()?;
        }
        for m in &self.markers {
            if !valid_text(&m.name, 120)
                || precise_point(m.position, "The station loses precision.")? != m.position
            {
                return Err(invalid());
            }
        }
        for survey in &self.surveys {
            survey.check(self.datum)?;
        }
        let mut ids = HashSet::new();
        for route in &self.routes {
            route.check()?;
            if !ids.insert(&route.id) {
                return Err(invalid());
            }
        }
        Ok(())
    }
    pub(super) fn locate(&mut self, position: SitePosition, move_existing: bool) -> Result<bool> {
        if matches!(position, SitePosition::Local { .. }) {
            return fail("datum", "Choose WGS 84 or UTM for the project origin.");
        }
        let mut position = position;
        if let SitePosition::Wgs84 { altitude, .. } | SitePosition::Utm { altitude, .. } =
            &mut position
        {
            if altitude.is_none() {
                *altitude = self.datum.map(|d| d.origin[2]);
            }
        }
        let next = convert(position, None, 0.)?.grid.ok_or_else(invalid)?;
        if let Some(old) = self.datum {
            if old.zone == next.zone
                && old.northern == next.northern
                && old
                    .origin
                    .iter()
                    .zip(next.origin)
                    .all(|(x, y)| (x - y).abs() < 1e-7)
            {
                return Ok(false);
            }
            if !move_existing {
                return fail(
                    "datum",
                    "Confirm moving the project origin. Local coordinates stay unchanged.",
                );
            }
            if self.surveys.iter().any(|s| s.utm) {
                return fail("datum", "The imported UTM stations fix the project origin.");
            }
        }
        self.datum = Some(next);
        Ok(true)
    }
    pub(super) fn station(
        &self,
        mut position: SitePosition,
        scale: f64,
        north: f64,
    ) -> Result<Point> {
        if let SitePosition::Local { values } = &mut position {
            *values = values.map(|v| v * scale);
        }
        convert(position, self.datum, north)?.local.ok_or_else(|| {
            Failure::new(
                "datum",
                "Set the project location before adding geographic points.",
            )
        })
    }
    pub(super) fn mark(&mut self, name: String, p: Point) -> Result<usize> {
        if !valid_text(&name, 120) {
            return Err(invalid());
        }
        let index = self.markers.len();
        self.markers.push(Arc::new(Marker {
            name: name.trim().into(),
            position: precise_point(p, "The station loses precision.")?,
        }));
        self.limits()?;
        Ok(index)
    }
    pub(super) fn import(
        &mut self,
        name: String,
        csv: &str,
        zone: Option<u8>,
        northern: Option<bool>,
        north: f64,
    ) -> Result<(terrain::Surface, terrain::Display, String)> {
        let source = name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_owned();
        let points = parse(csv)?;
        let utm = match (zone, northern) {
            (None, None) => false,
            (Some(zone @ 1..=60), Some(northern)) => {
                let d = self.datum.get_or_insert(Datum {
                    zone,
                    northern,
                    origin: points[0].east_north_height,
                });
                d.check()?;
                if d.zone != zone || d.northern != northern {
                    return fail(
                        "datum",
                        "Choose the same UTM zone and hemisphere as the document.",
                    );
                }
                true
            }
            _ => return Err(invalid()),
        };
        let survey = Survey {
            source,
            utm,
            north: if utm { north } else { 0. },
            points,
        };
        survey.check(self.datum)?;
        let surface = terrain::survey(
            survey
                .points
                .iter()
                .map(|p| survey.local(p, self.datum))
                .collect(),
        )?;
        let (lo, hi) = surface
            .points
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(p[2]), hi.max(p[2]))
            });
        let display = terrain::Display {
            survey: Some(self.surveys.len()),
            spacing: ((hi - lo) / 500.).ceil().max(1.),
            ..Default::default()
        };
        let name = survey
            .source
            .rsplit_once('.')
            .map_or(survey.source.as_str(), |r| r.0)
            .chars()
            .take(120)
            .collect::<String>();
        self.surveys.push(Arc::new(survey));
        self.limits()?;
        Ok((surface, display, name))
    }
    pub(super) fn add(
        &mut self,
        target: Option<String>,
        points: Vec<Point>,
        name: Option<String>,
        closed: bool,
        scale: f64,
    ) -> Result<String> {
        let points = points
            .into_iter()
            .map(|p| precise_point(p.map(|v| v * scale), "The profile loses precision."))
            .collect::<Result<_>>()?;
        let name = name.unwrap_or_else(|| {
            let on_surface = || self.routes.iter().filter(|r| r.terrain_id == target);
            if target.is_some() {
                for symbol in 'A'..='Z' {
                    let next = format!("{symbol}–{symbol}′");
                    if !on_surface().any(|r| r.name == next) {
                        return next;
                    }
                }
            }
            let prefix = if target.is_some() { "Profile" } else { "Path" };
            format!("{prefix} {}", on_surface().count() + 1)
        });
        let id = uuid::Uuid::new_v4().simple().to_string();
        let route = Route {
            id: id.clone(),
            terrain_id: target,
            name,
            points,
            closed,
        };
        route.check()?;
        self.routes.push(Arc::new(route));
        self.limits()?;
        Ok(id)
    }
    pub(super) fn move_node(&mut self, id: &str, node: usize, xy: [f64; 2]) -> Result<bool> {
        let row = self
            .routes
            .iter_mut()
            .find(|r| r.id == id && r.terrain_id.is_none())
            .ok_or_else(invalid)?;
        let route = Arc::make_mut(row);
        let p = route.points.get_mut(node).ok_or_else(invalid)?;
        let next = precise_point([xy[0], xy[1], p[2]], "The path node loses precision.")?;
        if next == *p {
            return Ok(false);
        }
        *p = next;
        route.check()?;
        Ok(true)
    }
}

#[derive(Debug)]
pub struct Sample {
    pub station: f64,
    pub xy: [f64; 2],
    pub elevation: Option<f64>,
}
#[derive(Debug)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub length: f64,
    pub altitude: Option<f64>,
    pub samples: Vec<Sample>,
}
impl Profile {
    pub fn csv(&self) -> String {
        let mut csv = String::new();
        if let Some(h) = self.altitude {
            writeln!(csv,"# elevation reference: survey elevations in the vertical reference of the source CSV\n# scene Z=0 is at {h:.3} m in that reference").unwrap();
        } else {
            csv.push_str("# elevation reference: local heights are relative to scene Z=0\n");
        }
        csv.push_str("station_m,x_m,y_m,elevation_m\n");
        for s in &self.samples {
            let [x, y] = s.xy;
            write!(csv, "{:.3},{x:.3},{y:.3},", s.station).unwrap();
            if let Some(z) = s.elevation {
                write!(csv, "{z:.3}").unwrap();
            }
            csv.push('\n');
        }
        csv
    }
}

impl Book {
    pub(super) fn profile(
        &self,
        root: &Creation,
        route: &Route,
        blocked: impl Fn(Option<&str>) -> bool,
    ) -> Result<Profile> {
        let unavailable = || {
            Failure::new(
                "terrain",
                "Choose a visible independent terrain with one upright surface.",
            )
        };
        let display = root
            .container
            .as_ref()
            .and_then(|c| c.terrain)
            .ok_or_else(unavailable)?;
        let [child] = root.children() else {
            return Err(unavailable());
        };
        if [root, child].iter().any(|r| {
            r.object.hidden || r.source_id().is_some() || blocked(r.object.layer.as_deref())
        }) || route.terrain_id.as_ref() != Some(&root.object.id)
        {
            return Err(unavailable());
        }
        let frame = Placement::from(root.pose().child(child.pose())?);
        if frame.frame.0[2] != [0., 0., 1.] {
            return Err(unavailable());
        }
        let mesh = child.mesh.as_ref().ok_or_else(unavailable)?;
        let graph = topology::Snapshot::new(mesh)?.graph;
        terrain::check_plan(&graph)?;
        let mut triangles = Vec::with_capacity(graph.faces.len());
        let attrs = mesh.attributes().map_or(&[][..], |a| a.faces.as_slice());
        for (i, face) in graph.faces.iter().enumerate() {
            let attr = attrs
                .binary_search_by_key(&i, |a| a.face)
                .ok()
                .map(|j| &attrs[j]);
            if attr.is_some_and(|a| a.hidden) || blocked(attr.and_then(|a| a.layer.as_deref())) {
                continue;
            }
            let t = &face[0];
            let [a, b, c] = [t[0], t[1], t[2]].map(|v| graph.points[v]);
            let area = terrain::side(a, b, c);
            let bounds = [0, 1].map(|k| [a[k].min(b[k]).min(c[k]), a[k].max(b[k]).max(c[k])]);
            triangles.push((a, b, c, area, bounds));
        }
        let altitude = self.altitude(display.survey);
        let nodes = route
            .points
            .iter()
            .map(|p| (p[0], p[1]))
            .collect::<Vec<_>>();
        let lengths = route
            .points
            .windows(2)
            .map(|w| terrain::length(w[0], w[1]))
            .collect::<Vec<_>>();
        let length = lengths.iter().sum::<f64>();
        let step = (length / 256.).max(1.);
        let count = ((length / step).ceil() as usize).clamp(1, 256);
        let stations = (0..=count)
            .map(|k| if k == count { length } else { k as f64 * step })
            .collect::<Vec<_>>();
        let xy = crate::profile_stations::interpolate(&nodes, &lengths, &stations)
            .map_err(|_| invalid())?;
        let samples = stations
            .into_iter()
            .zip(xy)
            .map(|(station, (x, y))| {
                let p = frame.local_point([x, y, frame.origin[2]]);
                let elevation = triangles.iter().find_map(|&(a, b, c, area, bounds)| {
                    if (0..2).any(|k| p[k] < bounds[k][0] - 1e-9 || p[k] > bounds[k][1] + 1e-9) {
                        return None;
                    }
                    let w = [
                        terrain::side(b, c, p),
                        terrain::side(c, a, p),
                        terrain::side(a, b, p),
                    ];
                    if w.iter().any(|&v| v < -1e-10 * area) {
                        return None;
                    }
                    Some(
                        frame.origin[2]
                            + (a[2] * w[0] + b[2] * w[1] + c[2] * w[2]) / area
                            + altitude.unwrap_or_default(),
                    )
                });
                Sample {
                    station,
                    xy: [x, y],
                    elevation,
                }
            })
            .collect();
        Ok(Profile {
            id: route.id.clone(),
            name: route.name.clone(),
            altitude,
            length,
            samples,
        })
    }
}
impl super::Document {
    pub fn terrain_profile(&self, id: &str) -> Result<Profile> {
        let book = self.survey_book();
        let route = book
            .routes
            .iter()
            .find(|r| r.id == id)
            .ok_or_else(invalid)?;
        let root = self.root_group(route.terrain_id.as_deref().ok_or_else(invalid)?)?;
        book.profile(root, route, |key| {
            self.context()
                .blocked_layers
                .contains(key.unwrap_or(formo_api::DEFAULT_LAYER))
        })
    }
}
