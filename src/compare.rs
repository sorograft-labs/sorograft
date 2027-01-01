//! The compatibility rules: what changed between two builds, and what that
//! breaks.
//!
//! Severity is about deployed reality, not style:
//! - **breaking**: something that works today stops working after the
//!   upgrade. Stored data no longer decodes, an existing call fails, or an
//!   indexer can no longer read an event.
//! - **warning**: works on chain, but generated bindings, clients or
//!   dashboards built against the old interface need attention.
//! - **info**: additive and safe.
//!
//! Every rule has a stable id (`SG001`...) that is documented in
//! docs/rules.md and printed with each finding.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::model::{Event, Function, IntEnum, Interface, Param, Struct, Union};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Warning,
    Breaking,
}

impl std::fmt::Display for Severity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Breaking => "breaking",
        })
    }
}

/// What a finding affects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Area {
    /// Data already in the contract's storage.
    Storage,
    /// Calls to the contract's functions.
    Interface,
    /// Contract error codes clients match on.
    Errors,
    /// Events indexers and wallets read.
    Events,
}

impl std::fmt::Display for Area {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Area::Storage => "storage",
            Area::Interface => "interface",
            Area::Errors => "errors",
            Area::Events => "events",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    /// Stable rule id, e.g. `SG102`.
    pub rule: &'static str,
    pub severity: Severity,
    pub area: Area,
    /// The function, type or event the finding is about, e.g. `Config.fee`.
    pub subject: String,
    pub message: String,
    /// Set by [`allow`]: the finding is expected, so it is still reported
    /// but does not count toward the verdict.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub allowed: bool,
}

/// Every rule id sorograft can report. docs/rules.md documents each one.
pub const RULE_IDS: &[&str] = &[
    "SG001", "SG002", "SG003", "SG004", "SG005", "SG006", "SG007", "SG008", "SG009", "SG101",
    "SG102", "SG103", "SG104", "SG105", "SG106", "SG107", "SG111", "SG112", "SG113", "SG121",
    "SG122", "SG123", "SG124", "SG131", "SG201", "SG202", "SG203", "SG204", "SG301", "SG302",
    "SG303", "SG304",
];

/// docs/rules.md, embedded so the CLI can explain rules offline.
const RULES_DOC: &str = include_str!("../docs/rules.md");

/// The documentation of one rule (case-insensitive id), as written in
/// docs/rules.md: its heading, severity, what breaks and what to do.
pub fn explain(id: &str) -> Option<&'static str> {
    let anchor = format!("<a id=\"{}\"></a>", id.trim().to_ascii_lowercase());
    let start = RULES_DOC.find(&anchor)? + anchor.len();
    let rest = &RULES_DOC[start..];
    let end = rest.find("<a id=\"").unwrap_or(rest.len());
    Some(rest[..end].trim())
}

/// A finding the user expects: a rule id (`SG004`), optionally for one
/// subject only (`SG001:legacy_mint`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allow {
    pub rule: &'static str,
    /// When set, only findings about exactly this subject are allowed.
    pub subject: Option<String>,
}

impl std::str::FromStr for Allow {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (id, subject) = match s.trim().split_once(':') {
            Some((id, subject)) if !subject.is_empty() => (id, Some(subject.to_string())),
            Some(_) => return Err(format!("`{s}`: a subject is needed after `:`")),
            None => (s.trim(), None),
        };
        let id = id.to_ascii_uppercase();
        match RULE_IDS.iter().find(|r| **r == id) {
            Some(rule) => Ok(Allow { rule, subject }),
            None => Err(format!(
                "`{s}` is not a sorograft rule id (SG001, SG102, ...; see docs/rules.md)"
            )),
        }
    }
}

impl Allow {
    fn matches(&self, f: &Finding) -> bool {
        f.rule == self.rule && self.subject.as_ref().is_none_or(|s| *s == f.subject)
    }
}

/// Marks the findings matched by `allows` as allowed.
pub fn allow(findings: &mut [Finding], allows: &[Allow]) {
    for f in findings.iter_mut() {
        if allows.iter().any(|a| a.matches(f)) {
            f.allowed = true;
        }
    }
}

/// Compares the interface of the deployed build (`old`) with the new one.
/// Findings come out in the order [`sort`] defines.
pub fn compare(old: &Interface, new: &Interface) -> Vec<Finding> {
    let mut out = Vec::new();
    functions(old, new, &mut out);
    types(old, new, &mut out);
    errors(old, new, &mut out);
    events(old, new, &mut out);
    sort(&mut out);
    out
}

/// The stable report order: severity (breaking first), then area
/// (storage, interface, errors, events), then subject, rule id and
/// message. It is a total order, so the same findings always come out the
/// same way whatever order the rules produced them in, and scripts can
/// diff reports.
pub fn sort(findings: &mut [Finding]) {
    findings.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then(a.area.cmp(&b.area))
            .then(a.subject.cmp(&b.subject))
            .then(a.rule.cmp(b.rule))
            .then(a.message.cmp(&b.message))
    });
}

