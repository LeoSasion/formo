// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared transport for desktop callbacks. Model reads and writes are
//! deliberately absent here. Topic and lifetime checks stay with the owner.
use super::{
    encode_call, invalid, Call, Cancellation, Entry, ExecutionKind, Failure, Guest, GuestInstance,
    Registry, Response, ABI_VERSION, CALL_FUEL,
};
use serde_json::{json, Value};

pub(super) fn denied() -> Failure {
    Failure::new(
        "permission",
        "The live subscription or requested fields are not authorized.",
    )
}

pub(super) struct Callback<'a> {
    guest: &'a Guest,
    command: usize,
    instance: GuestInstance,
    stop: Cancellation,
}

impl Registry {
    pub(super) fn desktop_observers(
        &self,
        entry: Entry,
        kind: ExecutionKind,
        protocol: &'static str,
        version: u32,
    ) -> impl Iterator<Item = Value> + '_ {
        self.commands(entry)
            .filter(move |(_, spec)| spec.execution == kind)
            .map(move |(name, spec)| {
                json!({
                    "name":name,"description":spec.description,"inputSchema":spec.input_schema,
                    "outputSchema":spec.output_schema,
                    "_meta":{"formo/execution":spec.execution,"formo/permissions":spec.permissions,
                    "formo/abi":ABI_VERSION,(protocol):version,"formo/entries":spec.entries}
                })
            })
    }

    pub(super) fn callback(
        &self,
        entry: Entry,
        name: &str,
        kind: ExecutionKind,
    ) -> Result<Callback<'_>, Failure> {
        let &(i, command) = self.names.get(name).ok_or_else(denied)?;
        let guest = &self.guests[i];
        let spec = &guest.manifest.commands[command];
        if spec.execution != kind || !spec.entries.contains(&entry) || !kind.is_desktop_observer() {
            return Err(denied());
        }
        let instance = GuestInstance::new(&guest.module()?, CALL_FUEL)?;
        drop(guest.require_loaded()?);
        Ok(Callback {
            guest,
            command,
            instance,
            stop: Cancellation::default(),
        })
    }
}

impl Callback<'_> {
    pub(super) fn cancellation(&self) -> Cancellation {
        self.stop.clone()
    }

    pub(super) fn check(&self) -> Result<(), Failure> {
        self.stop.check()?;
        drop(self.guest.require_loaded()?);
        Ok(())
    }

    pub(super) fn notify(&mut self, call: impl FnOnce(String) -> Call) -> Result<Value, Failure> {
        let command = self.guest.manifest.commands[self.command].name.clone();
        let bytes = encode_call(call(command))?;
        self.check()?;
        let response = self
            .instance
            .exchange_checked(&bytes, CALL_FUEL, &|| {
                self.stop.check()?;
                drop(self.guest.require_loaded()?);
                Ok(())
            })?
            .response;
        self.check()?;
        let schema = self.guest.contracts[self.command]
            .output
            .as_ref()
            .ok_or_else(invalid)?;
        let output = match response {
            Response::Notification { output }
                if formo_api::json_byte_len(&output).is_ok_and(|n| n <= 16 * 1024)
                    && schema.is_valid(&output) =>
            {
                output
            }
            Response::Notification { .. } => {
                return Err(Failure::new(
                    "plugin_output",
                    "Invalid or oversized desktop notification.",
                ))
            }
            Response::Error { error } => return Err(error),
            _ => return Err(denied()),
        };
        self.check()?;
        Ok(output)
    }
}

impl Drop for Callback<'_> {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}
