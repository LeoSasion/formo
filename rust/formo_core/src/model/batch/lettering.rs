// SPDX-License-Identifier: GPL-3.0-or-later
use super::{fail, placed, Batch, Creation, Host, Orientation, Outcome, Point, Result};
use crate::model::{hierarchy::Container, text3d, topology};
use formo_api::{MemberChange, Target, TextGlyph, TextSettings};

impl<H: Host> Batch<'_, H> {
    pub(super) fn solid_text(
        &mut self,
        mut settings: TextSettings,
        glyphs: Vec<TextGlyph>,
        origin: Point,
        normal: Option<Point>,
        replace: Option<String>,
    ) -> Result<Outcome> {
        self.require_default_layer()?;
        settings.height *= self.scale;
        settings.thickness *= self.scale;
        let label = settings.text.chars().take(24).collect::<String>();
        let mut before = None;
        let mut parent = if let Some(id) = replace.as_ref() {
            let obj = self.writable(Target::Id { id: id.clone() })?;
            let existing = self.host.lettering(id)?;
            let previous = &existing
                .container
                .as_ref()
                .unwrap()
                .text
                .as_ref()
                .unwrap()
                .settings;
            if previous == &settings {
                return fail("unchanged", "The text settings have not changed.");
            }
            if normal.is_some() || origin != [0.; 3] {
                return fail("placement", "Keep the original text placement.");
            }
            let mut next = obj.clone();
            before = Some(obj.clone());
            if obj.name == previous.text.chars().take(24).collect::<String>() {
                next.name = super::name(label)?;
            }
            self.patch.group_change = Some(MemberChange {
                path: vec![id.clone()],
                removed: existing
                    .children()
                    .iter()
                    .map(|c| c.object.id.clone())
                    .collect(),
                ..Default::default()
            });
            next
        } else {
            let id = self.new_root_id(None)?;
            let mut root = self.placement_record(id, Some(label), origin, "", None)?;
            Orientation::from_rows(text3d::frame(normal)?).write(&mut root);
            root
        };
        let mut children = Vec::new();
        let mut letters = Vec::new();
        for (name, mesh) in text3d::letters(&settings, &glyphs)? {
            self.control.check()?;
            self.charge_copies(&mesh.local(), 1)?;
            let id = self.child_id()?;
            let id = if self.dry_run {
                format!("{id:0>32}")
            } else {
                id
            };
            let mut object =
                self.placement_record(id.clone(), Some(name.clone()), [0.; 3], "", None)?;
            object.layer = None;
            placed(
                mesh.extent(),
                parent.translation.unwrap(),
                Orientation::from(&parent),
            )?;
            let stamp = topology::Snapshot::new(&mesh)?.stamp();
            letters.push((id, name, stamp));
            children.push(Creation {
                object,
                mesh: Some(mesh),
                container: None,
            });
        }
        parent.child_count = children.len();
        let container = Some(Box::new(Container {
            source: None,
            children,
            terrain: None,
            text: Some(text3d::Record { settings, letters }),
        }));
        if let Some(before) = before {
            self.patch.group_change.as_mut().unwrap().created = container
                .as_ref()
                .unwrap()
                .children
                .iter()
                .map(|c| c.object.id.clone())
                .collect();
            self.patch.replaced_group = container;
            self.update(before, parent.clone(), false);
            return Ok(Outcome::Object { object: parent });
        }
        Ok(self
            .add_root(Creation {
                object: parent,
                mesh: None,
                container,
            })
            .outcome())
    }
}
