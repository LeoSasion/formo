// SPDX-License-Identifier: GPL-3.0-or-later
//! Stateful input lives in a single host-owned session. A tool can only
//! submit arguments to its own workbench command, with the original base.
use super::{
    encode_call, invalid, Entry, Feedback, GuestInstance, PointerPhase, Registry, ToolContext,
    ToolEvent, CALL_FUEL,
};
use formo_api::{Failure, Request};
use formo_plugin_api::{
    tool::{ToolInput, ToolOutput},
    Call, Response,
};
use serde_json::{json, Value};

// Long pointer streams need more than a single command budget. Each
// activation is still finite, including events that do almost no work.
const SESSION_FUEL: u64 = 40_000_000_000;
const MAX_EVENTS: u64 = 65_536;

pub enum ToolStep {
    Preview,
    Cancelled,
    Submit { arguments: Value, request: Request },
}

/// Check the entire binding at a WASM checkpoint. Never retain a dispatch
/// permit while running guest code, so unloading can proceed between slices.
pub(super) struct Binding<'a> {
    registry: &'a Registry,
    name: String,
    pub(super) inputs: Vec<String>,
    control: &'a (dyn Fn() -> Result<(), Failure> + Sync),
}

impl Binding<'_> {
    pub(super) fn check(&self) -> Result<(), Failure> {
        (self.control)()?;
        drop(
            self.registry
                .permit_with_providers(Entry::Workbench, &self.name, &self.inputs)?,
        );
        Ok(())
    }
}

pub struct ToolSession<'a> {
    binding: Binding<'a>,
    context: ToolContext,
    writable: bool,
    instance: Option<GuestInstance>,
    sequence: u64,
    remaining: u64,
    feedback: Feedback,
    providers: Vec<super::provider::Bound>,
}

fn closed() -> Failure {
    Failure::new("tool_closed", "Activate the tool again.")
}

fn valid_feedback(feedback: &Feedback) -> bool {
    let valid = |p: &[f64; 3]| p.iter().all(|v| v.is_finite() && v.abs() <= 1e9);
    feedback.prompt.len() <= 512
        && feedback.segments.len() <= 2048
        && valid_handles(&feedback.handles, 64)
        && valid_handles(&feedback.snaps, 256)
        && feedback.segments.iter().flatten().all(valid)
}

pub(super) fn valid_handles(items: &[super::Handle], limit: usize) -> bool {
    let mut ids = std::collections::HashSet::new();
    items.len() <= limit
        && items.iter().all(|h| {
            !h.id.trim().is_empty()
                && h.id.len() <= 128
                && !h.id.chars().any(char::is_control)
                && h.world.iter().all(|v| v.is_finite() && v.abs() <= 1e9)
                && ids.insert(&h.id)
        })
}

