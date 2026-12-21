// SPDX-License-Identifier: GPL-3.0-or-later
//! A separately granted, read-only pointer callback. Provider suggestions
//! cannot create an object hit or enter a command route.
use super::{
    conflict, duplicate, encode_call, invalid, schema, Call, DispatchPermit, Entry, ExecutionKind,
    Failure, Feature, Guest, GuestInstance, Pointer, PointerPhase, Registry, Response, Suggestion,
    ToolContext, CALL_FUEL,
};
use formo_plugin_api::{
    provider::{Candidates, ProviderInput, ProviderSpec, PROVIDER_VERSION},
    tool::{Handle, Point},
};
use serde::Deserialize;
use serde_json::Value;

pub const MAX_PROVIDERS: usize = 4;
const MAX_CANDIDATES: usize = 64;
const HIT_RADIUS: f64 = 8.;

#[derive(Clone, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct ProviderBinding {
    pub name: String,
    pub features: Vec<Feature>,
    pub options: Value,
}

fn unavailable() -> Failure {
    Failure::new(
        "plugin_provider",
        "Select an installed pointer provider and its declared features.",
    )
}

pub(super) fn validate(spec: &ProviderSpec) -> Result<(), Failure> {
    if spec.provider_version != PROVIDER_VERSION {
        return Err(Failure::new(
            "plugin_version",
            "Unsupported pointer provider version.",
        ));
    }
    if spec.entry != Entry::Workbench
        || !formo_api::valid_plugin_name(&spec.name)
        || spec.description.trim().is_empty()
        || spec.description.len() > 512
        || spec.features.is_empty()
        || duplicate(&spec.features)
        || spec.options["type"] != "object"
    {
        return Err(invalid());
    }
    Ok(())
}

impl Registry {
    pub(super) fn register_providers(&mut self, guest: &mut Guest) -> Result<(), Failure> {
        // Commands are registered first. Check both orders across modules.
        if self
            .providers
            .keys()
            .any(|name| self.names.contains_key(name))
        {
            return Err(conflict());
        }
        for (j, spec) in guest.manifest.providers.iter().enumerate() {
            let name = format!("{}.{}", guest.manifest.id, spec.name);
            if self.names.contains_key(&name)
                || self
                    .providers
                    .insert(name, (self.guests.len(), j))
                    .is_some()
            {
                return Err(conflict());
            }
            guest.provider_options.push(schema::compile(&spec.options)?);
        }
        Ok(())
    }

    pub fn pointer_providers(&self, entry: Entry) -> impl Iterator<Item = ProviderSpec> + '_ {
        self.providers.iter().filter_map(move |(name, &(i, j))| {
            let guest = &self.guests[i];
            let spec = &guest.manifest.providers[j];
            if spec.entry != entry {
                return None;
            }
            drop(guest.require_loaded().ok()?);
            Some(ProviderSpec {
                name: name.clone(),
                ..spec.clone()
            })
        })
    }

    /// Check every contributor again before sending a queued confirmation.
    /// Never recursively acquire a module's read lock, including when the
    /// provider and the tool come from one file.
    pub fn permit_with_providers(
        &self,
        entry: Entry,
        name: &str,
        inputs: &[String],
    ) -> Result<DispatchPermit<'_>, Failure> {
        let &(i, j) = self
            .names
            .get(name)
            .filter(|&&(i, j)| self.guests[i].manifest.commands[j].entries.contains(&entry))
            .ok_or_else(|| Failure::new("plugin_command", "Command unavailable for this entry."))?;
        if !inputs.is_empty()
            && (entry != Entry::Workbench
                || self.guests[i].manifest.commands[j].execution != ExecutionKind::Tool
                || inputs.len() > MAX_PROVIDERS
                || duplicate(inputs))
        {
            return Err(unavailable());
        }
        let mut ids = Vec::with_capacity(inputs.len());
        for input in inputs {
            let &(module, _) = self.providers.get(input).ok_or_else(unavailable)?;
            if module != i && !ids.contains(&module) {
                ids.push(module);
            }
        }
        Ok(DispatchPermit {
            command: &self.guests[i].manifest.commands[j],
            _loaded: self.guests[i].require_loaded()?,
            _inputs: ids
                .into_iter()
                .map(|id| self.guests[id].require_loaded())
                .collect::<Result<_, _>>()?,
        })
    }
}

pub(super) struct Bound {
    name: String,
    features: Vec<Feature>,
    instance: GuestInstance,
    sequence: u64,
}

impl Bound {
    pub(super) fn activate(
        registry: &Registry,
        binding: ProviderBinding,
        context: &ToolContext,
        fuel: &mut u64,
        tool: &super::tool::Binding<'_>,
    ) -> Result<Self, Failure> {
        let &(i, j) = registry
            .providers
            .get(&binding.name)
            .ok_or_else(unavailable)?;
        let guest = &registry.guests[i];
        let spec = &guest.manifest.providers[j];
        if binding.features.is_empty()
            || duplicate(&binding.features)
            || binding.features.iter().any(|f| !spec.features.contains(f))
        {
            return Err(unavailable());
        }
        if !guest.provider_options[j].is_valid(&binding.options) {
            return Err(Failure::new(
                "plugin_arguments",
                "Check the pointer provider options schema.",
            ));
        }
        tool.check()?;
        let mut bound = Self {
            name: spec.name.clone(),
            features: binding.features.clone(),
            instance: GuestInstance::new(&guest.module()?, CALL_FUEL)?,
            sequence: 0,
        };
        let reply = bound.send(
            context,
            ProviderInput::Activate {
                options: binding.options,
                features: binding.features,
            },
            fuel,
            tool,
        )?;
        if reply != Candidates::default() {
            return Err(invalid());
        }
        Ok(bound)
    }