fn push(
    out: &mut Vec<Finding>,
    rule: &'static str,
    severity: Severity,
    area: Area,
    subject: impl Into<String>,
    message: impl Into<String>,
) {
    out.push(Finding {
        rule,
        severity,
        area,
        subject: subject.into(),
        message: message.into(),
        allowed: false,
    });
}

/// The constructor runs once, at deploy. An upgrade never runs it.
const CONSTRUCTOR: &str = "__constructor";
/// Common names of the function that calls `update_current_contract_wasm`
/// (OpenZeppelin `Upgradeable`, the Stellar examples, and variants seen in
/// deployed contracts). Removing one of these gets SG008, not SG001.
const UPGRADE: &[&str] = &["upgrade", "upgrade_contract", "update_code"];

fn functions(old: &Interface, new: &Interface, out: &mut Vec<Finding>) {
    match (old.functions.get(CONSTRUCTOR), new.functions.get(CONSTRUCTOR)) {
        (None, Some(_)) => push(
            out,
            "SG007",
            Severity::Warning,
            Area::Interface,
            CONSTRUCTOR,
            "constructor added: it will not run on upgrade, so state it would initialise does not exist on the deployed contract",
        ),
        (Some(b), Some(a)) if b != a => push(
            out,
            "SG007",
            Severity::Warning,
            Area::Interface,
            CONSTRUCTOR,
            format!(
                "constructor changed from ({}) to ({}): the change will not run on upgrade, only on new deployments, and deploy scripts must pass the new arguments",
                signature(&b.inputs),
                signature(&a.inputs)
            ),
        ),
        _ => {}
    }
    for (name, before) in &old.functions {
        if name == CONSTRUCTOR {
            continue;
        }
        match new.functions.get(name) {
            None if UPGRADE.contains(&name.as_str()) => push(
                out,
                "SG008",
                Severity::Breaking,
                Area::Interface,
                name,
                "upgrade function removed: after this upgrade the contract can never be upgraded again",
            ),
            None => push(
                out,
                "SG001",
                Severity::Breaking,
                Area::Interface,
                name,
                "function removed: every existing caller of it will fail",
            ),
            Some(after) => function(name, before, after, out),
        }
    }
    for name in new.functions.keys() {
        if name != CONSTRUCTOR && !old.functions.contains_key(name) {
            push(
                out,
                "SG006",
                Severity::Info,
                Area::Interface,
                name,
                "function added",
            );
        }
    }
}

/// `admin: Address, token: Address`
fn signature(params: &[Param]) -> String {
    params
        .iter()
        .map(|p| format!("{}: {}", p.name, p.ty))
        .collect::<Vec<_>>()
        .join(", ")
}

fn function(name: &str, before: &Function, after: &Function, out: &mut Vec<Finding>) {
    if before.inputs.len() != after.inputs.len() {
        push(
            out,
            "SG002",
            Severity::Breaking,
            Area::Interface,
            name,
            format!(
                "takes {} argument(s) instead of {}: existing callers pass the wrong number",
                after.inputs.len(),
                before.inputs.len()
            ),
        );
    } else {
        for (i, (b, a)) in before.inputs.iter().zip(&after.inputs).enumerate() {
            if b.ty != a.ty && a.ty == "Val" {
                // `Val` accepts every value the old type did, so old calls
                // still work; the contract code must now handle any value.
                push(
                    out,
                    "SG003",
                    Severity::Warning,
                    Area::Interface,
                    format!("{name}({})", a.name),
                    format!(
                        "argument {} widened from `{}` to `Val`: existing calls still work, but the function now accepts any value",
                        i + 1,
                        b.ty
                    ),
                );
            } else if b.ty != a.ty {
                push(
                    out,
                    "SG003",
                    Severity::Breaking,
                    Area::Interface,
                    format!("{name}({})", a.name),
                    format!(
                        "argument {} changed type from `{}` to `{}`",
                        i + 1,
                        b.ty,
                        a.ty
                    ),
                );
            } else if let Some(j) = before
                .inputs
                .iter()
                .position(|o| o.name == a.name && o.ty == a.ty)
                .filter(|j| *j != i)
            {
                // Same type, but the name that was at position j is now at
                // position i: the arguments were reordered.
                push(
                    out,
                    "SG009",
                    Severity::Breaking,
                    Area::Interface,
                    format!("{name}({})", a.name),
                    format!(
                        "argument `{}` moved from position {} to {}: calls are positional, so existing callers now pass their `{}` value as `{}`",
                        a.name,
                        j + 1,
                        i + 1,
                        b.name,
                        a.name
                    ),
                );
            } else if b.name != a.name {
                push(
                    out,
                    "SG004",
                    Severity::Warning,
                    Area::Interface,
                    format!("{name}({})", a.name),
                    format!(
                        "argument {} renamed from `{}` to `{}`: calls are positional and still work, but generated bindings and CLI invocations use the name",
                        i + 1,
                        b.name,
                        a.name
                    ),
                );
            }
        }
    }
    let old_out = before.output.as_deref().unwrap_or("()");
    let became_fallible = after
        .output
        .as_deref()
        .and_then(|o| o.strip_prefix("Result<"))
        .is_some_and(|rest| rest.starts_with(&format!("{old_out}, ")));
    if became_fallible {
        // The host returns Ok(v) as plain v and turns Err(code) into a
        // contract failure (soroban-env-host, host/frame.rs), so successful
        // calls see the same value and failures were always possible.
        push(
            out,
            "SG005",
            Severity::Warning,
            Area::Interface,
            name,
            format!(
                "now fallible (`{old_out}` to `{}`): on chain a success returns the same value and an error is a contract failure, but generated bindings now return a Result",
                after.output.as_deref().unwrap_or("()")
            ),
        );
    } else if before.output != after.output {
        push(
            out,
            "SG005",
            Severity::Breaking,
            Area::Interface,
            name,
            format!(
                "return type changed from `{}` to `{}`",
                before.output.as_deref().unwrap_or("()"),
                after.output.as_deref().unwrap_or("()")
            ),
        );
    }
}

