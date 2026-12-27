//! The typed payload of `GlobalEffect`: the buff, aura, curse or other effect a skill's mod
//! belongs to (design note 0022 §2).

// Behaviour reference: CalcActiveSkill.lua calcs.buildActiveSkillModList § global effects
// (lines 1063-1145); CalcPerform.lua calcs.perform § the skill buff loop (lines 2343-2800)
// @ 868135ae

use crate::model::tag::fields::{Misfit, Reader, Writer};
use crate::model::tag::payload::Amount;
use crate::model::{LuaTable, ModValue, TableKey, VarId};

/// A global effect's `effectType`: which branch of PoB's buff loop applies it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EffectType {
    /// `Buff`.
    Buff,
    /// `Guard`.
    Guard,
    /// `Aura`.
    Aura,
    /// `Debuff`.
    Debuff,
    /// `AuraDebuff`.
    AuraDebuff,
    /// `Curse`.
    Curse,
    /// `CurseBuff`.
    CurseBuff,
    /// `Warcry`.
    Warcry,
    /// `Link`.
    Link,
    /// `Global`: no branch applies it.
    Global,
}

impl EffectType {
    /// Every effect type PoB names.
    pub const ALL: [Self; 10] = [
        Self::Buff,
        Self::Guard,
        Self::Aura,
        Self::Debuff,
        Self::AuraDebuff,
        Self::Curse,
        Self::CurseBuff,
        Self::Warcry,
        Self::Link,
        Self::Global,
    ];

    /// The effect type for PoB's string; `None` for any other string.
    #[must_use]
    pub fn from_pob(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.pob_name() == name)
    }

    /// PoB's string.
    #[must_use]
    pub fn pob_name(self) -> &'static str {
        match self {
            Self::Buff => "Buff",
            Self::Guard => "Guard",
            Self::Aura => "Aura",
            Self::Debuff => "Debuff",
            Self::AuraDebuff => "AuraDebuff",
            Self::Curse => "Curse",
            Self::CurseBuff => "CurseBuff",
            Self::Warcry => "Warcry",
            Self::Link => "Link",
            Self::Global => "Global",
        }
    }
}

/// A debuff's stack count: the multiplier `effectStackVar`, capped by `effectStackLimit` or
/// `effectStackLimitVar`.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectStack {
    /// `effectStackVar`.
    pub var: VarId,
    /// `effectStackLimit` or `effectStackLimitVar`.
    pub limit: Option<Amount>,
}

/// `GlobalEffect`: the mod leaves its skill's mod list for the effect `effect_type` and
/// `effect_name` name. `EvalMod` ignores the tag (design note 0022 §2).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlobalEffectTag {
    /// `effectType`; without one the mod stays in the skill mod list.
    pub effect_type: Option<EffectType>,
    /// `effectName`; the skill's name when absent.
    pub effect_name: Option<Box<str>>,
    /// `effectCond`: a condition of the skill mod list the effect needs.
    pub cond: Option<VarId>,
    /// `effectEnemyCond`: a condition of the enemy the effect needs.
    pub enemy_cond: Option<VarId>,
    /// `modCond`: a condition of the skill mod list without which the mod is dropped.
    pub mod_cond: Option<VarId>,
    /// `effectStackVar` and its limit.
    pub stack: Option<EffectStack>,
    /// `allowTotemBuff`: a totem's skill still applies the buff.
    pub allow_totem_buff: bool,
    /// `applyNotPlayer`: the buff skips the player.
    pub apply_not_player: bool,
    /// `applyMinions`: the buff also applies to minions.
    pub apply_minions: bool,
    /// `remnant`: the buff comes from remnants, which may affect allies.
    pub remnant: bool,
}

