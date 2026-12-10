//! `report.md`: the report for the pull request comment (docs/design/crosscheck.md §9.8).

use std::collections::BTreeMap;

use super::{Report, blocker, change, item_change, problem, status};
use crate::attribution::{Attribution, Divergence, InstanceKey, Name, Trace};
use crate::baseline::{Changes, RunStatuses};
use crate::records::{RecordKey, Status};

/// The most rows or entries one markdown list shows; `report.json` has them all.
pub const MARKDOWN_ROWS: usize = 50;

/// The most bytes `report.md` holds, and so the most characters, under GitHub's comment limit.
pub const MARKDOWN_BUDGET: usize = 60_000;

/// The line that ends a report cut at [`MARKDOWN_BUDGET`].
const CUT: &str = "\n… the report is cut here; the rest is in `report.json`.\n";

impl Report<'_> {
    /// `report.md`: the same content for the pull request comment, each list cut at
    /// [`MARKDOWN_ROWS`] and the whole at [`MARKDOWN_BUDGET`], with untrusted text as escaped
    /// code spans.
    ///
    /// Spec: crosscheck.md §9.8.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut md = Markdown::default();
        self.markdown_header(&mut md);
        self.markdown_ratchet(&mut md);
        self.markdown_changes(&mut md);
        self.markdown_attribution(&mut md);
        md.text
    }

    fn markdown_header(&self, md: &mut Markdown) {
        let header = self.header;
        md.line(&format!(
            "## Crosscheck gate: {}",
            self.verdict().to_uppercase()
        ));
        md.line("");
        md.line("| BASE | head | comparator |");
        md.line("|---|---|---|");
        md.line(&format!(
            "| {} | {} | {} |",
            code(&header.base_sha),
            code(&header.head_sha),
            code(&header.comparator.to_string())
        ));
        if !self.blockers.is_empty() {
            let words: Vec<&str> = self.blockers.iter().map(|b| blocker(*b)).collect();
            md.line("");
            md.line(&format!("Blockers: {}.", words.join(", ")));
        }
    }

    fn markdown_ratchet(&self, md: &mut Markdown) {
        let ratchet = self.ratchet;
        let regressions: Vec<Vec<String>> = (ratchet.regressions.iter())
            .map(|(key, r)| row(key, [status(r.base), status(r.now)]))
            .collect();
        if !regressions.is_empty() {
            md.table("Regressions", &["base", "now"], regressions);
            let hash = ratchet.regressions.hash().to_string();
            md.line("");
            md.line(&format!("Regression-set hash: {}", code(&hash)));
        }
        let improvements = ratchet
            .improvements
            .iter()
            .map(|key| row(key, []))
            .collect();
        md.table("Improvements", &[], improvements);
        let new_passes = ratchet.new_passes.iter().map(|key| row(key, [])).collect();
        md.table("New passing records", &[], new_passes);
        let stale = (ratchet.stale_baseline.iter())
            .map(|(path, p)| vec![code(path), problem(*p).to_owned()])
            .collect();
        md.table_with("Stale baseline files", &["file", "problem"], stale);
    }

    fn markdown_changes(&self, md: &mut Markdown) {
        let set = self.ratchet.changes.set();
        let title = match self.ratchet.changes {
            Changes::Inventory(_) => "Inventory changes",
            Changes::NewPin(_) => "New-pin expectation changes",
        };
        let mut entries: Vec<Vec<String>> = Vec::new();
        for (item, c) in &set.inventory.items {
            let (what, aspects) = item_change(c);
            let detail = format!("{what} {}", aspects.join(", "));
            entries.push(vec![
                format!("item {} {}", item.level, code(item.id.as_str())),
                detail.trim_end().to_owned(),
            ]);
        }
        for (name, c) in &set.inventory.slices {
            entries.push(vec![
                format!("slice {}", code(name.as_str())),
                change(*c).into(),
            ]);
        }
        for (file, c) in &set.inventory.policy {
            entries.push(vec![
                format!("policy {}", code(file.path())),
                change(*c).into(),
            ]);
        }
        md.table_with(title, &["entry", "change"], entries);
        let touched = |records: &BTreeMap<RecordKey, RunStatuses>| -> Vec<Vec<String>> {
            (records.iter())
                .map(|(key, s)| row(key, [status(s.regression), status(s.proposed)]))
                .collect()
        };
        let heads = ["regression", "proposed"];
        md.table(&format!("{title}: records"), &heads, touched(&set.records));
        md.table(
            "Production records (advisory)",
            &heads,
            touched(&set.advisory),
        );
        let scope = (set.scope.iter())
            .map(|(key, c)| row(key, [change(*c)]))
            .collect();
        md.table("Scope changes", &["change"], scope);
    }

    fn markdown_attribution(&self, md: &mut Markdown) {
        if self.attributions.is_empty() {
            return;
        }
        md.line("");
        md.line("### Attribution");
        for ((mode, item), a) in self.attributions.iter().take(MARKDOWN_ROWS) {
            md.line("");
            md.line(&format!(
                "#### {mode} {} {}",
                item.level,
                code(item.id.as_str())
            ));
            md.line("");
            md.bullets(attribution_bullets(a));
        }
        let more = self.attributions.len().saturating_sub(MARKDOWN_ROWS);
        if more > 0 {
            md.line("");
            md.line(&format!("… and {more} more fixtures in `report.json`."));
        }
    }
}

