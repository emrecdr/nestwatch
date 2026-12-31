//! Guards on prose that states a checkable fact about the code, asserted against the code.
//!
//! `install.rs::the_docs_name_the_binary_this_install_actually_writes` and
//! `remotesetup.rs::plaintext_rules_are_matched_filters_first` already do this for two claims, and
//! the first states the principle outright: *"prose that states a fact about the code needs
//! something holding the two together."* This file applies that principle to the claims nothing was
//! holding, rather than introducing a new idea.
//!
//! Markdown is in the same category `tests/workflow_pins.rs` describes for workflow files: not
//! compiled, not linted by `clippy`, and only "tested" by a reader believing it. The difference is
//! that a wrong workflow fails a release loudly, while wrong prose is read and acted on. The three
//! examples below are the ones this file was opened for on 2026-09-02, each because it did **not**
//! hold days earlier and nothing noticed. It has grown since, and every guard in it arrived the
//! same way — written after the claim it pins had already drifted, never before. No count is given
//! here on purpose: a header that states how many tests are below is one more claim to keep true,
//! and this file exists because that is the kind nobody notices going stale:
//!
//!   * `README.md` said `argon2 0.5` for the several days after the crate moved to `0.6` — a
//!     security-adjacent claim, in the most-read file, wrong in the direction of understating what
//!     is deployed.
//!   * `docs/OPEN-FINDINGS.md`'s "Release state" header said `v0.5.1` after `v0.6.0` shipped. That
//!     paragraph's entire job is to say which released artifact the findings below are open
//!     against, so it is the one line in the file that cannot be allowed to drift.
//!   * `O71` cited four measurements of `assets/app.js` and its markup. All four were stale within
//!     six days, understating the component by 22–43%.
//!
//! **What is deliberately not pinned.** Prose that is a judgement rather than a fact, and numbers
//! whose drift is the point rather than an error. `DECLINED-OPTIONS.md` refuses a coverage
//! percentage gate on the reasoning that a threshold either never fires or fires for the wrong
//! reason; the `O71` bound below is one-sided and generous for exactly that reason — it fires only
//! when the file has grown well past its own citation, and the fix is to re-measure two numbers.

use std::fs;
use std::path::Path;

use nestwatch::srcscan::{call_arguments, find_tokens, production_source, statements};

fn repo(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// Every dependency in `Cargo.toml`, as (name, version).
///
/// Hand-parsed rather than via a TOML crate: adding a dependency so a test can read the dependency
/// list is the wrong trade for one table, and `release.yml` already reads this same file with `awk`
/// for the same reason. Only `[*dependencies]` tables are scanned, so `rust-version` and the
/// package's own `version` cannot be mistaken for a crate's.
fn cargo_dependencies() -> Vec<(String, String)> {
    let manifest = repo("Cargo.toml");
    let mut out = Vec::new();
    let mut in_deps = false;

    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_deps = line.contains("dependencies");
            continue;
        }
        if !in_deps || line.starts_with('#') || line.is_empty() {
            continue;
        }
        let Some((name, rest)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        {
            continue;
        }
        // Either `foo = "1.2"` or `foo = { version = "1.2", ... }`.
        let rest = rest.trim();
        let version = match rest.find("version") {
            Some(i) => quoted(&rest[i..]),
            None => quoted(rest),
        };
        if let Some(v) = version {
            out.push((name.to_owned(), v));
        }
    }

    assert!(
        out.len() > 20,
        "parsed only {} dependencies from Cargo.toml; the reader is broken, not the manifest",
        out.len()
    );
    out
}

/// The first `"..."`-quoted run in `s`.
fn quoted(s: &str) -> Option<String> {
    let start = s.find('"')? + 1;
    let end = s[start..].find('"')? + start;
    Some(s[start..end].to_owned())
}

