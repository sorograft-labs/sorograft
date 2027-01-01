//! Printing findings as a terminal table, Markdown (for PR comments and job
//! summaries) or JSON (for scripts).

use serde::Serialize;

use crate::compare::{Finding, Severity};
use crate::model::Interface;

/// The overall answer to "can I ship this upgrade?".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    /// Nothing changed, or only additions.
    Compatible,
    /// Works on chain; clients or bindings need attention.
    NeedsAttention,
    /// Something deployed today breaks after the upgrade.
    Breaking,
}

impl Verdict {
    /// The worst severity among findings that are not allowed.
    pub fn of(findings: &[Finding]) -> Self {
        match findings
            .iter()
            .filter(|f| !f.allowed)
            .map(|f| f.severity)
            .max()
        {
            Some(Severity::Breaking) => Verdict::Breaking,
            Some(Severity::Warning) => Verdict::NeedsAttention,
            _ => Verdict::Compatible,
        }
    }

    pub fn headline(self) -> &'static str {
        match self {
            Verdict::Compatible => "compatible: safe to upgrade",
            Verdict::NeedsAttention => {
                "needs attention: safe on chain, but clients or bindings are affected"
            }
            Verdict::Breaking => "breaking: this upgrade breaks something that works today",
        }
    }
}

/// One side of a comparison, for reports that name the builds.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Build<'a> {
    /// The path as given on the command line (`-` for standard input).
    pub path: &'a str,
    /// The soroban-sdk version that built it, when recorded.
    pub sdk_version: Option<&'a str>,
}

impl<'a> Build<'a> {
    pub fn new(path: &'a str, iface: &'a Interface) -> Self {
        Build {
            path,
            sdk_version: iface.sdk_version.as_deref(),
        }
    }
}

#[derive(Serialize)]
struct JsonReport<'a> {
    format_version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    old: Option<Build<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    new: Option<Build<'a>>,
    verdict: Verdict,
    breaking: usize,
    warnings: usize,
    info: usize,
    #[serde(skip_serializing_if = "is_zero")]
    allowed: usize,
    findings: &'a [Finding],
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Findings of severity `s` that count: allowed findings are left out.
fn count(findings: &[Finding], s: Severity) -> usize {
    findings
        .iter()
        .filter(|f| f.severity == s && !f.allowed)
        .count()
}

fn allowed(findings: &[Finding]) -> usize {
    findings.iter().filter(|f| f.allowed).count()
}

pub fn json(findings: &[Finding]) -> String {
    json_report(findings, None)
}

/// [`json`] with `old` and `new` objects naming each build's path and
/// soroban-sdk version. Additive: `format_version` stays 1.
pub fn json_with_builds(findings: &[Finding], old: Build, new: Build) -> String {
    json_report(findings, Some((old, new)))
}

fn json_report(findings: &[Finding], builds: Option<(Build, Build)>) -> String {
    serde_json::to_string_pretty(&JsonReport {
        format_version: 1,
        old: builds.map(|b| b.0),
        new: builds.map(|b| b.1),
        verdict: Verdict::of(findings),
        breaking: count(findings, Severity::Breaking),
        warnings: count(findings, Severity::Warning),
        info: count(findings, Severity::Info),
        allowed: allowed(findings),
        findings,
    })
    .expect("report serialises")
}

pub fn text(findings: &[Finding], show_info: bool) -> String {
    text_styled(findings, show_info, false)
}

/// ANSI style for a severity: bold red, yellow, dim.
fn style(s: Severity) -> &'static str {
    match s {
        Severity::Breaking => "\x1b[1;31m",
        Severity::Warning => "\x1b[33m",
        Severity::Info => "\x1b[2m",
    }
}

const RESET: &str = "\x1b[0m";

/// `rule` as an OSC 8 hyperlink to its section in docs/rules.md. Terminals
/// that support OSC 8 make it clickable; others print the id unchanged.
fn rule_link(rule: &str) -> String {
    format!(
        "\x1b]8;;{RULES_URL}#{}\x1b\\{rule}\x1b]8;;\x1b\\",
        rule.to_lowercase()
    )
}

