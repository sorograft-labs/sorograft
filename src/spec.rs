//! Reading a contract's interface from a wasm file.

use std::path::Path;

use stellar_xdr::{
    ScSpecEntry, ScSpecEventDataFormat, ScSpecEventParamLocationV0, ScSpecTypeDef,
    ScSpecUdtUnionCaseV0,
};

use crate::model::{Event, Function, IntEnum, Interface, Param, Struct, Union};

#[derive(Debug, thiserror::Error)]
pub enum SpecError {
    #[error("reading {path}: {source}{}", contract_id_hint(path))]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error(
        "{path} has no contract spec: {reason} (is it a Soroban contract built with soroban-sdk?)"
    )]
    NoSpec { path: String, reason: String },
}

/// Whether `s` looks like a contract strkey: `C` and 55 more base32
/// characters (A-Z, 2-7).
pub fn looks_like_contract_id(s: &str) -> bool {
    s.len() == 56
        && s.starts_with('C')
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b))
}

/// When a "path" is really a contract ID, say how to get its wasm.
fn contract_id_hint(path: &str) -> String {
    if looks_like_contract_id(path) {
        format!(
            "\n  hint: that looks like a contract ID, not a file. Fetch its wasm first:\n  stellar contract fetch --id {path} --network <network> -o deployed.wasm"
        )
    } else {
        String::new()
    }
}

/// Reads the `contractspecv0` custom section of the wasm at `path`.
///
/// The path `-` reads the wasm from standard input, so a build can be piped
/// in (`stellar contract fetch --id C... | sorograft check - new.wasm`).
pub fn load(path: &Path) -> Result<Interface, SpecError> {
    let wasm = read_input(path)?;
    from_wasm(&wasm).map_err(|reason| SpecError::NoSpec {
        path: display(path),
        reason,
    })
}

/// Whether `path` means standard input.
pub fn is_stdin(path: &Path) -> bool {
    path.as_os_str() == "-"
}

fn display(path: &Path) -> String {
    if is_stdin(path) {
        "standard input".into()
    } else {
        path.display().to_string()
    }
}

/// Reads the bytes of a build: a file, or standard input for `-`.
pub fn read_input(path: &Path) -> Result<Vec<u8>, SpecError> {
    let result = if is_stdin(path) {
        let mut buf = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut buf).map(|_| buf)
    } else {
        std::fs::read(path)
    };
    result.map_err(|source| SpecError::Read {
        path: display(path),
        source,
    })
}

/// Reads the interface from wasm bytes.
pub fn from_wasm(wasm: &[u8]) -> Result<Interface, String> {
    if !wasm.starts_with(b"\0asm") {
        return Err("it is not a wasm file (no `\\0asm` header)".into());
    }
    let entries = soroban_spec::read::from_wasm(wasm).map_err(|e| e.to_string())?;
    let mut iface = from_entries(&entries);
    iface.sdk_version = meta(wasm, "rssdkver");
    iface.rust_version = meta(wasm, "rsver");
    Ok(iface)
}

/// Reads one key from the `contractmetav0` custom section, if present.
pub fn meta(wasm: &[u8], key: &str) -> Option<String> {
    use stellar_xdr::{Limited, Limits, ReadXdr, ScMetaEntry};
    for payload in wasmparser::Parser::new(0).parse_all(wasm) {
        let Ok(wasmparser::Payload::CustomSection(section)) = payload else {
            continue;
        };
        if section.name() != "contractmetav0" {
            continue;
        }
        let mut cursor = Limited::new(std::io::Cursor::new(section.data()), Limits::none());
        for entry in ScMetaEntry::read_xdr_iter(&mut cursor) {
            let Ok(ScMetaEntry::ScMetaV0(v)) = entry else {
                break;
            };
            if v.key.to_utf8_string_lossy() == key {
                return Some(v.val.to_utf8_string_lossy());
            }
        }
    }
    None
}

