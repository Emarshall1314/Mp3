//! `cargo xtask <command>`: project automation that would otherwise live in shell scripts.
//!
//! Commands:
//!   fixtures [--out DIR] [--only GROUP...]  generate and self-check the test library (needs
//!                                           ffmpeg, sox, flac, lame, opusenc, oggenc, wavpack,
//!                                           python3, git, cmake)
//!   test                                    Rust + UI tests (generates fixtures first if missing)
//!   bench                                   performance budgets on a 200k-track library
//!   ci                                      everything CI runs: fmt, clippy, lint, typecheck, tests
//!   record-fixtures [--ai provider=model,...] [--mb "Album|Artist;..."|none] [--keys DATA_DIR]
//!                                           record real AI, MusicBrainz answers for Repair and
//!                                           Voice tests (needs the network and the AI keys)

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

type Result<T = ()> = std::result::Result<T, String>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (cmd, rest) = match args.split_first() {
        Some((cmd, rest)) => (cmd.as_str(), rest),
        None => {
            eprintln!("usage: cargo xtask <fixtures|test|bench|ci|record-fixtures> [args]");
            return ExitCode::from(2);
        }
    };
    let result = match cmd {
        "fixtures" => fixtures(rest),
        "test" => test(),
        "bench" => bench(),
        "ci" => ci(),
        "record-fixtures" => record_fixtures(rest),
        other => Err(format!("unknown command `{other}`")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("xtask: {err}");
            ExitCode::FAILURE
        }
    }
}

fn root() -> PathBuf {
    // xtask/ lives directly under the workspace root.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

/// Default fixture output directory; tests find it through `CADENZA_FIXTURES` or this path.
pub fn fixtures_dir() -> PathBuf {
    root().join("fixtures-out")
}

fn run(cmd: &mut Command) -> Result {
    let shown = format!("{cmd:?}");
    eprintln!("» {shown}");
    let status = cmd
        .current_dir(root())
        .status()
        .map_err(|e| format!("{shown}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{shown} failed: {status}"))
    }
}

/// Creates (once) a virtualenv with the fixture generator's pinned Python dependencies.
fn python_env() -> Result<PathBuf> {
    venv("fixtures-venv", "tools/fixtures/requirements.txt")
}

/// Creates (once) a virtualenv in `target/<name>` with pinned requirements.
fn venv(name: &str, requirements: &str) -> Result<PathBuf> {
    let venv = root().join("target").join(name);
    let python = venv.join("bin/python");
    let requirements = root().join(requirements);
    let stamp = venv.join(".requirements");
    let wanted = std::fs::read_to_string(&requirements).map_err(|e| e.to_string())?;
    if std::fs::read_to_string(&stamp).ok().as_deref() != Some(wanted.as_str()) {
        // --clear: a partly restored CI cache must not leave stale packages behind.
        run(Command::new("python3")
            .args(["-m", "venv", "--clear"])
            .arg(&venv))?;
        run(Command::new(&python)
            .args(["-m", "pip", "install", "-q", "-r"])
            .arg(&requirements))?;
        std::fs::write(&stamp, wanted).map_err(|e| e.to_string())?;
    }
    Ok(python)
}

/// Monkey's Audio has no distro package; build the encoder used for APE fixtures from a pinned
/// commit of the Unix port. It is a test-time tool only and never linked into Cadenza.
const MAC_REPO: &str = "https://github.com/fernandotcl/monkeys-audio";
const MAC_COMMIT: &str = "5fe956c7e67c13daa80518a4cc7001e9fa185297";