/// What kind of user-defined type a name is, for SG106.
fn kind(i: &Interface, name: &str) -> Option<&'static str> {
    if let Some(s) = i.structs.get(name) {
        return Some(if s.is_tuple() {
            "tuple struct"
        } else {
            "struct"
        });
    }
    if i.unions.contains_key(name) {
        return Some("enum with data");
    }
    if i.enums.contains_key(name) {
        return Some("integer enum");
    }
    None
}

fn types(old: &Interface, new: &Interface, out: &mut Vec<Finding>) {
    let names: BTreeSet<&String> = old
        .structs
        .keys()
        .chain(old.unions.keys())
        .chain(old.enums.keys())
        .collect();
    for name in &names {
        let (Some(k_old), k_new) = (kind(old, name), kind(new, name)) else {
            continue;
        };
        match k_new {
            None => push(
                out,
                "SG101",
                Severity::Breaking,
                Area::Storage,
                name.as_str(),
                "type removed: any value of it already in storage can no longer be read",
            ),
            Some(k_new) if k_new != k_old => push(
                out,
                "SG106",
                Severity::Breaking,
                Area::Storage,
                name.as_str(),
                format!(
                    "changed from a {k_old} to a {k_new}: stored values are encoded differently"
                ),
            ),
            Some(_) => {
                if let (Some(b), Some(a)) = (old.structs.get(*name), new.structs.get(*name)) {
                    structure(name, b, a, new.lenient_struct_decode(), out);
                } else if let (Some(b), Some(a)) = (old.unions.get(*name), new.unions.get(*name)) {
                    union(name, b, a, out);
                } else if let (Some(b), Some(a)) = (old.enums.get(*name), new.enums.get(*name)) {
                    int_enum(name, b, a, out);
                }
            }
        }
    }
    for name in new
        .structs
        .keys()
        .chain(new.unions.keys())
        .chain(new.enums.keys())
    {
        if kind(old, name).is_none() {
            push(
                out,
                "SG131",
                Severity::Info,
                Area::Storage,
                name,
                "type added",
            );
        }
    }
}

