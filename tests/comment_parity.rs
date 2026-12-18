#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "integration tests panic on broken invariants — that is the point"
)]
//! A doc comment accepts what a markdown doc accepts: a word inside an
//! accepted term of several words, a word inside a `[[wikilink]]`, and
//! the plural of an accepted word. `check --file` on a source file reads
//! the ontology of a `cross_repo_roots` sibling, as `check` does, and the
//! failure text puts adding the term first, at that sibling's folder.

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
    let p = std::env::temp_dir().join(format!("doc-linter-parity-test-{nanos}-{n}"));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn entity(dir: &Path, value_id: &str, display: &str, version: u32) {
    write(
        &dir.join(format!("{value_id}.md")),
        &format!(
            "---\n\
             id: entity-{value_id}\n\
             role: ontology-entity\n\
             title: \"Entity: {display}\"\n\
             summary: x\n\
             status: stable\n\
             updated: 2026-04-30\n\
             axis_id: covers\n\
             value_id: {value_id}\n\
             display: \"{display}\"\n\
             description: x\n\
             synonyms: []\n\
             introduced_in_version: {version}\n\
             ---\n\
             \n\
             body\n"
        ),
    );
}

/// A repo whose `rule` is an ambiguous word and whose ontology has the
/// entity "Pricing rule"; `Gizmo` is accepted in comments only.
fn seed_single(root: &Path) {
    write(
        &root.join(".doc-lint.toml"),
        "include = [\"**/*.md\"]\n\
         allowed_statuses = [\"stable\"]\n\
         required_fields = [\"id\", \"role\", \"title\", \"summary\", \"status\", \"updated\"]\n\
         vale_enabled = false\n\
         lint_code_comments = true\n\
         vale_ambiguous_words = [\"rule\"]\n\
         code_comment_extra_accept = [\"Gizmo\"]\n",
    );
    entity(
        &root.join("docs/ontology/entities"),
        "pricing-rule",
        "Pricing rule",
        1,
    );
}

fn check_file(root: &Path, file: &Path) -> Output {
    Command::new(doc_linter_bin())
        .arg("--root")
        .arg(root)
        .arg("--no-vale")
        .arg("--file")
        .arg(file)
        .arg("check")
        .output()
        .expect("run doc-linter")
}

