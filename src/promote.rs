//! Roadmap-48 Rule B — actionable promotion stubs for unknown nouns.
//!
//! When the vocab-closure lint flags a term that doesn't resolve to any
//! ontology entity, the diagnostic surface (in both human and JSON
//! output) appends a copy-paste-ready `entity-<term>.md` frontmatter
//! body. The advice puts adding the term first: a real term that the
//! ontology lacks is added, not reworded away to make the lint stop.
//!
//! The stub is generated once per diagnostic by [`format_promote_stub`].
//! Callers also pass the closest-by-token-similarity entity ids
//! (`crate::disambiguation::closest_entities_for_token`) so the rendered
//! template's `## Related entities` section points at concrete neighbours
//! the author can wikilink against.

use std::path::{Component, Path, PathBuf};

use chrono::Local;

use crate::ontology::Ontology;

/// The folder a new entity doc goes in, as the author sees it from
/// `root`: the folder under `root` that holds the most entity docs;
/// when `root` has none, the folder that holds the most anywhere (a
/// `cross_repo_roots` sibling's); else `docs/ontology/entities`. Ties
/// go to the first folder by path.
pub fn entities_dir_display(ontology: &Ontology, root: &Path) -> String {
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let root = canon(root);
    let best = |under_root: bool| {
        ontology
            .entity_dirs
            .iter()
            .map(|(d, n)| (canon(d), *n))
            .filter(|(d, _)| d.starts_with(&root) == under_root)
            .fold(None::<(PathBuf, usize)>, |acc, (d, n)| match acc {
                Some((_, m)) if m >= n => acc,
                _ => Some((d, n)),
            })
            .map(|(d, _)| d)
    };
    match best(true).or_else(|| best(false)) {
        Some(dir) => relative_path(&dir, &root).display().to_string(),
        None => "docs/ontology/entities".to_string(),
    }
}

/// `path` relative to `base`, with `..` for each step up; both are
/// absolute. Falls back to `path` when they share no more than the
/// filesystem root, where a chain of `..` would be no help.
fn relative_path(path: &Path, base: &Path) -> PathBuf {
    let p: Vec<Component> = path.components().collect();
    let b: Vec<Component> = base.components().collect();
    let common = p.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if p.iter()
        .take(common)
        .all(|c| matches!(c, Component::RootDir | Component::Prefix(_)))
    {
        return path.to_path_buf();
    }
    let mut out = PathBuf::new();
    for _ in common..b.len() {
        out.push("..");
    }
    for c in &p[common..] {
        out.push(c.as_os_str());
    }
    out
}

