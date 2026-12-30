// SPDX-License-Identifier: GPL-3.0-or-later
//! The only plugin path to the model is a bounded sequence of authorized queries
//! followed by a single checked request. No callback can run after that request.
use super::{encode_call, invalid, Entry, Guest, Invocation, CALL_FUEL};
use formo_api::{Action, Failure, PluginResult, Reply, Request, MAX_STEPS, VERSION};
use formo_plugin_api::{Call, CommandSpec, Context, Recipe, Response, Snapshot};

pub const MAX_READS: usize = 4;

pub enum Plan<'a> {
    Model(Request),
    Extension(Execution<'a>),
}

pub struct Execution<'a> {
    pub(super) guest: &'a Guest,
    pub(super) spec: &'a CommandSpec,
    pub(super) output: &'a jsonschema::Validator,
    pub(super) entry: Entry,
    pub(super) invocation: Invocation,
}

impl Execution<'_> {
    pub fn action(&self) -> Action {
        self.invocation.action
    }

    /// Only an isolated one-shot local file may supply its initial revision.
    /// Every stateful or live write needs the caller's explicit base.
    pub fn run(
        self,
        initial: Option<String>,
        execute: impl FnMut(Request) -> Result<Reply, Failure>,
    ) -> Result<Reply, Failure> {
        self.run_checked(initial, &|| Ok(()), execute)
    }

    /// Check for host cancellation during guest execution. The executor
    /// still owns the final, atomic decision to publish a model mutation.
    pub fn run_checked(
        self,
        initial: Option<String>,
        check: &dyn Fn() -> Result<(), Failure>,
        mut execute: impl FnMut(Request) -> Result<Reply, Failure>,
    ) -> Result<Reply, Failure> {
        check()?;
        if self.spec.execution == formo_plugin_api::ExecutionKind::Observer {
            return self.observe(check, execute);
        }
        let Self {
            guest,
            spec,
            output,
            entry,
            invocation,
        } = self;
        // The four callbacks share the original total budget. Only a
        // host-provided mesh can borrow fuel from later callbacks.
        let mut remaining = MAX_READS as u64 * CALL_FUEL;
        run_protocol(
            &guest.manifest.id,
            (spec, output),
            entry,
            invocation,
            initial,
            |request| {
                check()?;
                drop(guest.require_loaded()?);
                execute(request)
            },
            |call| {
                let Call::Resume { ref snapshot, .. } = call else {
                    return Ok(guest
                        .exchange_checked(&encode_call(call)?, CALL_FUEL, check)?
                        .response);
                };
                let fuel = resume_fuel(snapshot, remaining);
                let packet = guest.exchange_checked(&encode_call(call)?, fuel, check)?;
                remaining -= packet.fuel;
                drop(guest.require_loaded()?);
                Ok(packet.response)
            },
        )
    }
}

// Count delivered rows, including a scoped attribute table without its
// original mesh. The filtered-out rows never cross the guest boundary.
fn result_work(result: &formo_api::Outcome) -> usize {
    use formo_api::Outcome;
    match result {
        Outcome::Meshes {
            definitions,
            attributes,
            ..
        } => {
            definitions.iter().map(graph_work).sum::<usize>()
                + attributes.iter().map(attribute_work).sum::<usize>()
        }
        Outcome::Adjacency {
            attributes: Some(rows),
            ..
        } => attribute_work(rows),
        Outcome::MeshProperties { definitions, .. } => definitions
            .iter()
            .map(|d| attribute_work(&d.attributes) + d.soft.len() + d.hidden.len() + d.curved.len())
            .sum(),
        Outcome::Skin { definitions, .. } => definitions.iter().map(skin_work).sum(),
        _ => 0,
    }
}

// Share a fixed total budget. A dense sheet can contain far more loop
// work than point rows suggest. Only host-produced definitions count,
// never the number of occurrences, plugin arguments or private state.
fn graph_work(mesh: &formo_api::MeshTopology) -> usize {
    let corners = mesh.faces.iter().flatten().map(Vec::len).sum::<usize>();
    mesh.points.len().max(corners.div_ceil(3))
}

// Named rows are decoded from the JSON header, then grouped by layer
// and by front/back material. Count the actual returned rows once per
// definition, with the same per-call ceiling and shared total as geometry.
fn attribute_work(table: &formo_api::MeshAttributes) -> usize {
    (table.edges.len() + table.faces.len()) * 8
}