fn structure(name: &str, before: &Struct, after: &Struct, lenient: bool, out: &mut Vec<Finding>) {
    if before.is_tuple() {
        // Stored as a vector: position is identity.
        if before.fields.len() != after.fields.len() {
            push(
                out,
                "SG102",
                Severity::Breaking,
                Area::Storage,
                name,
                format!(
                    "tuple struct has {} field(s) instead of {}: stored values no longer decode",
                    after.fields.len(),
                    before.fields.len()
                ),
            );
            return;
        }
        for (b, a) in before.fields.iter().zip(&after.fields) {
            if b.ty != a.ty {
                push(
                    out,
                    "SG104",
                    Severity::Breaking,
                    Area::Storage,
                    format!("{name}.{}", b.name),
                    format!(
                        "field type changed from `{}` to `{}`: stored values no longer decode",
                        b.ty, a.ty
                    ),
                );
            }
        }
        return;
    }

    // Named struct: stored as a map keyed by field name. How strictly it is
    // decoded depends on the soroban-sdk that built the new code
    // (`Interface::lenient_struct_decode`).
    let find = |fields: &[Param], n: &str| fields.iter().position(|f| f.name == n);
    for b in &before.fields {
        match find(&after.fields, &b.name) {
            None if lenient => push(
                out,
                "SG103",
                Severity::Info,
                Area::Storage,
                format!("{name}.{}", b.name),
                "field removed: safe, soroban-sdk 29+ ignores stored keys the struct no longer has (the old data stays in storage until rewritten)",
            ),
            None => push(
                out,
                "SG103",
                Severity::Breaking,
                Area::Storage,
                format!("{name}.{}", b.name),
                "field removed: values stored with it no longer decode, because this soroban-sdk requires stored keys to match exactly (29+ does not)",
            ),
            Some(i) if after.fields[i].ty == format!("Option<{}>", b.ty) => push(
                out,
                "SG107",
                Severity::Info,
                Area::Storage,
                format!("{name}.{}", b.name),
                format!("field made optional (`{}` to `{}`): stored values still decode", b.ty, after.fields[i].ty),
            ),
            Some(i) if b.ty == format!("Option<{}>", after.fields[i].ty) => push(
                out,
                "SG104",
                Severity::Breaking,
                Area::Storage,
                format!("{name}.{}", b.name),
                format!(
                    "field no longer optional (`{}` to `{}`): stored values holding `None` no longer decode",
                    b.ty, after.fields[i].ty
                ),
            ),
            Some(i) if after.fields[i].ty != b.ty => push(
                out,
                "SG104",
                Severity::Breaking,
                Area::Storage,
                format!("{name}.{}", b.name),
                format!(
                    "field type changed from `{}` to `{}`: stored values no longer decode",
                    b.ty, after.fields[i].ty
                ),
            ),
            Some(_) => {}
        }
    }
    for a in &after.fields {
        if find(&before.fields, &a.name).is_some() {
            continue;
        }
        let optional = a.ty.starts_with("Option<");
        if lenient && optional {
            push(
                out,
                "SG102",
                Severity::Info,
                Area::Storage,
                format!("{name}.{}", a.name),
                format!("optional field added (`{}`): safe, values stored before the upgrade read it as `None`", a.ty),
            );
        } else {
            let hint = if optional {
                "; soroban-sdk 29+ would read it as `None`, so rebuilding with it makes this safe"
            } else {
                "; make it an `Option`, migrate stored values, or put new data under a new key"
            };
            push(
                out,
                "SG102",
                Severity::Breaking,
                Area::Storage,
                format!("{name}.{}", a.name),
                format!(
                    "field added (`{}`): values stored before the upgrade lack it and no longer decode{hint}",
                    a.ty
                ),
            );
        }
    }
    let common = |fields: &[Param], other: &[Param]| -> Vec<String> {
        fields
            .iter()
            .filter(|f| find(other, &f.name).is_some())
            .map(|f| f.name.clone())
            .collect()
    };
    if common(&before.fields, &after.fields) != common(&after.fields, &before.fields) {
        push(
            out,
            "SG105",
            Severity::Info,
            Area::Storage,
            name,
            "fields reordered: safe, named structs are stored by field name",
        );
    }
}

fn union(name: &str, before: &Union, after: &Union, out: &mut Vec<Finding>) {
    for (case, payload) in &before.cases {
        match after.cases.get(case) {
            None => push(
                out,
                "SG111",
                Severity::Breaking,
                Area::Storage,
                format!("{name}::{case}"),
                "variant removed: stored values (and storage keys) using it can no longer be read",
            ),
            Some(p) if p != payload => push(
                out,
                "SG112",
                Severity::Breaking,
                Area::Storage,
                format!("{name}::{case}"),
                format!(
                    "{}: stored values using it no longer decode, and storage keys built from it point at different entries",
                    match (payload.is_empty(), p.is_empty()) {
                        (true, _) => format!("unit variant now carries ({})", p.join(", ")),
                        (_, true) => format!("variant no longer carries ({}), it is a unit variant", payload.join(", ")),
                        _ => format!("variant payload changed from ({}) to ({})", payload.join(", "), p.join(", ")),
                    }
                ),
            ),
            Some(_) => {}
        }
    }
    for case in after.cases.keys() {
        if !before.cases.contains_key(case) {
            push(
                out,
                "SG113",
                Severity::Info,
                Area::Storage,
                format!("{name}::{case}"),
                "variant added",
            );
        }
    }
}

fn int_enum(name: &str, before: &IntEnum, after: &IntEnum, out: &mut Vec<Finding>) {
    for (case, value) in &before.cases {
        match after.cases.get(case) {
            Some(v) if v != value => push(
                out,
                "SG122",
                Severity::Breaking,
                Area::Storage,
                format!("{name}::{case}"),
                format!("value changed from {value} to {v}: stored {value}s now mean something else, or nothing"),
            ),
            Some(_) => {}
            None => match after.cases.iter().find(|(_, v)| *v == value) {
                Some((renamed, _)) => push(
                    out,
                    "SG123",
                    Severity::Info,
                    Area::Storage,
                    format!("{name}::{case}"),
                    format!("renamed to `{renamed}` with the same value {value}: stored values still decode"),
                ),
                None => push(
                    out,
                    "SG121",
                    Severity::Breaking,
                    Area::Storage,
                    format!("{name}::{case}"),
                    format!("case removed: stored values equal to {value} no longer decode"),
                ),
            },
        }
    }
    for (case, value) in &after.cases {
        if !before.cases.contains_key(case) && !before.cases.values().any(|v| v == value) {
            push(
                out,
                "SG124",
                Severity::Info,
                Area::Storage,
                format!("{name}::{case}"),
                format!("case added ({value})"),
            );
        }
    }
}

