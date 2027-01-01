//! A contract's interface, normalised from its `contractspecv0` entries into
//! plain Rust values that are easy to compare.
//!
//! Types are kept as their rendered Rust-like form (`Option<Vec<Address>>`,
//! `DataKey`), which is what a developer reads in their source and what the
//! report prints. Two types are the same when they render the same.

use std::collections::BTreeMap;

use serde::Serialize;

/// Everything sorograft compares between two builds of one contract.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Interface {
    /// The soroban-sdk version that built the wasm (`rssdkver` in the
    /// `contractmetav0` section), when recorded.
    pub sdk_version: Option<String>,
    /// The Rust compiler version that built the wasm (`rsver` in the
    /// `contractmetav0` section), when recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rust_version: Option<String>,
    pub functions: BTreeMap<String, Function>,
    pub structs: BTreeMap<String, Struct>,
    pub unions: BTreeMap<String, Union>,
    pub enums: BTreeMap<String, IntEnum>,
    pub errors: BTreeMap<String, IntEnum>,
    pub events: BTreeMap<String, Event>,
}

impl Interface {
    /// The major soroban-sdk version, e.g. `30` for `30.1.0#abc`.
    pub fn sdk_major(&self) -> Option<u64> {
        self.sdk_version
            .as_deref()?
            .split(['.', '#', '-', '+'])
            .next()?
            .parse()
            .ok()
    }

    /// soroban-sdk 29 and later decode a named struct from storage
    /// leniently: keys the struct no longer has are ignored, and a missing
    /// key reads as `Void`, which decodes as `None` for an `Option` field.
    /// Earlier versions require the stored keys to match exactly. Unknown
    /// versions are treated as strict, so findings err on the safe side.
    pub fn lenient_struct_decode(&self) -> bool {
        self.sdk_major().is_some_and(|m| m >= 29)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Function {
    pub inputs: Vec<Param>,
    /// `None` for a function that returns nothing.
    pub output: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Param {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
}

/// A `#[contracttype]` struct.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Struct {
    pub fields: Vec<Param>,
}

impl Struct {
    /// Tuple structs (`struct Pair(u32, u32)`) have fields named `0`, `1`...
    /// and are stored as a vector, by position. Named structs are stored as a
    /// map keyed by field name, so their field order does not matter.
    pub fn is_tuple(&self) -> bool {
        !self.fields.is_empty()
            && self
                .fields
                .iter()
                .enumerate()
                .all(|(i, f)| f.name == i.to_string())
    }
}

/// A `#[contracttype]` enum with data (or unit) variants, stored as
/// `[Symbol(case), payload...]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Union {
    /// Case name to payload types (empty for a unit case).
    pub cases: BTreeMap<String, Vec<String>>,
}

/// A `#[contracttype]` or `#[contracterror]` enum with integer values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IntEnum {
    /// Case name to value.
    pub cases: BTreeMap<String, u32>,
}

/// A `#[contractevent]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Event {
    pub prefix_topics: Vec<String>,
    pub topics: Vec<Param>,
    pub data: Vec<Param>,
    pub data_format: String,
}
