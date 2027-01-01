use std::path::PathBuf;
use std::process::ExitCode;

use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use sorograft::compare::{allow, compare, explain, Allow, Severity, RULE_IDS};
use sorograft::report::{self, Verdict};
use sorograft::spec;

/// `sorograft --version`: the crate version and the soroban-spec version
/// that decides which spec format sorograft can read. A test checks it
/// against `Cargo.toml`.
const LONG_VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), " (soroban-spec 30.1.0)");

/// Catch breaking Soroban contract upgrades before they ship.
#[derive(Parser)]
#[command(version, long_version = LONG_VERSION, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Compare the deployed build with the new one and report what breaks
    Check {
        /// The wasm that is deployed today (`-` reads standard input)
        old: PathBuf,
        /// The wasm you are about to upgrade to (`-` reads standard input)
        new: PathBuf,
        /// Output format
        #[arg(short, long, value_enum, default_value_t = Format::Text)]
        format: Format,
        /// Also fail (exit 1) on warnings, not only on breaking changes
        #[arg(long)]
        deny_warnings: bool,
        /// Show info findings (additions) in the text output too
        #[arg(long)]
        all: bool,
        /// Expected findings: rule ids that are reported but don't fail the
        /// check, e.g. `--allow SG004,SG301`, or one subject only with
        /// `RULE:subject`, e.g. `SG001:legacy_mint` (repeatable)
        #[arg(long, value_delimiter = ',', value_name = "RULES")]
        allow: Vec<Allow>,
        /// Print only the verdict line (text output; other formats are
        /// unchanged). The exit code is the same.
        #[arg(short, long)]
        quiet: bool,
    },
    /// Print the interface sorograft reads from a wasm: functions, types,
    /// errors and events
    Inspect {
        wasm: PathBuf,
        /// Output format (text or json)
        #[arg(short, long, value_enum, default_value_t = Format::Text)]
        format: Format,
    },
    /// Explain a rule: what changed, what breaks on chain, what to do
    Explain {
        /// A rule id such as SG102 (case-insensitive)
        rule: String,
    },
    /// Print a shell completion script, e.g.
    /// `sorograft completions zsh > ~/.zfunc/_sorograft`
    Completions {
        #[arg(value_enum)]
        shell: Shell,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Shell {
    Bash,
    Zsh,
    Fish,
    Powershell,
    Elvish,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Markdown,
    Json,
    /// SARIF 2.1.0 for GitHub code scanning (check only)
    Sarif,
    /// JUnit XML for CI dashboards (check only)
    Junit,
}

/// Exit codes: 0 safe, 1 breaking (or warnings with --deny-warnings),
/// 2 bad input. Documented in docs/exit-codes.md.
fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, spec::SpecError> {
    match cli.command {
        Command::Check {
            old,
            new,
            format,
            deny_warnings,
            all,
            allow: allows,
            quiet,
        } => {
            if spec::is_stdin(&old) && spec::is_stdin(&new) {
                eprintln!("error: only one of old and new can be read from standard input (-)");
                return Ok(ExitCode::from(2));
            }
            let (old_iface, new_iface) = match (spec::load(&old), spec::load(&new)) {
                (Ok(o), Ok(n)) => (o, n),
                (Err(e), Ok(_)) | (Ok(_), Err(e)) => return Err(e),
                (Err(a), Err(b)) => {
                    eprintln!("error: {a}");
                    return Err(b);
                }
            };
            // Comparing a build with itself is almost always a CI mistake.
            let either_stdin = spec::is_stdin(&old) || spec::is_stdin(&new);
            if !either_stdin && std::fs::read(&old).ok() == std::fs::read(&new).ok() {
                eprintln!(
                    "warning: old and new are identical: {} and {}",
                    old.display(),
                    new.display()
                );
            }
            let mut findings = compare(&old_iface, &new_iface);
            allow(&mut findings, &allows);
            match format {
                Format::Text if quiet => {
                    let text = report::text_styled(&findings, all, use_color());
                    println!("{}", text.lines().last().unwrap_or_default());
                }
                Format::Text => print!(
                    "{}\n{}",
                    report::sdk_line(&old_iface, &new_iface),
                    report::text_styled(&findings, all, use_color())
                ),
                Format::Markdown => print!(
                    "{}",
                    report::markdown_with_builds(&findings, &old_iface, &new_iface)
                ),
                Format::Json => println!(
                    "{}",
                    report::json_with_builds(
                        &findings,
                        report::Build::new(&old.to_string_lossy(), &old_iface),
                        report::Build::new(&new.to_string_lossy(), &new_iface),
                    )
                ),
                Format::Sarif => println!("{}", report::sarif(&findings, &new.to_string_lossy())),
                Format::Junit => print!("{}", report::junit(&findings)),
            }
            // Someone running `-f json` by hand sees the verdict too; piped
            // or redirected stdout stays pure JSON and stderr stays quiet.
            if matches!(format, Format::Json)
                && std::io::IsTerminal::is_terminal(&std::io::stdout())
            {
                eprintln!("{}", report::verdict_line(&findings));
            }
            let fail = match Verdict::of(&findings) {
                Verdict::Breaking => true,
                Verdict::NeedsAttention => deny_warnings,
                Verdict::Compatible => false,
            };
            debug_assert!(
                !fail
                    || findings
                        .iter()
                        .any(|f| !f.allowed && f.severity >= Severity::Warning)
            );
            Ok(if fail {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            })
        }
        Command::Explain { rule } => match explain(&rule) {
            Some(text) => {
                println!("{text}");
                Ok(ExitCode::SUCCESS)
            }
            None => {
                eprintln!(
                    "error: `{rule}` is not a sorograft rule id. Known rules: {}",
                    RULE_IDS.join(", ")
                );
                Ok(ExitCode::from(2))
            }
        },
        Command::Completions { shell } => {
            use clap_complete::{generate, shells};
            let mut cmd = Cli::command();
            let out = &mut std::io::stdout();
            match shell {
                Shell::Bash => generate(shells::Bash, &mut cmd, "sorograft", out),
                Shell::Zsh => generate(shells::Zsh, &mut cmd, "sorograft", out),
                Shell::Fish => generate(shells::Fish, &mut cmd, "sorograft", out),
                Shell::Powershell => generate(shells::PowerShell, &mut cmd, "sorograft", out),
                Shell::Elvish => generate(shells::Elvish, &mut cmd, "sorograft", out),
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Inspect { wasm, format } => {
            let iface = spec::load(&wasm)?;
            match format {
                Format::Json => println!(
                    "{}",
                    serde_json::to_string_pretty(&iface).expect("interface serialises")
                ),
                _ => print!("{}", sorograft::inspect::text(&iface)),
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

/// Colour only for a terminal, and never when `NO_COLOR` is set to
/// anything non-empty (<https://no-color.org>).
fn use_color() -> bool {
    use std::io::IsTerminal;
    std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
}