fn attribution_bullets(a: &Attribution) -> Vec<String> {
    let mut bullets: Vec<String> = Vec::new();
    if a.trace == Trace::Invalid {
        bullets.push("Untrusted: the trace is invalid, so no first divergence is named.".into());
    }
    match &a.first {
        Some(d) => bullets.push(format!("First divergence: {}", divergence(d, "stages"))),
        None if a.trace == Trace::Valid => {
            bullets.push("No first divergence: no reliable pair diverges first.".into());
        }
        None => {}
    }
    bullets.extend(a.candidates.iter().map(|d| {
        let label = format!("{} candidate stages", d.boundary.as_str());
        format!("Candidates: {}", divergence(d, &label))
    }));
    for (side, keys) in [("ours", &a.unmatched_ours), ("PoB", &a.unmatched_pob)] {
        if !keys.is_empty() {
            bullets.push(format!("Unmatched {side}: {}", instances(keys)));
        }
    }
    bullets.extend(a.unmapped.iter().map(|c| {
        format!(
            "Unmapped {} {}: candidate stages {}; PoB writers {}",
            c.actor,
            code(c.path.as_str()),
            names(&c.stages),
            list(c.pob_writers.iter().map(|w| code(w)))
        )
    }));
    bullets.extend(a.unscored.iter().map(|u| {
        format!(
            "Unscored {} at {}: {}",
            code(u.path.as_str()),
            instance(&u.ours),
            u.kind
        )
    }));
    bullets
}

#[derive(Default)]
struct Markdown {
    text: String,
    cut: bool,
}

impl Markdown {
    /// Appends a line, unless it would take the report past [`MARKDOWN_BUDGET`]: then the
    /// report ends with [`CUT`] and takes no more lines.
    fn line(&mut self, text: &str) {
        if self.cut {
            return;
        }
        let len = self.text.len().saturating_add(text.len()).saturating_add(1);
        if len > MARKDOWN_BUDGET.saturating_sub(CUT.len()) {
            self.text.push_str(CUT);
            self.cut = true;
            return;
        }
        self.text.push_str(text);
        self.text.push('\n');
    }

    /// A section of record rows with `extra` columns after the five key fields; nothing if
    /// `rows` is empty.
    fn table(&mut self, title: &str, extra: &[&str], rows: Vec<Vec<String>>) {
        let mut heads = vec!["mode", "level", "item", "actor", "assertion"];
        heads.extend_from_slice(extra);
        self.table_with(title, &heads, rows);
    }

    fn table_with(&mut self, title: &str, heads: &[&str], rows: Vec<Vec<String>>) {
        if rows.is_empty() {
            return;
        }
        self.line("");
        self.line(&format!("### {title} ({})", rows.len()));
        self.line("");
        self.line(&format!("| {} |", heads.join(" | ")));
        self.line(&format!("|{}", "---|".repeat(heads.len())));
        let more = rows.len().saturating_sub(MARKDOWN_ROWS);
        for cells in rows.into_iter().take(MARKDOWN_ROWS) {
            self.line(&format!("| {} |", cells.join(" | ")));
        }
        if more > 0 {
            self.line("");
            self.line(&format!("… and {more} more in `report.json`."));
        }
    }

