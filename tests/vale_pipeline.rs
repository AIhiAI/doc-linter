#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "integration tests panic on broken invariants — that is the point"
)]
//! Round 2A integration tests: end-to-end behavior of `doc-linter check`
//! when Vale is in the loop.
//!
//! Vale itself is an external binary; on a typical CI runner it isn't
//! installed. Rather than gate every test on its presence, these tests
//! exercise the *Rust-side* pipeline: config generation, the
//! missing-binary path, and the `--no-vale` opt-out. The
//! bounded-context post-processor is unit-tested in
//! `src/disambiguation.rs`.

use std::path::Path;
use std::process::Command;

fn doc_linter_bin() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_BIN_EXE_doc-linter"))
}

fn write(path: &Path, contents: &str) {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

/// Seed a tiny self-contained vault: minimal config, one ontology
/// entity, one bounded-context value, and one "regular" doc that sits
/// in that context. Enough to drive the Vale pipeline through a full
/// generation pass.
fn seed(root: &Path) {
    write(
        &root.join(".doc-lint.toml"),
        "include = [\"**/*.md\"]\n\
         allowed_statuses = [\"stable\"]\n\
         required_fields = [\"id\", \"role\", \"title\", \"summary\", \"status\", \"updated\"]\n",
    );

    // Bounded-context value doc.
    write(
        &root.join("docs/ontology/values/bounded-context/pricing.md"),
        "---\n\
         id: value-bounded-context-pricing\n\
         role: ontology-value\n\
         title: \"Bounded Context: pricing\"\n\
         summary: pricing\n\
         status: stable\n\
         updated: 2026-04-30\n\
         axis_id: bounded-context\n\
         value_id: pricing\n\
         display: pricing\n\
         description: pricing\n\
         ---\n\
         \n\
         body\n",
    );

    // One ontology entity in `pricing`.
    write(
        &root.join("docs/ontology/entities/pricing-rule.md"),
        "---\n\
         id: entity-pricing-rule\n\
         role: ontology-entity\n\
         title: \"Entity: Pricing Rule\"\n\
         summary: pr\n\
         status: stable\n\
         updated: 2026-04-30\n\
         axis_id: covers\n\
         value_id: pricing-rule\n\
         display: Pricing Rule\n\
         description: pr\n\
         synonyms: [rule]\n\
         bounded_contexts: [pricing]\n\
         ---\n\
         \n\
         body\n",
    );

    // A regular doc using the synonym in pricing context.
    write(
        &root.join("docs/some-pricing-doc.md"),
        "---\n\
         id: some-pricing-doc\n\
         role: doc\n\
         kind: reference\n\
         lifecycle: stable\n\
         bounded_context: pricing\n\
         title: x\n\
         summary: y\n\
         status: stable\n\
         updated: 2026-04-30\n\
         ---\n\
         \n\
         The rule resolves quickly.\n",
    );
}

/// `doc-linter check --no-vale` runs successfully and does NOT generate
/// the `.doc-lint/vale/` tree.
#[test]
fn no_vale_flag_skips_config_generation() {
    let tmp = tempdir();
    seed(&tmp);

    let status = Command::new(doc_linter_bin())
        .arg("--root")
        .arg(&tmp)
        .arg("--no-vale")
        .arg("check")
        .output()
        .expect("run doc-linter");

    let stderr = String::from_utf8_lossy(&status.stderr);
    let stdout = String::from_utf8_lossy(&status.stdout);

    // Should not contain the vale-missing message.
    assert!(
        !stderr.contains("vale binary not on PATH"),
        "stderr leaked vale-missing diagnostic with --no-vale:\n{stderr}\n{stdout}"
    );

    // Config tree must NOT have been written.
    assert!(
        !tmp.join(".doc-lint/vale/.vale.ini").exists(),
        "Vale config was generated despite --no-vale"
    );
}

/// `doc-linter check` (Vale enabled) regenerates the Vale config tree
/// idempotently. Whether or not Vale is installed, the config files
/// must be present after the run.
#[test]
fn vale_config_tree_is_generated() {
    let tmp = tempdir();
    seed(&tmp);

    let _ = Command::new(doc_linter_bin())
        .arg("--root")
        .arg(&tmp)
        .arg("check")
        .output()
        .expect("run doc-linter");

    let vale_root = tmp.join(".doc-lint/vale");
    assert!(vale_root.join(".vale.ini").exists(), ".vale.ini missing");
    assert!(
        vale_root.join("styles/Vocabulary/Vocabulary.yml").exists(),
        "Vocabulary rule missing"
    );
    assert!(
        vale_root
            .join("styles/DocLinter/AmbiguousBare.yml")
            .exists(),
        "AmbiguousBare rule missing"
    );
    let accept =
        std::fs::read_to_string(vale_root.join("styles/config/vocabularies/DocLinter/accept.txt"))
            .expect("read accept.txt");
    assert!(
        accept.contains("Pricing Rule"),
        "accept.txt missing entity display:\n{accept}"
    );
    assert!(
        accept.contains("Pricing Rules"),
        "accept.txt missing naive plural:\n{accept}"
    );
    assert!(
        accept.contains("rule"),
        "accept.txt missing synonym:\n{accept}"
    );

    // Re-run; mtime stability isn't tested here (filesystems vary), but
    // we verify content stability.
    let before = std::fs::read_to_string(vale_root.join(".vale.ini")).unwrap();
    let _ = Command::new(doc_linter_bin())
        .arg("--root")
        .arg(&tmp)
        .arg("check")
        .output()
        .unwrap();
    let after = std::fs::read_to_string(vale_root.join(".vale.ini")).unwrap();
    assert_eq!(before, after, ".vale.ini diverged across runs");
}

/// Files matching `exempt` patterns must be skipped uniformly: every
/// downstream validator (frontmatter parser, link checker, Vale
/// post-processor) sees the same target set. We assert the exempt
/// path never appears in the issue list — independent of any unrelated
/// issues in the rest of the vault.
///
/// (a) full-corpus `check` does not report on the exempt file, even
///     when its frontmatter (Claude Code skill schema:
///     `name`/`description`/`trigger`) doesn't match the vault
///     ontology and would otherwise fail parsing.
/// (b) `--file <exempt-path>` returns success without producing
///     issues for that file (silent no-op semantics).
///
/// Regression for the bug where `target_files` didn't apply the exempt
/// filter — Vale alerts and per-file validators both fired on
/// `.claude/skills/**` and `.opencode/skills/**` even though the
/// exempt-list comment promised "the linter ignores these files
/// entirely." Audit ref: S11 in `docs/cypher-graph-gaps.md`.
#[test]
fn exempt_files_excluded_from_target_set() {
    let tmp = tempdir();

    // Minimal config: no required_fields beyond the defaults; the
    // important entry is `exempt`. We keep allowed_statuses generous
    // so any seed-side noise doesn't mask the assertion.
    write(
        &tmp.join(".doc-lint.toml"),
        "include = [\"**/*.md\"]\n\
         exempt = [\".claude/skills/**\"]\n",
    );

    // The malformed-from-the-vault's-perspective skill file. Without
    // the exempt filter the parser bails on the missing `id` etc. and
    // the file path appears in the issue report.
    let skill_rel = ".claude/skills/example/SKILL.md";
    write(
        &tmp.join(skill_rel),
        "---\n\
         name: example\n\
         description: a skill, not a vault doc\n\
         trigger: /example\n\
         ---\n\
         \n\
         body\n",
    );

    let canon_skill = tmp
        .join(skill_rel)
        .canonicalize()
        .expect("canonicalize skill path");
    let canon_skill_str = canon_skill.to_string_lossy().to_string();

    // (a) Full-corpus check: exempt path must not appear in stderr.
    let out = Command::new(doc_linter_bin())
        .arg("--root")
        .arg(&tmp)
        .arg("check")
        .output()
        .expect("run doc-linter check");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains(skill_rel) && !stderr.contains(&canon_skill_str),
        "exempt file leaked into full-corpus report:\n--- stderr ---\n{stderr}",
    );

    // (b) --file <exempt>: silent success (no issues, exit 0).
    let out = Command::new(doc_linter_bin())
        .arg("--root")
        .arg(&tmp)
        .arg("check")
        .arg("--file")
        .arg(skill_rel)
        .output()
        .expect("run doc-linter check --file");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "--file <exempt> should exit 0; got {:?}\n--- stderr ---\n{stderr}",
        out.status.code(),
    );
    assert!(
        !stderr.contains(skill_rel) && !stderr.contains(&canon_skill_str),
        "--file <exempt> should not produce issues for the exempt path:\n--- stderr ---\n{stderr}",
    );
}