/// Where `text` names `crate <version>`, that version must be a prefix of the manifest's.
///
/// Prefix rather than equality because the README quotes the series a reader cares about — `axum
/// 0.8` for a manifest pin of `0.8.9` is correct and should stay writable. `argon2 0.5` against
/// `0.6` is not a prefix, which is the case this exists to catch.
///
/// A crate name is only considered where a version-shaped token follows it immediately, so ordinary
/// prose using a word that happens to be a crate name (`time`, `image`, `pem`) cannot match.
/// Verified against the real README before this was written: 12 mentions matched, 11 agreed, and
/// the single disagreement was the defect.
#[test]
fn the_readme_names_the_crate_versions_this_build_actually_uses() {
    let readme = repo("README.md");
    let deps = cargo_dependencies();
    let mut checked = 0usize;

    for (name, manifest_version) in &deps {
        let manifest_version = manifest_version.trim_start_matches(['^', '~', '=']);
        let mut from = 0usize;
        while let Some(i) = readme[from..].find(name.as_str()) {
            let at = from + i;
            from = at + name.len();

            // The match must be a whole word, not a substring of a longer name — otherwise
            // `axum` matches inside `axum-server` and compares against the wrong pin.
            let before_ok = at == 0
                || !readme[..at]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '-' || c == '_');
            if !before_ok {
                continue;
            }

            // The separator is REQUIRED, not optional. A version claim in prose is always
            // `name 1.2`; nothing writes `name1.2`. Without this, `nestwatch.exe.sha256` parses as
            // the crate `sha2` at version `56` — which is exactly what this test reported the first
            // time it ran, and the reason the space is spelled out here rather than tolerated.
            let Some(rest) = readme[from..].strip_prefix(' ') else {
                continue;
            };
            let rest = rest.strip_prefix('v').unwrap_or(rest);
            let claimed: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            let claimed = claimed.trim_end_matches('.');
            if claimed.is_empty() || !claimed.contains(|c: char| c.is_ascii_digit()) {
                continue;
            }

            checked += 1;
            assert!(
                manifest_version.starts_with(claimed),
                "README.md says `{name} {claimed}`, Cargo.toml says `{manifest_version}`.\n\
                 Update whichever is wrong. This is the check that was missing when the README \
                 said `argon2 0.5` for days after the crate moved to 0.6."
            );
        }
    }

    assert!(
        checked >= 8,
        "only {checked} crate-version claims found in README.md; the scanner stopped matching, \
         which would make this test pass by reading nothing"
    );
}

/// `OPEN-FINDINGS.md` must say which release its findings are open against, and mean this one.
///
/// The file's own preamble calls itself "a task list, not a history" and requires every entry to be
/// true of the tree right now. The release-state header is the one line that scopes all of them, so
/// a stale version there mis-scopes the whole file. It went stale at `v0.6.0` because the release
/// commit touched `CHANGELOG.md`, `Cargo.lock`, `Cargo.toml` and `README.md` and nothing else —
/// this makes the next release commit fail until the header comes with it.
#[test]
fn the_findings_release_state_names_this_version() {
    let findings = repo("docs/OPEN-FINDINGS.md");
    let version = env!("CARGO_PKG_VERSION");

    let start = findings
        .find("## Release state")
        .expect("docs/OPEN-FINDINGS.md has no `## Release state` section");
    // Bound the search to the section, so a version mentioned elsewhere cannot satisfy this.
    let section_end = findings[start + 1..]
        .find("\n## ")
        .map(|i| start + 1 + i)
        .unwrap_or(findings.len());
    let section = &findings[start..section_end];

    assert!(
        section.contains(&format!("`v{version}`")),
        "Cargo.toml is at {version}, but the `## Release state` section of \
         docs/OPEN-FINDINGS.md does not name `v{version}`.\n\
         Bumping the version is part of cutting a release; so is saying which release the open \
         findings are open against."
    );
}