/// Render a copy-paste promotion stub for an unknown noun. The output
/// is intended to be appended to a diagnostic message; it includes:
///
/// - The four-space indent so the block reads as a code-fenced
///   instruction inside the surrounding human-output flow.
/// - Pre-filled frontmatter (id, role, title, summary, status,
///   updated, axis_id=covers, value_id, display, description,
///   synonyms, bounded_contexts, introduced_in_version).
/// - A skeleton body with `# Entity — Title` and a `## Related
///   entities` list seeded from the closest candidates.
/// - A trailing `to <entities_dir>/<slug>.md` line that tells the
///   author where to save the file: the folder the ontology was read
///   from, which in a repo with `cross_repo_roots` is a sibling's.
/// - `introduced_in_version` from `version` (at least 1).
///
/// Token shape: the raw `unknown_noun` is normalised by
/// [`stub_slug`] (lowercase, kebab-cased) for the id / value_id /
/// filename, and by [`stub_display`] (title-cased per word) for the
/// human-facing title / display fields.
pub fn format_promote_stub(
    unknown_noun: &str,
    closest: &[String],
    entities_dir: &str,
    version: u32,
) -> String {
    let slug = stub_slug(unknown_noun);
    let display = stub_display(unknown_noun);
    let today = Local::now().date_naive();
    let dir = entities_dir.trim_end_matches('/');
    let version = version.max(1);

    let mut s = String::new();
    s.push_str("\n\nTo resolve it:\n");
    s.push_str(
        "  (a) A real term that the ontology lacks (a term of the product, its domain, its\n      \
         tech stack, or an outside standard): add it. Fill in the file below with the\n      \
         term's definition and source, save it as\n",
    );
    s.push_str(&format!("        {dir}/{slug}.md\n"));
    s.push_str("      and link the term where you first use it.\n");
    s.push_str(
        "  (b) A code name (a file, a type, a function, an operation): put it in inline code.\n",
    );
    s.push_str(
        "  (c) A wrong word, or a bare word that needs its precise term: write the precise\n      \
         term, and add that term if the ontology lacks it.\n",
    );
    if !closest.is_empty() {
        s.push_str("      Entities closest by token similarity: ");
        s.push_str(&closest.join(", "));
        s.push('\n');
    }
    s.push_str(
        "  Do not reword, cut or backtick a real term only to pass the check: adding the term\n  \
         is the fix, and it is not an exemption.\n\n",
    );
    s.push_str("      ---\n");
    s.push_str(&format!("      id: entity-{slug}\n"));
    s.push_str("      role: ontology-entity\n");
    s.push_str(&format!("      title: \"Entity: {display}\"\n"));
    s.push_str("      summary: \"<one-sentence definition you fill in>\"\n");
    s.push_str("      status: stable\n");
    s.push_str(&format!("      updated: {today}\n"));
    s.push_str("      axis_id: covers\n");
    s.push_str(&format!("      value_id: {slug}\n"));
    s.push_str(&format!("      display: {display}\n"));
    s.push_str("      description: \"<one-sentence definition>\"\n");
    s.push_str("      synonyms: []\n");
    s.push_str("      bounded_contexts: []\n");
    s.push_str(&format!("      introduced_in_version: {version}\n"));
    s.push_str("      ---\n\n");
    s.push_str(&format!("      # Entity — {display}\n\n"));
    s.push_str("      <one-paragraph definition, and its source>\n\n");
    s.push_str("      ## Related entities\n\n");
    if closest.is_empty() {
        s.push_str("      - <no neighbours yet — wikilink at least one related entity>\n");
    } else {
        for c in closest {
            s.push_str(&format!("      - [[entity-{c}]]\n"));
        }
    }
    s.push('\n');
    s.push_str(&format!("      to {dir}/{slug}.md"));
    s
}

