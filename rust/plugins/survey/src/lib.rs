// SPDX-License-Identifier: GPL-3.0-or-later
//! An independent, read-only site grid. Named survey stations can be
//! picked without snapping, snapped without picking, or used together.
use formo_plugin_api::{
    provider::{Candidates, Feature, PointerProvider},
    tool::{Handle, Point, Pointer, PointerPhase, ToolContext},
    Failure,
};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GridOptions {
    #[schemars(range(min = 1., max = 1000000000.))]
    spacing_mm: f64,
    #[serde(default)]
    origin_mm: Point,
    #[serde(default)]
    degrees: f64,
}

pub struct Grid {
    step: f64,
    origin: Point,
    axes: [f64; 2],
    pick: bool,
    snap: bool,
}

impl PointerProvider for Grid {
    const NAME: &'static str = "grid";
    const DESCRIPTION: &'static str =
        "Offer nearby survey stations on a rotated horizontal site grid.";
    const FEATURES: &'static [Feature] = &[Feature::Pick, Feature::Snap];
    const COALESCE_MOVES: bool = true;
    type Options = GridOptions;
    type State = Self;

    fn activate(
        _: &ToolContext,
        options: GridOptions,
        features: &[Feature],
    ) -> Result<Self, Failure> {
        if !(1.0..=1e9).contains(&options.spacing_mm)
            || !options
                .origin_mm
                .iter()
                .all(|n| n.is_finite() && n.abs() <= 1e12)
            || !options.degrees.is_finite()
        {
            return Err(Failure::new(
                "plugin_arguments",
                "Use a valid survey grid in millimetres.",
            ));
        }
        let (s, c) = options.degrees.rem_euclid(360.).to_radians().sin_cos();
        Ok(Self {
            step: options.spacing_mm / 1000.,
            origin: options.origin_mm.map(|n| n / 1000.),
            axes: [c, s],
            pick: features.contains(&Feature::Pick),
            snap: features.contains(&Feature::Snap),
        })
    }

    fn sample(
        _: &ToolContext,
        grid: &mut Self,
        _: PointerPhase,
        pointer: &Pointer,
    ) -> Result<Candidates, Failure> {
        let mut output = Candidates::default();
        let Some(p) = &pointer.point else {
            return Ok(output);
        };
        let [x, y, z] = grid.origin;
        let [c, s] = grid.axes;
        let (dx, dy) = (p.world[0] - x, p.world[1] - y);
        let u = ((dx * c + dy * s) / grid.step).floor() as i64;
        let v = ((dy * c - dx * s) / grid.step).floor() as i64;
        // The host reprojects these candidates and applies the pixel radius.
        for i in [u, u.saturating_add(1)] {
            for j in [v, v.saturating_add(1)] {
                let (a, b) = (grid.step * i as f64, grid.step * j as f64);
                let world = [x + a * c - b * s, y + a * s + b * c, z];
                if world.iter().any(|n| !n.is_finite() || n.abs() > 1e9) {
                    continue;
                }
                let dot = Handle {
                    id: format!("{i},{j}"),
                    world,
                };
                if grid.pick {
                    output.picks.push(dot.clone());
                }
                if grid.snap {
                    output.snaps.push(dot);
                }
            }
        }
        Ok(output)
    }
}

formo_plugin_api::export_plugin!("formo.survey", providers = [Grid]);