/// Frontmatter is metadata: a jargon word in `summary:` must not raise a
/// Vale vocabulary alert, while the same kind of word in the body still
/// does (proving Vale ran). Skipped when `vale` is not installed.
#[test]
fn vale_alerts_inside_frontmatter_are_dropped() {
    if which::which("vale").is_err() {
        return; // needs the Vale binary
    }
    let tmp = tempdir();
    let init = Command::new(doc_linter_bin())
        .arg("--root")
        .arg(&tmp)
        .arg("init")
        .output()
        .expect("run doc-linter init");
    assert!(init.status.success(), "init failed");
    // `init` turns Vale on by default; no config edit needed.
    write(
        &tmp.join("docs/note.md"),
        "---\n\
         id: note\n\
         role: doc\n\
         kind: reference\n\
         title: \"Note\"\n\
         summary: \"Loads the Qwertyzorb cache.\"\n\
         status: stable\n\
         updated: 2026-01-01\n\
         ---\n\
         \n\
         The body names a Blorptastic widget.\n",
    );
    let out = Command::new(doc_linter_bin())
        .arg("--root")
        .arg(&tmp)
        .arg("check")
        .output()
        .expect("run doc-linter check");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Blorptastic"),
        "Vale did not run on the body:\n{stderr}"
    );
    assert!(
        !stderr.contains("Qwertyzorb"),
        "frontmatter summary was linted:\n{stderr}"
    );
}

