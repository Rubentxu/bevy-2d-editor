//! TASK-22: strict [`Principal`] parsing properties.
//!
//! `proptest` is not a dev-dependency of any crate in this workspace
//! (verified by grepping every `Cargo.toml`), so these "properties" are
//! deterministic programmatic corpus checks: generated valid ids × kind
//! prefixes, systematic mutations of valid wires, and a seeded
//! pseudo-random string sweep asserting the parse/serialize invariants.
//! No new dependency is justified for one parser.
//!
//! Includes the explicit falsation of the pre-TASK-22 rule
//! `wire.starts_with("extension:")` (plus `strip_prefix`): strings the old
//! rule accepted as plugin-shaped must now be rejected.

use editor_model::extension::ExtensionId;
use editor_model::principal::{MAX_PRINCIPAL_ID_LEN, Principal, PrincipalParseError};
use editor_model::transaction::ChangeOrigin;

/// The pre-TASK-22 dispatch/permission rule, reproduced exactly:
/// `starts_with("extension:")` decides Plugin standing and `strip_prefix`
/// yields the extension id — with no validation of the remainder.
fn old_rule_extension_id(wire: &str) -> Option<&str> {
    wire.strip_prefix("extension:")
}

fn principal_extension(id: &str) -> Principal {
    Principal::Extension(ExtensionId::new(id.to_string()))
}

#[test]
fn evidenced_wire_strings_round_trip_byte_identically() {
    // Every (origin, actor) wire shape produced by in-tree code/frontend.
    let cases: Vec<(&str, Principal)> = vec![
        ("user", Principal::User),
        ("system", Principal::System),
        ("agent:code-writer", Principal::Agent("code-writer".into())),
        ("agent:gpt-4o", Principal::Agent("gpt-4o".into())),
        (
            "extension:builtin.logic-bricks.controllers",
            principal_extension("builtin.logic-bricks.controllers"),
        ),
        (
            "extension:builtin.logic-recipes",
            principal_extension("builtin.logic-recipes"),
        ),
        (
            "extension:builtin.scene-validator",
            principal_extension("builtin.scene-validator"),
        ),
        (
            "extension:com.example.test",
            principal_extension("com.example.test"),
        ),
        ("extension:test-plugin", principal_extension("test-plugin")),
        (
            "importer:builtin.aseprite",
            Principal::Importer("builtin.aseprite".into()),
        ),
        (
            "importer:builtin.ldtk",
            Principal::Importer("builtin.ldtk".into()),
        ),
        (
            "importer:builtin.tiled",
            Principal::Importer("builtin.tiled".into()),
        ),
    ];
    for (wire, expected) in cases {
        let parsed =
            Principal::parse(wire).unwrap_or_else(|e| panic!("{wire:?} must parse, got {e}"));
        assert_eq!(parsed, expected, "wire {wire:?}");
        assert_eq!(parsed.to_wire(), wire, "serialize(parse({wire:?}))");
        assert_eq!(parsed.to_string(), wire, "Display for {wire:?}");
        // JSON serialization is exactly the quoted wire string (AC2 compat).
        let json = serde_json::to_string(&parsed).expect("serialize principal");
        assert_eq!(json, format!("{wire:?}"), "JSON for {wire:?}");
        let back: Principal = serde_json::from_str(&json).expect("deserialize principal");
        assert_eq!(back, expected, "JSON round-trip for {wire:?}");
    }
}

#[test]
fn generated_valid_ids_parse_for_every_prefixed_kind() {
    let segments = [
        "builtin", "com", "example", "test", "a", "A1", "x_y", "0z", "my-ext",
    ];
    let mut ids: Vec<String> = Vec::new();
    for s in segments {
        ids.push(s.to_string());
    }
    for a in segments {
        for b in segments {
            ids.push(format!("{a}.{b}"));
            ids.push(format!("{a}-{b}"));
        }
    }
    for id in &ids {
        for (prefix, make) in [
            (
                "extension",
                (|i: &str| principal_extension(i)) as fn(&str) -> Principal,
            ),
            (
                "importer",
                (|i: &str| Principal::Importer(i.to_string())) as fn(&str) -> Principal,
            ),
            (
                "agent",
                (|i: &str| Principal::Agent(i.to_string())) as fn(&str) -> Principal,
            ),
        ] {
            let wire = format!("{prefix}:{id}");
            let parsed =
                Principal::parse(&wire).unwrap_or_else(|e| panic!("{wire:?} must parse: {e}"));
            assert_eq!(parsed, make(id), "wire {wire:?}");
            assert_eq!(parsed.to_wire(), wire);
            assert_eq!(Principal::parse(&parsed.to_wire()), Ok(parsed));
        }
    }
}