// Only the indices actually delivered to the guest consume work. Totals
// and instance counts cannot inflate the per-callback or shared limits.
fn skin_work(skin: &formo_api::SkinDiagnosis) -> usize {
    skin.loose.len()
        + skin.boundary.len()
        + skin.non_manifold.len()
        + skin.same_direction.len()
        + skin.duplicate_faces.len()
        + skin.internal_walls.len()
        + skin.partitions.len()
}

pub(super) fn resume_fuel(snapshot: &formo_plugin_api::Snapshot, remaining: u64) -> u64 {
    read_fuel(snapshot.results.iter().map(result_work).sum(), remaining)
}

fn read_fuel(work: usize, remaining: u64) -> u64 {
    let extra = (work as u64).saturating_mul(8192).min(CALL_FUEL * 2);
    (CALL_FUEL + extra).min(remaining)
}

fn run_protocol(
    owner: &str,
    (spec, output_contract): (&CommandSpec, &jsonschema::Validator),
    entry: Entry,
    invocation: Invocation,
    initial: Option<String>,
    mut execute: impl FnMut(Request) -> Result<Reply, Failure>,
    mut send: impl FnMut(Call) -> Result<Response, Failure>,
) -> Result<Reply, Failure> {
    let Invocation {
        action,
        base,
        operation_id,
        arguments,
    } = invocation;
    let context = Context { entry, action };
    let mut base = base.or(initial);
    if action == Action::Apply && base.is_none() {
        return Err(Failure::new(
            "base_required",
            "Supply the observed revision in base.",
        ));
    }
    let command = &spec.name;
    let mut response = send(Call::Start {
        command: command.clone(),
        context,
        arguments,
    })?;
    let mut reads = 0;
    let mut steps_left = MAX_STEPS;
    let mut doc = None;
    loop {
        match response {
            Response::Read { recipe, state } => {
                if reads == MAX_READS {
                    return Err(Failure::new(
                        "plugin_budget",
                        "Use at most four read batches per invocation.",
                    ));
                }
                reads += 1;
                let mut request = request(
                    owner,
                    spec,
                    entry,
                    Action::Query,
                    base.clone(),
                    recipe,
                    &mut steps_left,
                )?;
                // Forward only to the authorized host. A retry must see the
                // prior revision before any stale query can mislead the guest.
                request.operation_id.clone_from(&operation_id);
                let count = request.steps.len();
                let reply = execute(request)?;
                if !reply.ok {
                    return Ok(reply);
                }
                if reply.version != VERSION
                    || reply.results.len() != count
                    || reply.document_id.is_empty()
                    || reply.revision.is_empty()
                    || !reply.events.is_empty()
                    || reply.plugin.is_some()
                    || reply.error.is_some()
                {
                    return Err(invalid());
                }
                if base.as_ref().is_some_and(|b| b != &reply.revision)
                    || doc.as_ref().is_some_and(|id| id != &reply.document_id)
                {
                    return Err(Failure::new(
                        "conflict",
                        "Plugin read crossed a document revision.",
                    ));
                }
                // Legacy extensions may silently ignore the extra parents and
                // plan a write from an incorrect object count. Check the whole
                // read batch before sending any of it back to the guest.
                if spec.multiple_parent_changes() != Some(true)
                    && reply.results.iter().any(|outcome| {
                        matches!(outcome,
                        formo_api::Outcome::Changes { items, .. }
                            if items.iter().any(|e| !e.changes.reparentings.is_empty()))
                    })
                {
                    return Err(Failure::new(
                        "resync_required",
                        "Refresh the document. This extension cannot read multiple parent changes.",
                    ));
                }
                base = Some(reply.revision.clone());
                doc = Some(reply.document_id.clone());
                response = send(Call::Resume {
                    command: command.clone(),
                    context,
                    state,
                    snapshot: Snapshot {
                        document_id: reply.document_id,
                        revision: reply.revision,
                        results: reply.results,
                    },
                })?;
            }
            Response::Finish { recipe, output } => {
                let Some(document_id) = doc else {
                    return Err(invalid());
                };
                let revision = base.ok_or_else(invalid)?;
                if !output_contract.is_valid(&output) {
                    return Err(Failure::new(
                        "plugin_output",
                        "The extension result does not match its declared output schema.",
                    ));
                }
                let mut request = request(
                    owner,
                    spec,
                    entry,
                    action,
                    Some(revision.clone()),
                    recipe,
                    &mut steps_left,
                )?;
                request.operation_id = operation_id;
                let mut reply = if request.steps.is_empty() && action != Action::Apply {
                    Reply::empty(&document_id, &revision)
                } else {
                    execute(request)?
                };
                if reply.ok && action != Action::Validate {
                    reply.plugin = Some(PluginResult {
                        command: format!("{owner}.{}", spec.name),
                        source_revision: revision,
                        data: output,
                    });
                }
                return Ok(reply);
            }
            Response::Error { error } => return Err(error),
            _ => return Err(invalid()),
        }
    }
}

