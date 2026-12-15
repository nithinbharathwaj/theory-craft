export const MECHANIC_MESSAGES: ReadonlyMap<string, string> = new Map(
  Object.entries({
    items: "Items aren't calculated yet. Stats ignore your gear.",
    skills: "Skills aren't calculated yet. Stats ignore your skill gems.",
    party: "Party buffs aren't calculated yet. Stats ignore them.",
    "config.options": "Some configuration options aren't calculated yet. Stats ignore them.",
    "defence.energy_shield_to_ward": "Converting energy shield to ward isn't calculated yet.",
    "defence.pool_conversion":
      "Converting between life, mana and energy shield isn't calculated yet.",
    "defence.pool_feedback":
      "Effects that depend on your other life, mana or energy shield totals aren't calculated yet.",
    "defence.recharge_conversion": "Changes to energy shield recharge aren't calculated yet.",
    "defence.reserved_pool_aura": "Auras based on reserved life or mana aren't calculated yet.",
    "defence.resist_conversion": "Converting one resistance to another isn't calculated yet.",
    "defence.skill_reservation": "Reservation by skills isn't calculated yet.",
    "perform.charges_misc_buffs": "Charges and some buffs aren't calculated yet.",
    "perform.main_skill_conditions":
      "Effects that depend on your main skill aren't calculated yet.",
    "perform.shrines": "Shrine effects aren't calculated yet.",
    "skill.embedded_function":
      "Some skill effects that PoB computes with its own code aren't calculated yet.",
    "tree.allocate_from_radius":
      "Allocating passives near keystones without a connection isn't calculated yet.",
    "tree.alternate_class_start":
      "Allocating passives from another class's starting point isn't checked yet, so allocated passives may differ.",
    "tree.cluster_nodes": "Cluster jewel passives aren't calculated yet.",
    "tree.explode": "Passives that make enemies explode aren't calculated yet.",
    "tree.gapped_tags": "Some passive modifiers aren't limited to their weapon set yet.",
    "tree.granted_skills": "Skills granted by passives aren't calculated yet.",
    "tree.keystones": "Keystone effects aren't calculated yet.",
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