/// Normalises spec entries into an [`Interface`].
pub fn from_entries(entries: &[ScSpecEntry]) -> Interface {
    let mut out = Interface::default();
    for entry in entries {
        match entry {
            ScSpecEntry::FunctionV0(f) => {
                // `__constructor` is kept: the rules treat it specially
                // (it never runs on upgrade).
                let name = f.name.to_utf8_string_lossy();
                out.functions.insert(
                    name,
                    Function {
                        inputs: f
                            .inputs
                            .iter()
                            .map(|i| Param {
                                name: i.name.to_utf8_string_lossy(),
                                ty: render(&i.type_),
                            })
                            .collect(),
                        output: f.outputs.first().map(render),
                    },
                );
            }
            ScSpecEntry::UdtStructV0(s) => {
                out.structs.insert(
                    s.name.to_utf8_string_lossy(),
                    Struct {
                        fields: s
                            .fields
                            .iter()
                            .map(|f| Param {
                                name: f.name.to_utf8_string_lossy(),
                                ty: render(&f.type_),
                            })
                            .collect(),
                    },
                );
            }
            ScSpecEntry::UdtUnionV0(u) => {
                let cases = u
                    .cases
                    .iter()
                    .map(|c| match c {
                        ScSpecUdtUnionCaseV0::VoidV0(v) => (v.name.to_utf8_string_lossy(), vec![]),
                        ScSpecUdtUnionCaseV0::TupleV0(t) => (
                            t.name.to_utf8_string_lossy(),
                            t.type_.iter().map(render).collect(),
                        ),
                    })
                    .collect();
                out.unions
                    .insert(u.name.to_utf8_string_lossy(), Union { cases });
            }
            ScSpecEntry::UdtEnumV0(e) => {
                let cases = e
                    .cases
                    .iter()
                    .map(|c| (c.name.to_utf8_string_lossy(), c.value))
                    .collect();
                out.enums
                    .insert(e.name.to_utf8_string_lossy(), IntEnum { cases });
            }
            ScSpecEntry::UdtErrorEnumV0(e) => {
                let cases = e
                    .cases
                    .iter()
                    .map(|c| (c.name.to_utf8_string_lossy(), c.value))
                    .collect();
                out.errors
                    .insert(e.name.to_utf8_string_lossy(), IntEnum { cases });
            }
            ScSpecEntry::EventV0(e) => {
                let mut topics = vec![];
                let mut data = vec![];
                for p in e.params.iter() {
                    let param = Param {
                        name: p.name.to_utf8_string_lossy(),
                        ty: render(&p.type_),
                    };
                    match p.location {
                        ScSpecEventParamLocationV0::TopicList => topics.push(param),
                        ScSpecEventParamLocationV0::Data => data.push(param),
                    }
                }
                out.events.insert(
                    e.name.to_utf8_string_lossy(),
                    Event {
                        prefix_topics: e
                            .prefix_topics
                            .iter()
                            .map(|t| t.to_utf8_string_lossy())
                            .collect(),
                        topics,
                        data,
                        data_format: match e.data_format {
                            ScSpecEventDataFormat::SingleValue => "single-value",
                            ScSpecEventDataFormat::Vec => "vec",
                            ScSpecEventDataFormat::Map => "map",
                        }
                        .to_string(),
                    },
                );
            }
        }
    }
    out
}

/// A spec type in the form a developer writes it in Rust.
///
/// Two types are the same when they render the same, which is how the
/// rules compare them.
///
/// `ScSpecTypeDef::Val` renders as `Val`: a parameter of that type accepts
/// any value. So a change from `u32` to `Val` is a *widening*: every call
/// that worked still works, although the rules currently report it as a
/// type change (SG003). Narrowing from `Val` to a concrete type really
/// does break callers that passed something else. See #27 for treating
/// widening to `Val` as a warning.
pub fn render(t: &ScSpecTypeDef) -> String {
    match t {
        ScSpecTypeDef::Val => "Val".into(),
        ScSpecTypeDef::Bool => "bool".into(),
        ScSpecTypeDef::Void => "()".into(),
        ScSpecTypeDef::Error => "Error".into(),
        ScSpecTypeDef::U32 => "u32".into(),
        ScSpecTypeDef::I32 => "i32".into(),
        ScSpecTypeDef::U64 => "u64".into(),
        ScSpecTypeDef::I64 => "i64".into(),
        ScSpecTypeDef::Timepoint => "Timepoint".into(),
        ScSpecTypeDef::Duration => "Duration".into(),
        ScSpecTypeDef::U128 => "u128".into(),
        ScSpecTypeDef::I128 => "i128".into(),
        ScSpecTypeDef::U256 => "U256".into(),
        ScSpecTypeDef::I256 => "I256".into(),
        ScSpecTypeDef::Bytes => "Bytes".into(),
        ScSpecTypeDef::String => "String".into(),
        ScSpecTypeDef::Symbol => "Symbol".into(),
        ScSpecTypeDef::Address => "Address".into(),
        ScSpecTypeDef::MuxedAddress => "MuxedAddress".into(),
        ScSpecTypeDef::Option(o) => format!("Option<{}>", render(&o.value_type)),
        ScSpecTypeDef::Result(r) => {
            format!("Result<{}, {}>", render(&r.ok_type), render(&r.error_type))
        }
        ScSpecTypeDef::Vec(v) => format!("Vec<{}>", render(&v.element_type)),
        ScSpecTypeDef::Map(m) => {
            format!("Map<{}, {}>", render(&m.key_type), render(&m.value_type))
        }
        ScSpecTypeDef::Tuple(t) => format!(
            "({})",
            t.value_types
                .iter()
                .map(render)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        ScSpecTypeDef::BytesN(b) => format!("BytesN<{}>", b.n),
        ScSpecTypeDef::Udt(u) => u.name.to_utf8_string_lossy(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_rust_version_from_contract_meta() {
        let wasm = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/vault-v1.wasm"
        ))
        .unwrap();
        let rust = meta(&wasm, "rsver").expect("the fixture records rsver");
        assert!(rust.starts_with('1'), "{rust}");
        assert_eq!(from_wasm(&wasm).unwrap().rust_version, Some(rust));
    }

    #[test]
    fn non_wasm_input_is_named_as_such() {
        let err = from_wasm(b"[package]\nname = \"x\"\n").unwrap_err();
        assert!(err.contains("not a wasm file"), "{err}");
    }

    #[test]
    fn recognises_contract_ids() {
        assert!(looks_like_contract_id(
            "CCEBVDYM32YNYCVNRXQKDFFPISJJCV557CDZEIRBEE4NCV4KHPQ44HGF"
        ));
        // Account IDs, short strings and lower case are not contract IDs.
        assert!(!looks_like_contract_id(
            "GCEBVDYM32YNYCVNRXQKDFFPISJJCV557CDZEIRBEE4NCV4KHPQ44HGF"
        ));
        assert!(!looks_like_contract_id("CABC"));
        assert!(!looks_like_contract_id(
            "cceBVDYM32YNYCVNRXQKDFFPISJJCV557CDZEIRBEE4NCV4KHPQ44HGF"
        ));
    }
}