/// The size the Windows checklist is quoted as having, wherever it is quoted, is the size it has.
///
/// Three files cite it, and all three are arguments about how much of this project is unverified
/// on the platform it runs on: `README.md`'s release-state paragraph, the `## Release state` header
/// in `docs/OPEN-FINDINGS.md`, and the checklist's own section-H preamble. A count that has drifted
/// downward understates that gap, in the most-read file in the project — the same shape as the
/// `argon2` claim this file's header describes, and the same direction.
///
/// **It fired on the day it was written.** `§H9` was added after `v0.8.0` shipped and moved every
/// citation at once, 38 items to 42 and 209 boxes to 213. Four places said 38 for a day and nothing
/// noticed, which is the whole argument for this test rather than a fifth careful reader.
///
/// Exact rather than one-sided, unlike `o71_line_counts_have_not_drifted_past_its_citation` above.
/// These are counted, not estimated: `- [ ]` occurrences in a markdown file. Re-counting costs a
/// grep, so there is no honest reason for the three to disagree, and no band inside which drift is
/// tolerable.
///
/// §D2b is held the same way. It sits outside section H, so the range above never counts it, and
/// "seven items of its own in §D2b" stood unguarded in two of the three files. The history behind
/// these numbers is told once, in section H's preamble; the other two files carry only the counts.
///
/// When this fires: re-count and edit the citations. It is a prompt to re-measure, not a budget.
#[test]
fn the_windows_checklist_is_the_size_its_citations_claim() {
    let checklist = repo("docs/WINDOWS-TESTING.md");
    let section_h = checklist_section(&checklist, "H.");

    let items = section_h.matches("- [ ]").count();
    let boxes = checklist.matches("- [ ]").count();
    let last = section_h
        .rmatch_indices("\n### H")
        .next()
        .map(|(i, _)| {
            section_h[i + 6..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty())
        .expect("section H has no `### H<n>` subsections");

    // Anti-vacuity in both directions: a scan that stopped matching must not report agreement.
    assert!(
        items >= 20 && boxes > items,
        "counted {items} items in section H and {boxes} in the whole file; the scan is broken, \
         not the checklist"
    );

    // The citations say nothing has ever been recorded as run. If that stops being true, the
    // sentence around these numbers is wrong in a way no count would catch.
    assert_eq!(
        checklist.matches("- [x]").count(),
        0,
        "an item is ticked, so `docs/OPEN-FINDINGS.md`'s claim that no commit has ever recorded a \
         ticked item is now false. Rewrite that sentence rather than deleting this assertion."
    );

    let range = format!("{items} items across §H1–§H{last}");
    for file in [
        "README.md",
        "docs/OPEN-FINDINGS.md",
        "docs/WINDOWS-TESTING.md",
    ] {
        assert!(
            repo(file).contains(&range),
            "{file} does not say `{range}`. Section H holds {items} items across §H1–§H{last} \
             right now; every file that cites the checklist's size has to say the same number."
        );
    }

    let findings = repo("docs/OPEN-FINDINGS.md");
    for claim in [format!("{boxes} boxes"), format!("carries {items} items")] {
        assert!(
            findings.contains(&claim),
            "docs/OPEN-FINDINGS.md does not say `{claim}`, which is what the checklist measures now."
        );
    }

    // The first number a parent reads in the checklist is its own size, in "Short on time?". It
    // said 199 for a release after the file had reached 239, because nothing held it.
    let opening = format!("The full list is {boxes} items");
    assert!(
        checklist.contains(&opening),
        "docs/WINDOWS-TESTING.md's opening does not say `{opening}`, which is what it holds now."
    );

    // Small counts are written out in words in all three files, and the phrase is matched across
    // line breaks so that rewrapping a paragraph cannot break it.
    const WORDS: [&str; 13] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        "eleven", "twelve",
    ];
    let d2b = checklist_section(&checklist, "D2b.")
        .matches("- [ ]")
        .count();
    assert!(
        d2b > 0,
        "counted no items in §D2b; the scan is broken, not the checklist"
    );
    let spelled = WORDS
        .get(d2b)
        .map_or_else(|| d2b.to_string(), |w| w.to_string());
    let claim = format!("{spelled} more in §D2b");
    for file in [
        "README.md",
        "docs/OPEN-FINDINGS.md",
        "docs/WINDOWS-TESTING.md",
    ] {
        assert!(
            collapse_whitespace(&repo(file)).contains(&claim),
            "{file} does not say `{claim}`. §D2b holds {d2b} items right now; every file that \
             cites the checklist's size has to say the same number."
        );
    }
}

/// The `## <heading>` section of a markdown file, up to the next `## ` heading or the end.
fn checklist_section<'a>(doc: &'a str, heading: &str) -> &'a str {
    let start = doc
        .find(&format!("\n## {heading} "))
        .unwrap_or_else(|| panic!("no `## {heading}` section"));
    let end = doc[start + 1..]
        .find("\n## ")
        .map(|i| start + 1 + i)
        .unwrap_or(doc.len());
    &doc[start..end]
}

/// The number immediately before `anchor`, written `**2,501 ` or `2,501 `.
fn cited_number_before(entry: &str, anchor: &str) -> Option<usize> {
    let at = entry.find(anchor)?;
    let head = &entry[..at];
    let digits: String = head
        .chars()
        .rev()
        .skip_while(|c| c.is_whitespace())
        .take_while(|c| c.is_ascii_digit() || *c == ',')
        .filter(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return None;
    }
    digits.chars().rev().collect::<String>().parse().ok()
}

/// Which `pub async fn` in `src/auth.rs` each interesting statement belongs to.
///
/// **Two bugs deep, and both are the same bug.** The first version collected lines starting
/// `session.`, and rustfmt wraps a long call — so `session.insert(SCOPE_KEY, …)` is stored as a
/// bare `session` followed by `.insert(…)`, neither of which matches. It reported `login` as
/// missing a write three lines above the assertion. The second version scanned the body as one
/// string, which fixed that and still read the file with `.lines()` while hunting a needle of the
/// form `IDENT(` — the precise shape `scanner_guards.rs` exists to reject, and it did reject it.
///
/// So this uses [`nestwatch::srcscan::statements`], the reader that joins lines until parentheses
/// balance. The lesson is not about formatting: a guard that can be defeated by the formatter
/// reports success while matching nothing, which is worse than no guard, because a passing test
/// is read as evidence.
fn scope_writes_by_function(auth: &str) -> (Vec<(usize, String)>, Vec<String>) {
    let stmts = statements(production_source(auth));

    // Every `pub async fn` and the line it starts on, so a statement can be attributed to one.
    let functions: Vec<(usize, String)> = stmts
        .iter()
        .filter_map(|(line, stmt)| {
            let rest = stmt.strip_prefix("pub async fn ")?;
            Some((*line, rest.split('(').next().unwrap_or_default().to_owned()))
        })
        .collect();
    let owner = |line: usize| -> Option<String> {
        functions
            .iter()
            .rev()
            .find(|(at, _)| *at <= line)
            .map(|(_, name)| name.clone())
    };

    let authenticates = stmts
        .iter()
        .filter(|(_, stmt)| stmt.contains("insert(AUTH_KEY"))
        .filter_map(|(line, _)| owner(*line).map(|name| (*line, name)))
        .collect();
    let scopes = stmts
        .iter()
        .filter(|(_, stmt)| stmt.contains("insert(SCOPE_KEY"))
        .filter_map(|(line, _)| owner(*line))
        .collect();
    (authenticates, scopes)
}