fn errors(old: &Interface, new: &Interface, out: &mut Vec<Finding>) {
    // Clients see an error as its numeric code, so compare by code across
    // every error enum, not by enum name.
    let codes = |i: &Interface| -> Vec<(u32, String)> {
        i.errors
            .iter()
            .flat_map(|(e, cases)| {
                cases
                    .cases
                    .iter()
                    .map(move |(c, v)| (*v, format!("{e}::{c}")))
            })
            .collect()
    };
    let (before, after) = (codes(old), codes(new));
    // Same codes and case names under a different enum name: nothing
    // changes on chain, but bindings name the enum.
    let cases = |i: &Interface| -> Vec<(u32, String)> {
        let mut v: Vec<_> = i
            .errors
            .values()
            .flat_map(|e| e.cases.iter().map(|(c, v)| (*v, c.clone())))
            .collect();
        v.sort();
        v
    };
    let names = |i: &Interface| i.errors.keys().cloned().collect::<Vec<_>>();
    if !before.is_empty() && cases(old) == cases(new) && names(old) != names(new) {
        push(
            out,
            "SG204",
            Severity::Info,
            Area::Errors,
            names(new).join(", "),
            format!(
                "error enum renamed from `{}` to `{}` with the same codes: clients see only codes, but generated bindings use the new name",
                names(old).join(", "),
                names(new).join(", ")
            ),
        );
    }
    for (code, name) in &before {
        match after.iter().find(|(c, _)| c == code) {
            None => push(
                out,
                "SG201",
                Severity::Warning,
                Area::Errors,
                name.as_str(),
                format!("error code {code} removed: clients that handle it will never see it again"),
            ),
            Some((_, n)) if n.rsplit("::").next() != name.rsplit("::").next() => push(
                out,
                "SG202",
                Severity::Breaking,
                Area::Errors,
                name.as_str(),
                format!("error code {code} now means `{n}`: clients that handle it will misreport the failure"),
            ),
            Some(_) => {}
        }
    }
    for (code, name) in &after {
        if !before.iter().any(|(c, _)| c == code) {
            push(
                out,
                "SG203",
                Severity::Info,
                Area::Errors,
                name.as_str(),
                format!("error code {code} added"),
            );
        }
    }
}

fn events(old: &Interface, new: &Interface, out: &mut Vec<Finding>) {
    for (name, before) in &old.events {
        match new.events.get(name) {
            None => push(
                out,
                "SG301",
                Severity::Warning,
                Area::Events,
                name,
                "event removed: indexers and dashboards that follow it will go quiet",
            ),
            Some(after) => event(name, before, after, out),
        }
    }
    for name in new.events.keys() {
        if !old.events.contains_key(name) {
            push(
                out,
                "SG304",
                Severity::Info,
                Area::Events,
                name,
                "event added",
            );
        }
    }
}