fn combined(o: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// The ambiguous word inside the accepted term passes; bare, it does not.
#[test]
fn word_inside_a_term_of_several_words_passes() {
    let tmp = tempdir();
    seed_single(&tmp);
    let ok = tmp.join("src/ok.rs");
    write(
        &ok,
        "/// Applies the pricing rule to each line.\npub fn apply() {}\n",
    );
    let o = check_file(&tmp, &ok);
    assert!(o.status.success(), "{}", combined(&o));

    let title = tmp.join("src/title.rs");
    write(
        &title,
        "/// Applies the Pricing Rule to each line.\npub fn apply() {}\n",
    );
    let o = check_file(&tmp, &title);
    assert!(o.status.success(), "{}", combined(&o));

    let bare = tmp.join("src/bare.rs");
    write(
        &bare,
        "/// Applies the rule to each line.\npub fn apply() {}\n",
    );
    let o = check_file(&tmp, &bare);
    assert!(!o.status.success(), "{}", combined(&o));
    assert!(combined(&o).contains("term 'rule'"), "{}", combined(&o));
}

/// A word inside a wikilink passes, as in a markdown doc.
#[test]
fn word_inside_a_wikilink_passes() {
    let tmp = tempdir();
    seed_single(&tmp);
    let f = tmp.join("src/link.rs");
    write(
        &f,
        "/// Applies [[entity-pricing-rule]] to each line.\npub fn apply() {}\n",
    );
    let o = check_file(&tmp, &f);
    assert!(o.status.success(), "{}", combined(&o));
}

/// The plural of an accepted word passes, as in a markdown doc.
#[test]
fn plural_of_an_accepted_word_passes() {
    let tmp = tempdir();
    seed_single(&tmp);
    let f = tmp.join("src/plural.rs");
    write(
        &f,
        "/// Counts the Gizmos of each line.\npub fn count() {}\n",
    );
    let o = check_file(&tmp, &f);
    assert!(o.status.success(), "{}", combined(&o));
}

/// A repo with no ontology of its own reads its sibling's through
/// `cross_repo_roots`: a known term passes in `--file` mode, and an
/// unknown one gets the advice to add it at the sibling's folder.
#[test]
fn file_mode_reads_the_ontology_of_a_cross_repo_root() {
    let tmp = tempdir();
    let handbook = tmp.join("handbook");
    entity(
        &handbook.join("docs/ontology/entities"),
        "ledger",
        "Ledger",
        2,
    );
    let app = tmp.join("app");
    write(
        &app.join(".doc-lint.toml"),
        "include = [\"**/*.md\"]\n\
         cross_repo_roots = [\"../handbook/docs\"]\n\
         allowed_statuses = [\"stable\"]\n\
         required_fields = [\"id\", \"role\", \"title\", \"summary\", \"status\", \"updated\"]\n\
         vale_enabled = false\n\
         lint_code_comments = true\n",
    );
    let known = app.join("src/known.rs");
    write(
        &known,
        "/// Posts each line to the Ledger.\npub fn post() {}\n",
    );
    let o = check_file(&app, &known);
    assert!(o.status.success(), "{}", combined(&o));

    let unknown = app.join("src/unknown.rs");
    write(
        &unknown,
        "/// Posts each line to the Zorblax.\npub fn post() {}\n",
    );
    let o = check_file(&app, &unknown);
    let out = combined(&o);
    assert!(!o.status.success(), "{out}");
    assert!(out.contains("(a) A real term"), "{out}");
    assert!(
        out.contains("        ../handbook/docs/ontology/entities/zorblax.md\n"),
        "{out}"
    );
    assert!(out.contains("introduced_in_version: 2"), "{out}");
    assert!(!out.contains("rephrase"), "{out}");
}

/// A repo with entities of its own is told to add a new one there, even
/// when a `cross_repo_roots` sibling's path sorts first.
#[test]
fn a_new_entity_goes_in_the_repo_own_folder_when_it_has_one() {
    let tmp = tempdir();
    entity(
        &tmp.join("handbook/docs/ontology/entities"),
        "ledger",
        "Ledger",
        1,
    );
    let app = tmp.join("zapp");
    entity(&app.join("docs/ontology/entities"), "invoice", "Invoice", 1);
    write(
        &app.join(".doc-lint.toml"),
        "include = [\"**/*.md\"]\n\
         cross_repo_roots = [\"../handbook/docs\"]\n\
         allowed_statuses = [\"stable\"]\n\
         required_fields = [\"id\", \"role\", \"title\", \"summary\", \"status\", \"updated\"]\n\
         vale_enabled = false\n\
         lint_code_comments = true\n",
    );
    let f = app.join("src/unknown.rs");
    write(
        &f,
        "/// Posts each Invoice line to the Zorblax.\npub fn post() {}\n",
    );
    let o = check_file(&app, &f);
    let out = combined(&o);
    assert!(!o.status.success(), "{out}");
    assert!(
        out.contains("        docs/ontology/entities/zorblax.md\n"),
        "{out}"
    );
}

/// With `data` and `platform` as ambiguous words, a comment that names
/// the entity "Data platform" passes, written plain or as a wikilink with
/// a label, as it does in a doc; a bare "data" is still refused.
#[test]
fn ambiguous_words_inside_an_entity_name_or_its_wikilink_pass() {
    let tmp = tempdir();
    write(
        &tmp.join(".doc-lint.toml"),
        "include = [\"**/*.md\"]\n\
         allowed_statuses = [\"stable\"]\n\
         required_fields = [\"id\", \"role\", \"title\", \"summary\", \"status\", \"updated\"]\n\
         vale_enabled = false\n\
         lint_code_comments = true\n\
         vale_ambiguous_words = [\"data\", \"platform\"]\n",
    );
    entity(
        &tmp.join("docs/ontology/entities"),
        "data-platform",
        "Data platform",
        1,
    );

    for (name, line) in [
        ("plain", "/// Reads the marts of the data platform.\n"),
        (
            "link",
            "/// Reads the marts of the [[entity-data-platform|data platform]].\n",
        ),
        (
            "bare-link",
            "/// Reads the marts of [[entity-data-platform]].\n",
        ),
    ] {
        let f = tmp.join(format!("src/{name}.rs"));
        write(&f, &format!("{line}pub fn read() {{}}\n"));
        let o = check_file(&tmp, &f);
        assert!(o.status.success(), "{name}: {}", combined(&o));
    }

    let bare = tmp.join("src/bare.rs");
    write(
        &bare,
        "/// Reads the data of each line.\npub fn read() {}\n",
    );
    let o = check_file(&tmp, &bare);
    assert!(!o.status.success(), "{}", combined(&o));
    assert!(combined(&o).contains("term 'data'"), "{}", combined(&o));
}
