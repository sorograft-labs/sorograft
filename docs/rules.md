# Rules

Every finding has a stable id. `sorograft explain <id>` prints any section below in the terminal. Severity reflects deployed reality: **breaking** means something that works today stops working after the upgrade; **warning** means it still works on chain, but clients, bindings or dashboards need attention; **info** is additive and safe.

| Rule | Severity | Area | Change |
|---|---|---|---|
| [SG001](#sg001) | breaking | interface | Function removed |
| [SG002](#sg002) | breaking | interface | Argument count changed |
| [SG003](#sg003) | breaking | interface | Argument type changed |
| [SG004](#sg004) | warning | interface | Argument renamed |
| [SG005](#sg005) | breaking (warning for `T` to `Result<T, E>`) | interface | Return type changed |
| [SG006](#sg006) | info | interface | Function added |
| [SG007](#sg007) | warning | interface | Constructor added or changed |
| [SG008](#sg008) | breaking | interface | `upgrade` removed |
| [SG009](#sg009) | breaking | interface | Arguments of the same type reordered |
| [SG101](#sg101) | breaking | storage | Type removed |
| [SG102](#sg102) | breaking (info for an `Option` field on soroban-sdk 29+) | storage | Field added (or tuple-struct length changed) |
| [SG103](#sg103) | breaking before soroban-sdk 29, info from 29 | storage | Field removed |
| [SG104](#sg104) | breaking | storage | Field type changed |
| [SG107](#sg107) | info | storage | Field made optional (`T` to `Option<T>`) |
| [SG105](#sg105) | info | storage | Named-struct fields reordered |
| [SG106](#sg106) | breaking | storage | Type changed kind |
| [SG111](#sg111) | breaking | storage | Enum variant removed |
| [SG112](#sg112) | breaking | storage | Enum variant payload changed |
| [SG113](#sg113) | info | storage | Enum variant added |
| [SG121](#sg121) | breaking | storage | Integer-enum case removed |
| [SG122](#sg122) | breaking | storage | Integer-enum value changed |
| [SG123](#sg123) | info | storage | Integer-enum case renamed, same value |
| [SG124](#sg124) | info | storage | Integer-enum case added |
| [SG131](#sg131) | info | storage | Type added |
| [SG201](#sg201) | warning | errors | Error code removed |
| [SG202](#sg202) | breaking | errors | Error code now means something else |
| [SG203](#sg203) | info | errors | Error code added |
| [SG204](#sg204) | info | errors | Error enum renamed, same codes |
| [SG301](#sg301) | warning | events | Event removed |
| [SG302](#sg302) | breaking | events | Event topics changed |
| [SG303](#sg303) | breaking | events | Event data changed |
| [SG304](#sg304) | info | events | Event added |

<a id="sg001"></a>

## SG001: Function removed

**breaking**, interface. Every transaction, contract or script calling it fails with a missing-function error after the upgrade.

**What to do:** Keep the function and make it forward to the new one, or deprecate it for a release first.

<a id="sg002"></a>

## SG002: Argument count changed

**breaking**, interface. Calls are positional. Existing callers pass the old number of arguments and fail.

**What to do:** Add a new function with the new signature and keep the old one.

<a id="sg003"></a>

## SG003: Argument type changed

**breaking**, interface. Callers send values of the old type; the host rejects the call when converting the argument.

**What to do:** As SG002.

**About `Val`:** a parameter typed `Val` accepts any value. Changing `u32` to `Val` widens the parameter, so old calls still work: sorograft reports that as a SG003 **warning**, because the function must now cope with any value. Changing `Val` to a concrete type narrows it and does break callers that passed anything else, so that stays breaking.

<a id="sg004"></a>

## SG004: Argument renamed

**warning**, interface. On chain nothing changes: arguments are positional. Generated TypeScript bindings and `stellar contract invoke -- --name value` use the name, so clients regenerated from the new spec and scripts using the old name disagree.

**What to do:** Fine if you regenerate bindings and update scripts; otherwise keep the old name.

<a id="sg005"></a>

## SG005: Return type changed

**breaking**, interface. Callers decode the result as the old type.

**What to do:** Add a new function.

**Exception: becoming fallible.** `T` to `Result<T, E>` (including `()` to `Result<(), E>`) is a **warning**. The host returns `Ok(v)` as plain `v` and turns `Err(code)` into a contract failure (soroban-env-host, `host/frame.rs`). So a successful call returns exactly what it did before, and callers already had to handle failures. Only generated bindings change: their method now returns a `Result`.

<a id="sg006"></a>

## SG006: Function added

**info**, interface. Additive.

<a id="sg007"></a>

## SG007: Constructor added or changed

**warning**, interface. `__constructor` runs only when a contract is deployed. An upgrade swaps the code and never calls it, so anything it would set up is missing on the upgraded contract.

**What to do:** Initialise new state lazily, or in a one-off `migrate` function called right after the upgrade.

When the constructor changes, the finding shows its old and new arguments, because deploy scripts for new instances must pass the new ones.

<a id="sg008"></a>

## SG008: `upgrade` removed

**breaking**, interface. The upgrade entry point is gone: once this build is live, nothing can call `update_current_contract_wasm` again and the contract is frozen. sorograft recognises the names `upgrade`, `upgrade_contract` and `update_code`; removing a differently named upgrader is reported as SG001.

**What to do:** Keep an upgrade function, unless freezing the contract is deliberate.

<a id="sg009"></a>

## SG009: Arguments of the same type reordered

**breaking**, interface. `transfer(from: Address, to: Address)` becoming `transfer(to: Address, from: Address)` keeps every type in place, so nothing fails to decode. But calls are positional: every existing caller now passes its `from` value as `to`. That silently does the wrong thing rather than failing, which makes it worse than SG003.

**What to do:** keep the old order, or add a new function and deprecate the old one.

<a id="sg101"></a>

## SG101: Type removed

**breaking**, storage. Values of the type already in storage can no longer be read by the new code.

**What to do:** Keep the type while any stored value uses it.

<a id="sg102"></a>

## SG102: Field added (or tuple-struct length changed)

**breaking**, storage. A named `#[contracttype]` struct is stored as a map keyed by field name. How it is read back depends on the soroban-sdk that built the **new** code, which sorograft reads from the wasm's `contractmetav0` section (`rssdkver`):

- **soroban-sdk 29 and later** read it with `sparse_map_unpack_to_slice`: a key missing from the stored map reads as `Void`. That decodes as `None` for an `Option<T>` field, so **adding an `Option` field is safe (info)**. Adding a required field still traps on every value stored before the upgrade.
- **Earlier versions** use `map_unpack_to_slice`, which requires the stored keys to match the struct exactly, so any added field breaks.

An unknown SDK version is treated as strict. A tuple struct is stored as a vector, so any length change breaks it on every version.

**What to do:** make the new field an `Option` (on soroban-sdk 29+), migrate stored values in a `migrate` function, or store the new data under a new key.

<a id="sg103"></a>

## SG103: Field removed

**breaking before soroban-sdk 29, info from 29.** soroban-sdk 29+ ignores stored keys the struct no longer has, so removing a field is safe. The old value stays in storage until the entry is rewritten. Earlier versions need an exact key match, so removal breaks.

<a id="sg104"></a>

## SG104: Field type changed

**breaking**, storage. The stored value has the old type.

**What to do:** As SG102.

<a id="sg107"></a>

## SG107: Field made optional

**info**, storage. A stored `T` still decodes as `Option<T>` (as `Some`), on every soroban-sdk version. The reverse, `Option<T>` to `T`, is SG104: any stored `None` would fail.

<a id="sg105"></a>

## SG105: Named-struct fields reordered

**info**, storage. Safe: named structs are stored by field name, not position.

<a id="sg106"></a>

## SG106: Type changed kind

**breaking**, storage. A struct, tuple struct, enum with data and integer enum are each encoded differently (map, vector, vector with a symbol, u32).

**What to do:** Keep the old type and add a new one.

<a id="sg111"></a>

## SG111: Enum variant removed

**breaking**, storage. Stored values using the variant no longer decode. If the enum is a storage key (`DataKey`), the entries under it become unreachable.

**What to do:** Keep the variant.

<a id="sg112"></a>

## SG112: Enum variant payload changed

**breaking**, storage. Stored values no longer decode, and a storage key built from the variant now points at different ledger entries: `Balance(addr)` and `Balance(addr, 0)` are different keys.

**What to do:** Add a new variant instead.

<a id="sg113"></a>

## SG113: Enum variant added

**info**, storage. Old data never used it. Clients that match every variant need updating.

<a id="sg121"></a>

## SG121: Integer-enum case removed

**breaking**, storage. Stored values equal to its number no longer decode.

**What to do:** Keep the case.

<a id="sg122"></a>

## SG122: Integer-enum value changed

**breaking**, storage. Integer enums are stored as their `u32` value. Stored values now mean a different case, or none.

**What to do:** Never renumber; add new cases with new numbers.

<a id="sg123"></a>

## SG123: Integer-enum case renamed, same value

**info**, storage. Storage only holds the number, so this is safe on chain.

<a id="sg124"></a>

## SG124: Integer-enum case added

**info**, storage. Additive.

<a id="sg131"></a>

## SG131: Type added

**info**, storage. Additive.

<a id="sg201"></a>

## SG201: Error code removed

**warning**, errors. Clients that handle the code will never see it again. Usually harmless, but worth knowing.

<a id="sg202"></a>

## SG202: Error code now means something else

**breaking**, errors. Clients see a contract error only as its number. Reusing a number makes them report the wrong failure.

**What to do:** Never reuse an error number; retire it and add a new one.

<a id="sg203"></a>

## SG203: Error code added

**info**, errors. Additive.

<a id="sg204"></a>

## SG204: Error enum renamed, same codes

**info**, errors. Renaming `VaultError` to `Error` while keeping every case and number changes nothing on chain: clients see a contract error only as its number. Generated TypeScript bindings and Rust clients name the enum, though, so code importing the old name needs updating.

<a id="sg301"></a>

## SG301: Event removed

**warning**, events. Indexers and dashboards that follow it go quiet.

<a id="sg302"></a>

## SG302: Event topics changed

**breaking**, events. Indexers filter events by topic. Changed prefix topics or topic fields mean they no longer match the new events.

**What to do:** Publish a new event with a new name and keep the old one for a while.

<a id="sg303"></a>

## SG303: Event data changed

**breaking**, events. Consumers decoding the event body as the old shape fail.

**What to do:** As SG302.

A change of data format alone (`single-value`, `vec`, `map`) with the same fields gets its own message: the values are the same, but the event body is a different shape.

<a id="sg304"></a>

## SG304: Event added

**info**, events. Additive.