/// Like [`text`], with the severity column and verdict coloured when
/// `color` is true. The CLI turns colour on only for a terminal and when
/// `NO_COLOR` is unset (<https://no-color.org>).
pub fn text_styled(findings: &[Finding], show_info: bool, color: bool) -> String {
    let paint = |s: Severity, text: String| {
        if color {
            format!("{}{text}{RESET}", style(s))
        } else {
            text
        }
    };
    let mut out = String::new();
    let shown: Vec<&Finding> = findings
        .iter()
        .filter(|f| show_info || f.severity != Severity::Info)
        .collect();
    let w_sub = shown.iter().map(|f| f.subject.len()).max().unwrap_or(0);
    for f in &shown {
        out.push_str(&format!(
            "{}  {}  {:<9}  {:<w_sub$}  {}\n",
            paint(f.severity, format!("{:<8}", f.severity.to_string())),
            if color {
                rule_link(f.rule)
            } else {
                f.rule.to_string()
            },
            f.area.to_string(),
            f.subject,
            if f.allowed {
                format!("(allowed) {}", f.message)
            } else {
                f.message.clone()
            },
        ));
    }
    let hidden = findings.len() - shown.len();
    if !shown.is_empty() {
        out.push('\n');
    }
    let worst = findings
        .iter()
        .map(|f| f.severity)
        .max()
        .unwrap_or(Severity::Info);
    out.push_str(&match Verdict::of(findings) {
        Verdict::Compatible => summary(findings),
        _ => paint(worst, summary(findings)),
    });
    if hidden > 0 {
        let s = if hidden == 1 { "" } else { "s" };
        out.push_str(&format!(
            " ({hidden} info finding{s} hidden; --all shows them)"
        ));
    }
    out.push('\n');
    out
}

/// The verdict line `text` ends with, without colour or the hidden-info
/// note: `breaking: ... (7 breaking, 1 warning, 0 info)`.
pub fn verdict_line(findings: &[Finding]) -> String {
    summary(findings)
}

fn summary(findings: &[Finding]) -> String {
    let warnings = count(findings, Severity::Warning);
    let allowed = match allowed(findings) {
        0 => String::new(),
        n => format!(", {n} allowed"),
    };
    format!(
        "{} ({} breaking, {} {}, {} info{allowed})",
        Verdict::of(findings).headline(),
        count(findings, Severity::Breaking),
        warnings,
        if warnings == 1 { "warning" } else { "warnings" },
        count(findings, Severity::Info),
    )
}

/// Which soroban-sdk built each side, e.g.
/// `deployed build: soroban-sdk 22.0.7, new build: soroban-sdk 30.1.0`.
/// The commit hash after `#` is left out.
pub fn sdk_line(old: &Interface, new: &Interface) -> String {
    let v = |i: &Interface| match i.sdk_version.as_deref() {
        Some(v) => format!("soroban-sdk {}", v.split('#').next().unwrap_or(v)),
        None => "soroban-sdk version not recorded".to_string(),
    };
    format!("deployed build: {}, new build: {}", v(old), v(new))
}

/// [`markdown`] with the [`sdk_line`] under the heading.
pub fn markdown_with_builds(findings: &[Finding], old: &Interface, new: &Interface) -> String {
    let md = markdown(findings);
    match md.split_once("\n\n") {
        Some((heading, rest)) => format!("{heading}\n\n{}\n\n{rest}", sdk_line(old, new)),
        None => md,
    }
}

pub fn markdown(findings: &[Finding]) -> String {
    let verdict = Verdict::of(findings);
    let icon = match verdict {
        Verdict::Compatible => "✅",
        Verdict::NeedsAttention => "⚠️",
        Verdict::Breaking => "❌",
    };
    let mut out = format!("### sorograft: {icon} {}\n\n", summary(findings));
    if findings.is_empty() {
        out.push_str("No interface, storage or event changes.\n");
        return out;
    }
    let (info, main): (Vec<&Finding>, Vec<&Finding>) = findings
        .iter()
        .partition(|f| f.severity == Severity::Info && !f.allowed);
    if !main.is_empty() {
        out.push_str(&markdown_table(&main));
    }
    if !info.is_empty() {
        // Additions are safe; fold them away so the rows that need action
        // stay at the top of a PR comment.
        let s = if info.len() == 1 { "" } else { "s" };
        out.push_str(&format!(
            "{}<details><summary>{} addition{s} (info)</summary>\n\n{}\n</details>\n",
            if main.is_empty() { "" } else { "\n" },
            info.len(),
            markdown_table(&info)
        ));
    }
    out
}

