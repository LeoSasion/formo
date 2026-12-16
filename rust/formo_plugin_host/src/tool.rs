// SPDX-License-Identifier: GPL-3.0-or-later
//! Stateful input lives in a single host-owned session. A tool can only
//! submit arguments to its own workbench command, with the original base.
use super::{invalid, invoke, Entry, Feedback, PointerPhase, Registry, ToolContext, ToolEvent};
use formo_api::{Failure, Request};
use formo_plugin_api::{
    tool::{ToolInput, ToolOutput},
    Call, Response,
};
use serde_json::{json, Value};

pub enum ToolStep {
    Preview,
    Cancelled,
    Submit { arguments: Value, request: Request },
}

pub struct ToolSession<'a> {
    registry: &'a Registry,
    name: String,
    context: ToolContext,
    writable: bool,
    state: Option<Value>,
    feedback: Feedback,
}

fn closed() -> Failure {
    Failure::new("tool_closed", "Activate the tool again.")
}

fn valid_feedback(feedback: &Feedback) -> bool {
    let valid = |p: &[f64; 3]| p.iter().all(|v| v.is_finite() && v.abs() <= 1e9);
    if feedback.prompt.len() > 512
        || feedback.segments.len() > 2048
        || feedback.handles.len() > 64
        || feedback.snaps.len() > 256
        || !feedback.segments.iter().flatten().all(valid)
    {
        return false;
    }
    for group in [&feedback.handles, &feedback.snaps] {
        let mut ids = std::collections::HashSet::new();
        if group.iter().any(|h| {
            h.id.is_empty()
                || h.id.len() > 128
                || h.id.chars().any(char::is_control)
                || !valid(&h.world)
                || !ids.insert(&h.id)
        }) {
            return false;
        }
    }
    true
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
            registry: self,
            name: name.into(),
            context,
            writable,
            state: None,
            feedback: Feedback::default(),
        };
        let response = session.send(ToolInput::Activate { options })?;
        let ToolOutput::Continue { state, feedback } = response else {
            return Err(invalid());
        };
        session.keep(state, feedback)?;
        Ok(session)
    }
}

impl ToolSession<'_> {
    pub fn feedback(&self) -> &Feedback {
        &self.feedback
    }

    pub fn active(&self) -> bool {
        self.state.is_some()
    }

    fn keep(&mut self, state: Value, feedback: Feedback) -> Result<(), Failure> {
        if !valid_feedback(&feedback) {
            return Err(Failure::new(
                "plugin_output",
                "Invalid tool overlay or handles.",
            ));
        }
        self.state = Some(state);
        self.feedback = feedback;
        Ok(())
    }

    fn send(&self, input: ToolInput) -> Result<ToolOutput, Failure> {
        let (i, j) = self.registry.names[&self.name];
        let guest = &self.registry.guests[i];
        match invoke(
            &guest.module,
            Call::Tool {
                command: guest.manifest.commands[j].name.clone(),
                context: self.context.clone(),
                input,
            },
        )? {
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
        let state = self.state.take().ok_or_else(closed)?;
        self.feedback = Feedback::default();
        if self.context.document_id != current.document_id
            || self.context.revision != current.revision
            || self.context.path != current.path
        {
            return Err(Failure::new(
                "conflict",
                "The tool's document, revision or edit path changed.",
            ));
        }
        self.writable &= writable;
        let ending = matches!(event, ToolEvent::Cancel | ToolEvent::Deactivate);
        let explicit = matches!(
            event,
            ToolEvent::Confirm
                | ToolEvent::Pointer {
                    phase: PointerPhase::Click,
                    ..
                }
        );
        let reply = self.send(ToolInput::Event { state, event });
        if ending {
            // Never allow a last callback to keep state or generate edits.
            return Ok(ToolStep::Cancelled);
        }
        match reply? {
            ToolOutput::Continue { state, feedback } => {
                self.keep(state, feedback)?;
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
                let request = self.registry.plan(
                    Entry::Workbench,
                    self.writable,
                    &self.name,
                    json!({"base":self.context.revision,"action":"apply","arguments":arguments}),
                )?;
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