/// Authenticating without recording an authority must stay impossible to do by accident.
///
/// **This guard replaces its own opposite, and the history is the point.** It used to assert that
/// `pair` and `login` left *identical* session state — four documents said so, nothing held them
/// to it, and the sameness was `O89`: a paired third-party app was indistinguishable from the
/// parent, so it could grant as `source=parent` and skip the registry, the day latch and the
/// daily ceiling together. It was written to go red on the commit that fixed that, and it did.
///
/// What replaces it is the invariant the fix depends on: **every site that writes `AUTH_KEY`
/// writes `SCOPE_KEY` in the same function.** A session carrying authentication but no authority
/// is refused by `require_auth`, so forgetting the second line does not open a hole — it creates
/// a credential that silently never works, which a parent meets as "pairing did nothing".
///
/// Deliberately a source scan and not a behaviour test: the behaviour is covered in
/// `tests/pairing_scope.rs`, and what this adds is *totality* — it fails on a third
/// authentication path nobody wrote a test for, which is the one that would actually get missed.
#[test]
fn nothing_authenticates_a_session_without_also_recording_what_it_may_do() {
    let auth = repo("src/auth.rs");
    let (authenticates, scopes) = scope_writes_by_function(&auth);

    assert_eq!(
        authenticates.len(),
        2,
        "expected exactly `login` and `pair` to authenticate, found {authenticates:?}. A third \
         path is not a failure — add it here once you have checked it records a scope."
    );
    for name in ["login", "pair"] {
        assert!(
            authenticates.iter().any(|(_, f)| f == name),
            "`{name}` no longer writes AUTH_KEY — this guard has gone blind rather than passed"
        );
    }
    for (line, name) in &authenticates {
        assert!(
            scopes.contains(name),
            "`{name}` (src/auth.rs:{line}) authenticates a session without recording its scope. \
             `require_auth` refuses a session with no scope, so this is not a hole — it is a \
             credential that pairs and then cannot do anything, which is worse to diagnose. \
             Write the scope beside AUTH_KEY."
        );
    }
}

/// The public part of `print_usage`, as printed — commands and flags, before `Internal:`.
///
/// Read out of the source for the reason `lib.rs`'s own usage guard gives: `print_usage` writes to
/// stdout, which a test here cannot capture, and the raw string is the artefact a person sees.
/// Everything after `Internal (` is deliberately excluded — `service-run` and `helper` are invoked
/// by the service, never typed, and the README is right not to list them.
fn public_usage() -> (Vec<String>, Vec<String>) {
    let text = repo("src/lib.rs").replace("\r\n", "\n");
    let body = text
        .split_once("\nfn print_usage(")
        .expect("print_usage must exist")
        .1
        // Bounded at the end of the function, the way `lib.rs`'s own usage guard bounds it.
        // Without this the scan runs past the raw string into the rest of the crate the moment
        // the `Internal (` heading is reworded, and starts collecting flags from ordinary code.
        .split_once("\n}\n")
        .expect("print_usage must end")
        .0
        .split_once("r#\"")
        .expect("print_usage must print a raw string")
        .1;
    // Start at the command list: the line above it is the `nestwatch {VERSION} — …` banner, whose
    // second word is a placeholder rather than a command. The first draft of this scan collected
    // it and demanded the README document a subcommand called `{VERSION}`.
    let listed = body
        .split_once("\nUSAGE:\n")
        .expect("print_usage must have a USAGE: section")
        .1;
    // `service-run` and `helper` are invoked by the service, never typed, and the README is right
    // not to list them.
    let public = listed.split_once("\nInternal (").map_or(listed, |(p, _)| p);

    let mut commands: Vec<String> = public
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("nestwatch "))
        .filter_map(|rest| rest.split_whitespace().next())
        .map(str::to_owned)
        .collect();
    commands.sort();
    commands.dedup();

    // Flat over tokens rather than nested inside the line walk: a flag's position on its line
    // means nothing here, and the nesting made the two halves look coupled when they are not.
    let mut flags: Vec<String> = public
        .split_whitespace()
        .map(|token| token.trim_end_matches(|c: char| !c.is_alphanumeric()))
        .filter(|token| {
            token
                .strip_prefix("--")
                .is_some_and(|rest| !rest.is_empty())
        })
        .map(str::to_owned)
        .collect();
    flags.sort();
    flags.dedup();

    (commands, flags)
}

