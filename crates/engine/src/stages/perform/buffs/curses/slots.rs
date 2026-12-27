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
}

enum Fit {
    Empty,
    Nowhere,
    ByPriority,
}

pub(super) fn fill(curses: &[Curse], limits: Limits, skipped: &[Box<str>]) -> Slots {
    let mut needs_priority = false;
    let (mut curse_slots, mut mark_slots) = (Vec::new(), Vec::new());
    for (at, curse) in curses.iter().enumerate() {
        if curse.ignores_limit || curse.socketed_limit || skipped.contains(&curse.name) {
            continue;
        }
        let (slots, limit) = if curse.mark {
            (&mut mark_slots, limits.marks)
        } else {
            (&mut curse_slots, limits.curses)
        };
        match fit(curses, slots, curse, limit) {
            Fit::Empty => slots.push(at),
            Fit::Nowhere => {}
            Fit::ByPriority => needs_priority = true,
        }
    }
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
        }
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
