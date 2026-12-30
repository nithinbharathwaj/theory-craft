// Behaviour reference: CalcPerform.lua calcs.perform § curse limits and slots
// (lines 3252-3337) @ 868135ae

use super::Curse;

#[derive(Clone, Copy, Debug)]
pub(super) struct Limits {
    pub(super) curses: f64,
    pub(super) marks: f64,
    pub(super) socketed: f64,
}

#[derive(Debug, PartialEq)]
pub(super) struct Slots {
    pub(super) order: Vec<usize>,
    pub(super) needs_priority: bool,
    pub(super) ally_order: bool,
}

enum Fit {
    Empty,
    Nowhere,
    ByPriority,
}

pub(super) fn fill(curses: &[Curse], limits: Limits, skipped: &[Box<str>]) -> Slots {
    let mut needs_priority = false;
    let (mut curse_slots, mut mark_slots) = (Vec::new(), Vec::new());
    let (mut ally_curses, mut ally_marks) = (AllyFits::default(), AllyFits::default());
    for (at, curse) in curses.iter().enumerate() {
        if curse.ignores_limit || curse.socketed_limit || skipped.contains(&curse.name) {
            continue;
        }
        let (slots, limit) = if curse.mark {
            (&mut mark_slots, limits.marks)
        } else {
            (&mut curse_slots, limits.curses)
        };
        if curse.ally {
            let fits = if curse.mark {
                &mut ally_marks
            } else {
                &mut ally_curses
            };
            match ally_fit(curses, slots, curse, limit) {
                AllyFit::Empty => {
                    slots.push(at);
                    fits.slotted = true;
                }
                AllyFit::Taken => {}
                AllyFit::Full => fits.left_out = true,
            }
            continue;
        }
        match fit(curses, slots, curse, limit) {
            Fit::Empty => slots.push(at),
            Fit::Nowhere => {}
            Fit::ByPriority => needs_priority = true,
        }
    }
    let ally_order = [ally_curses, ally_marks]
        .iter()
        .any(|fits| fits.slotted && fits.left_out);
    let mut order = curse_slots;
    order.append(&mut mark_slots);
    for (at, curse) in curses.iter().enumerate() {
        if curse.ignores_limit {
            match holder(curses, &order, curse) {
                Some(held) => needs_priority |= held != at,
                None => order.push(at),
            }
        }
        if curse.socketed_limit {
            match holder(curses, &order, curse) {
                Some(held) => needs_priority |= held != at,
                None if below(order.len(), limits.socketed) => order.push(at),
                None => {}
            }
        }
    }
    Slots {
        order,
        needs_priority,
        ally_order,
    }
}

/// Whether an ally's curse of one kind took a slot, and whether one was left out for lack of
/// slots: then which take the slots follows PoB's `pairs` order.
#[derive(Clone, Copy, Default)]
struct AllyFits {
    slotted: bool,
    left_out: bool,
}

enum AllyFit {
    Empty,
    Taken,
    Full,
}

/// An ally's curse, at priority 0, takes the first empty slot unless one holds its name; it
/// never replaces a curse, whose priority is above 0.
fn ally_fit(curses: &[Curse], slots: &[usize], curse: &Curse, limit: f64) -> AllyFit {
    let mut index = 1.0;
    for &held in slots {
        if index > limit {
            return AllyFit::Full;
        }
        if same_name(curses, held, curse) {
            return AllyFit::Taken;
        }
        index += 1.0;
    }
    if index <= limit {
        AllyFit::Empty
    } else {
        AllyFit::Full
    }
}

fn fit(curses: &[Curse], slots: &[usize], curse: &Curse, limit: f64) -> Fit {
    let mut index = 1.0;
    for &held in slots {
        if index > limit {
            return Fit::ByPriority;
        }
        if same_name(curses, held, curse) {
            return Fit::ByPriority;
        }
        index += 1.0;
    }
    if index <= limit {
        Fit::Empty
    } else if slots.is_empty() {
        Fit::Nowhere
    } else {
        Fit::ByPriority
    }
}

fn below(held: usize, limit: f64) -> bool {
    let mut index = 1.0;
    for _ in 0..held {
        if index >= limit {
            return false;
        }
        index += 1.0;
    }
    true
}

fn holder(curses: &[Curse], order: &[usize], curse: &Curse) -> Option<usize> {
    order
        .iter()
        .copied()
        .find(|&held| same_name(curses, held, curse))
}