/// A Vale runtime failure (exit 2, `E100` on stderr, empty stdout) used to
/// read as "no alerts", so every file reported clean. It must surface as
/// `vale-failed`. Uses a fake `vale` on PATH, so it runs without Vale.
#[cfg(unix)]
#[test]
fn vale_runtime_failure_is_reported_not_clean() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempdir();
    seed(&tmp);
    let bin = tmp.join("fakebin");
    let vale = bin.join("vale");
    write(
        &vale,
        "#!/bin/sh\necho '{\"Code\": \"E100\", \"Text\": \"boom\"}' >&2\nexit 2\n",
    );
    std::fs::set_permissions(&vale, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = Command::new(doc_linter_bin())
        .env("PATH", path)
        .arg("--root")
        .arg(&tmp)
        .args(["check", "--format", "json"])
        .output()
        .expect("run doc-linter check");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("vale-failed"), "no vale-failed:\n{stdout}");
    assert!(
        stdout.contains("boom"),
        "vale stderr not surfaced:\n{stdout}"
    );
    assert!(!out.status.success(), "a failed Vale run must not pass");
}

/// One dangling symlink anywhere under the root made Vale abort the whole
/// run when it walked the root. Vale now gets the target files only, so
/// the body alert still lands. Skipped when `vale` is not installed.
#[cfg(unix)]
#[test]
fn dangling_symlink_under_root_does_not_blind_vale() {
    if which::which("vale").is_err() {
        return; // needs the Vale binary
    }
    let tmp = tempdir();
    let init = Command::new(doc_linter_bin())
        .arg("--root")
        .arg(&tmp)
        .arg("init")
        .output()
        .expect("run doc-linter init");
    assert!(init.status.success(), "init failed");
    write(
        &tmp.join("docs/note.md"),
        "---\n\
         id: note\n\
         role: doc\n\
         kind: reference\n\
         title: \"Note\"\n\
         summary: \"A note.\"\n\
         status: stable\n\
         updated: 2026-01-01\n\
         ---\n\
         \n\
         The body names a Blorptastic widget.\n",
    );
    std::fs::create_dir_all(tmp.join("build")).unwrap();
    std::os::unix::fs::symlink("/nonexistent/doc-linter-test", tmp.join("build/dangling")).unwrap();
    let out = Command::new(doc_linter_bin())
        .arg("--root")
        .arg(&tmp)
        .arg("check")
        .output()
        .expect("run doc-linter check");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Blorptastic"),
        "Vale alerts were lost:\n{stderr}"
    );
}

