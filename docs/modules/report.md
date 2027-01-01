# Module: report

**Code:** `src/report.rs`. **Label:** `module:report`

`Verdict::of(findings)` reduces findings to `compatible`, `needs-attention` or `breaking`. `text`, `markdown` and `json` render the findings. The JSON shape carries a `format_version` and must stay backwards compatible within a version. The Markdown links every rule id to its section in `docs/rules.md`.

With `-f json` and stdout a terminal, the verdict line is also printed to stderr; piped output is pure JSON with nothing on stderr. In a colour terminal (`text` output, `NO_COLOR` unset) every rule id is an OSC 8 hyperlink to its section in `docs/rules.md`; terminals without OSC 8 show the plain id.