fn event(name: &str, before: &Event, after: &Event, out: &mut Vec<Finding>) {
    let sig = |ps: &[Param]| {
        ps.iter()
            .map(|p| format!("{}: {}", p.name, p.ty))
            .collect::<Vec<_>>()
            .join(", ")
    };
    if before.prefix_topics != after.prefix_topics || before.topics != after.topics {
        push(
            out,
            "SG302",
            Severity::Breaking,
            Area::Events,
            name,
            format!(
                "topics changed from [{}{}] to [{}{}]: indexers filtering on them will miss the new events",
                before.prefix_topics.join(", "),
                if before.topics.is_empty() { String::new() } else { format!(", {}", sig(&before.topics)) },
                after.prefix_topics.join(", "),
                if after.topics.is_empty() { String::new() } else { format!(", {}", sig(&after.topics)) },
            ),
        );
    }
    if before.data == after.data && before.data_format != after.data_format {
        // Same fields, different encoding: worth its own explanation.
        push(
            out,
            "SG303",
            Severity::Breaking,
            Area::Events,
            name,
            format!(
                "data format changed from {} to {} with the same fields ({}): the event body is encoded differently, so consumers decoding it as {} will fail",
                before.data_format,
                after.data_format,
                sig(&after.data),
                before.data_format
            ),
        );
    } else if before.data != after.data || before.data_format != after.data_format {
        push(
            out,
            "SG303",
            Severity::Breaking,
            Area::Events,
            name,
            format!(
                "data changed from {} ({}) to {} ({}): consumers decoding it will fail",
                before.data_format,
                sig(&before.data),
                after.data_format,
                sig(&after.data)
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn p(name: &str, ty: &str) -> Param {
        Param {
            name: name.into(),
            ty: ty.into(),
        }
    }

    fn rules(old: &Interface, new: &Interface) -> Vec<&'static str> {
        compare(old, new).iter().map(|f| f.rule).collect()
    }

    fn with_struct(fields: Vec<Param>) -> Interface {
        let mut i = Interface::default();
        i.structs.insert("Config".into(), Struct { fields });
        i
    }

    #[test]
    fn identical_interfaces_have_no_findings() {
        let i = with_struct(vec![p("fee", "u32")]);
        assert!(compare(&i, &i).is_empty());
    }

    #[test]
    fn named_struct_field_changes_break_storage_but_reordering_does_not() {
        let old = with_struct(vec![p("admin", "Address"), p("fee", "u32")]);
        assert_eq!(
            rules(
                &old,
                &with_struct(vec![p("fee", "u32"), p("admin", "Address")])
            ),
            ["SG105"]
        );
        assert_eq!(
            rules(
                &old,
                &with_struct(vec![
                    p("admin", "Address"),
                    p("fee", "u32"),
                    p("cap", "i128")
                ])
            ),
            ["SG102"]
        );
        assert_eq!(
            rules(&old, &with_struct(vec![p("admin", "Address")])),
            ["SG103"]
        );
        assert_eq!(
            rules(
                &old,
                &with_struct(vec![p("admin", "Address"), p("fee", "u64")])
            ),
            ["SG104"]
        );
    }

    #[test]
    fn soroban_sdk_29_decodes_named_structs_leniently() {
        let old = with_struct(vec![p("admin", "Address"), p("fee", "u32")]);
        let lenient = |mut i: Interface| {
            i.sdk_version = Some("30.1.0#abc".into());
            i
        };
        // Removing a field and adding an Option field are safe...
        let f = compare(
            &old,
            &lenient(with_struct(vec![
                p("admin", "Address"),
                p("memo", "Option<u32>"),
            ])),
        );
        assert!(f.iter().all(|f| f.severity == Severity::Info), "{f:?}");
        // ...adding a required field is not.
        assert_eq!(
            rules(
                &old,
                &lenient(with_struct(vec![
                    p("admin", "Address"),
                    p("fee", "u32"),
                    p("cap", "i128")
                ]))
            ),
            ["SG102"]
        );
        // T to Option<T> is safe on any version.
        assert_eq!(
            rules(
                &old,
                &with_struct(vec![p("admin", "Address"), p("fee", "Option<u32>")])
            ),
            ["SG107"]
        );
    }

    #[test]
    fn messages_explain_option_and_unit_changes() {
        let old = with_struct(vec![p("fee", "Option<u32>")]);
        let f = compare(&old, &with_struct(vec![p("fee", "u32")]));
        assert_eq!(f[0].rule, "SG104");
        assert!(f[0].message.contains("`None`"), "{}", f[0].message);

        let mk = |payload: &[&str]| {
            let mut i = Interface::default();
            i.unions.insert(
                "DataKey".into(),
                Union {
                    cases: [(
                        "Admin".to_string(),
                        payload.iter().map(|s| s.to_string()).collect(),
                    )]
                    .into(),
                },
            );
            i
        };
        let f = compare(&mk(&[]), &mk(&["u32"]));
        assert!(
            f[0].message.starts_with("unit variant now carries (u32)"),
            "{}",
            f[0].message
        );
    }

    #[test]
    fn tuple_struct_is_positional() {
        let old = with_struct(vec![p("0", "u32"), p("1", "Address")]);
        assert_eq!(
            rules(&old, &with_struct(vec![p("0", "Address"), p("1", "u32")])),
            ["SG104", "SG104"]
        );
    }

    #[test]
    fn union_variants() {
        let mk = |cases: &[(&str, &[&str])]| {
            let mut i = Interface::default();
            i.unions.insert(
                "DataKey".into(),
                Union {
                    cases: cases
                        .iter()
                        .map(|(c, t)| (c.to_string(), t.iter().map(|s| s.to_string()).collect()))
                        .collect(),
                },
            );
            i
        };
        let old = mk(&[("Admin", &[]), ("Balance", &["Address"])]);
        assert_eq!(
            rules(
                &old,
                &mk(&[("Admin", &[]), ("Balance", &["Address"]), ("Paused", &[])])
            ),
            ["SG113"]
        );
        assert_eq!(rules(&old, &mk(&[("Balance", &["Address"])])), ["SG111"]);
        assert_eq!(
            rules(
                &old,
                &mk(&[("Admin", &[]), ("Balance", &["Address", "u32"])])
            ),
            ["SG112"]
        );
    }

    #[test]
    fn integer_enum_values_are_identity() {
        let mk = |cases: &[(&str, u32)]| {
            let mut i = Interface::default();
            i.enums.insert(
                "Status".into(),
                IntEnum {
                    cases: cases.iter().map(|(c, v)| (c.to_string(), *v)).collect(),
                },
            );
            i
        };
        let old = mk(&[("Open", 0), ("Closed", 1)]);
        assert_eq!(rules(&old, &mk(&[("Open", 0), ("Closed", 2)])), ["SG122"]);
        assert_eq!(rules(&old, &mk(&[("Open", 0), ("Done", 1)])), ["SG123"]);
        assert_eq!(rules(&old, &mk(&[("Open", 0)])), ["SG121"]);
    }

    #[test]
    fn function_changes() {
        let mk = |inputs: Vec<Param>, output: Option<&str>| {
            let mut i = Interface::default();
            i.functions.insert(
                "transfer".into(),
                Function {
                    inputs,
                    output: output.map(Into::into),
                },
            );
            i
        };
        let old = mk(vec![p("from", "Address"), p("amount", "i128")], None);
        assert_eq!(
            rules(
                &old,
                &mk(vec![p("from", "Address"), p("value", "i128")], None)
            ),
            ["SG004"]
        );
        assert_eq!(
            rules(
                &old,
                &mk(vec![p("from", "Address"), p("amount", "u64")], None)
            ),
            ["SG003"]
        );
        assert_eq!(
            rules(&old, &mk(vec![p("from", "Address")], None)),
            ["SG002"]
        );
        assert_eq!(
            rules(
                &old,
                &mk(
                    vec![p("from", "Address"), p("amount", "i128")],
                    Some("bool")
                )
            ),
            ["SG005"]
        );
        assert_eq!(rules(&old, &Interface::default()), ["SG001"]);
    }

    #[test]
    fn widening_to_val_is_a_warning() {
        let mk = |ty: &str| {
            let mut i = Interface::default();
            i.functions.insert(
                "set".into(),
                Function {
                    inputs: vec![p("v", ty)],
                    output: None,
                },
            );
            i
        };
        let widened = compare(&mk("u32"), &mk("Val"));
        assert_eq!(widened.len(), 1);
        assert_eq!(
            (widened[0].rule, widened[0].severity),
            ("SG003", Severity::Warning)
        );
        let narrowed = compare(&mk("Val"), &mk("u32"));
        assert_eq!(narrowed[0].severity, Severity::Breaking);
    }

    #[test]
    fn constructor_and_upgrade_entry_point() {
        let f = || Function {
            inputs: vec![],
            output: None,
        };
        let mut old = Interface::default();
        old.functions.insert("upgrade".into(), f());
        let mut new = Interface::default();
        new.functions.insert("__constructor".into(), f());
        assert_eq!(rules(&old, &new), ["SG008", "SG007"]);
    }

    #[test]
    fn alternative_upgrade_names_get_sg008() {
        let mut old = Interface::default();
        old.functions.insert(
            "upgrade_contract".into(),
            Function {
                inputs: vec![p("hash", "BytesN<32>")],
                output: None,
            },
        );
        assert_eq!(rules(&old, &Interface::default()), ["SG008"]);
    }

    #[test]
    fn allow_marks_matching_findings() {
        let old = with_struct(vec![p("fee", "u32")]);
        let mut f = compare(&old, &with_struct(vec![p("fee", "u64")]));
        allow(&mut f, &["sg104".parse().unwrap()]);
        assert!(f[0].allowed);
        assert!("SG999".parse::<Allow>().is_err());
        // Every documented id parses.
        for id in RULE_IDS {
            assert!(id.parse::<Allow>().is_ok());
        }
    }

    #[test]
    fn allow_can_target_one_subject() {
        let mut old = Interface::default();
        for name in ["legacy_mint", "burn"] {
            old.functions.insert(
                name.into(),
                Function {
                    inputs: vec![],
                    output: None,
                },
            );
        }
        let mut f = compare(&old, &Interface::default());
        allow(&mut f, &["SG001:legacy_mint".parse().unwrap()]);
        let allowed: Vec<_> = f
            .iter()
            .filter(|f| f.allowed)
            .map(|f| f.subject.as_str())
            .collect();
        assert_eq!(allowed, ["legacy_mint"]);
        assert!("SG001:".parse::<Allow>().is_err());
    }

    #[test]
    fn every_rule_is_documented() {
        for id in RULE_IDS {
            let doc = explain(id).unwrap_or_else(|| panic!("{id} has no section in docs/rules.md"));
            assert!(doc.starts_with(&format!("## {id}:")), "{id}: {doc}");
        }
        assert!(explain("sg999").is_none());
    }

    fn with_event(data_format: &str, data: Vec<Param>) -> Interface {
        let mut i = Interface::default();
        i.events.insert(
            "Deposited".into(),
            Event {
                prefix_topics: vec!["deposited".into()],
                topics: vec![],
                data,
                data_format: data_format.into(),
            },
        );
        i
    }

    #[test]
    fn event_data_format_change_is_explained() {
        let old = with_event("map", vec![p("amount", "i128")]);
        let f = compare(&old, &with_event("vec", vec![p("amount", "i128")]));
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].rule, "SG303");
        assert!(
            f[0].message
                .starts_with("data format changed from map to vec"),
            "{}",
            f[0].message
        );
        let f = compare(&old, &with_event("map", vec![p("amount", "u64")]));
        assert!(
            f[0].message.starts_with("data changed from"),
            "{}",
            f[0].message
        );
    }

    #[test]
    fn reordered_arguments_are_breaking() {
        let mk = |inputs: Vec<Param>| {
            let mut i = Interface::default();
            i.functions.insert(
                "transfer".into(),
                Function {
                    inputs,
                    output: None,
                },
            );
            i
        };
        let old = mk(vec![
            p("from", "Address"),
            p("to", "Address"),
            p("amount", "i128"),
        ]);
        let new = mk(vec![
            p("to", "Address"),
            p("from", "Address"),
            p("amount", "i128"),
        ]);
        let f = compare(&old, &new);
        assert_eq!(
            f.iter().map(|f| f.rule).collect::<Vec<_>>(),
            ["SG009", "SG009"]
        );
        assert!(f.iter().all(|f| f.severity == Severity::Breaking));
        assert!(
            f[0].message.contains("moved from position"),
            "{}",
            f[0].message
        );
        // A plain rename is still SG004.
        let renamed = mk(vec![
            p("sender", "Address"),
            p("to", "Address"),
            p("amount", "i128"),
        ]);
        assert_eq!(rules(&old, &renamed), ["SG004"]);
    }

    #[test]
    fn becoming_fallible_is_a_warning() {
        let mk = |output: Option<&str>| {
            let mut i = Interface::default();
            i.functions.insert(
                "withdraw".into(),
                Function {
                    inputs: vec![],
                    output: output.map(Into::into),
                },
            );
            i
        };
        let f = compare(&mk(Some("i128")), &mk(Some("Result<i128, VaultError>")));
        assert_eq!((f[0].rule, f[0].severity), ("SG005", Severity::Warning));
        let f = compare(&mk(None), &mk(Some("Result<(), VaultError>")));
        assert_eq!(f[0].severity, Severity::Warning);
        // A different success type is still breaking.
        let f = compare(&mk(Some("i128")), &mk(Some("Result<u64, VaultError>")));
        assert_eq!(f[0].severity, Severity::Breaking);
    }

    #[test]
    fn constructor_change_shows_arguments() {
        let mk = |inputs: Vec<Param>| {
            let mut i = Interface::default();
            i.functions.insert(
                "__constructor".into(),
                Function {
                    inputs,
                    output: None,
                },
            );
            i
        };
        let old = mk(vec![p("admin", "Address"), p("token", "Address")]);
        let new = mk(vec![p("admin", "Address")]);
        let f = compare(&old, &new);
        assert_eq!((f[0].rule, f[0].severity), ("SG007", Severity::Warning));
        assert!(
            f[0].message
                .contains("from (admin: Address, token: Address) to (admin: Address)"),
            "{}",
            f[0].message
        );
    }

    #[test]
    fn renamed_error_enum_is_info() {
        let mk = |name: &str, cases: &[(&str, u32)]| {
            let mut i = Interface::default();
            i.errors.insert(
                name.into(),
                IntEnum {
                    cases: cases.iter().map(|(c, v)| (c.to_string(), *v)).collect(),
                },
            );
            i
        };
        let cases = [("InsufficientBalance", 1), ("Paused", 2)];
        let f = compare(&mk("VaultError", &cases), &mk("Error", &cases));
        assert_eq!(
            rules(&mk("VaultError", &cases), &mk("Error", &cases)),
            ["SG204"]
        );
        assert!(
            f[0].message.contains("from `VaultError` to `Error`"),
            "{}",
            f[0].message
        );
        // A renamed enum with a renumbered case is not just a rename.
        let moved = [("InsufficientBalance", 1), ("Paused", 3)];
        assert!(!rules(&mk("VaultError", &cases), &mk("Error", &moved)).contains(&"SG204"));
    }

    #[test]
    fn sort_order_ignores_input_order() {
        let old = {
            let mut i = with_struct(vec![p("fee", "u32"), p("owner", "Address")]);
            for name in ["a", "b", "c"] {
                i.functions.insert(
                    name.into(),
                    Function {
                        inputs: vec![p("x", "u32")],
                        output: None,
                    },
                );
            }
            i
        };
        let new = {
            let mut i = with_struct(vec![p("fee", "u64")]);
            i.functions.insert(
                "b".into(),
                Function {
                    inputs: vec![p("y", "u32")],
                    output: None,
                },
            );
            i.functions.insert(
                "d".into(),
                Function {
                    inputs: vec![],
                    output: None,
                },
            );
            i
        };
        let expected = compare(&old, &new);
        assert!(expected.len() >= 5);
        // Every rotation and its reverse sorts back to the same order.
        for k in 0..expected.len() {
            for reverse in [false, true] {
                let mut shuffled = expected.clone();
                shuffled.rotate_left(k);
                if reverse {
                    shuffled.reverse();
                }
                sort(&mut shuffled);
                assert_eq!(shuffled, expected);
            }
        }
        assert!(expected.windows(2).all(|w| w[0].severity >= w[1].severity));
    }

    #[test]
    fn breaking_findings_sort_first() {
        let mut old = with_struct(vec![p("fee", "u32")]);
        old.functions.insert(
            "f".into(),
            Function {
                inputs: vec![],
                output: None,
            },
        );
        let mut new = with_struct(vec![p("fee", "u32")]);
        new.functions.insert(
            "g".into(),
            Function {
                inputs: vec![],
                output: None,
            },
        );
        let f = compare(&old, &new);
        assert_eq!(f[0].severity, Severity::Breaking);
        assert_eq!(f.last().unwrap().severity, Severity::Info);
    }
}