impl Registry {
    /// A session borrows the registry that issued it. It cannot be rebound to
    /// another module or document, or survive the unload of this registry.
    pub fn activate_tool(
        &self,
        name: &str,
        context: ToolContext,
        options: Value,
        writable: bool,
    ) -> Result<ToolSession<'_>, Failure> {
        self.activate_tool_with_providers(name, context, options, writable, vec![])
    }

    pub fn activate_tool_with_providers(
        &self,
        name: &str,
        context: ToolContext,
        options: Value,
        writable: bool,
        bindings: Vec<super::ProviderBinding>,
    ) -> Result<ToolSession<'_>, Failure> {
        self.activate_tool_checked(name, context, options, writable, bindings, &|| Ok(()))
    }

    /// The owning host may stop a worker even during activation, before the
    /// session is returned. Check cancellation and grants only, without
    /// executing guest or model code or holding a lock during callbacks.
    pub fn activate_tool_checked<'a>(
        &'a self,
        name: &str,
        context: ToolContext,
        options: Value,
        writable: bool,
        bindings: Vec<super::ProviderBinding>,
        control: &'a (dyn Fn() -> Result<(), Failure> + Sync),
    ) -> Result<ToolSession<'a>, Failure> {
        control()?;
        if bindings.len() > super::MAX_PROVIDERS {
            return Err(Failure::new(
                "limit",
                "Activate at most four pointer providers.",
            ));
        }
        let unavailable = || Failure::new("plugin_tool", "Select an installed workbench tool.");
        let &(i, j) = self.names.get(name).ok_or_else(unavailable)?;
        let spec = &self.guests[i].manifest.commands[j];
        if spec.execution != formo_plugin_api::ExecutionKind::Tool
            || !spec.entries.contains(&Entry::Workbench)
        {
            return Err(unavailable());
        }
        if !self.guests[i].contracts[j]
            .options
            .as_ref()
            .is_some_and(|schema| schema.is_valid(&options))
        {
            return Err(Failure::new(
                "plugin_arguments",
                "Check the tool options schema.",
            ));
        }
        if context.document_id.is_empty()
            || context.revision.is_empty()
            || context.path.len() > 32
            || context.path.iter().any(|id| id.is_empty())
        {
            return Err(Failure::new(
                "tool_context",
                "Open a versioned model to activate this tool.",
            ));
        }
        let mut session = ToolSession {
            binding: Binding {
                registry: self,
                name: name.into(),
                inputs: bindings.iter().map(|b| b.name.clone()).collect(),
                control,
            },
            context,
            writable,
            instance: None,
            sequence: 0,
            remaining: SESSION_FUEL,
            feedback: Feedback::default(),
            providers: vec![],
        };
        session.binding.check()?;
        for binding in bindings {
            session.providers.push(super::provider::Bound::activate(
                self,
                binding,
                &session.context,
                &mut session.remaining,
                &session.binding,
            )?);
        }
        session.binding.check()?;
        let mut instance = GuestInstance::new(&self.guests[i].module()?, CALL_FUEL)?;
        let response = session.send(&mut instance, ToolInput::Activate { options })?;
        let ToolOutput::Continue { sequence, feedback } = response else {
            return Err(invalid());
        };
        session.keep(instance, sequence, feedback)?;
        Ok(session)
    }
}