    fn bullets(&mut self, bullets: Vec<String>) {
        let more = bullets.len().saturating_sub(MARKDOWN_ROWS);
        for bullet in bullets.into_iter().take(MARKDOWN_ROWS) {
            self.line(&format!("- {bullet}"));
        }
        if more > 0 {
            self.line(&format!("- … and {more} more in `report.json`."));
        }
    }
}

/// `text` as an inert markdown code span: at most [`crate::driver::EXCERPT_LEN`] characters,
/// printable ASCII except the backtick, `|` and `\`, anything else replaced by `?`.
#[must_use]
pub fn code(text: &str) -> String {
    let inner = escape(text);
    if inner.trim().is_empty() {
        return "(empty)".to_owned();
    }
    format!("`{inner}`")
}

/// `text` cut to [`crate::driver::EXCERPT_LEN`] characters, each printable ASCII other than the
/// backtick, `|` and `\`, anything else replaced by `?`.
fn escape(text: &str) -> String {
    text.chars()
        .take(crate::driver::EXCERPT_LEN)
        .map(|c| match c {
            '`' | '|' | '\\' => '?',
            ' '..='~' => c,
            _ => '?',
        })
        .collect()
}

fn row<const N: usize>(key: &RecordKey, extra: [&str; N]) -> Vec<String> {
    let mut cells = vec![
        key.mode.to_string(),
        key.level.to_string(),
        code(key.item.as_str()),
        key.actor.to_string(),
        code(key.assertion.as_str()),
    ];
    cells.extend(extra.iter().map(|text| (*text).to_owned()));
    cells
}

fn divergence(d: &Divergence, stages_label: &str) -> String {
    let paths = list(
        d.paths
            .iter()
            .map(|(path, verdict)| format!("{} {}", code(path.as_str()), Status::from(*verdict))),
    );
    format!(
        "PoB {} ⇄ ours {}; {stages_label} {}; diverging {paths}",
        instance(&d.pob),
        instance(&d.ours),
        names(&d.stages)
    )
}

fn instances(keys: &[InstanceKey]) -> String {
    list(keys.iter().map(instance))
}

/// An instance key as a code span, each field escaped (the skill id is untrusted) and the `|`
/// separators kept, which is safe outside tables.
fn instance(key: &InstanceKey) -> String {
    let fields: Vec<String> = key.to_string().split('|').map(escape).collect();
    format!("`{}`", fields.join("|"))
}

fn names(names: &[Name]) -> String {
    list(names.iter().map(|name| code(name.as_str())))
}

fn list(items: impl Iterator<Item = String>) -> String {
    let items: Vec<String> = items.collect();
    if items.is_empty() {
        return "none".to_owned();
    }
    let more = items.len().saturating_sub(MARKDOWN_ROWS);
    let mut text = items
        .into_iter()
        .take(MARKDOWN_ROWS)
        .collect::<Vec<_>>()
        .join(", ");
    if more > 0 {
        text.push_str(&format!(" and {more} more"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_spans_are_inert_and_bounded() {
        assert_eq!(code("/SkillDPS/#1/dps"), "`/SkillDPS/#1/dps`");
        assert_eq!(code("a`b|c\\d\ne\u{202e}é"), "`a?b?c?d?e??`");
        assert_eq!(
            code("@x <b> [l](u) https://x.y"),
            "`@x <b> [l](u) https://x.y`"
        );
        assert_eq!(code(""), "(empty)");
        assert_eq!(code(" "), "(empty)");
        let key = InstanceKey {
            point: "offence.exit".parse().unwrap(),
            actor: "player".parse().unwrap(),
            skill: Some("a`b <i>\\x".parse().unwrap()),
            hand: None,
            pass: "main".parse().unwrap(),
            occurrence: std::num::NonZeroU32::MIN,
        };
        assert_eq!(instance(&key), "`offence.exit|player|a?b <i>?x|-|main|1`");
        let long = code(&"x".repeat(500));
        assert_eq!(long.len(), crate::driver::EXCERPT_LEN + 2);
    }
}
