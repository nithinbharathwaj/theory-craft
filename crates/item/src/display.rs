//! The skill an item's implicit line shows, which the item's mods leave out.

// Behaviour reference: src/Modules/ItemTools.lua itemLib.getImplicitDisplaySkill (lines 35-43),
// src/Classes/Item.lua ItemClass:BuildModList (lines 3075-3080) @ 60e8e7c4

use tc_data::SkillDisplay;

use crate::model::{Item, LineFlag, ModLine, Section};

impl Item {
    /// `getImplicitDisplaySkill`: the skill of `displays` that the first included implicit line
    /// with one shows on an item of type `item_type`, and whether that line is disabled.
    #[must_use]
    pub fn implicit_display<'d>(
        &self,
        displays: &'d [SkillDisplay],
        item_type: &str,
    ) -> Option<(&'d SkillDisplay, bool)> {
        implicit_display(&self.lines, displays, item_type)
    }
}

fn implicit_display<'d>(
    lines: &[ModLine],
    displays: &'d [SkillDisplay],
    item_type: &str,
) -> Option<(&'d SkillDisplay, bool)> {
    lines
        .iter()
        .filter(|line| line.section == Section::Implicit)
        .find_map(|line| {
            let display = display_of(line, displays, item_type)?;
            line.active
                .then(|| (display, line.flags.contains(&LineFlag::Disabled)))
        })
}

fn display_of<'d>(
    line: &ModLine,
    displays: &'d [SkillDisplay],
    item_type: &str,
) -> Option<&'d SkillDisplay> {
    SkillDisplay::find(displays, item_type, &line.text.to_ascii_lowercase())
}

/// Leaves the implicit lines that show the item's implicit display skill out of its mods.
pub(crate) fn hide_implicit_display(
    lines: &mut [ModLine],
    displays: &[SkillDisplay],
    item_type: &str,
) {
    let Some((shown, _)) = implicit_display(lines, displays, item_type) else {
        return;
    };
    for line in lines
        .iter_mut()
        .filter(|line| line.section == Section::Implicit)
    {
        if display_of(line, displays, item_type).is_some_and(|d| std::ptr::eq(d, shown)) {
            line.copies = 0;
        }
    }
}