fn same_name(curses: &[Curse], at: usize, curse: &Curse) -> bool {
    curses.get(at).is_some_and(|held| held.name == curse.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curse(name: &str) -> Curse {
        Curse {
            name: name.into(),
            ..Curse::default()
        }
    }

    fn mark(name: &str) -> Curse {
        Curse {
            mark: true,
            ..curse(name)
        }
    }

    const ONE_EACH: Limits = Limits {
        curses: 1.0,
        marks: 1.0,
        socketed: 0.0,
    };

    fn slots(order: &[usize], needs_priority: bool) -> Slots {
        Slots {
            order: order.to_vec(),
            needs_priority,
            ally_order: false,
        }
    }

    fn ally(curse: Curse) -> Curse {
        Curse {
            ally: true,
            ..curse
        }
    }

    #[test]
    fn fill_an_allys_curse_takes_a_free_slot_and_never_one_held_or_by_name() {
        let limits = Limits {
            curses: 2.0,
            ..ONE_EACH
        };
        let curses = [curse("Despair"), ally(curse("Enfeeble")), ally(mark("A"))];
        assert_eq!(fill(&curses, limits, &[]), slots(&[0, 1, 2], false));
        let curses = [curse("Despair"), ally(curse("Despair"))];
        assert_eq!(fill(&curses, limits, &[]), slots(&[0], false));
        let curses = [curse("Despair"), ally(curse("Enfeeble"))];
        assert_eq!(fill(&curses, ONE_EACH, &[]), slots(&[0], false));
    }

    #[test]
    fn fill_allys_curses_of_one_kind_left_out_by_the_limit_follow_pobs_order() {
        let curses = [
            ally(curse("Despair")),
            ally(curse("Enfeeble")),
            ally(mark("A")),
        ];
        let want = Slots {
            ally_order: true,
            ..slots(&[0, 2], false)
        };
        assert_eq!(fill(&curses, ONE_EACH, &[]), want);
        let curses = [ally(curse("Despair")), ally(mark("A")), ally(mark("B"))];
        assert!(fill(&curses, ONE_EACH, &[]).ally_order);
    }

    #[test]
    fn fill_puts_curses_before_marks_in_loop_order() {
        let curses = [mark("Sniper's Mark"), curse("Despair"), curse("Enfeeble")];
        let limits = Limits {
            curses: 2.0,
            ..ONE_EACH
        };
        assert_eq!(fill(&curses, limits, &[]), slots(&[1, 2, 0], false));
    }

    #[test]
    fn fill_over_the_limit_or_twice_by_name_needs_priority() {
        for curses in [
            [curse("Despair"), curse("Enfeeble")],
            [curse("Despair"), curse("Despair")],
            [mark("A"), mark("B")],
        ] {
            assert_eq!(fill(&curses, ONE_EACH, &[]), slots(&[0], true));
        }
    }

    #[test]
    fn fill_with_a_limit_below_one_takes_no_curse_and_needs_no_priority() {
        let limits = Limits {
            curses: 0.5,
            ..ONE_EACH
        };
        assert_eq!(fill(&[curse("Despair")], limits, &[]), slots(&[], false));
    }

    #[test]
    fn fill_skips_an_aura_curse_named_skipped() {
        let curses = [curse("Despair"), curse("Enfeeble")];
        let skipped: [Box<str>; 1] = ["Despair".into()];
        assert_eq!(fill(&curses, ONE_EACH, &skipped), slots(&[1], false));
    }

    #[test]
    fn fill_appends_a_curse_that_ignores_the_limit_unless_one_holds_its_name() {
        let free = |name: &str| Curse {
            ignores_limit: true,
            ..curse(name)
        };
        let curses = [free("Enfeeble"), curse("Despair")];
        assert_eq!(fill(&curses, ONE_EACH, &[]), slots(&[1, 0], false));
        let curses = [curse("Despair"), free("Despair")];
        assert_eq!(fill(&curses, ONE_EACH, &[]), slots(&[0], true));
    }

    #[test]
    fn fill_appends_a_socketed_curse_while_the_slots_are_below_its_limit() {
        let socketed = |name: &str| Curse {
            socketed_limit: true,
            ..curse(name)
        };
        let curses = [
            curse("Despair"),
            socketed("Enfeeble"),
            socketed("Vulnerability"),
        ];
        let limits = Limits {
            socketed: 2.0,
            ..ONE_EACH
        };
        assert_eq!(fill(&curses, limits, &[]), slots(&[0, 1], false));
    }

    #[test]
    fn fill_appends_a_curse_with_both_limits_once() {
        let both = Curse {
            ignores_limit: true,
            socketed_limit: true,
            ..curse("Despair")
        };
        let limits = Limits {
            socketed: 5.0,
            ..ONE_EACH
        };
        assert_eq!(fill(&[both], limits, &[]), slots(&[0], false));
    }
}