fn markdown_table(findings: &[&Finding]) -> String {
    let mut out = String::from(
        "| severity | rule | area | subject | what it means |\n|---|---|---|---|---|\n",
    );
    for f in findings {
        out.push_str(&format!(
            "| {} | [{}](https://github.com/sorograft-labs/sorograft/blob/main/docs/rules.md#{}) | {} | `{}` | {} |\n",
            if f.allowed {
                format!("{} (allowed)", f.severity)
            } else {
                f.severity.to_string()
            },
            f.rule,
            f.rule.to_lowercase(),
            f.area,
            f.subject.replace('|', "\\|"),
            f.message.replace('|', "\\|"),
        ));
    }
    out
}

const RULES_URL: &str = "https://github.com/sorograft-labs/sorograft/blob/main/docs/rules.md";

/// SARIF 2.1.0, for GitHub code scanning and other SARIF viewers.
/// Findings have no source line, so each points at `artifact`, the new
/// build. Breaking findings are errors, warnings warnings, info notes;
/// allowed findings carry an external suppression.
pub fn sarif(findings: &[Finding], artifact: &str) -> String {
    use serde_json::json;
    let mut rule_ids: Vec<&str> = findings.iter().map(|f| f.rule).collect();
    rule_ids.sort_unstable();
    rule_ids.dedup();
    let rules: Vec<_> = rule_ids
        .iter()
        .map(|id| {
            json!({
                "id": id,
                "helpUri": format!("{RULES_URL}#{}", id.to_lowercase()),
            })
        })
        .collect();
    let results: Vec<_> = findings
        .iter()
        .map(|f| {
            let mut r = json!({
                "ruleId": f.rule,
                "level": match f.severity {
                    Severity::Breaking => "error",
                    Severity::Warning => "warning",
                    Severity::Info => "note",
                },
                "message": { "text": format!("{}: {}", f.subject, f.message) },
                "locations": [{
                    "physicalLocation": { "artifactLocation": { "uri": artifact } }
                }],
                "properties": { "area": f.area, "subject": f.subject },
            });
            if f.allowed {
                r["suppressions"] = json!([{ "kind": "external" }]);
            }
            r
        })
        .collect();
    serde_json::to_string_pretty(&json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": {
                "name": "sorograft",
                "version": env!("CARGO_PKG_VERSION"),
                "informationUri": "https://github.com/sorograft-labs/sorograft",
                "rules": rules,
            }},
            "results": results,
        }],
    }))
    .expect("report serialises")
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// JUnit XML, which GitLab, Jenkins and most CI dashboards display. One
/// test case per area (storage, interface, errors, events); breaking
/// findings in an area are its failures, other findings go in its
/// `system-out`. Allowed findings never fail.
pub fn junit(findings: &[Finding]) -> String {
    use crate::compare::Area;
    let areas = [Area::Storage, Area::Interface, Area::Errors, Area::Events];
    let failing = |f: &&Finding| f.severity == Severity::Breaking && !f.allowed;
    let failures = areas
        .iter()
        .filter(|a| findings.iter().filter(failing).any(|f| f.area == **a))
        .count();
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites name=\"sorograft\" tests=\"{}\" failures=\"{failures}\">\n  <testsuite name=\"sorograft\" tests=\"{}\" failures=\"{failures}\">\n",
        areas.len(),
        areas.len()
    );
    for area in areas {
        let in_area: Vec<&Finding> = findings.iter().filter(|f| f.area == area).collect();
        out.push_str(&format!(
            "    <testcase classname=\"sorograft\" name=\"{area} compatibility\">\n"
        ));
        for f in in_area.iter().filter(|f| failing(f)) {
            out.push_str(&format!(
                "      <failure type=\"{}\" message=\"{}: {}\"/>\n",
                f.rule,
                xml_escape(&f.subject),
                xml_escape(&f.message)
            ));
        }
        let other: Vec<String> = in_area
            .iter()
            .filter(|f| !failing(f))
            .map(|f| {
                let allowed = if f.allowed { " (allowed)" } else { "" };
                format!(
                    "{} {}{allowed} {}: {}",
                    f.severity, f.rule, f.subject, f.message
                )
            })
            .collect();
        if !other.is_empty() {
            out.push_str(&format!(
                "      <system-out>{}</system-out>\n",
                xml_escape(&other.join("\n"))
            ));
        }
        out.push_str("    </testcase>\n");
    }
    out.push_str("  </testsuite>\n</testsuites>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::Area;

    fn finding(severity: Severity) -> Finding {
        Finding {
            rule: "SG000",
            severity,
            area: Area::Interface,
            subject: "f".into(),
            message: "m".into(),
            allowed: false,
        }
    }

    #[test]
    fn verdict_line_matches_the_end_of_text() {
        let f = [finding(Severity::Warning)];
        assert!(text(&f, false).trim_end().ends_with(&verdict_line(&f)));
    }

    #[test]
    fn colour_is_opt_in() {
        let f = [finding(Severity::Breaking)];
        assert!(!text(&f, false).contains('\x1b'));
        let coloured = text_styled(&f, false, true);
        assert!(coloured.contains("\x1b[1;31mbreaking"), "{coloured:?}");
        assert!(coloured.contains(RESET));
    }

    #[test]
    fn rule_ids_link_to_the_docs_only_with_colour() {
        let f = [finding(Severity::Breaking)];
        assert!(!text(&f, false).contains("\x1b]8;;"));
        let coloured = text_styled(&f, false, true);
        assert!(
            coloured.contains(&format!("\x1b]8;;{RULES_URL}#sg000\x1b\\SG000")),
            "{coloured:?}"
        );
    }

    #[test]
    fn allowed_findings_do_not_count() {
        let mut f = vec![finding(Severity::Breaking), finding(Severity::Info)];
        f[0].allowed = true;
        assert_eq!(Verdict::of(&f), Verdict::Compatible);
        assert!(summary(&f).contains("0 breaking") && summary(&f).contains("1 allowed"));
        assert!(text(&f, false).contains("(allowed) m"));
        assert!(markdown(&f).contains("breaking (allowed)"));
        assert!(json(&f).contains("\"allowed\": 1"));
    }

    #[test]
    fn markdown_folds_additions() {
        let f = [finding(Severity::Breaking), finding(Severity::Info)];
        let md = markdown(&f);
        let details = md
            .find("<details><summary>1 addition (info)</summary>")
            .expect(&md);
        // The breaking row comes before the folded block, the info row inside it.
        assert!(md.find("| breaking |").unwrap() < details, "{md}");
        assert!(md[details..].contains("| info |"), "{md}");
        // Without info findings there is no <details>.
        assert!(!markdown(&f[..1]).contains("<details>"));
    }

    #[test]
    fn junit_fails_only_breaking_areas() {
        let mut f = vec![finding(Severity::Breaking), finding(Severity::Warning)];
        f[0].message = "a <b> & \"c\"".into();
        let x = junit(&f);
        assert!(x.contains("failures=\"1\""), "{x}");
        assert!(x.contains("&lt;b&gt; &amp; &quot;c&quot;"), "{x}");
        assert!(x.contains("<system-out>warning"), "{x}");
        f[0].allowed = true;
        assert!(junit(&f).contains("failures=\"0\""));
    }

    #[test]
    fn counts_are_pluralised() {
        assert!(summary(&[finding(Severity::Warning)]).contains("1 warning,"));
        assert!(summary(&[]).contains("0 warnings,"));
        let two = [finding(Severity::Info), finding(Severity::Info)];
        assert!(text(&two, false).contains("2 info findings hidden"));
        assert!(text(&two[..1], false).contains("1 info finding hidden"));
    }
}
