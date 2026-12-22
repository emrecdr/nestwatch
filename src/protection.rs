//! What stands between an administrator child and closing the service: the password gate, the
//! one-time recovery code, and the check that the service's permission list still carries the lock.
//!
//! **Pure on purpose.** Nothing here calls Windows, so every rule below is unit tested on every
//! host. The calls that read and write the permission list live in `svclock`, which is compiled on
//! Windows only and verified on the PC. The design, and what this does and does not resist, is
//! `docs/superpowers/specs/2026-12-14-service-watchdog-design.md`.

use std::path::Path;

/// The service's permission list with the lock on, as SDDL (the DACL only).
///
/// **Allow-only, never deny.** LocalSystem's token carries the Administrators group, so a deny
/// entry for Administrators would refuse SYSTEM too, and the service could no longer put its own
/// lock back. Narrowing what Administrators are *allowed* is the whole mechanism:
///
/// - SYSTEM (`SY`) keeps everything it had and gains change-config (`DC`) and write-DAC (`WD`).
/// - Administrators (`BA`) keep query, start (`RP`), interrogate, user-defined control, read-control
///   and **write-DAC** — the parent's guaranteed way back, used by `unlock` and the installer — and
///   lose stop (`WP`), pause (`DT`), change-config (`DC`), delete (`SD`) and write-owner (`WO`).
/// - Interactive users (`IU`) and service accounts (`SU`) are as Windows leaves them: query only.
pub const LOCKED_DACL: &str = "D:(A;;CCDCLCSWRPWPDTLOCRRCWD;;;SY)(A;;CCLCSWRPLOCRRCWD;;;BA)\
                               (A;;CCLCSWLOCRRC;;;IU)(A;;CCLCSWLOCRRC;;;SU)";

/// Windows' own permission list for a newly created service, which lifting the lock restores.
///
/// The value `sc sdshow` prints for a service `CreateService` has just made. The checklist item
/// that first installs on the PC records the real one, so a Windows build that differs is seen.
pub const UNLOCKED_DACL: &str = "D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)\
                                 (A;;CCLCSWLOCRRC;;;IU)(A;;CCLCSWLOCRRC;;;SU)";

/// The file in the data folder that holds the recovery code's hash.
///
/// **Not a field of `config.json`.** The running service rewrites that file from its in-memory
/// copy on every settings change (`api::update_config`), and the earned-time checks change settings
/// on a timer. A code replaced by `unlock` while the service runs would be put back to the used one
/// at the next save. Only `install`, `uninstall` and `unlock` read or write this file.
pub const RECOVERY_FILE: &str = "recovery.hash";

/// Which of the parent's two secrets was typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Matched {
    Password,
    RecoveryCode,
}

/// Whether `install`, `uninstall` or `unlock` must ask for the current password first.
///
/// Only over a setup that has one: a fresh install, or a configuration that could not be read,
/// has nothing to check against. `install --forgot-password` skips it, on purpose — that is the
/// way back that needs no secret, and it is loud instead (it signs every device out).
pub fn gate_applies(password_hash: Option<&str>, forgot_password: bool) -> bool {
    !forgot_password && password_hash.is_some_and(|hash| !hash.is_empty())
}

/// Which secret `supplied` is, if either. The password is tried first, as typed; the recovery code
/// after normalising, so dashes, spaces, case and look-alike letters do not matter.
pub fn check_secret(
    supplied: &str,
    password_hash: &str,
    recovery_hash: Option<&str>,
) -> Option<Matched> {
    if crate::auth::verify_password(supplied, password_hash) {
        return Some(Matched::Password);
    }
    let code_hash = recovery_hash?;
    crate::auth::verify_password(&normalise_code(supplied), code_hash)
        .then_some(Matched::RecoveryCode)
}

/// Characters in a recovery code. The alphabet has 32 symbols, so each carries 5 random bits:
/// 16 of them are 80 bits, far beyond guessing at a prompt that allows three tries per run.
const CODE_LEN: usize = 16;