impl ToolSession<'_> {
    /// A single path-sensitive contributor requires ordered motion. This is
    /// a scheduling hint only and does not allow dropping clicks or keys.
    pub fn coalesces_moves(&self) -> bool {
        let registry = self.binding.registry;
        let (i, j) = registry.names[&self.binding.name];
        registry.guests[i].manifest.commands[j]
            .tool
            .as_ref()
            .is_some_and(|t| t.coalesce_moves)
            && self.binding.inputs.iter().all(|name| {
                let (i, j) = registry.providers[name];
                registry.guests[i].manifest.providers[j].coalesce_moves
            })
    }

    pub fn feedback(&self) -> &Feedback {
        &self.feedback
    }

    pub fn active(&self) -> bool {
        self.instance.is_some() && self.binding.check().is_ok()
    }

    fn keep(
        &mut self,
        instance: GuestInstance,
        sequence: u64,
        feedback: Feedback,
    ) -> Result<(), Failure> {
        if sequence != self.sequence + 1 || !valid_feedback(&feedback) {
            return Err(Failure::new(
                "plugin_output",
                "Invalid tool overlay or handles.",
            ));
        }
        self.binding.check()?;
        self.instance = Some(instance);
        self.sequence = sequence;
        self.feedback = feedback;
        Ok(())
    }

    fn send(
        &mut self,
        instance: &mut GuestInstance,
        input: ToolInput,
    ) -> Result<ToolOutput, Failure> {
        if self.remaining == 0 || self.sequence > MAX_EVENTS {
            return Err(Failure::new(
                "plugin_budget",
                "The tool session reached its work limit. Activate it again.",
            ));
        }
        let (i, j) = self.binding.registry.names[&self.binding.name];
        let data = encode_call(Call::Tool {
            command: self.binding.registry.guests[i].manifest.commands[j]
                .name
                .clone(),
            context: self.context.clone(),
            input,
        })?;
        let used = instance.exchange_checked(&data, self.remaining.min(CALL_FUEL), &|| {
            self.binding.check()
        })?;
        self.remaining -= used.fuel;
        match used.response {
            Response::Tool { output } => Ok(output),
            Response::Error { error } => Err(error),
            _ => Err(invalid()),
        }
    }

    /// Fail closed on a stale context or a malformed response. Only an
    /// explicit confirmation or primary click can request a transaction.
    pub fn event(
        &mut self,
        current: &ToolContext,
        event: ToolEvent,
        writable: bool,
    ) -> Result<ToolStep, Failure> {
        self.advance(current, event, writable, None::<fn(_) -> _>)
    }

    /// Reuse the projection of the actual input frame, including its clip
    /// and visible rectangle. The projector returns logical viewport pixels.
    pub fn event_projected(
        &mut self,
        current: &ToolContext,
        event: ToolEvent,
        writable: bool,
        project: impl Fn([f64; 3]) -> Option<[f64; 2]>,
    ) -> Result<ToolStep, Failure> {
        self.advance(current, event, writable, Some(project))
    }

    fn advance(
        &mut self,
        current: &ToolContext,
        mut event: ToolEvent,
        writable: bool,
        project: Option<impl Fn([f64; 3]) -> Option<[f64; 2]>>,
    ) -> Result<ToolStep, Failure> {
        // Taking the instance first releases all guest memory on every exit
        // except a verified Continue, even if callers retain this session.
        let mut instance = self.instance.take().ok_or_else(closed)?;
        self.feedback = Feedback::default();
        let mut providers = std::mem::take(&mut self.providers);
        self.binding.check()?;
        if self.context != *current {
            return Err(Failure::new(
                "conflict",
                "The tool's document, revision or edit path changed.",
            ));
        }
        if self.writable && !writable {
            return Err(Failure::new(
                "permission",
                "Tool modeling access was revoked.",
            ));
        }
        if let ToolEvent::Pointer { phase, sample } = &mut event {
            if !providers.is_empty() && project.is_none() {
                return Err(Failure::new(
                    "tool_context",
                    "Pass the current viewport projection.",
                ));
            }
            if !providers.is_empty() || sample.custom_pick.is_some() || sample.custom_snap.is_some()
            {
                super::provider::enrich(
                    current,
                    &self.binding,
                    &mut providers,
                    &mut self.remaining,
                    *phase,
                    sample,
                    &|world| project.as_ref().and_then(|p| p(world)),
                )?;
                self.binding.check()?;
            }
        }
        let ending = matches!(event, ToolEvent::Cancel | ToolEvent::Deactivate);
        let explicit = matches!(
            event,
            ToolEvent::Confirm
                | ToolEvent::Pointer {
                    phase: PointerPhase::Click,
                    ..
                }
        );
        let reply = self.send(
            &mut instance,
            ToolInput::Event {
                sequence: self.sequence,
                event,
            },
        );
        if ending {
            // Never allow a last callback to keep state or generate edits.
            return Ok(ToolStep::Cancelled);
        }
        match reply? {
            ToolOutput::Continue { sequence, feedback } => {
                self.keep(instance, sequence, feedback)?;
                self.providers = providers;
                Ok(ToolStep::Preview)
            }
            ToolOutput::Cancel => Ok(ToolStep::Cancelled),
            ToolOutput::Commit { arguments } => {
                if !explicit {
                    return Err(Failure::new(
                        "permission",
                        "Confirm the tool before submitting a change.",
                    ));
                }
                drop(instance);
                let super::Plan::Model(request) = self.binding.registry.prepare_checked(
                    Entry::Workbench,
                    self.writable,
                    &self.binding.name,
                    json!({"base":self.context.revision,"action":"apply","arguments":arguments}),
                    &|_| self.binding.check(),
                )?
                else {
                    return Err(invalid());
                };
                self.binding.check()?;
                Ok(ToolStep::Submit { arguments, request })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_handles_and_overlay() {
        let mut preview = Feedback::default();
        assert!(valid_feedback(&preview));
        preview.handles.push(crate::Handle {
            id: "start".into(),
            world: [0.; 3],
        });
        preview.handles.push(preview.handles[0].clone());
        assert!(!valid_feedback(&preview));
        preview.handles.pop();
        preview.handles[0].world[1] = f64::INFINITY;
        assert!(!valid_feedback(&preview));
        preview.handles.clear();
        preview.segments = vec![[[0.; 3]; 2]; 2049];
        assert!(!valid_feedback(&preview));
    }
}