fn monkeys_audio() -> Result<PathBuf> {
    let src = root().join("target/tools/monkeys-audio");
    let bin = src.join("build/mac");
    if bin.exists() {
        return Ok(bin);
    }
    // Start from a clean clone: a CI cache can restore the directory without its build or `.git`.
    if src.exists() {
        std::fs::remove_dir_all(&src).map_err(|e| e.to_string())?;
    }
    run(Command::new("git")
        .args(["clone", "--quiet", MAC_REPO])
        .arg(&src))?;
    run(Command::new("git")
        .arg("-C")
        .arg(&src)
        .args(["checkout", "--quiet", MAC_COMMIT]))?;
    run(Command::new("cmake")
        .arg("-S")
        .arg(&src)
        .arg("-B")
        .arg(src.join("build"))
        .arg("-DCMAKE_BUILD_TYPE=Release"))?;
    run(Command::new("cmake")
        .arg("--build")
        .arg(src.join("build"))
        .arg("-j"))?;
    Ok(bin)
}

fn fixtures(args: &[String]) -> Result {
    let python = python_env()?;
    let mut cmd = Command::new(&python);
    cmd.env("CADENZA_MAC", monkeys_audio()?);
    // -I: isolated mode, so nothing from the current directory shadows stdlib modules.
    cmd.arg("-I").arg(root().join("tools/fixtures/generate.py"));
    let out = match args.iter().position(|a| a == "--out") {
        Some(i) => PathBuf::from(args.get(i + 1).ok_or("--out needs a directory")?),
        None => {
            cmd.arg("--out").arg(fixtures_dir());
            fixtures_dir()
        }
    };
    run(cmd.args(args))?;
    // Never hand tests a library that doesn't match its own manifest.
    run(Command::new(python)
        .arg("-I")
        .arg(root().join("tools/fixtures/check.py"))
        .arg(out))
}

fn test() -> Result {
    if !fixtures_dir().join("manifest.json").exists() {
        fixtures(&[])?;
    }
    run(Command::new("cargo")
        .args(["test", "--workspace"])
        .env("CADENZA_FIXTURES", fixtures_dir()))?;
    run(Command::new("pnpm").args(["-r", "test"]))
}

/// Performance budgets at library scale (`CADENZA_PERF_TRACKS`, default 200 000).
fn bench() -> Result {
    run(Command::new("cargo").args([
        "test",
        "--release",
        "-p",
        "cadenza-library",
        "--test",
        "perf",
        "--",
        "--ignored",
        "--nocapture",
    ]))
}

fn ci() -> Result {
    run(Command::new("cargo").args(["fmt", "--all", "--check"]))?;
    run(Command::new("cargo").args([
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]))?;
    run(Command::new("pnpm").args(["format:check"]))?;
    run(Command::new("pnpm").args(["-r", "lint"]))?;
    run(Command::new("pnpm").args(["-r", "typecheck"]))?;
    // Regenerate from scratch so CI exercises the generator and its self-check every time.
    fixtures(&[])?;
    test()
}

/// Records real service answers into `core/repair/tests/fixtures/recorded-*.json` by running the
/// ignored `record_fixtures` test with its settings in the environment (none are secrets: keys
/// come from a Cadenza data folder's key store, or a network proxy that adds them).
fn record_fixtures(args: &[String]) -> Result {
    let value = |flag: &str| -> Result<Option<String>> {
        match args.iter().position(|a| a == flag) {
            Some(i) => Ok(Some(
                args.get(i + 1)
                    .ok_or(format!("{flag} needs a value"))?
                    .clone(),
            )),
            None => Ok(None),
        }
    };
    let mut cmd = Command::new("cargo");
    cmd.args([
        "test",
        "-p",
        "cadenza-api",
        "--test",
        "recorded",
        "--",
        "--ignored",
        "--nocapture",
        "record_fixtures",
    ]);
    if let Some(ai) = value("--ai")? {
        cmd.env("CADENZA_RECORD_AI", ai);
    }
    if let Some(mb) = value("--mb")? {
        cmd.env("CADENZA_RECORD_MB", mb);
    }
    if let Some(keys) = value("--keys")? {
        cmd.env("CADENZA_KEYS_DIR", keys);
    }
    if let Some(contact) = value("--contact")? {
        cmd.env("CADENZA_MB_CONTACT", contact);
    }
    run(&mut cmd)
}