/// A fresh recovery code, ungrouped. Drawn with [`crate::token::random`], so it shares the one
/// alphabet and the one audited random source every typed secret here uses.
pub fn new_recovery_code() -> String {
    crate::token::random(CODE_LEN)
}

/// A code as it is shown: four groups of four, `XXXX-XXXX-XXXX-XXXX`, to be copied onto paper.
pub fn format_code(code: &str) -> String {
    code.as_bytes()
        .chunks(4)
        .map(String::from_utf8_lossy)
        .collect::<Vec<_>>()
        .join("-")
}

/// Typed input in the form the code is stored in.
///
/// [`crate::token::normalize`] upper-cases and drops everything but letters and digits; then the
/// letters the alphabet leaves out because they look like digits are read as those digits — `O` as
/// `0`, `I` and `L` as `1` — so a code misread off paper still matches.
pub fn normalise_code(input: &str) -> String {
    crate::token::normalize(input)
        .chars()
        .map(|c| match c {
            'O' => '0',
            'I' | 'L' => '1',
            other => other,
        })
        .collect()
}

/// The file whose presence says an `install --forgot-password` saved its new password and did not
/// finish. The next `install` is let in by that new password, so without this it would look like any
/// other, and the reset's other half would never happen: every device signed out, and the recovery
/// code replaced.
pub const RESET_PENDING_FILE: &str = "reset.pending";

/// Whether `install` may offer to keep the current password: only to someone who has just typed it.
/// Anyone let in by the recovery code or by `--forgot-password` does not know it, so keeping it
/// would leave them where they were.
pub fn may_keep_password(matched: Option<Matched>) -> bool {
    matched == Some(Matched::Password)
}

/// Whether `install` must issue a new recovery code at its end: when none exists yet (a first
/// install, or the first upgrade since codes existed), or when the password was reset with
/// `--forgot-password` (which replaces the code the child may have seen). Never when the old code
/// was just used: that one was replaced the moment it was accepted, and a second new code would
/// make the first a dud the parent has already written down.
pub fn needs_new_code(existing: Option<&str>, matched: Option<Matched>, reset: bool) -> bool {
    matched != Some(Matched::RecoveryCode) && (existing.is_none() || reset)
}

/// The stored hash of the recovery code, if there is one. A missing or blank file is none.
pub fn read_recovery_hash(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(RECOVERY_FILE)).ok()?;
    let hash = text.trim();
    (!hash.is_empty()).then(|| hash.to_string())
}

/// Store `phc`, the hash of a new recovery code, replacing the old one in one atomic step.
pub fn write_recovery_hash(dir: &Path, phc: &str) -> std::io::Result<()> {
    crate::config::write_atomic(&dir.join(RECOVERY_FILE), phc.as_bytes())
}

/// What anyone but SYSTEM must not hold: change-config `0x2`, stop `0x20`, pause `0x40`, delete
/// `0x1_0000`, write-owner `0x8_0000`, and the four generic rights `0xF000_0000`. One literal, so
/// the rule is a single value to read.
const FORBIDDEN: u32 = 0xF009_0062;

/// Rewriting the list itself. SYSTEM and Administrators hold it, and nobody else may: whoever does
/// can give themselves any right above.
const WRITE_DAC: u32 = 0x4_0000;

/// What SYSTEM and Administrators must both keep: read-control `0x2_0000` and write-DAC. SYSTEM
/// puts the lock back with them; for Administrators they are the parent's guaranteed way back.
const WAY_BACK: u32 = 0x6_0000;