    fn send(
        &mut self,
        context: &ToolContext,
        input: ProviderInput,
        fuel: &mut u64,
        tool: &super::tool::Binding<'_>,
    ) -> Result<Candidates, Failure> {
        if *fuel == 0 {
            return Err(Failure::new(
                "plugin_budget",
                "The pointer session reached its work limit.",
            ));
        }
        let data = encode_call(Call::Provider {
            name: self.name.clone(),
            context: context.clone(),
            input,
        })?;
        let result = self
            .instance
            .exchange_checked(&data, CALL_FUEL.min(*fuel), &|| tool.check())?;
        *fuel -= result.fuel;
        match result.response {
            Response::Provider { output } if output.sequence == self.sequence + 1 => {
                self.sequence = output.sequence;
                Ok(output.candidates)
            }
            Response::Error { error } => Err(error),
            _ => Err(invalid()),
        }
    }
}

#[derive(Default)]
struct Nearest(Option<(f64, Suggestion)>);

impl Nearest {
    fn offer(
        &mut self,
        provider: &str,
        granted: bool,
        items: Vec<Handle>,
        screen: [f64; 2],
        project: &impl Fn(Point) -> Option<[f64; 2]>,
    ) -> Result<(), Failure> {
        if !granted && !items.is_empty() {
            return Err(Failure::new(
                "permission",
                "An ungranted pointer feature returned data.",
            ));
        }
        if !super::tool::valid_handles(&items, MAX_CANDIDATES) {
            return Err(Failure::new(
                "plugin_output",
                "Invalid pointer provider candidates.",
            ));
        }
        for item in items {
            let Some([x, y]) = project(item.world) else {
                continue;
            };
            let distance = (screen[0] - x).hypot(screen[1] - y);
            if distance < HIT_RADIUS && self.0.as_ref().is_none_or(|(best, _)| distance < *best) {
                self.0 = Some((
                    distance,
                    Suggestion {
                        provider: provider.to_owned(),
                        id: item.id,
                        world: item.world,
                    },
                ));
            }
        }
        Ok(())
    }
}

pub(super) fn enrich(
    context: &ToolContext,
    tool: &super::tool::Binding<'_>,
    providers: &mut [Bound],
    fuel: &mut u64,
    phase: PointerPhase,
    sample: &mut Pointer,
    project: &impl Fn(Point) -> Option<[f64; 2]>,
) -> Result<(), Failure> {
    if sample.custom_pick.is_some() || sample.custom_snap.is_some() {
        return Err(Failure::new(
            "permission",
            "Only the host may bind provider results.",
        ));
    }
    if sample.handle.is_some() {
        return Ok(());
    }
    let (mut pick, mut snap) = (Nearest::default(), Nearest::default());
    for (name, provider) in tool.inputs.iter().zip(providers) {
        // All providers see exactly the original sample, never prior results.
        let input = ProviderInput::Sample {
            sequence: provider.sequence,
            phase,
            pointer: Box::new(sample.clone()),
        };
        let out = provider.send(context, input, fuel, tool)?;
        pick.offer(
            name,
            provider.features.contains(&Feature::Pick),
            out.picks,
            sample.screen,
            project,
        )?;
        snap.offer(
            name,
            provider.features.contains(&Feature::Snap),
            out.snaps,
            sample.screen,
            project,
        )?;
    }
    sample.custom_pick = pick.0.map(|(_, hit)| hit);
    sample.custom_snap = snap.0.map(|(_, hit)| hit);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reject_unknown_provider_capabilities_versions_and_non_desktop_routes() {
        let fields = json!({"name":"grid","description":"survey","features":["pick","snap"],
            "options":{"type":"object"},"entry":"workbench","access":"pointer_read","provider_version":1});
        let mut spec: ProviderSpec = serde_json::from_value(fields.clone()).unwrap();
        assert!(!spec.coalesce_moves);
        validate(&spec).unwrap();
        spec.provider_version = 2;
        assert_eq!(validate(&spec).unwrap_err().code, "plugin_version");
        for (key, value) in [
            ("access", json!("model_write")),
            ("coalesce_moves", json!(1)),
            ("features", json!(["write"])),
            ("entry", json!("cli")),
            ("features", json!([])),
            ("features", json!(["pick", "pick"])),
        ] {
            let mut bad = fields.clone();
            bad[key] = value;
            assert!(
                !serde_json::from_value::<ProviderSpec>(bad).is_ok_and(|p| validate(&p).is_ok())
            );
        }
    }

    #[test]
    fn forbid_invalid_and_ungranted_points_and_choose_a_stable_pixel_winner() {
        let mut nearest = Nearest::default();
        let dot = |x| Handle {
            id: "origin".into(),
            world: [x, 0., 0.],
        };
        let project = |p: Point| (p[0] >= 0.).then_some([p[0], 0.]);
        let mut send = |name, grant, items| nearest.offer(name, grant, items, [0., 0.], &project);
        assert_eq!(
            send("a", false, vec![dot(0.)]).unwrap_err().code,
            "permission"
        );
        for bad in [
            vec![dot(0.); 65],
            vec![dot(1.), dot(2.)],
            vec![dot(f64::NAN)],
            vec![dot(2e9)],
        ] {
            assert_eq!(send("a", true, bad).unwrap_err().code, "plugin_output");
        }
        send("behind", true, vec![dot(-0.5)]).unwrap();
        send("boundary", true, vec![dot(8.)]).unwrap();
        assert!(nearest.0.is_none());
        for (name, distance) in [("a", 7.), ("b", 2.), ("c", 2.)] {
            nearest
                .offer(name, true, vec![dot(distance)], [0., 0.], &project)
                .unwrap();
        }
        assert_eq!(nearest.0.unwrap().1.provider, "b");
    }
}