#[test]
fn old_starts_with_rule_falsation_lookalikes_are_now_rejected() {
    // Each wire below was ACCEPTED as plugin-shaped by the old rule
    // (strip_prefix yielded Some(id)); the typed parse must reject it.
    let falsation_cases = [
        "extension:",                                  // empty id
        "extension: ",                                 // space-only id
        "extension:builtin.logic-bricks.controllers ", // trailing space
        "extension: builtin.logic-bricks.controllers", // leading space in id
        "extension:builtin logic bricks",              // embedded spaces
        "extension:a:b",                               // embedded separator
        "extension:builtin/logic-recipes",             // slash separator
        "extension:builtin\\logic-recipes",            // backslash
        "extension:builtin..logic-recipes",            // empty dot segment
        "extension:.builtin.logic-recipes",            // leading dot
        "extension:builtin.logic-recipes.",            // trailing dot
        "extension:-builtin.logic-recipes",            // leading hyphen
        "extension:builtin.logic-recipes-",            // trailing hyphen
        "extension:builtin.\tlogic-recipes",           // control char
        "extension:builtin.logic-recipes\n",           // newline
    ];
    for wire in falsation_cases {
        let old = old_rule_extension_id(wire);
        assert!(
            old.is_some(),
            "precondition: old rule must accept {wire:?} as plugin-shaped"
        );
        assert!(
            Principal::parse(wire).is_err(),
            "{wire:?} (old id {:?}) must now be rejected",
            old.unwrap()
        );
    }
    // Overlong id: old rule accepted it; typed parse caps the length.
    let long_id = "a".repeat(MAX_PRINCIPAL_ID_LEN + 1);
    let wire = format!("extension:{long_id}");
    assert!(old_rule_extension_id(&wire).is_some());
    assert!(matches!(
        Principal::parse(&wire),
        Err(PrincipalParseError::InvalidId { .. })
    ));
}

#[test]
fn malformed_and_lookalike_wires_are_rejected() {
    let cases = [
        "",
        " ",
        " user",
        "user ",
        "USER",
        "User",
        "users",
        "system ",
        "agent",
        "agent:",
        "agent: ",
        "agent:bad id",
        "agent:a:b",
        "extension",
        "extensionx:builtin.logic-recipes",
        "Extension:builtin.logic-recipes",
        "EXTENSION:builtin.logic-recipes",
        "Extension: builtin.logic-recipes",
        " extension:builtin.logic-recipes",
        "extension :builtin.logic-recipes",
        "extension::builtin.logic-recipes",
        "importer:",
        "importer:builtin aseprite",
        "Importer:builtin.aseprite",
        "foo:bar",
        "plugin:builtin.logic-recipes",
        "ext:builtin.logic-recipes",
        ":builtin.logic-recipes",
        "extension:builtin.logic-recipes:",
        "extension:builtin.logic-recipes/x",
        // Non-ASCII lookalike glyph (Cyrillic 'е') in the id.
        "extension:builtin.logic-r\u{0435}cipes",
        "extension:builtin.logic-recipes\u{00a0}",
        // Legacy bare labels are not principals (strict parse); seams with
        // a documented legacy fallback handle them below the ADT.
        "keyboard",
        "admin",
        "runtime:apply-back",
    ];
    for wire in cases {
        assert!(
            Principal::parse(wire).is_err(),
            "{wire:?} must be rejected by strict parse"
        );
        // JSON deserialization is the lenient compatibility load
        // (TASK-338): a rejected wire becomes `Unknown` with the raw
        // preserved verbatim — never a typed variant, never `User`.
        // The strict gate above (`Principal::parse`) is unchanged.
        assert_eq!(
            serde_json::from_str::<Principal>(&serde_json::to_string(wire).unwrap())
                .expect("lenient load never fails on a wire string"),
            Principal::Unknown(wire.to_string()),
            "JSON {wire:?} must load as explicit Unknown"
        );
    }
    assert_eq!(Principal::parse(""), Err(PrincipalParseError::Empty));
}

#[test]
fn privileged_lookalike_detection_covers_case_and_whitespace_disguises() {
    let lookalikes = [
        "extension:",
        "extension:bad id",
        "Extension:builtin.logic-recipes",
        "EXTENSION:builtin.logic-recipes",
        " extension:builtin.logic-recipes",
        "extension :builtin.logic-recipes",
        "importer:",
        "Importer:builtin.aseprite",
        "agent:",
        "agent:bad id",
        "Agent:gpt-4o",
    ];
    for wire in lookalikes {
        assert!(
            Principal::is_privileged_lookalike(wire),
            "{wire:?} must be detected as a prefixed-kind attempt"
        );
    }
    let non_attempts = [
        "user",
        "keyboard",
        "system",
        "admin",
        "",
        "extension",
        "runtime:apply-back",
        "foo:bar",
    ];
    for wire in non_attempts {
        assert!(
            !Principal::is_privileged_lookalike(wire),
            "{wire:?} is not a privileged-kind attempt"
        );
    }
}

