// Behaviour reference: Modules/ModParser.lua parseMod, the value logic per form
// (lines 6795-6992) @ 868135ae

use tc_core::ParseResult;
use tc_data::Form;

use crate::pipeline::Scanned;

/// The answer the form's value logic and assembly give for what the scans found; `None` while
/// the form is not implemented.
pub(crate) fn apply(scanned: &Scanned<'_>) -> Option<ParseResult> {
    match scanned.form {
        Form::Base
        | Form::BaseCost
        | Form::Chance
        | Form::Degen
        | Form::DegenFlat
        | Form::DegenPercent
        | Form::Dmg
        | Form::DmgAttacks
        | Form::DmgBoth
        | Form::DmgSpells
        | Form::DmgThorns
        | Form::DmgThornsBase
        | Form::DmgThornsLife
        | Form::Doubled
        | Form::Flag
        | Form::Gain
        | Form::Grants
        | Form::GrantsGlobal
        | Form::Immune
        | Form::Inc
        | Form::Less
        | Form::Lose
        | Form::More
        | Form::Override
        | Form::Pen
        | Form::Red
        | Form::RegenFlat
        | Form::RegenPercent
        | Form::Removes
        | Form::TotalCost => None,
    }
}
