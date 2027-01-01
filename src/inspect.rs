//! Rendering one build's interface for people: what `sorograft inspect`
//! prints. Library users (the web app, editor plugins) can show the same
//! listing.

use crate::model::{Interface, Param};

/// The interface as an indented listing: soroban-sdk version, functions,
/// structs, enums with data, integer enums, errors and events, each section
/// with its count.
pub fn text(i: &Interface) -> String {
    let mut out = format!(
        "built with soroban-sdk {}\n",
        i.sdk_version.as_deref().unwrap_or("(not recorded)")
    );
    if let Some(rust) = &i.rust_version {
        out.push_str(&format!("built with rustc {rust}\n"));
    }
    let params = |ps: &[Param]| {
        ps.iter()
            .map(|p| format!("{}: {}", p.name, p.ty))
            .collect::<Vec<_>>()
            .join(", ")
    };
    out.push_str(&format!("functions ({})\n", i.functions.len()));
    for (n, f) in &i.functions {
        out.push_str(&format!(
            "  {n}({}){}\n",
            params(&f.inputs),
            f.output
                .as_ref()
                .map(|o| format!(" -> {o}"))
                .unwrap_or_default()
        ));
    }
    if !i.structs.is_empty() {
        out.push_str(&format!("structs ({})\n", i.structs.len()));
        for (n, s) in &i.structs {
            out.push_str(&format!("  {n} {{ {} }}\n", params(&s.fields)));
        }
    }
    if !i.unions.is_empty() {
        out.push_str(&format!("enums with data ({})\n", i.unions.len()));
        for (n, u) in &i.unions {
            let cases: Vec<String> = u
                .cases
                .iter()
                .map(|(c, t)| {
                    if t.is_empty() {
                        c.clone()
                    } else {
                        format!("{c}({})", t.join(", "))
                    }
                })
                .collect();
            out.push_str(&format!("  {n} {{ {} }}\n", cases.join(", ")));
        }
    }
    for (title, map) in [("integer enums", &i.enums), ("errors", &i.errors)] {
        if !map.is_empty() {
            out.push_str(&format!("{title} ({})\n", map.len()));
            for (n, e) in map {
                let cases: Vec<String> =
                    e.cases.iter().map(|(c, v)| format!("{c} = {v}")).collect();
                out.push_str(&format!("  {n} {{ {} }}\n", cases.join(", ")));
            }
        }
    }
    if !i.events.is_empty() {
        out.push_str(&format!("events ({})\n", i.events.len()));
        for (n, e) in &i.events {
            out.push_str(&format!(
                "  {n} topics [{}{}] data {} ({})\n",
                e.prefix_topics.join(", "),
                if e.topics.is_empty() {
                    String::new()
                } else {
                    format!(", {}", params(&e.topics))
                },
                e.data_format,
                params(&e.data)
            ));
        }
    }
    out
}
