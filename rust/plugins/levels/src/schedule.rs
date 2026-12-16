// SPDX-License-Identifier: GPL-3.0-or-later
//! Upgrade existing level schedules on explicit request. The host never
//! executes this code just because it opened a document.
use super::{validate_levels, NoArguments, Schedule, ENTRIES, PLUGIN};
use formo_plugin_api::{
    Action, Capability, Context, Entry, Extension, ExtensionResult, Failure, Next, Outcome, Recipe,
    RecordSchema, RecordUpdate, Snapshot, Step, Target, Unit,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const VERSION: u32 = 1;

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Report {
    from: Option<u32>,
    version: u32,
    source_id: String,
    levels: usize,
}

struct Stored {
    // Upgrade without converting integers to floats or expanding absent defaults.
    value: Value,
    schedule: Schedule,
    version: u32,
}

fn invalid() -> Failure {
    Failure::new(
        "levels_record",
        "Cannot safely interpret the stored schedule.",
    )
}

fn record() -> Step {
    Step::GetDocumentData {
        plugin: PLUGIN.into(),
    }
}

fn source(id: &str) -> Target {
    Target::Id { id: id.into() }
}

fn read(mut snapshot: Snapshot) -> Result<Option<Stored>, Failure> {
    let Some(Outcome::DocumentData {
        plugin,
        value,
        schema,
    }) = snapshot.results.pop()
    else {
        return Err(invalid());
    };
    if !snapshot.results.is_empty() || plugin != PLUGIN {
        return Err(invalid());
    }
    let Some(value) = value else {
        return if schema.is_none() {
            Ok(None)
        } else {
            Err(invalid())
        };
    };
    let version = schema.as_ref().map_or(0, |s| s.version);
    if version > VERSION {
        return Err(Failure::new(
            "schema_newer",
            "Install a plugin that supports this schedule version.",
        ));
    }
    let schedule = Schedule::deserialize(&value).map_err(|_| invalid())?;
    validate_levels(&schedule.levels)?;
    if schema.is_some_and(|s| {
        s.version == 0 || !s.resources.is_empty() || s.objects != [source(&schedule.source_id)]
    }) {
        return Err(invalid());
    }
    Ok(Some(Stored {
        value,
        schedule,
        version,
    }))
}

fn report(schedule: &Schedule, from: Option<u32>) -> Report {
    Report {
        from,
        version: VERSION,
        source_id: schedule.source_id.clone(),
        levels: schedule.levels.len(),
    }
}

fn write(schedule: &Schedule, from: Option<u32>, value: Value) -> Step {
    Step::SetDocumentData {
        plugin: PLUGIN.into(),
        value,
        schema: Some(RecordUpdate {
            from,
            to: RecordSchema {
                version: VERSION,
                objects: vec![source(&schedule.source_id)],
                resources: vec![],
            },
        }),
    }
}

pub(super) struct Upgrade;
impl Extension for Upgrade {
    type Arguments = NoArguments;
    type State = ();
    type Output = Report;
    const NAME: &'static str = "upgrade";
    const DESCRIPTION: &'static str =
        "Check or upgrade the stored schedule and its source link. Does not place new geometry.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = Place::PERMISSIONS;

    fn start(_: Context, _: NoArguments) -> ExtensionResult<Self> {
        Ok(Next::read(vec![record()], ()))
    }

    fn resume(ctx: Context, _: (), snapshot: Snapshot) -> ExtensionResult<Self> {
        let stored = read(snapshot)?.ok_or_else(|| {
            Failure::new("schema_missing", "This document has no level schedule.")
        })?;
        let from = Some(stored.version);
        let report = report(&stored.schedule, from);
        if ctx.action == Action::Query {
            return Ok(Next::report(report));
        }
        if stored.version == VERSION {
            return Err(Failure::new(
                "schema_current",
                "The level schedule is already current.",
            ));
        }
        Ok(Next::finish(
            report,
            vec![write(&stored.schedule, from, stored.value)],
        ))
    }
}

pub(super) struct Place;
impl Extension for Place {
    type Arguments = Schedule;
    type State = Schedule;
    type Output = Report;
    const NAME: &'static str = "place";
    const DESCRIPTION: &'static str =
        "Place a component at named elevations and store this schedule together.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[
        Capability::ModelRead,
        Capability::ModelWrite,
        Capability::ResourceWrite,
        Capability::DocumentData,
    ];

    fn start(_: Context, args: Schedule) -> ExtensionResult<Self> {
        validate_levels(&args.levels)?;
        Ok(Next::read(vec![record()], args))
    }

    fn resume(ctx: Context, args: Schedule, snapshot: Snapshot) -> ExtensionResult<Self> {
        let from = read(snapshot)?.map(|s| s.version);
        if from == Some(0) {
            return Err(Failure::new(
                "schema_required",
                "Run formo.levels.upgrade before replacing this legacy schedule.",
            ));
        }
        let output = report(&args, from);
        if ctx.action == Action::Query {
            return Ok(Next::report(output));
        }
        let store = write(
            &args,
            from,
            serde_json::to_value(&args).map_err(|_| invalid())?,
        );
        let [x, y] = args.anchor_mm;
        let (origins, names) = args
            .levels
            .into_iter()
            .map(|level| ([x, y, level.elevation_mm], level.name))
            .unzip();
        Ok(Next::Finish {
            output,
            recipe: Recipe {
                unit: Unit::Mm,
                steps: vec![
                    store,
                    Step::PlaceInstances {
                        target: Target::Id { id: args.source_id },
                        origins: Some(origins),
                        grid: None,
                        names: Some(names),
                        first_as: None,
                        last_as: None,
                    },
                ],
            },
        })
    }
}