impl GlobalEffectTag {
    /// The payload from a raw tag's fields; a misfit for an unknown `effectType` or a stack
    /// limit without `effectStackVar`, which keeps the tag raw.
    pub(super) fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        let effect_type = match fields.name("effectType", EffectType::from_pob)? {
            Some(None) => return Err("effectType".into()),
            Some(Some(kind)) => Some(kind),
            None => None,
        };
        let var = fields.name("effectStackVar", VarId::from_pob)?;
        let limit = fields.amount("effectStackLimit", "effectStackLimitVar")?;
        let stack = match (var, limit) {
            (Some(var), limit) => Some(EffectStack { var, limit }),
            (None, Some(_)) => return Err("effectStackLimit".into()),
            (None, None) => None,
        };
        Ok(Self {
            effect_type,
            effect_name: fields.name("effectName", |name| name.into())?,
            cond: fields.name("effectCond", VarId::from_pob)?,
            enemy_cond: fields.name("effectEnemyCond", VarId::from_pob)?,
            mod_cond: fields.name("modCond", VarId::from_pob)?,
            stack,
            allow_totem_buff: fields.switch("allowTotemBuff")?,
            apply_not_player: fields.switch("applyNotPlayer")?,
            apply_minions: fields.switch("applyMinions")?,
            remnant: fields.switch("remnant")?,
        })
    }

    /// The raw tag, with PoB's field names; `read` of it gives `self` back.
    pub(super) fn write(&self) -> LuaTable {
        let mut fields = Writer::new("GlobalEffect");
        fields.name("effectType", self.effect_type.map(EffectType::pob_name));
        fields.name("effectName", self.effect_name.as_deref());
        let name = |var: &Option<VarId>| var.as_ref().map(VarId::pob_name);
        fields.name("effectCond", name(&self.cond));
        fields.name("effectEnemyCond", name(&self.enemy_cond));
        fields.name("modCond", name(&self.mod_cond));
        if let Some(stack) = &self.stack {
            fields.name("effectStackVar", Some(stack.var.pob_name()));
            let limit = stack.limit.as_ref();
            fields.amount("effectStackLimit", "effectStackLimitVar", limit);
        }
        fields.switch("allowTotemBuff", self.allow_totem_buff);
        fields.switch("applyNotPlayer", self.apply_not_player);
        fields.switch("applyMinions", self.apply_minions);
        fields.switch("remnant", self.remnant);
        fields.finish()
    }
}

/// Whether `table`, a raw tag, has PoB's type `GlobalEffect`.
pub(super) fn is_raw_global_effect(table: &LuaTable) -> bool {
    table.get(&TableKey::Str("type".into())) == Some(&ModValue::Str("GlobalEffect".into()))
}

#[cfg(test)]
mod tests {
    use crate::canon;
    use crate::model::{EffectStack, EffectType, Fallback, GlobalEffectTag, Tag, TagKind, VarId};

    fn tag(json: &str) -> Tag {
        Tag::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    #[test]
    fn tag_decode_global_effect_with_every_field_types_it_and_encodes_it_back() {
        let json = r#"{"allowTotemBuff":true,"applyMinions":true,"applyNotPlayer":true,"effectCond":"C","effectEnemyCond":"E","effectName":"N","effectStackLimitVar":"L","effectStackVar":"S","effectType":"AuraDebuff","modCond":"M","remnant":true,"type":"GlobalEffect"}"#;
        let decoded = tag(json);
        let want = GlobalEffectTag {
            effect_type: Some(EffectType::AuraDebuff),
            effect_name: Some("N".into()),
            cond: Some(VarId::from_pob("C")),
            enemy_cond: Some(VarId::from_pob("E")),
            mod_cond: Some(VarId::from_pob("M")),
            stack: Some(EffectStack {
                var: VarId::from_pob("S"),
                limit: Some(crate::model::Amount::Var(VarId::from_pob("L"))),
            }),
            allow_totem_buff: true,
            apply_not_player: true,
            apply_minions: true,
            remnant: true,
        };
        assert_eq!(decoded.kind, TagKind::GlobalEffect(Box::new(want)));
        assert!(decoded.is_global_effect());
        assert_eq!(decoded.encode(), canon::decode(json.as_bytes()).unwrap());
    }

    #[test]
    fn tag_decode_global_effect_that_misfits_stays_raw_and_is_still_a_global_effect() {
        for (json, field) in [
            (
                r#"{"effectType":"Banner","type":"GlobalEffect"}"#,
                "effectType",
            ),
            (
                r#"{"effectStackLimit":2,"type":"GlobalEffect"}"#,
                "effectStackLimit",
            ),
            (
                r#"{"div":5,"effectType":"Warcry","type":"GlobalEffect"}"#,
                "div",
            ),
        ] {
            let decoded = tag(json);
            let TagKind::Unknown(raw) = &decoded.kind else {
                panic!("{json} is typed");
            };
            let shape = Fallback::UnexpectedShape {
                field: field.into(),
            };
            assert_eq!(raw.reason, shape, "{json}");
            assert!(decoded.is_global_effect(), "{json}");
        }
    }

    #[test]
    fn tag_decode_ignore_cond_types_it_and_only_without_fields() {
        let decoded = tag(r#"{"type":"IgnoreCond"}"#);
        assert_eq!(decoded.kind, TagKind::IgnoreCond);
        assert!(!decoded.is_global_effect());
        assert_eq!(
            decoded.encode(),
            canon::decode(br#"{"type":"IgnoreCond"}"#).unwrap()
        );
        let with_field = tag(r#"{"type":"IgnoreCond","var":"X"}"#);
        assert!(matches!(with_field.kind, TagKind::Unknown(_)));
    }
}