/// Whether `dacl` (SDDL, as `svclock::read_dacl` returns it) still carries the lock.
///
/// Read by meaning rather than compared as text, because Windows may print the entries in another
/// order or a right as hex. Intact means: every entry allows (no deny entries — the lock never
/// writes one); no entry for anyone but SYSTEM holds a `FORBIDDEN` right; nobody but SYSTEM and
/// Administrators may rewrite the list; and those two keep `WAY_BACK`, so a list that shuts the
/// parent out is put right like one that lets a child in. Anything unreadable is not intact, so it
/// gets re-applied.
pub fn lock_intact(dacl: &str) -> bool {
    let Some(start) = dacl.find("D:") else {
        return false;
    };
    let body = &dacl[start + 2..];
    let body = body.find("S:").map_or(body, |end| &body[..end]);
    let Some(open) = body.find('(') else {
        return false;
    };

    let (mut system_ok, mut admins_ok) = (false, false);
    for piece in body[open..].split(')').filter(|p| !p.is_empty()) {
        let Some(ace) = piece.strip_prefix('(') else {
            return false;
        };
        let fields: Vec<&str> = ace.split(';').collect();
        let [kind, _flags, rights_field, _object, _inherited, sid] = fields[..] else {
            return false;
        };
        if kind != "A" {
            return false;
        }
        let Some(mask) = rights(rights_field) else {
            return false;
        };
        let has_way_back = mask & WAY_BACK == WAY_BACK;
        if is_system(sid) {
            system_ok |= has_way_back;
            continue;
        }
        if mask & FORBIDDEN != 0 {
            return false;
        }
        if is_administrators(sid) {
            admins_ok |= has_way_back;
        } else if mask & WRITE_DAC != 0 {
            return false;
        }
    }
    system_ok && admins_ok
}

fn is_system(sid: &str) -> bool {
    sid == "SY" || sid == "S-1-5-18"
}

fn is_administrators(sid: &str) -> bool {
    sid == "BA" || sid == "S-1-5-32-544"
}

/// An SDDL rights field as a mask: hex (`0x6019d`), or two-letter codes. `None` for a code this
/// does not know, so a right it cannot read is never taken as harmless. An odd letter left over at
/// the end is such a code: a one-byte chunk matches nothing in `right`.
fn rights(field: &str) -> Option<u32> {
    if let Some(hex) = field.strip_prefix("0x") {
        return u32::from_str_radix(hex, 16).ok();
    }
    field
        .as_bytes()
        .chunks(2)
        .try_fold(0u32, |mask, code| Some(mask | right(code)?))
}