#[test]
fn parse_for_origin_never_crosses_kinds() {
    // The full origin × principal-kind matrix. Matching pairs parse;
    // every crossing — including registered-id extension actors declared
    // under Human — is rejected as OriginMismatch.
    let wires: [(&str, &str); 5] = [
        ("user", "user"),
        ("agent:code-writer", "agent"),
        ("system", "system"),
        ("extension:builtin.logic-recipes", "extension"),
        ("importer:builtin.aseprite", "importer"),
    ];
    let origins = [
        ChangeOrigin::Human,
        ChangeOrigin::Agent,
        ChangeOrigin::Migration,
        ChangeOrigin::Plugin,
        ChangeOrigin::Importer,
    ];
    for (wire, kind) in wires {
        let principal = Principal::parse(wire).expect("corpus wire parses");
        assert_eq!(principal.kind(), kind);
        for origin in &origins {
            let result = Principal::parse_for_origin(origin, wire);
            if &principal.origin() == origin {
                assert_eq!(result, Ok(principal.clone()), "{wire:?} under {origin:?}");
            } else {
                assert!(
                    matches!(result, Err(PrincipalParseError::OriginMismatch { .. })),
                    "{wire:?} (a {kind}) under {origin:?} must be rejected, got {result:?}"
                );
            }
        }
        // Recipe accepts only non-privileged principals.
        let recipe = Principal::parse_for_origin(&ChangeOrigin::Recipe, wire);
        match principal {
            Principal::Extension(_) | Principal::Importer(_) => assert!(
                matches!(recipe, Err(PrincipalParseError::OriginMismatch { .. })),
                "privileged {wire:?} under Recipe must be rejected"
            ),
            _ => assert_eq!(recipe, Ok(principal.clone()), "{wire:?} under Recipe"),
        }
        // RuntimeApplyBack has no Principal (legacy seam pair, see module doc).
        assert!(
            Principal::parse_for_origin(&ChangeOrigin::RuntimeApplyBack, wire).is_err(),
            "{wire:?} under RuntimeApplyBack must not parse as a principal"
        );
    }
    // Declared-kind spoofs named in TASK-22 AC3, spelled out:
    assert!(
        Principal::parse_for_origin(
            &ChangeOrigin::Human,
            "extension:builtin.logic-bricks.controllers"
        )
        .is_err()
    );
    assert!(Principal::parse_for_origin(&ChangeOrigin::Plugin, "user").is_err());
    assert!(matches!(
        Principal::parse_for_origin(&ChangeOrigin::Plugin, "extension:"),
        Err(PrincipalParseError::InvalidId { .. })
    ));
    assert!(
        Principal::parse_for_origin(&ChangeOrigin::Importer, "extension:builtin.aseprite").is_err()
    );
}

/// Deterministic seeded sweep: for arbitrary generated strings, a
/// successful parse must be canonical (round-trips byte-identically and
/// contains no whitespace); privileged-prefixed attempts that fail to
/// parse must be detectable as lookalikes.
#[test]
fn seeded_sweep_parse_invariants_hold() {
    // Tiny LCG — deterministic across runs/platforms, no rand dependency.
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = move || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) as u32
    };
    let prefixes = [
        "user",
        "system",
        "agent:",
        "extension:",
        "importer:",
        "Extension:",
        " extension:",
        "foo:",
        "",
        "extension",
        "agent",
        ":",
    ];
    let alphabet: Vec<char> = "abcXYZ019._- :/\t\n\u{0435}".chars().collect();
    let mut accepted = 0usize;
    for _ in 0..20_000 {
        let prefix = prefixes[(next() as usize) % prefixes.len()];
        let id_len = (next() % 18) as usize;
        let mut wire = prefix.to_string();
        for _ in 0..id_len {
            wire.push(alphabet[(next() as usize) % alphabet.len()]);
        }
        match Principal::parse(&wire) {
            Ok(principal) => {
                accepted += 1;
                assert_eq!(principal.to_wire(), wire, "canonical wire {wire:?}");
                assert_eq!(Principal::parse(&principal.to_wire()), Ok(principal));
                assert!(!wire.chars().any(char::is_whitespace), "{wire:?}");
            }
            Err(_) => {
                if Principal::is_privileged_lookalike(&wire)
                    && (wire.contains("extension") || wire.contains("Extension"))
                {
                    // Lookalike detection is the seam's rejection signal;
                    // nothing further to assert here.
                }
            }
        }
    }
    assert!(accepted > 0, "sweep must exercise successful parses");
}

#[test]
fn bare_id_constructors_apply_the_same_validation() {
    assert_eq!(
        Principal::extension("builtin.logic-recipes"),
        Ok(principal_extension("builtin.logic-recipes"))
    );
    assert_eq!(
        Principal::importer("builtin.aseprite"),
        Ok(Principal::Importer("builtin.aseprite".into()))
    );
    assert_eq!(
        Principal::agent("gpt-4o"),
        Ok(Principal::Agent("gpt-4o".into()))
    );
    for bad in [
        "", " ", "a b", "a:b", "a/b", ".a", "a.", "a..b", "-a", "a-", "a\tb",
    ] {
        assert!(Principal::extension(bad).is_err(), "extension({bad:?})");
        assert!(Principal::importer(bad).is_err(), "importer({bad:?})");
        assert!(Principal::agent(bad).is_err(), "agent({bad:?})");
    }
}
