#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "integration tests panic on broken invariants — that is the point"
)]
//! `check --file <source file>` reports what the full `check` reports.
//! The full `check` lints doc comments only when `lint_code_comments`
//! is on (in `.doc-lint.toml` or by `--lint-code-comments`). So with the
//! setting off, `--file` on a source file lints nothing, says so in one
//! line on stderr, and exits 0; with it on, it lints the comments.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn doc_linter_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_doc-linter"))
}

fn write(path: &Path, contents: &str) {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn tempdir() -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let n = N.fetch_add(1, Ordering::SeqCst);
    let p = std::env::temp_dir().join(format!("doc-linter-comment-gate-{nanos}-{n}"));
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// A repo with one ontology entity and one source file whose doc
/// comment names an unknown term. `lint_code_comments` is written into
/// `.doc-lint.toml` only when `Some`.
fn seed(lint_code_comments: Option<bool>) -> (PathBuf, PathBuf) {
    let root = tempdir();
    let mut toml = String::from(
        "include = [\"**/*.md\"]\n\
         allowed_statuses = [\"stable\"]\n\
         required_fields = [\"id\", \"role\", \"title\", \"summary\", \"status\", \"updated\"]\n\
         vale_enabled = false\n",
    );
    if let Some(on) = lint_code_comments {
        toml.push_str(&format!("lint_code_comments = {on}\n"));
    }
    write(&root.join(".doc-lint.toml"), &toml);
    write(
        &root.join("docs/ontology/entities/outlet.md"),
        "---\n\
         id: entity-outlet\n\
         role: ontology-entity\n\
         title: \"Entity: Outlet\"\n\
         summary: x\n\
         status: stable\n\
         updated: 2026-04-30\n\
         axis_id: covers\n\
         value_id: outlet\n\
         display: Outlet\n\
         description: x\n\
         ---\n\
         \n\
         body\n",
    );
    let file = root.join("src/lib.rs");
    write(
        &file,
        "/// Adjusts the Zorblax for each Outlet.\npub fn adjust() {}\n",
    );
    (root, file)
}

fn check_file(root: &Path, file: &Path, extra: &[&str]) -> Output {
    Command::new(doc_linter_bin())
        .arg("--root")
        .arg(root)
        .arg("--no-vale")
        .args(extra)
        .arg("--file")
        .arg(file)
        .arg("check")
        .output()
        .expect("run doc-linter")
}

fn text(out: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn assert_skipped(out: &Output) {
    let (stdout, stderr) = text(out);
    assert!(
        out.status.success(),
        "expected exit 0 with comment linting off;\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        !stdout.contains("Zorblax") && !stderr.contains("Zorblax"),
        "expected no comment finding with comment linting off;\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    let notice: Vec<&str> = stderr
        .lines()
        .filter(|l| l.contains("lint_code_comments"))
        .collect();
    assert_eq!(
        notice.len(),
        1,
        "expected one notice line naming lint_code_comments;\nstderr:\n{stderr}"
    );
}

fn assert_linted(out: &Output) {
    let (stdout, stderr) = text(out);
    assert!(
        !out.status.success(),
        "expected exit 1 with comment linting on;\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        format!("{stdout}\n{stderr}").contains("Zorblax"),
        "expected the comment finding for `Zorblax`;\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
}

/// The setting is absent: it defaults to off, as in the full `check`.
#[test]
fn file_on_source_is_a_noop_when_setting_absent() {
    let (root, file) = seed(None);
    assert_skipped(&check_file(&root, &file, &[]));
}

/// The setting is written as `false`.
#[test]
fn file_on_source_is_a_noop_when_setting_false() {
    let (root, file) = seed(Some(false));
    assert_skipped(&check_file(&root, &file, &[]));
}

/// The notice goes to stderr, so `--format json` keeps stdout clean.
#[test]
fn file_on_source_noop_keeps_json_stdout_clean() {
    let (root, file) = seed(None);
    let out = check_file(&root, &file, &["--format", "json"]);
    assert_skipped(&out);
    let (stdout, _) = text(&out);
    assert!(
        !stdout.contains("lint_code_comments"),
        "notice leaked into stdout:\n{stdout}"
    );
}

/// The setting is on in `.doc-lint.toml`: `--file` lints the comments.
#[test]
fn file_on_source_lints_when_setting_true() {
    let (root, file) = seed(Some(true));
    assert_linted(&check_file(&root, &file, &[]));
}

/// The setting is off in the config but `--lint-code-comments` is
/// passed: the flag turns it on, as it does for the full `check`.
#[test]
fn file_on_source_lints_with_cli_flag() {
    let (root, file) = seed(None);
    assert_linted(&check_file(&root, &file, &["--lint-code-comments"]));
}

/// A source file that the comment pass skips even with the setting on
/// (here under the default `**/tests/**` exclude) stays a silent no-op:
/// the notice would wrongly say that the setting is the reason.
#[test]
fn excluded_source_file_gives_no_notice() {
    let (root, _) = seed(None);
    let file = root.join("crates/x/tests/foo.rs");
    write(&file, "/// Adjusts the Zorblax.\npub fn adjust() {}\n");
    let out = check_file(&root, &file, &[]);
    let (stdout, stderr) = text(&out);
    assert!(out.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(
        !stderr.contains("lint_code_comments") && !stderr.contains("Zorblax"),
        "expected a silent no-op for an excluded file;\nstderr:\n{stderr}"
    );
}