/// `PATH` for a child process with every directory holding `asciidoctor`
/// removed, so the test proves the Ruby tool is not needed.
fn path_without_asciidoctor() -> std::ffi::OsString {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs = std::env::split_paths(&path)
        .filter(|d| !d.join("asciidoctor").exists() && !d.join("asciidoctor.bat").exists());
    std::env::join_paths(dirs).unwrap()
}

/// AsciiDoc is linted by Vale through the built-in prose extractor, with no
/// `asciidoctor` on PATH: a vocabulary violation in prose is reported at its
/// original line, while the same word in a source block, an inline-code span,
/// a comment or the header is not. Skipped unless `vale` is installed.
#[test]
fn adoc_is_linted_through_builtin_extractor_with_original_line_numbers() {
    if which::which("vale").is_err() {
        return;
    }
    let tmp = tempdir();
    let init = Command::new(doc_linter_bin())
        .arg("--root")
        .arg(&tmp)
        .arg("init")
        .output()
        .expect("run doc-linter init");
    assert!(init.status.success(), "init failed");
    write(
        &tmp.join("guide/index.adoc"),
        "= Loan Guide\n\
         Jane Doe <jane@example.org>\n\
         :toc:\n\
         \n\
         // Zorptastic in a comment\n\
         == Approve\n\
         \n\
         [source,java]\n\
         ----\n\
         class Qwertyzorb {}\n\
         ----\n\
         \n\
         Call `Flimflamtastic` first.\n\
         \n\
         * a list item\n\
         * Press the Blorptastic button.\n",
    );
    write(
        &tmp.join("docs/note.md"),
        "---\nid: note\nrole: doc\nkind: reference\ntitle: Note\nsummary: A note.\n\
         status: stable\nupdated: 2026-01-01\n---\n\nThe Qwertyzorb widget.\n",
    );
    let out = Command::new(doc_linter_bin())
        .env("PATH", path_without_asciidoctor())
        .arg("--root")
        .arg(&tmp)
        .args(["check", "--format", "json"])
        .output()
        .expect("run doc-linter check");
    let report: serde_json::Value =
        serde_json::from_slice(&out.stdout).expect("check --format json");
    let entry = |suffix: &str| {
        report["report"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["file"].as_str().unwrap().ends_with(suffix))
            .unwrap_or_else(|| panic!("no report entry for {suffix}: {report}"))
            .clone()
    };
    let adoc = entry("guide/index.adoc");
    let issues: Vec<String> = adoc["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i.as_str().unwrap().to_string())
        .collect();
    let all = issues.join("\n");
    assert!(
        issues
            .iter()
            .any(|i| i.contains("Blorptastic") && i.contains("line 16")),
        "no Blorptastic finding at original line 16:\n{all}"
    );
    for hidden in ["Qwertyzorb", "Flimflamtastic", "Zorptastic"] {
        assert!(!all.contains(hidden), "{hidden} must be masked:\n{all}");
    }
    assert!(!all.contains("asciidoctor"), "{all}");
    // Markdown still goes through Vale in the same run.
    assert!(
        entry("docs/note.md")["codes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "vale-vocabulary-vocabulary"),
        "markdown Vale alerts lost: {report}"
    );
}

/// An unreadable `vale_dictionaries` file used to empty the accept set
/// (or abort `check`) without a diagnostic. It is now reported by name
/// and path, and the rest of the run carries on.
#[test]
fn unreadable_vale_dictionary_is_reported() {
    let tmp = tempdir();
    seed(&tmp);
    let cfg = tmp.join(".doc-lint.toml");
    let text = std::fs::read_to_string(&cfg).unwrap();
    std::fs::write(
        &cfg,
        format!("{text}\n[vale_dictionaries]\nCompany = \"dicts/missing.txt\"\n"),
    )
    .unwrap();
    let out = Command::new(doc_linter_bin())
        .arg("--root")
        .arg(&tmp)
        .args(["check", "--format", "json"])
        .output()
        .expect("run doc-linter check");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("vocab-dictionary-unreadable") && stdout.contains("dicts/missing.txt"),
        "no diagnostic naming the dictionary:\n{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!out.status.success());
}

/// Append a top-level line to the seeded `.doc-lint.toml`.
fn add_config(root: &Path, line: &str) {
    let cfg = root.join(".doc-lint.toml");
    let text = std::fs::read_to_string(&cfg).unwrap();
    std::fs::write(&cfg, format!("{line}\n{text}")).unwrap();
}

/// `vale_styles` copies the built-in STE style and a repo-owned style
/// directory into the generated tree and lists both in `BasedOnStyles`.
#[test]
fn vale_styles_are_generated_and_listed() {
    let tmp = tempdir();
    seed(&tmp);
    write(
        &tmp.join("docs/vale/House/NoFoo.yml"),
        "extends: existence\nmessage: \"no foo\"\nlevel: suggestion\ntokens:\n  - foo\n",
    );
    add_config(&tmp, "vale_styles = [\"STE\", \"docs/vale/House\"]");
    let _ = Command::new(doc_linter_bin())
        .arg("--root")
        .arg(&tmp)
        .arg("check")
        .output()
        .expect("run doc-linter");
    let vale_root = tmp.join(".doc-lint/vale");
    assert!(vale_root.join("styles/STE/SentenceLength.yml").exists());
    assert!(vale_root.join("styles/House/NoFoo.yml").exists());
    let ini = std::fs::read_to_string(vale_root.join(".vale.ini")).unwrap();
    assert!(
        ini.contains("BasedOnStyles = Vocabulary, DocLinter, STE, House"),
        "styles not listed:\n{ini}"
    );
}

/// A built-in STE rule and a repo rule at `suggestion` level both come
/// back as `vale-<style>-<rule>` codes. (Which levels gate the build is
/// unit-tested next to `Issue::is_error`.)
#[test]
fn ste_and_repo_style_alerts_are_reported() {
    if which::which("vale").is_err() {
        return; // needs the Vale binary
    }
    let body = "---\nid: some-pricing-doc\nrole: doc\nkind: reference\nlifecycle: stable\n\
                bounded_context: pricing\ntitle: x\nsummary: y\nstatus: stable\n\
                updated: 2026-04-30\n---\n\n";
    let run = |root: &Path| {
        Command::new(doc_linter_bin())
            .arg("--root")
            .arg(root)
            .args(["check", "--format", "json"])
            .output()
            .expect("run doc-linter check")
    };

    let tmp = tempdir();
    seed(&tmp);
    add_config(&tmp, "vale_styles = [\"STE\"]");
    write(
        &tmp.join("docs/some-pricing-doc.md"),
        &format!("{body}The pricing rule doesn't change.\n"),
    );
    let out = run(&tmp);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("vale-ste-contractions"),
        "no STE alert:\n{stdout}"
    );

    let tmp = tempdir();
    seed(&tmp);
    write(
        &tmp.join("docs/vale/House/NoQuick.yml"),
        "extends: existence\nmessage: \"no quick\"\nlevel: suggestion\ntokens:\n  - quickly\n",
    );
    add_config(&tmp, "vale_styles = [\"docs/vale/House\"]");
    let out = run(&tmp);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("vale-house-noquick"),
        "suggestion not reported:\n{stdout}"
    );
}