fn right(code: &[u8]) -> Option<u32> {
    Some(match code {
        b"CC" => 0x1,
        b"DC" => 0x2,
        b"LC" => 0x4,
        b"SW" => 0x8,
        b"RP" => 0x10,
        b"WP" => 0x20,
        b"DT" => 0x40,
        b"LO" => 0x80,
        b"CR" => 0x100,
        b"SD" => 0x1_0000,
        b"RC" => 0x2_0000,
        b"WD" => 0x4_0000,
        b"WO" => 0x8_0000,
        b"GA" => 0x1000_0000,
        b"GX" => 0x2000_0000,
        b"GW" => 0x4000_0000,
        b"GR" => 0x8000_0000,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swap(dacl: &str, from: &str, to: &str) -> String {
        assert!(dacl.contains(from), "the fixture must contain {from}");
        dacl.replacen(from, to, 1)
    }
    const BA_LOCKED: &str = "(A;;CCLCSWRPLOCRRCWD;;;BA)";

    #[test]
    fn windows_default_dacl_is_not_locked() {
        assert!(!lock_intact(UNLOCKED_DACL));
    }

    #[test]
    fn the_locked_dacl_is_locked() {
        assert!(lock_intact(LOCKED_DACL));
    }

    #[test]
    fn ace_order_does_not_matter() {
        let aces: Vec<&str> = LOCKED_DACL[2..].split_inclusive(')').collect();
        let reversed = format!("D:{}", aces.iter().rev().copied().collect::<String>());
        assert!(lock_intact(&reversed));
    }

    #[test]
    fn each_forbidden_right_given_back_to_admins_lifts_the_lock() {
        for right in ["DC", "WP", "DT", "SD", "WO", "GA"] {
            let loosened = swap(
                LOCKED_DACL,
                BA_LOCKED,
                &format!("(A;;CCLCSWRPLOCRRCWD{right};;;BA)"),
            );
            assert!(
                !lock_intact(&loosened),
                "{right} must count as lifting the lock"
            );
        }
    }

    #[test]
    fn another_group_granted_stop_is_not_locked() {
        assert!(!lock_intact(&format!("{LOCKED_DACL}(A;;WP;;;WD)")));
    }

    #[test]
    fn a_deny_entry_is_not_our_lock() {
        assert!(!lock_intact(&format!("{LOCKED_DACL}(D;;WP;;;IU)")));
    }

    #[test]
    fn system_must_keep_read_and_write_dac() {
        for without in [
            "(A;;CCDCLCSWRPWPDTLOCRWD;;;SY)",
            "(A;;CCDCLCSWRPWPDTLOCRRC;;;SY)",
        ] {
            let weak = swap(LOCKED_DACL, "(A;;CCDCLCSWRPWPDTLOCRRCWD;;;SY)", without);
            assert!(!lock_intact(&weak), "{without}");
        }
    }

    /// Administrators keep write-DAC as the parent's way back. Nobody else may hold it: whoever can
    /// rewrite the list can give themselves stop, so a list that lets them is not locked.
    #[test]
    fn another_account_that_may_rewrite_the_list_is_not_locked() {
        for sid in ["IU", "WD", "S-1-5-32-545"] {
            let opened = format!("{LOCKED_DACL}(A;;WD;;;{sid})");
            assert!(!lock_intact(&opened), "{sid} can rewrite the list");
        }
    }

    /// The parent's way back is part of the lock. Without it `unlock`, `install` and `uninstall`
    /// are all refused, so a list that drops it is put right at the next start like any other.
    #[test]
    fn administrators_must_keep_read_and_write_dac() {
        for without in ["", "(A;;CCLCSWRPLOCRRC;;;BA)", "(A;;CCLCSWRPLOCRWD;;;BA)"] {
            let shut_out = swap(LOCKED_DACL, BA_LOCKED, without);
            assert!(!lock_intact(&shut_out), "Administrators hold {without:?}");
        }
    }

    #[test]
    fn the_administrators_sid_spelled_out_counts_as_administrators() {
        assert!(lock_intact(
            &LOCKED_DACL.replace(";;;BA)", ";;;S-1-5-32-544)")
        ));
    }

    #[test]
    fn hex_rights_are_read_like_letters() {
        assert!(lock_intact(&swap(
            LOCKED_DACL,
            BA_LOCKED,
            "(A;;0x6019d;;;BA)"
        )));
        assert!(
            !lock_intact(&swap(LOCKED_DACL, BA_LOCKED, "(A;;0x601bd;;;BA)")),
            "0x20 is stop"
        );
    }

    #[test]
    fn a_sacl_after_the_dacl_is_ignored() {
        assert!(lock_intact(&format!(
            "{LOCKED_DACL}S:(AU;FA;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;WD)"
        )));
    }

    #[test]
    fn the_system_sid_spelled_out_counts_as_system() {
        assert!(lock_intact(&LOCKED_DACL.replace(";;;SY)", ";;;S-1-5-18)")));
    }

    /// A full descriptor carries an owner and a group before the permission list; reading starts
    /// at `D:`, wherever it is.
    #[test]
    fn an_owner_and_group_before_the_dacl_are_skipped() {
        assert!(lock_intact(&format!("O:SYG:SY{LOCKED_DACL}")));
    }

    /// SYSTEM may hold anything, generic rights included: the rule limits everyone else. Every
    /// right has to be *known* for that, or SYSTEM's own entry would read as garbled.
    #[test]
    fn system_may_hold_every_right() {
        let all = "(A;;CCDCLCSWRPWPDTLOCRSDRCWDWOGAGXGWGR;;;SY)";
        assert!(lock_intact(&swap(
            LOCKED_DACL,
            "(A;;CCDCLCSWRPWPDTLOCRRCWD;;;SY)",
            all
        )));
    }

    /// A right written twice is still held: `sc sdset` takes whatever an administrator types.
    #[test]
    fn a_right_written_twice_still_counts() {
        let doubled = swap(LOCKED_DACL, BA_LOCKED, "(A;;CCLCSWRPLOCRRCWDWPWP;;;BA)");
        assert!(
            !lock_intact(&doubled),
            "stop is held, however often it is written"
        );
    }

    #[test]
    fn an_empty_or_garbled_dacl_is_not_locked() {
        for s in ["", "D:", "garbage", "D:(A;;ZZ;;;BA)", "D:(A;;CCLCS;;;BA)"] {
            assert!(!lock_intact(s), "{s:?}");
        }
    }

    #[test]
    fn the_gate_applies_only_to_a_saved_password_and_not_to_forgot_password() {
        assert!(gate_applies(Some("$argon2id$x"), false));
        assert!(!gate_applies(Some("$argon2id$x"), true));
        assert!(!gate_applies(Some(""), false));
        assert!(!gate_applies(None, false));
    }

    #[test]
    fn the_password_and_the_code_each_pass_and_anything_else_does_not() {
        let pw = crate::auth::hash_password("kw7pxq2mzv").unwrap();
        let code = crate::auth::hash_password("7KQ2M9XD4TRWH3PB").unwrap();
        assert_eq!(
            check_secret("kw7pxq2mzv", &pw, Some(&code)),
            Some(Matched::Password)
        );
        assert_eq!(
            check_secret("7KQ2M9XD4TRWH3PB", &pw, Some(&code)),
            Some(Matched::RecoveryCode)
        );
        assert_eq!(check_secret("wrong-password", &pw, Some(&code)), None);
        assert_eq!(
            check_secret("7KQ2M9XD4TRWH3PB", &pw, None),
            None,
            "no code issued yet"
        );
    }

    #[test]
    fn a_code_typed_with_look_alikes_and_dashes_still_matches() {
        assert_eq!(normalise_code("7kq2-m9xd 4trw-h3pb"), "7KQ2M9XD4TRWH3PB");
        assert_eq!(normalise_code("o-i-L"), "011");
        let code = crate::auth::hash_password("70112222333344445").unwrap();
        let pw = crate::auth::hash_password("kw7pxq2mzv").unwrap();
        assert_eq!(
            check_secret("7oIL-2222-3333-4444-5", &pw, Some(&code)),
            Some(Matched::RecoveryCode)
        );
    }

    #[test]
    fn a_new_code_is_sixteen_characters_of_the_shared_alphabet_and_never_repeats() {
        let (a, b) = (new_recovery_code(), new_recovery_code());
        assert_eq!(a.len(), 16);
        assert!(
            a.bytes().all(|c| crate::token::ALPHABET.contains(&c)),
            "{a}"
        );
        assert_ne!(a, b);
    }

    #[test]
    fn a_code_is_shown_in_four_groups() {
        assert_eq!(format_code("ABCDEFGHJKMNPQRS"), "ABCD-EFGH-JKMN-PQRS");
    }

    #[test]
    fn install_ends_with_a_new_code_when_none_exists_or_the_password_was_reset() {
        assert!(needs_new_code(None, None, false));
        assert!(!needs_new_code(Some("h"), None, false));
        assert!(!needs_new_code(Some("h"), Some(Matched::Password), false));
        assert!(needs_new_code(Some("h"), None, true));
        assert!(needs_new_code(Some("h"), Some(Matched::Password), true));
        for reset in [false, true] {
            assert!(
                !needs_new_code(Some("h"), Some(Matched::RecoveryCode), reset),
                "a used code was replaced when it was accepted"
            );
        }
    }

    #[test]
    fn only_someone_who_typed_the_password_may_keep_it() {
        assert!(may_keep_password(Some(Matched::Password)));
        assert!(!may_keep_password(Some(Matched::RecoveryCode)));
        assert!(!may_keep_password(None));
    }

    #[test]
    fn the_recovery_hash_round_trips_and_an_empty_file_is_none() {
        let dir = crate::testutil::ScratchDir::new("recovery");
        assert_eq!(read_recovery_hash(dir.path()), None);
        write_recovery_hash(dir.path(), "$argon2id$abc").unwrap();
        assert_eq!(
            read_recovery_hash(dir.path()).as_deref(),
            Some("$argon2id$abc")
        );
        std::fs::write(dir.join(RECOVERY_FILE), "  \n").unwrap();
        assert_eq!(read_recovery_hash(dir.path()), None);
    }
}