/// Everything `--help` offers must also be findable in the README.
///
/// `lib.rs::every_accepted_option_is_named_in_the_usage_message` guards the hop from the argument
/// table to the usage message, and its own comment calls that message "the last hop outward". It
/// is not the last one. Someone deciding whether to install this reads the README and has no
/// binary to ask, so for them the README *is* the last hop — and nothing tied the two together.
///
/// **`pair --integration` was exactly that.** It is the flag that makes a paired app safe to lose,
/// added the same day the README paragraph about pairing was left saying the opposite; it reached
/// `accepts`, `print_usage` and `docs/SECURITY.md`, and the README's command reference never
/// learned it existed. The usage guard passed throughout, because from where it stands the flag
/// was documented.
///
/// Scans the whole README rather than the command-reference block: `run` is a development command
/// and is correctly described in the developer section instead of that block, and a block-scoped
/// check would need an exemption that says nothing true. Passing in *passing* is enough here —
/// the failure this catches is a command or flag documented nowhere at all.
#[test]
fn every_command_and_flag_in_the_usage_message_is_findable_in_the_readme() {
    let readme = repo("README.md");
    let (commands, flags) = public_usage();

    for command in &commands {
        assert!(
            readme.contains(&format!("nestwatch.exe {command}"))
                || readme.contains(&format!("nestwatch {command}")),
            "`nestwatch {command}` is in the usage message but nowhere in README.md, so a reader \
             who has not installed this cannot discover it. Add it to the command reference."
        );
    }
    for flag in &flags {
        assert!(
            readme.contains(flag.as_str()),
            "`{flag}` is in the usage message but nowhere in README.md. That is how \
             `--integration` stayed invisible while the README still told parents a paired \
             phone could do anything they could."
        );
    }

    // Both scans must have found something. A parser that silently matches nothing passes this
    // test while proving nothing — the failure mode `srcscan`'s module docs record three scanners
    // dying of.
    assert!(
        commands.len() >= 6 && flags.len() >= 5,
        "usage scan found {} commands and {} flags — it has drifted and proves nothing",
        commands.len(),
        flags.len()
    );
}