/// STE keeps the words that state meaning: "may" (something is not
/// certain, which "can" does not say) and "at the same time" (two
/// things together) raise no alert, while "should" and "and then"
/// still do.
#[test]
fn ste_keeps_may_and_at_the_same_time() {
    if which::which("vale").is_err() {
        return; // needs the Vale binary
    }
    let body = "---\nid: some-pricing-doc\nrole: doc\nkind: reference\nlifecycle: stable\n\
                bounded_context: pricing\ntitle: x\nsummary: y\nstatus: stable\n\
                updated: 2026-04-30\n---\n\n";
    let tmp = tempdir();
    seed(&tmp);
    add_config(&tmp, "vale_styles = [\"STE\"]");
    write(
        &tmp.join("docs/some-pricing-doc.md"),
        &format!(
            "{body}The new job may wait for a free place.\n\n\
             Two callers who ask at the same time start one job.\n\n\
             The job should stop.\n\n\
             Open the file and then save it.\n"
        ),
    );
    let out = Command::new(doc_linter_bin())
        .arg("--root")
        .arg(&tmp)
        .args(["check", "--format", "json"])
        .output()
        .expect("run doc-linter check");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("use 'must', not 'should'"), "{stdout}");
    assert!(stdout.contains("'and then' joins"), "{stdout}");
    assert!(!stdout.contains("not 'may'"), "{stdout}");
    assert!(!stdout.contains("'at the same time'"), "{stdout}");
}