/// Normalise an unknown noun to a kebab-case slug usable as the
/// [[entity-doc-graph]] entity id (and the on-disk filename stem) when
/// promoting. Leading/trailing non-alphanumerics drop; runs of
/// non-alphanumerics collapse to a single `-`. Snake-case input
/// (`throttling_policy`) and space-separated input (`Throttling Policy`)
/// both produce the same `throttling-policy`.
pub fn stub_slug(noun: &str) -> String {
    let mut out = String::with_capacity(noun.len());
    let mut prev_dash = true;
    for c in noun.chars() {
        if c.is_ascii_alphanumeric() {
            for lc in c.to_lowercase() {
                out.push(lc);
            }
            prev_dash = false;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Title-case an unknown noun for the stub's `title:` / `display:`
/// fields. Splits on `-`, `_`, whitespace; capitalises each token's
/// first ASCII letter; rejoins with single spaces.
pub fn stub_display(noun: &str) -> String {
    let parts: Vec<String> = noun
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => {
                    let head: String = first.to_uppercase().collect();
                    let tail: String = chars.flat_map(char::to_lowercase).collect();
                    format!("{head}{tail}")
                }
                None => String::new(),
            }
        })
        .collect();
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pins the kebab-slug normaliser used by the doc-graph promote-stub
    /// generator: snake_case, mixed-case spaces, and already-kebab
    /// inputs all collapse to the same lowercase form.
    #[test]
    fn slug_kebab_cases_snake_and_space_inputs() {
        assert_eq!(stub_slug("throttling_policy"), "throttling-policy");
        assert_eq!(stub_slug("Throttling Policy"), "throttling-policy");
        assert_eq!(stub_slug("Throttling-Policy"), "throttling-policy");
        assert_eq!(stub_slug("UPPER"), "upper");
    }

    /// Pins the display-title humaniser used by doc-graph promote-stub
    /// scaffolding: every word in the input gets title-cased, hyphens
    /// and underscores become spaces, already-cased input stays stable.
    #[test]
    fn display_titlecases_each_word() {
        assert_eq!(stub_display("throttling-policy"), "Throttling Policy");
        assert_eq!(stub_display("Pricing Rule"), "Pricing Rule");
        assert_eq!(stub_display("MIXED_word"), "Mixed Word");
    }

    /// Pins the doc-graph promote-stub frontmatter shape: every key
    /// the linter requires (id, role, title, axis_id, value_id,
    /// display) plus the body skeleton with closest-entity wikilinks.
    #[test]
    fn stub_includes_frontmatter_keys_and_body() {
        let s = format_promote_stub(
            "throttling-policy",
            &["pricing-rule".to_string()],
            "docs/ontology/entities",
            3,
        );
        // Spot-check key fragments callers / tests assert on.
        assert!(s.contains("id: entity-throttling-policy"));
        assert!(s.contains("role: ontology-entity"));
        assert!(s.contains("title: \"Entity: Throttling Policy\""));
        assert!(s.contains("axis_id: covers"));
        assert!(s.contains("value_id: throttling-policy"));
        assert!(s.contains("display: Throttling Policy"));
        assert!(s.contains("# Entity — Throttling Policy"));
        assert!(s.contains("[[entity-pricing-rule]]"));
        assert!(s.contains("to docs/ontology/entities/throttling-policy.md"));
        assert!(s.contains("introduced_in_version: 3"));
    }

    /// Pins the order of the advice: adding the term comes first, at the
    /// folder the ontology was read from, and rewording to pass is named
    /// as what not to do.
    #[test]
    fn stub_says_add_the_term_first_at_the_ontology_folder() {
        let s = format_promote_stub("ledger", &[], "../handbook/docs/ontology/entities", 0);
        let add = s.find("(a) A real term").unwrap();
        let precise = s.find("(c) A wrong word").unwrap();
        assert!(add < precise);
        assert!(s.contains("        ../handbook/docs/ontology/entities/ledger.md\n"));
        assert!(s.contains("to ../handbook/docs/ontology/entities/ledger.md"));
        assert!(s.contains("Do not reword"));
        assert!(!s.contains("rephrase"));
        assert!(s.contains("introduced_in_version: 1"));
    }

    /// Pins the save path of a repo that reads a sibling's ontology:
    /// relative to the root, with `..` up to the shared parent.
    #[test]
    fn relative_path_walks_up_to_a_sibling() {
        let p = relative_path(
            Path::new("/w/handbook/docs/ontology/entities"),
            Path::new("/w/app"),
        );
        assert_eq!(p, PathBuf::from("../handbook/docs/ontology/entities"));
        let q = relative_path(
            Path::new("/w/app/docs/ontology/entities"),
            Path::new("/w/app"),
        );
        assert_eq!(q, PathBuf::from("docs/ontology/entities"));
        let far = relative_path(Path::new("/srv/handbook/entities"), Path::new("/w/app"));
        assert_eq!(far, PathBuf::from("/srv/handbook/entities"));
    }

    /// Pins the doc-graph promote-stub no-neighbours fallback: when
    /// the closest-entity list is empty, the body embeds an explicit
    /// `<no neighbours yet>` placeholder.
    #[test]
    fn stub_with_no_closest_uses_placeholder() {
        let s = format_promote_stub("foo", &[], "docs/ontology/entities", 1);
        assert!(s.contains("<no neighbours yet"));
        assert!(s.contains("id: entity-foo"));
    }
}