fn request(
    owner: &str,
    spec: &CommandSpec,
    entry: Entry,
    action: Action,
    base: Option<String>,
    recipe: Recipe,
    steps_left: &mut usize,
) -> Result<Request, Failure> {
    if !spec.permits_for(owner, entry, &recipe)
        || action == Action::Query && recipe.steps.iter().any(formo_api::Step::writes)
    {
        return Err(Failure::new(
            "permission",
            "The extension exceeded its declared capabilities.",
        ));
    }
    *steps_left = steps_left.checked_sub(recipe.steps.len()).ok_or_else(|| {
        Failure::new(
            "plugin_budget",
            "Use at most 256 steps across all reads and final edits.",
        )
    })?;
    Ok(Request {
        version: VERSION,
        action,
        base,
        operation_id: None,
        unit: recipe.unit,
        steps: recipe.steps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use formo_api::{Step, Unit};
    use formo_plugin_api::Capability;
    use serde_json::{json, Value};

    #[test]
    #[ignore = "requires FORMO_SOLIDS_WASM"]
    fn cancellation_or_unload_during_an_authorized_read_blocks_resume_and_submit() {
        let reg = crate::Registry::load(&[std::env::var_os("FORMO_SOLIDS_WASM").unwrap().into()])
            .unwrap();
        for failure in ["cancelled", "plugin_unloaded"] {
            let stop = crate::Cancellation::default();
            let Plan::Extension(command) = reg
                .prepare(
                    Entry::Workbench,
                    true,
                    "formo.solid.fill",
                    json!({"action":"apply","base":"rev1","arguments":{"ids":["sheet"]}}),
                )
                .unwrap()
            else {
                panic!()
            };
            let mut count = 0;
            let result = command.run_checked(None, &|| stop.check(), |request| {
                count += 1;
                assert_eq!(request.action, Action::Query);
                if failure == "cancelled" {
                    stop.cancel();
                } else {
                    reg.unload("formo.solid").unwrap();
                }
                let mut reply = Reply::empty("doc", "rev1");
                reply.results.push(formo_api::Outcome::Meshes {
                    definitions: vec![],
                    instances: vec![],
                    attributes: vec![],
                });
                Ok(reply)
            });
            assert!(matches!(result,Err(e) if e.code==failure));
            assert_eq!(count, 1);
        }
    }

    #[test]
    fn compact_skin_pages_charge_only_the_actual_rows() {
        let mut skin = formo_api::SkinDiagnosis {
            edges: usize::MAX,
            faces: usize::MAX,
            ..Default::default()
        };
        assert_eq!(skin_work(&skin), 0);
        skin.boundary = vec![5, 6];
        skin.loose = vec![1];
        skin.non_manifold = vec![2];
        skin.same_direction = vec![3];
        skin.duplicate_faces = vec![4];
        skin.internal_walls = vec![7];
        skin.partitions = vec![8];
        assert_eq!(skin_work(&skin), 8);
        assert_eq!(read_fuel(skin_work(&skin), 7), 7);
    }

    #[test]
    fn compact_properties_charge_rows_and_flags_without_full_geometry() {
        let out = formo_api::Outcome::MeshProperties {
            instances: vec![],
            definitions: vec![formo_api::MeshProperties {
                edge_count: 8192,
                face_count: 2048,
                hidden: vec![2],
                soft: vec![7, 8],
                curved: vec![8],
                attributes: formo_api::MeshAttributes {
                    edges: vec![Default::default()],
                    faces: vec![Default::default()],
                },
            }],
        };
        assert_eq!(result_work(&out), 2 * 8 + 4);
    }

    #[test]
    fn adjacency_only_borrows_for_the_actual_attributes_in_the_snapshot() {
        let page = |attributes| formo_api::Outcome::Adjacency {
            handle: formo_api::MeshHandle {
                path: vec!["root".into(), "part".into()],
                owner: "shape".into(),
                stamp: "v1".into(),
            },
            items: Vec::new(),
            placement: None,
            attributes,
        };
        assert_eq!(result_work(&page(None)), 0);
        let mut table = formo_api::MeshAttributes::default();
        assert_eq!(result_work(&page(Some(table.clone()))), 0);
        table.edges.push(formo_api::EdgeAttributes {
            edge: 8191,
            ..Default::default()
        });
        table.faces.push(formo_api::FaceAttributes {
            face: 500,
            ..Default::default()
        });
        let work = result_work(&page(Some(table)));
        let cap = MAX_READS as u64 * CALL_FUEL;
        assert_eq!(work, 16);
        assert_eq!(read_fuel(work, cap), CALL_FUEL + 16 * 8192);
        assert_eq!(read_fuel(work, CALL_FUEL - 1), CALL_FUEL - 1);
        assert_eq!(read_fuel(work, 0), 0);
    }

    #[test]
    fn reading_more_geometry_cannot_increase_the_total_budget() {
        let cap = MAX_READS as u64 * CALL_FUEL;
        assert_eq!(read_fuel(0, cap), CALL_FUEL);
        assert_eq!(read_fuel(4096, cap), CALL_FUEL + 4096 * 8192);
        assert_eq!(read_fuel(usize::MAX, cap), 3 * CALL_FUEL);
        assert_eq!(read_fuel(4096, 12), 12);
        assert_eq!(read_fuel(1, 0), 0);
        let mut sheet = formo_api::MeshTopology {
            points: vec![[0.; 3]; 57 * 57],
            faces: vec![vec![vec![0, 1, 2, 3]]; 56 * 56],
            ..Default::default()
        };
        assert_eq!(graph_work(&sheet), 4182);
        assert_eq!(read_fuel(graph_work(&sheet), cap), 54258944);
        sheet.faces.clear();
        assert_eq!(graph_work(&sheet), 3249);
        let mut attrs = formo_api::MeshAttributes::default();
        assert_eq!(attribute_work(&attrs), 0);
        attrs.edges.push(Default::default());
        attrs.faces.push(Default::default());
        assert_eq!(attribute_work(&attrs), 16);
        assert_eq!(read_fuel(attribute_work(&attrs), 500), 500);
    }

    fn spec() -> CommandSpec {
        CommandSpec {
            name: "diagnose".into(),
            execution: formo_plugin_api::ExecutionKind::Extension,
            description: "inspect".into(),
            entries: vec![Entry::Workbench],
            permissions: vec![Capability::ModelRead, Capability::ModelWrite],
            input_schema: json!({"type":"object"}),
            output_schema: Some(json!({"type":"object"})),
            tool: None,
        }
    }

    fn command(spec: &CommandSpec) -> (&CommandSpec, &jsonschema::Validator) {
        static OUTPUT: std::sync::LazyLock<jsonschema::Validator> =
            std::sync::LazyLock::new(|| {
                jsonschema::validator_for(&json!({"type":"object"})).unwrap()
            });
        (spec, &OUTPUT)
    }

    fn invocation() -> Invocation {
        Invocation {
            action: Action::Apply,
            base: Some("rev1".into()),
            operation_id: None,
            arguments: json!({}),
        }
    }

    fn recipe() -> Recipe {
        Recipe {
            unit: Unit::M,
            steps: Vec::new(),
        }
    }

    fn read() -> Response {
        Response::Read {
            recipe: recipe(),
            state: Value::Null,
        }
    }

    fn finish(output: Value) -> Response {
        Response::Finish {
            recipe: recipe(),
            output,
        }
    }

    #[test]
    fn multiple_parents_require_extension_opt_in_before_resume_or_write() {
        use formo_api::{Changes, Event, EventOrigin, Outcome, ParentChange};
        use formo_plugin_api::{observer::EventQuery, Extension, ExtensionResult, Next};

        // Ask the SDK for the declaration and send the actual typed callbacks.
        // A hand-built schema would miss a guest that lost its opt-in.
        struct Reader<const MULTI: bool>;
        impl<const MULTI: bool> Extension for Reader<MULTI> {
            type Arguments = EventQuery;
            type State = ();
            type Output = std::collections::BTreeMap<String, usize>;
            const NAME: &'static str = "count";
            const DESCRIPTION: &'static str = "Count changed parents before editing.";
            const ENTRIES: &'static [Entry] = &[Entry::Workbench];
            const PERMISSIONS: &'static [Capability] =
                &[Capability::ModelRead, Capability::ModelWrite];
            const MULTIPLE_PARENT_CHANGES: bool = MULTI;

            fn start(_: Context, args: EventQuery) -> ExtensionResult<Self> {
                Ok(Next::read(vec![args.into_step()], ()))
            }

            fn resume(_: Context, _: (), snapshot: Snapshot) -> ExtensionResult<Self> {
                let [Outcome::Changes { items, .. }] = snapshot.results.as_slice() else {
                    panic!("expected an event page")
                };
                let count = items
                    .iter()
                    .flat_map(|e| e.changes.parent_changes())
                    .count();
                Ok(Next::finish(
                    [("parents".into(), count)].into(),
                    vec![Step::Rectangle {
                        plane: None,
                        alias: None,
                        name: None,
                        origin: [0.; 3],
                        size: [1.; 2],
                    }],
                ))
            }
        }
        fn check<const MULTI: bool>(multiple: bool) {
            let spec = Reader::<MULTI>::spec();
            assert_eq!(
                spec.input_schema.get("x-formo-event-page").cloned(),
                MULTI.then(|| json!(2))
            );
            let mut call = invocation();
            call.arguments = json!({"since":"rev0","limit":16});
            let mut resumed = 0;
            let mut writes = 0;
            let result = run_protocol(
                "a",
                command(&spec),
                Entry::Workbench,
                call,
                None,
                |req| {
                    let mut reply = Reply::empty("doc", "rev1");
                    if req.action == Action::Apply {
                        assert!(matches!(req.steps.as_slice(), [Step::Rectangle { .. }]));
                        writes += 1;
                        return Ok(reply);
                    }
                    assert_eq!(req.action, Action::Query);
                    assert!(matches!(req.steps.as_slice(), [Step::ChangesSince { .. }]));
                    let lift = |id: &str| ParentChange {
                        before: Some(id.into()),
                        after: None,
                        path: vec![],
                        members: vec![format!("{id}-child")],
                        extracted: vec![],
                        joined: vec![],
                    };
                    let mut changes = Changes::default();
                    if multiple {
                        changes.reparentings = vec![lift("A"), lift("B")];
                    } else {
                        changes.reparented = Some(lift("A"));
                    }
                    let event = Event {
                        origin: EventOrigin::Menu,
                        source: Default::default(),
                        action: Action::Apply,
                        replay_of: None,
                        revision: "rev1".into(),
                        changes: changes.into(),
                    };
                    reply.results.push(Outcome::Changes {
                        items: vec![event],
                        next: "rev1".into(),
                        more: false,
                    });
                    Ok(reply)
                },
                |call| match call {
                    Call::Start {
                        context, arguments, ..
                    } => Ok(Reader::<MULTI>::begin(context, arguments)),
                    Call::Resume {
                        context,
                        state,
                        snapshot,
                        ..
                    } => {
                        resumed += 1;
                        Ok(Reader::<MULTI>::advance(context, state, snapshot))
                    }
                    _ => panic!("unexpected callback"),
                },
            );
            if !MULTI && multiple {
                assert_eq!(result.unwrap_err().code, "resync_required");
                assert_eq!((resumed, writes), (0, 0));
            } else {
                let reply = result.unwrap();
                assert!(reply.ok);
                assert_eq!(
                    reply.plugin.unwrap().data["parents"],
                    if multiple { 2 } else { 1 }
                );
                assert_eq!((resumed, writes), (1, 1));
            }
        }
        check::<false>(false);
        check::<false>(true);
        check::<true>(false);
        check::<true>(true);
    }

    #[test]
    fn preflight_never_mutates_even_for_a_writer_and_never_forges_a_grant() {
        let mut left = MAX_STEPS;
        let mut spec = spec();
        let write = || Recipe {
            unit: Unit::M,
            steps: vec![Step::Rectangle {
                plane: None,
                alias: None,
                name: None,
                origin: [0.; 3],
                size: [1.; 2],
            }],
        };
        let denied = run_protocol(
            "a",
            command(&spec),
            Entry::Workbench,
            invocation(),
            None,
            |_| panic!("write during query"),
            |_| {
                Ok(Response::Read {
                    recipe: write(),
                    state: Value::Null,
                })
            },
        )
        .unwrap_err();
        assert_eq!(denied.code, "permission");
        assert_eq!(
            request(
                "a",
                &spec,
                Entry::Mcp,
                Action::Apply,
                None,
                write(),
                &mut left
            )
            .unwrap_err()
            .code,
            "permission"
        );
        spec.permissions.pop();
        assert_eq!(
            request(
                "a",
                &spec,
                Entry::Workbench,
                Action::Preview,
                None,
                write(),
                &mut left
            )
            .unwrap_err()
            .code,
            "permission"
        );
        assert_eq!(left, MAX_STEPS);
        spec.permissions.push(Capability::ModelWrite);
        left = 1;
        request(
            "a",
            &spec,
            Entry::Workbench,
            Action::Apply,
            None,
            write(),
            &mut left,
        )
        .unwrap();
        assert_eq!(
            request(
                "a",
                &spec,
                Entry::Workbench,
                Action::Apply,
                None,
                write(),
                &mut left
            )
            .unwrap_err()
            .code,
            "plugin_budget"
        );
    }

    #[test]
    fn repeated_reads_pin_both_identity_and_revision_and_stop_before_the_write() {
        for (doc, rev, code, count) in [
            ("doc2", "rev1", "conflict", 2),
            ("doc1", "rev2", "conflict", 2),
            ("doc1", "rev1", "plugin_budget", MAX_READS),
        ] {
            let mut reads = 0;
            let err = run_protocol(
                "a",
                command(&spec()),
                Entry::Workbench,
                invocation(),
                None,
                |q| {
                    reads += 1;
                    assert_eq!(q.action, Action::Query);
                    assert_eq!(q.base.as_deref(), Some("rev1"));
                    Ok(if reads == 1 {
                        Reply::empty("doc1", "rev1")
                    } else {
                        Reply::empty(doc, rev)
                    })
                },
                |_| Ok(read()),
            )
            .unwrap_err();
            assert_eq!(reads, count);
            assert_eq!(err.code, code);
        }
    }

    #[test]
    fn invalid_nested_result_blocks_the_whole_edit_recipe() {
        let mut spec = spec();
        spec.output_schema = Some(json!({
            "type":"object","additionalProperties":false,"required":["issues"],
            "properties":{"issues":{"type":"array","items":{"$ref":"#/$defs/Issue"}}},
            "$defs":{"Issue":{"type":"object","required":["edge"],"properties":{"edge":{"type":"integer","minimum":0}}}}
        }));
        let contracts = super::super::Contract::compile(&spec).unwrap();
        let output = contracts.output.as_ref().unwrap();
        for (value, valid) in [
            (json!({"issues":[{"edge":1}]}), true),
            (json!({"issues":[{"edge":-1}]}), false),
            (json!({"issues":[{"edge":"bad"}]}), false),
            (json!({"issues":[],"other":1}), false),
            (json!({}), false),
        ] {
            let mut actions = Vec::new();
            let result = run_protocol(
                "a",
                (&spec, output),
                Entry::Workbench,
                invocation(),
                None,
                |q| {
                    actions.push(q.action);
                    Ok(Reply::empty("doc1", "rev1"))
                },
                |call| {
                    Ok(if matches!(call, Call::Start { .. }) {
                        read()
                    } else {
                        Response::Finish {
                            output: value.clone(),
                            recipe: Recipe {
                                unit: Unit::M,
                                steps: vec![Step::Box {
                                    alias: None,
                                    name: None,
                                    origin: [0.; 3],
                                    size: [1.; 3],
                                }],
                            },
                        }
                    })
                },
            );
            if valid {
                assert_eq!(result.unwrap().plugin.unwrap().data, value);
                assert_eq!(actions, [Action::Query, Action::Apply]);
            } else {
                assert_eq!(result.unwrap_err().code, "plugin_output");
                assert_eq!(actions, [Action::Query]);
            }
        }
    }

    #[test]
    fn malformed_finish_cannot_commit() {
        let no_read = run_protocol(
            "a",
            command(&spec()),
            Entry::Workbench,
            invocation(),
            None,
            |_| panic!("missing read"),
            |_| Ok(finish(json!({}))),
        )
        .unwrap_err();
        assert_eq!(no_read.code, "plugin");
        let result = run_protocol(
            "a",
            command(&spec()),
            Entry::Workbench,
            invocation(),
            None,
            |q| {
                assert_eq!(q.action, Action::Query);
                Ok(Reply::empty("doc1", "rev1"))
            },
            |call| {
                Ok(if matches!(call, Call::Start { .. }) {
                    read()
                } else {
                    finish(json!([]))
                })
            },
        )
        .unwrap_err();
        assert_eq!(result.code, "plugin_output");
    }
}
