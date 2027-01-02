export const MECHANIC_MESSAGES: ReadonlyMap<string, string> = new Map(
  Object.entries({
    skills: "Skills aren't calculated yet. Stats ignore your skill gems.",
    party: "Party buffs aren't calculated yet. Stats ignore them.",
    "config.options": "Some configuration options aren't calculated yet. Stats ignore them.",
    "defence.ally_block": "Block chances shared with an ally aren't calculated yet.",
    "defence.ally_order":
      "Damage taken by more than one ally before you isn't calculated in the game's order yet.",
    "defence.energy_shield_to_ward": "Converting energy shield to ward isn't calculated yet.",
    "defence.pool_conversion":
      "Converting between life, mana and energy shield isn't calculated yet.",
    "defence.pool_feedback":
      "Effects that depend on your other life, mana or energy shield totals aren't calculated yet.",
    "defence.recharge_conversion": "Changes to energy shield recharge aren't calculated yet.",
    "defence.recoup": "Recoup and its net recovery over time aren't calculated yet.",
    "defence.reserved_pool_aura": "Auras based on reserved life or mana aren't calculated yet.",
    "defence.resist_conversion": "Converting one resistance to another isn't calculated yet.",
    "defence.skill_reservation": "Reservation by skills isn't calculated yet.",
    "fulldps.ailments": "Ailment and damage over time DPS isn't counted in Full DPS yet.",
    "fulldps.living_lightning":
      "Living Lightning bolts aren't counted in Full DPS yet, as their triggers aren't calculated.",
    "fulldps.minion": "Minion damage isn't counted in Full DPS yet.",
    "items.condition_search":
      "Modifiers that depend on which modifiers your equipped items have aren't calculated yet.",
    "items.disablers": "Items that disable other item slots aren't calculated yet.",
    "items.explode": "Items that make enemies explode aren't calculated yet.",
    "items.extra_slots":
      "Items in the third ring slot and Prospero's Coin slots aren't calculated yet.",
    "items.flasks": "Flasks and charms aren't calculated yet.",
    "items.jewels": "Jewels aren't calculated yet.",
    "items.mod_range":
      "Some saved item modifier rolls differ from the item text, so item stats may differ.",
    "items.rejected": "Some items couldn't be read, so they're ignored.",
    "items.slot_weapon_data": "Weapon modifiers that apply in only one hand aren't calculated yet.",
    "items.special_uniques": "Some uniques with special handling aren't calculated yet.",
    "items.ties":
      "Some item modifiers match more than one game modifier, so item stats may differ.",
    "items.tree_effects":
      "Passives that change which items you can equip or how they apply aren't calculated yet.",
    "items.weapon_accuracy": "Conditional accuracy on weapons isn't calculated yet.",
    "offence.ancestral_boost":
      "Fist of War, Ancestral Call and other Ancestral Boost effects aren't calculated yet.",
    "offence.armour_break_below_zero":
      "Breaking enemy armour below zero to its lowest value isn't calculated yet.",
    "offence.corpse_explosion": "Corpse and enemy explosion damage isn't calculated yet.",
    "offence.detonation_limit":
      "The hit rate of skills limited by how many of their patches can detonate at once isn't calculated yet.",
    "offence.disabled_skill": "Disabled skills aren't calculated yet.",
    "offence.error":
      "The skill's damage couldn't be calculated, so its offence results are left out.",
    "offence.minion_data": "Minion limits and permanent minion durations aren't calculated yet.",
    "offence.per_second_cost_rate":
      "Costs per second of traps, mines, totems and fully unleashed seals aren't calculated yet.",
    "offence.pvp": "PvP damage scaling isn't calculated yet.",
    "offence.skill_mod_conversion":
      "Some effects that convert or add to a skill's modifiers aren't calculated yet.",
    "offence.skill_type_stats":
      "Stats of traps, mines, totems, brands, warcries, corpses, remnants and hazards aren't calculated yet.",
    "offence.warcries": "Warcry and exert effects on your attacks aren't calculated yet.",
    "perform.charges_misc_buffs": "Charges and some buffs aren't calculated yet.",
    "perform.exposure": "Exposure applied to enemies isn't calculated yet.",
    "perform.keystones_legacy": "Keystones from legacy passive trees aren't calculated yet.",
    "perform.main_skill_conditions":
      "Effects that depend on your main skill aren't calculated yet.",
    "perform.shrines": "Shrine effects aren't calculated yet.",
    "skill.embedded_function":
      "Some skill effects that PoB computes with its own code aren't calculated yet.",
    "skills.buffs": "Buffs, auras and other global effects that skills grant aren't applied yet.",
    "skills.empower": "Effects added to empowered skills aren't calculated yet.",
    "skills.energy_blade": "Energy Blade isn't calculated yet.",
    "skills.explode": "Skills that make enemies explode aren't calculated yet.",
    "skills.facebreaker_damage":
      "Unarmed attacks that use your gloves' damage aren't calculated yet.",
    "skills.gem_level": "Gem levels outside the game data's range aren't calculated yet.",
    "skills.gem_name": "Gems saved only by name aren't recognised yet, so they're ignored.",
    "skills.gem_property": "Some effects that change gem levels or quality aren't calculated yet.",
    "skills.gem_quality":
      "Copies of a support gem at the same level can't be compared yet when one has no quality.",
    "skills.gem_variant":
      "Some gems with more than one version can't be told apart yet, so they're ignored.",
    "skills.granted_unknown":
      "Some skills granted by passives aren't in the game data yet, so they're ignored.",
    "skills.hollow_palm_damage":
      "Hollow Palm Technique's added physical damage isn't calculated yet.",
    "skills.instance_stats": "Some skill gem stats can't be worked out yet, so they're ignored.",
    "skills.item_granted": "Skills granted by items aren't calculated yet.",
    "skills.legacy_default_attack":
      "Older builds that saved a weapon's default attack twice aren't merged yet.",
    "skills.minion_buff_name":
      "Buffs named after the minion a skill creates aren't calculated yet.",
    "skills.minion_list": "Spectre and Companion minions aren't calculated yet.",
    "skills.skill_data": "Some skill data set by modifiers isn't calculated yet, so it's ignored.",
    "skills.skill_data_entry": "Some skill data modifiers can't be read yet, so they're ignored.",
    "skills.stat_set_write_order":
      "Some skills set one value from two gem stats, which gives results that change between Path of Building runs, so it may differ.",
    "skills.stat_map":
      "Some skill gem stats can't be turned into modifiers yet, so they're ignored.",
    "skills.support_contexts":
      "Supports that only apply to some of a gem's skills aren't fully calculated yet.",
    "skills.support_effects": "Support gems that support each other aren't calculated yet.",
    "skills.supported_gem_property":
      "Supports that change the level or quality of the gems they support aren't calculated yet.",
    "skills.thorns": "Skills that deal thorns damage aren't calculated yet.",
    "skills.totem_base": "Totem skills aren't calculated yet.",
    "skills.weapon_flag": "Some weapon types aren't recognised for attacks yet.",
    "skills.weapon_set_contexts": "Skills used with your other weapon set aren't calculated yet.",
    "tree.allocate_from_radius":
      "Allocating passives near keystones without a connection isn't calculated yet.",
    "tree.alternate_class_start":
      "Allocating passives from another class's starting point isn't checked yet, so allocated passives may differ.",
    "tree.cluster_nodes": "Cluster jewel passives aren't calculated yet.",
    "tree.explode": "Passives that make enemies explode aren't calculated yet.",
    "tree.gapped_tags": "Some passive modifiers aren't limited to their weapon set yet.",
    "tree.granted_nodes": "Passives allocated by items or other effects aren't calculated yet.",
    "tree.node_effects": "Passives that change other passives' effects aren't calculated yet.",
    "tree.small_passive_effect": "Increased effect of small passives isn't calculated yet.",
    "tree.unlock_constraint":
      "Some passive tree connections aren't checked yet, so allocated passives may differ.",
    "tree.weapon_sets": "Weapon set passives aren't calculated yet.",
  }),
);

export const UNKNOWN_MECHANIC = "This build uses a mechanic that isn't calculated yet.";

export function mechanicMessage(mechanic: string): string {
  return MECHANIC_MESSAGES.get(mechanic) ?? UNKNOWN_MECHANIC;
}