/// Every `/api` route registered with `post(…)` whose handler does not insist on a `Json<…>` body.
///
/// `Option<Json<…>>` does not insist: a request without a body reaches that handler like any other,
/// so for this count it is the same as no parameter at all.
///
/// These are the endpoints a plain HTML form can reach: with no JSON body there is no
/// `Content-Type: application/json`, so the browser sends no CORS preflight, so nothing fails
/// closed ahead of them. `security.rs::require_same_origin` is what actually stops them, and its
/// argument opens by counting them — which is why the count has to be checked rather than trusted.
///
/// Built with [`find_tokens`], not by reading lines: `rustfmt` breaks
/// `.route("/x", post(api::handler))` across as many lines as it likes, and a line-oriented scan
/// would silently match fewer routes each time the formatter moved one.
fn post_routes_without_a_json_body() -> Vec<String> {
    let server = repo("src/server.rs");
    let nest = nestwatch::srcscan::api_router_body(&server)
        .expect("src/server.rs must build the `/api` router and carry the auth layer");
    let api = repo("src/api.rs");

    let mut bodyless = Vec::new();
    for at in find_tokens(nest, &["post", "(", "api::"]) {
        let after = &nest[at..];
        let name: String = after[after.find("api::").expect("token matched") + 5..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();

        // The path literal opening the `.route(` this `post(` belongs to — the nearest one before
        // it, which is what `.route("PATH", post(api::NAME))` always puts there. A miss is a
        // broken scan, not an odd route, so it panics like its two neighbours below: the earlier
        // version substituted a placeholder string, which would have been pushed and counted as
        // though it were a real endpoint.
        let path = nest[..at]
            .rfind(".route(")
            .and_then(|r| quoted(&nest[r..]))
            .unwrap_or_else(|| panic!("`post(api::{name})` is not inside a `.route(\"PATH\", …)`"));

        let Some(decl) = find_tokens(&api, &["pub async fn", &name, "("])
            .first()
            .copied()
        else {
            panic!("src/server.rs routes `api::{name}`, which src/api.rs does not declare");
        };
        let params = call_arguments(&api, decl).unwrap_or_else(|| {
            panic!("`pub async fn {name}` has no closing paren — the scan is broken, not the code")
        });
        if !params.replace("Option<Json<", "").contains("Json<") {
            bodyless.push(path);
        }
    }
    bodyless.sort();
    bodyless.dedup();
    bodyless
}

/// The CSRF argument counts the endpoints a form can reach. That count must be the real one.
///
/// **It drifted three times without anyone noticing, and the direction is what makes it worth a
/// test.** `security.rs` and `SECURITY.md` both said *seven*, written 2026-08-19 and correct then.
/// `re-anchor` (2026-08-26), `providers/{name}/delete` (2026-09-02) and `sessions/{handle}/revoke`
/// (2026-09-03) each added a bodyless `POST`, and each time the number stayed at seven with the
/// whole suite green. By 2026-09-04 the real figure was ten.
///
/// Understating it is the bad direction: the sentence exists to justify why an origin check is
/// needed *in addition* to `SameSite` and the JSON content-type, so a reader auditing the argument
/// is being told the exposed surface is smaller than it is. The origin check does cover all ten —
/// nothing was ever unprotected — but "the mitigation happens to be broader than the stated
/// problem" is luck, and this file exists because luck is not a control.
#[test]
fn the_bodyless_post_count_in_the_csrf_argument_is_the_real_one() {
    let routes = post_routes_without_a_json_body();
    let actual = routes.len();

    for what in ["docs/SECURITY.md", "src/security.rs"] {
        let text = repo(what);
        let anchor = "`/api` endpoints take no JSON body";
        let at = text
            .find(anchor)
            .unwrap_or_else(|| panic!("{what} no longer contains \"{anchor}\""));
        let cited = cited_number_before(&text, anchor).unwrap_or_else(|| {
            panic!(
                "{what} no longer states a count before \"{anchor}\". If the sentence was \
                     rewritten, update this test with it — do not delete the claim, it is the \
                     premise of the origin check."
            )
        });
        assert_eq!(
            cited,
            actual,
            "{what} says {cited} `/api` endpoints take no JSON body; there are {actual}:\n  {}\n\
             Update the number and the list in BOTH src/security.rs and docs/SECURITY.md.",
            routes.join("\n  ")
        );

        // The count is the weaker half of the claim, and on its own it is satisfiable by a wrong
        // list: add one bodyless route in the commit that deletes another and the total stays put
        // while the enumeration beside it goes stale.
        //
        // **Scoped to the list, not to the file, and the first draft was not.** Searching the
        // whole text passed for `/sessions/{handle}/revoke` no matter what the list said, because
        // `SECURITY.md` also names that route ten lines above in the revocation section. The
        // mutation written to catch exactly this — drop one entry, keep the count — survived. Both
        // copies write the list between two em dashes (`… no JSON body** — `/lock`, … — so …`),
        // so that span is the claim and anything outside it is a different sentence.
        let listed = text[at..]
            .split('—')
            .nth(1)
            .expect("the endpoint list must follow the count, set off by em dashes");
        for path in &routes {
            let tail = path.rsplit('/').next().unwrap_or(path.as_str());
            assert!(
                listed.contains(path) || listed.contains(&format!(".../{tail}")),
                "{what} agrees the count is {actual} but its list never names `{path}`. The \
                 number and the list have to move together — a reader auditing the origin check \
                 reads the list, not the total."
            );
        }
    }

    // Non-vacuity: a scan that matched nothing would agree with a prose count of zero and prove
    // nothing at all. `srcscan`'s module docs record three guards that died exactly this way.
    assert!(
        actual >= 5,
        "only {actual} bodyless POST routes found — the router scan has drifted and proves nothing"
    );
}

/// Every heading `assets/ask.html` renders is named in `SECURITY.md`'s child-page check.
///
/// Item 7 of the verification checklist told a parent to open the child's page and confirm it
/// shows "only the request form: no controls, no screen, no data". That was true when it was
/// written. The page has since grown **Your last 7 days** and a count of how often the child was
/// captured today, both deliberately — so the one line telling a parent what a correct page looks
/// like described a page that no longer exists, and the failure is quiet in the worst way: the
/// checklist still reads as passable, so it gets ticked.
///
/// Derived rather than enumerated, which is the whole point. Listing the four headings in a
/// constant here would pin today's page against a copy of itself; reading them out of the markup
/// means a **fifth** section fails this until the checklist names it too. English lives inline in
/// `ask.html` (`ask.js` carries only the `nl` and `tr` tables), so the page really is its own
/// source of truth for what a parent will read on screen.
///
/// Scoped to the child-page item rather than the whole document: a heading that happened to appear
/// somewhere else in `SECURITY.md` would otherwise satisfy this without the checklist saying
/// anything.
#[test]
fn the_child_page_checklist_names_every_section_that_page_has() {
    let markup = repo("assets/ask.html");
    let headings = child_page_headings(&markup);

    // Fail closed. If the scan stops matching the markup it must say so, not report success on an
    // empty list — the trap `tests/scanner_guards.rs` exists to police.
    assert!(
        headings.len() >= 3,
        "found {} headings in ask.html; the scan is broken, not the page: {headings:?}",
        headings.len()
    );

    let item = child_page_checklist_item(&repo("docs/SECURITY.md"));
    for heading in &headings {
        let heading = collapse_whitespace(heading);
        assert!(
            item.contains(heading.as_str()),
            "`assets/ask.html` shows a section called {heading:?} and SECURITY.md's child-page \
             check does not mention it. A parent following that checklist is being told to \
             confirm a page that is not the one they will see.\n\nThe item says:\n{item}"
        );
    }
}

/// The visible text of every `<h1>`/`<h2>` in the child page that carries a translation key.
///
/// The key is what distinguishes a section heading from decoration: everything the page shows a
/// child is translated, so an untranslated heading would be a defect of its own rather than a
/// section this checklist has to describe.
fn child_page_headings(markup: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in ["<h1", "<h2"] {
        let mut from = 0usize;
        while let Some(i) = markup[from..].find(tag) {
            let at = from + i;
            let Some(gt) = markup[at..].find('>') else {
                break;
            };
            let open_end = at + gt + 1;
            let Some(lt) = markup[open_end..].find('<') else {
                break;
            };
            let text = markup[open_end..open_end + lt].trim();
            if markup[at..open_end].contains("data-i18n=") && !text.is_empty() {
                out.push(text.to_owned());
            }
            from = open_end;
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The text of the numbered **Child page** item, up to the start of the next one.
///
/// Whitespace is collapsed, and that is load-bearing rather than tidying. Markdown wraps prose at
/// the column, so this item really does contain `**Your\n   screen time**` — a substring search for
/// the heading a reader sees on screen fails against the bytes on disk. The first run of this guard
/// failed for exactly that reason, on a document that was already correct.
fn child_page_checklist_item(security: &str) -> String {
    let start = security
        .find("**Child page**")
        .expect("SECURITY.md no longer has a `**Child page**` checklist item");
    let rest = &security[start..];
    // Items are separated by a blank line; the next section heading ends the list.
    let end = rest.find("\n\n").unwrap_or(rest.len());
    collapse_whitespace(&rest[..end])
}

/// Runs of whitespace to a single space, so wrapped prose compares as it reads.
fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Every module-level `pub fn` in `src/` carries a doc comment of its own, directly above it.
///
/// **This is `O69`'s own mitigation, made to run.** Inserting an item between a doc comment and the
/// item it describes moves the doc onto the newcomer and leaves the owner bare, and nothing in the
/// build notices: no compiler error, no clippy lint, and the stranded prose reads fine where it
/// landed. `O69` tried three detectors for the stolen-doc half and found none precise enough to
/// keep. What it kept was the other half — the owner left undocumented — and the advice to hold the
/// list of undocumented module-level `pub fn`s at zero, so that anything appearing on it is short
/// enough to be read. It said the list was "two entries away" from zero. Nothing held it there, and
/// on 2026-10-05 it was three: `be1c07e` had put `remember_device` between `require_auth` and its
/// doc, so the middleware guarding every `/api/*` route had shipped for a month undocumented, its
/// explanation of the sliding expiry opening the doc of a different function.
///
/// Only module-level free functions, as `O69` scoped it: methods and nested items are indented and
/// do not match. Attributes between the doc and the item are allowed; a blank line is not, because
/// rustdoc would not attach the comment across it either. The production half of each file only,
/// cut by `srcscan::production_source`, so test helpers are not held to it.
#[test]
fn every_module_level_pub_fn_has_its_own_doc_comment() {
    fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    files.sort();
    assert!(
        files.len() > 30,
        "found {} files under src/; the walk is broken, not the code",
        files.len()
    );

    let mut bare = Vec::new();
    let mut seen = 0;
    for path in &files {
        let text = fs::read_to_string(path).unwrap();
        let lines: Vec<&str> = production_source(&text).lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let Some(rest) = line
                .strip_prefix("pub fn ")
                .or_else(|| line.strip_prefix("pub async fn "))
            else {
                continue;
            };
            seen += 1;
            let above = lines[..i]
                .iter()
                .rev()
                .find(|l| !l.trim_start().starts_with("#["))
                .copied()
                .unwrap_or("");
            if !above.trim_start().starts_with("///") {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let file = path.strip_prefix(root).unwrap().display();
                bare.push(format!("{file}:{} {name}", i + 1));
            }
        }
    }
    assert!(
        seen > 50,
        "found only {seen} module-level pub fns; the scan is broken, not the code"
    );
    assert!(
        bare.is_empty(),
        "these module-level pub fns have no doc comment directly above them. If one was just \
         inserted, check the item above it: a doc comment may have been moved onto the newcomer \
         rather than lost (O69).\n  {}",
        bare.join("\n  ")
    );
}

/// No text a parent reads may promise that a word on an app group never reaches Windows' own
/// programs, because the code does not keep that promise.
///
/// The service spares a built-in list of about thirty Windows programs that run under the child's
/// account, and `words.rs` says outright that the list is not complete. Windows' own Notepad is not
/// on it, and the checklist's first words item (§D2b) closes Notepad by a word on purpose. The
/// first draft of the 0.11.0 release notes, the README's App rules row and the dashboard's hint
/// under the words field, in all three languages, promised "never Windows' own" all the same; a
/// review caught it before the tag. A false safety claim is the one kind the changelog corrects in
/// place once released, so this one is held here instead of being left to the next reader.
#[test]
fn nothing_promises_that_a_word_never_reaches_windows_own_programs() {
    use std::collections::{BTreeMap, BTreeSet};

    // The code first: a word reaches a Windows program that is not on the list, and spares one
    // that is. If the second half ever stops holding, the list is gone, and the prose needs more
    // than a softer adjective.
    let child: BTreeMap<u32, String> = [(1, "notepad.exe"), (2, "svchost.exe")]
        .into_iter()
        .map(|(pid, name)| (pid, name.to_string()))
        .collect();
    let reached = nestwatch::words::preview(
        &["notepad".to_string(), "host".to_string()],
        &child,
        &BTreeSet::new(),
    );
    assert_eq!(
        reached,
        vec!["notepad.exe".to_string()],
        "a word must reach Notepad and the built-in list must spare svchost.exe; this test's \
         reading of the code is out of date"
    );

    // Then the prose: none of the places that made the promise makes it again, in any language.
    for (file, promise) in [
        ("README.md", "never Windows' or Nestwatch's own"),
        ("CHANGELOG.md", "never Windows' own"),
        ("assets/app.js", "never Windows' own"),
        ("assets/app.js", "nooit die van Windows zelf"),
        ("assets/app.js", "Windows'un kendi programları asla"),
    ] {
        assert!(
            !repo(file).contains(promise),
            "{file} says \"{promise}\", but a word reaches any Windows program that runs under the \
             child's account and is not on the built-in list (Notepad, for one). Say what the list \
             does, and that it is not complete."
        );
    }
}

/// No page a parent follows may still say the child must be a standard user.
///
/// The lock and the password gate exist because the owner's child is a local administrator and
/// stays one, so a page that calls that setup unprotectable tells the parent to do the opposite of
/// what they chose. The rewrite reached the README and the security notes and missed the install
/// guide, which the README sends a parent to first — exactly the gap a list of files closes. The
/// remote-access pages are left out on purpose: remoting is a different question, and there an
/// administrator child really does defeat it.
#[test]
fn no_parent_page_still_says_the_child_must_be_a_standard_user() {
    const STALE: [&str; 5] = [
        "rests on one assumption",
        "an administrator can undo any of this",
        "must be a **standard user**",
        "the managed account is a standard user",
        "is meaningless against a local admin",
    ];
    for file in [
        "README.md",
        "site/index.html",
        "docs/SECURITY.md",
        "docs/WINDOWS-TESTING.md",
    ] {
        let text = collapse_whitespace(&repo(file)).to_lowercase();
        for stale in STALE {
            assert!(
                !text.contains(&stale.to_lowercase()),
                "{file} still says `{stale}`; with the service lock a child who is an \
                 administrator is a supported setup — say a standard account is the stronger one"
            );
        }
    }
}

/// The remote update runs `install` over PowerShell remoting, where there is no terminal to type
/// into, so the password gate refuses at once unless the procedure answers it. It used to say
/// `install` "prompts … the same as it does locally", which stopped being possible when the gate
/// arrived.
#[test]
fn the_remote_update_answers_the_password_gate() {
    let doc = repo("docs/REMOTE-UPDATE.md");
    for needed in ["$env:NESTWATCH_CURRENT_PASSWORD", "$env:NESTWATCH_PASSWORD"] {
        assert!(
            doc.contains(needed),
            "docs/REMOTE-UPDATE.md's install step does not set `{needed}`; over remoting nothing \
             can be typed, so `install` would refuse"
        );
    }
    assert!(
        !collapse_whitespace(&doc).contains(
            "prompts for a password and runs its pre-flight checks the same as it does locally"
        ),
        "docs/REMOTE-UPDATE.md still says `install` prompts over remoting"
    );
}