/// Vale replaces inline code with a run of `*` before it tags a
/// sentence, and its tagger can tag that run VBN. A form of "be" followed
/// by a code name is not a passive, so STE.PassiveVoice raises no alert
/// on it. A true passive still raises one, with or without code near it.
#[test]
fn ste_passive_voice_skips_inline_code_after_be() {
    if which::which("vale").is_err() {
        return; // needs the Vale binary
    }
    let body = "---\nid: some-pricing-doc\nrole: doc\nkind: reference\nlifecycle: stable\n\
                bounded_context: pricing\ntitle: x\nsummary: y\nstatus: stable\n\
                updated: 2026-04-30\n---\n\n";
    // One sentence per vault, so each alert belongs to its sentence.
    let passive = |sentence: &str| {
        let tmp = tempdir();
        seed(&tmp);
        add_config(&tmp, "vale_styles = [\"STE\"]");
        write(
            &tmp.join("docs/some-pricing-doc.md"),
            &format!("{body}{sentence}\n"),
        );
        let out = Command::new(doc_linter_bin())
            .arg("--root")
            .arg(&tmp)
            .args(["check", "--format", "json"])
            .output()
            .expect("run doc-linter check");
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        (stdout.contains("STE: passive voice"), stdout)
    };
    // Each of these raised the alert before the fix (Vale 3.24.0).
    for sentence in [
        "Its contract is `spec/orders.yaml`.",
        "The contract is `x.json` here.",
        "The first contract is `pets.yaml`.",
    ] {
        let (hit, stdout) = passive(sentence);
        assert!(!hit, "false passive on {sentence:?}:\n{stdout}");
    }
    for sentence in [
        "The file is written by the build step.",
        "The config was read by `loader`.",
        "The rows are sorted and `x` is kept.",
        "The flag is `x` deprecated in the plan.",
        "The page is being rendered.",
        "The rule has been changed by a review.",
    ] {
        let (hit, stdout) = passive(sentence);
        assert!(hit, "passive not flagged on {sentence:?}:\n{stdout}");
    }
}

fn tempdir() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let n = N.fetch_add(1, Ordering::SeqCst);
    let p = std::env::temp_dir().join(format!("doc-linter-vale-test-{nanos}-{n}"));
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// Vale drops a Vocab pack past ~13k entries, and the `EnglishCommon`
/// baseline is far bigger, so Vale alone flags every capitalised word.
/// The post-processor must still accept ontology terms and common English
/// mid-sentence, and treat a list item's first word as a sentence start.
#[test]
fn accepted_terms_and_list_starts_are_not_vocab_violations() {
    if which::which("vale").is_err() {
        return; // needs the Vale binary
    }
    let tmp = tempdir();
    seed(&tmp);
    write(
        &tmp.join("docs/some-pricing-doc.md"),
        "---\nid: some-pricing-doc\nrole: doc\nkind: reference\nlifecycle: stable\n\
         bounded_context: pricing\ntitle: x\nsummary: y\nstatus: stable\n\
         updated: 2026-04-30\n---\n\n\
         The Pricing Rule and the Window close a Zorblat over two APIs.\n\n\
         - Each list item starts a sentence.\n\n\
         See [[some-data-doc]] and `data`, then the data.\n",
    );
    let out = Command::new(doc_linter_bin())
        .arg("--root")
        .arg(&tmp)
        .args(["check", "--format", "json"])
        .output()
        .expect("run doc-linter check");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Zorblat"), "Vale did not run:\n{stdout}");
    // A qualified ambiguous noun ("Pricing Rule") is a Vale vocab exception.
    assert!(
        !stdout.contains("ambiguous noun 'Rule'"),
        "qualified noun flagged:\n{stdout}"
    );
    // A bare ambiguous noun fires once; the link target and code span do not.
    assert_eq!(
        stdout.matches("ambiguous noun 'data'").count(),
        1,
        "link or code span flagged:\n{stdout}"
    );
    for ok in ["'Pricing'", "'Rule'", "'Window'", "'APIs'", "'Each'"] {
        assert!(!stdout.contains(ok), "{ok} flagged:\n{stdout}");
    }
}
