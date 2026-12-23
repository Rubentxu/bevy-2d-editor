//! TASK-227 (C21): Localization Studio model contract tests.
//!
//! Covers the acceptance criteria with native focal tests: fallback
//! chain, interpolation (ok / missing / escape), plurals by count in
//! locales with distinct rules, editor/game scope separation,
//! placeholder-gap detection (missing + extra), JSON/YAML/PO/XLIFF
//! roundtrips over the declared subsets, batch import→export stability,
//! search, deterministic pseudolocalization + HUD overflow, review
//! transitions, revision guards and typed errors.

use std::collections::BTreeMap;

use editor_model::StableId;
use editor_model::localization::{
    EntryContext, FallbackSource, HudBox, LocaleTag, LocalizationCatalog, LocalizationEntry,
    LocalizationError, LocalizationFormat, Message, PlaceholderIssueKind, PluralCategory,
    PseudoOptions, ReviewStatus, Scope, plural_category, preview_hud, pseudolocalize,
};

fn tag(s: &str) -> LocaleTag {
    LocaleTag::parse(s).expect("test locale must be valid")
}

fn params(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn entry(key: &str, translations: &[(&str, Message)], usage: &str) -> LocalizationEntry {
    let mut e = LocalizationEntry::new(key);
    e.context = EntryContext {
        usage: usage.to_string(),
        entity: None,
    };
    for (locale, message) in translations {
        e.translations.insert(tag(locale), message.clone());
    }
    e
}

/// Game catalog, default `en`, with a rich entry set reused across tests.
fn fixture_catalog() -> LocalizationCatalog {
    let mut catalog = LocalizationCatalog::new(Scope::Game, tag("en"));
    let mut rev = catalog.revision;

    let mut title = entry(
        "hud.title",
        &[
            ("en", Message::Simple("Hello {name}".into())),
            ("es", Message::Simple("Hola {name}".into())),
            ("en-GB", Message::Simple("Hello {name} (GB)".into())),
        ],
        "Main HUD title",
    );
    title.context.entity = Some(StableId::new("entity-hud-1"));
    rev = catalog.upsert_entry(rev, title).unwrap();

    let mut items = entry(
        "hud.items",
        &[
            (
                "en",
                Message::Plural {
                    forms: BTreeMap::from([
                        (PluralCategory::One, "You have {count} item".into()),
                        (PluralCategory::Other, "You have {count} items".into()),
                    ]),
                },
            ),
            (
                "ru",
                Message::Plural {
                    forms: BTreeMap::from([
                        (PluralCategory::One, "У вас {count} предмет".into()),
                        (PluralCategory::Few, "У вас {count} предмета".into()),
                        (PluralCategory::Many, "У вас {count} предметов".into()),
                        (
                            PluralCategory::Other,
                            "У вас {count} предмета (other)".into(),
                        ),
                    ]),
                },
            ),
            (
                "fr",
                Message::Plural {
                    forms: BTreeMap::from([
                        (PluralCategory::One, "Vous avez {count} article".into()),
                        (PluralCategory::Other, "Vous avez {count} articles".into()),
                    ]),
                },
            ),
            (
                "ja",
                Message::Plural {
                    forms: BTreeMap::from([(PluralCategory::Other, "{count} 個のアイテム".into())]),
                },
            ),
        ],
        "Inventory counter",
    );
    items.review.insert(tag("ru"), ReviewStatus::Reviewed);
    rev = catalog.upsert_entry(rev, items).unwrap();

    let _ = catalog.upsert_entry(
        rev,
        entry(
            "ui.literal",
            &[(
                "en",
                Message::Simple("Braces: {{{{x}}}} and {{{name}}}".into()),
            )],
            "Literal-brace demo",
        ),
    );
    catalog
}

#[test]
fn fallback_chain_exact_base_default_key() {
    let catalog = fixture_catalog();
    let p = params(&[("name", "Ada")]);

    // Exact hit: en-GB exists.
    let r = catalog
        .resolve(Scope::Game, "hud.title", &tag("en-GB"), None, &p)
        .unwrap();
    assert_eq!(r.source, FallbackSource::Exact);
    assert_eq!(r.locale, Some(tag("en-GB")));
    assert_eq!(r.text, "Hello Ada (GB)");

    // Base-language hit: es-MX -> es.
    let r = catalog
        .resolve(Scope::Game, "hud.title", &tag("es-MX"), None, &p)
        .unwrap();
    assert_eq!(r.source, FallbackSource::BaseLanguage);
    assert_eq!(r.locale, Some(tag("es")));
    assert_eq!(r.text, "Hola Ada");

    // Default-locale hit: de has nothing -> en.
    let r = catalog
        .resolve(Scope::Game, "hud.title", &tag("de"), None, &p)
        .unwrap();
    assert_eq!(r.source, FallbackSource::DefaultLocale);
    assert_eq!(r.locale, Some(tag("en")));
    assert_eq!(r.text, "Hello Ada");

    // Total miss: the key itself, marked as such.
    let r = catalog
        .resolve(Scope::Game, "hud.absent", &tag("de"), None, &p)
        .unwrap();
    assert_eq!(r.source, FallbackSource::Key);
    assert_eq!(r.locale, None);
    assert_eq!(r.text, "hud.absent");

    // Entry exists but no locale matches and default lacks it -> Key.
    let r = catalog
        .resolve(Scope::Game, "ui.literal", &tag("es"), None, &p)
        .unwrap();
    // ui.literal only has en (the default) -> DefaultLocale, not Key.
    assert_eq!(r.source, FallbackSource::DefaultLocale);
}

#[test]
fn interpolation_ok_missing_and_escape() {
    let catalog = fixture_catalog();

    // Ok + extra values ignored.
    let p = params(&[("name", "Ada"), ("unused", "x")]);
    let r = catalog
        .resolve(Scope::Game, "hud.title", &tag("en"), None, &p)
        .unwrap();
    assert_eq!(r.text, "Hello Ada");

    // Missing value -> typed error naming the placeholder.
    let err = catalog
        .resolve(Scope::Game, "hud.title", &tag("en"), None, &params(&[]))
        .unwrap_err();
    assert_eq!(
        err,
        LocalizationError::MissingInterpolationValue {
            name: "name".into()
        }
    );

    // Escapes: "{{{{x}}}}" renders "{{x}}"; "{{{name}}}" renders "{Ada}".
    let r = catalog
        .resolve(Scope::Game, "ui.literal", &tag("en"), None, &p)
        .unwrap();
    assert_eq!(r.text, "Braces: {{x}} and {Ada}");
}

#[test]
fn plurals_by_count_in_distinct_locales() {
    // Category selection across rules (counts 0/1/2/5 minimum evidence).
    use PluralCategory::*;
    // English-style default rule.
    assert_eq!(plural_category("en", 0), Other);
    assert_eq!(plural_category("en", 1), One);
    assert_eq!(plural_category("en", 2), Other);
    assert_eq!(plural_category("en", 5), Other);
    // French: 0 is `one`.
    assert_eq!(plural_category("fr", 0), One);
    assert_eq!(plural_category("fr", 1), One);
    assert_eq!(plural_category("fr", 2), Other);
    assert_eq!(plural_category("fr", 5), Other);
    // Russian: 1 one, 2-4 few, 5 many, 21 one, 25 many.
    assert_eq!(plural_category("ru", 0), Many);
    assert_eq!(plural_category("ru", 1), One);
    assert_eq!(plural_category("ru", 2), Few);
    assert_eq!(plural_category("ru", 5), Many);
    assert_eq!(plural_category("ru", 21), One);
    assert_eq!(plural_category("ru", 25), Many);
    // Arabic: 0 zero, 2 two, 5 few (3..=10 mod 100), 11 many.
    assert_eq!(plural_category("ar", 0), Zero);
    assert_eq!(plural_category("ar", 2), Two);
    assert_eq!(plural_category("ar", 5), Few);
    assert_eq!(plural_category("ar", 11), Many);
    // Japanese: always other.
    assert_eq!(plural_category("ja", 1), Other);
    assert_eq!(plural_category("ja", 5), Other);

    // End-to-end resolution picks the right form in >=2 distinct rules.
    let catalog = fixture_catalog();
    let p = params(&[("count", "5")]);
    let r = catalog
        .resolve(Scope::Game, "hud.items", &tag("en"), Some(5), &p)
        .unwrap();
    assert_eq!(r.plural_category, Some(PluralCategory::Other));
    assert_eq!(r.text, "You have 5 items");

    let p1 = params(&[("count", "1")]);
    let r = catalog
        .resolve(Scope::Game, "hud.items", &tag("en"), Some(1), &p1)
        .unwrap();
    assert_eq!(r.plural_category, Some(PluralCategory::One));
    assert_eq!(r.text, "You have 1 item");

    let r = catalog
        .resolve(Scope::Game, "hud.items", &tag("ru"), Some(5), &p)
        .unwrap();
    assert_eq!(r.plural_category, Some(PluralCategory::Many));
    assert_eq!(r.text, "У вас 5 предметов");

    let r = catalog
        .resolve(
            Scope::Game,
            "hud.items",
            &tag("fr"),
            Some(0),
            &params(&[("count", "0")]),
        )
        .unwrap();
    assert_eq!(r.plural_category, Some(PluralCategory::One));
    assert_eq!(r.text, "Vous avez 0 article");

    // Plural without a count is a typed error.
    let err = catalog
        .resolve(Scope::Game, "hud.items", &tag("en"), None, &p)
        .unwrap_err();
    assert!(
        matches!(err, LocalizationError::MissingCount { .. }),
        "got {err:?}"
    );
}

#[test]
fn editor_game_scope_separation_no_leaks() {
    let game = fixture_catalog();
    // Same key exists in the editor catalog with different text.
    let mut editor = LocalizationCatalog::new(Scope::Editor, tag("en"));
    editor
        .upsert_entry(
            0,
            entry(
                "hud.title",
                &[("en", Message::Simple("EDITOR Hello {name}".into()))],
                "Editor title",
            ),
        )
        .unwrap();

    // Cross-scope resolution is refused on both catalogs.
    let p = params(&[("name", "Ada")]);
    let err = game
        .resolve(Scope::Editor, "hud.title", &tag("en"), None, &p)
        .unwrap_err();
    assert!(
        matches!(err, LocalizationError::ScopeMismatch { .. }),
        "got {err:?}"
    );
    let err = editor
        .resolve(Scope::Game, "hud.title", &tag("en"), None, &p)
        .unwrap_err();
    assert!(
        matches!(err, LocalizationError::ScopeMismatch { .. }),
        "got {err:?}"
    );

    // Each scope resolves only its own text.
    let r = game
        .resolve(Scope::Game, "hud.title", &tag("en"), None, &p)
        .unwrap();
    assert_eq!(r.text, "Hello Ada");
    let r = editor
        .resolve(Scope::Editor, "hud.title", &tag("en"), None, &p)
        .unwrap();
    assert_eq!(r.text, "EDITOR Hello Ada");

    // A key that exists only in the other scope is a Key miss here,
    // never a leak of the other scope's text.
    let r = editor
        .resolve(Scope::Editor, "hud.items", &tag("en"), Some(1), &p)
        .unwrap();
    assert_eq!(r.source, FallbackSource::Key);
    assert_eq!(r.text, "hud.items");

    // Search and reports are scope-guarded too.
    assert!(matches!(
        game.search(Scope::Editor, "hud").unwrap_err(),
        LocalizationError::ScopeMismatch { .. }
    ));
    assert!(matches!(
        game.placeholder_report(Scope::Editor, &tag("en"))
            .unwrap_err(),
        LocalizationError::ScopeMismatch { .. }
    ));
}

#[test]
fn placeholder_gaps_detected_missing_and_extra() {
    let mut catalog = LocalizationCatalog::new(Scope::Game, tag("en"));
    // Incomplete fixture on purpose: es drops {player}, fr adds {extra},
    // de has no translation at all for the key.
    catalog
        .upsert_entry(
            0,
            entry(
                "quest.offer",
                &[
                    (
                        "en",
                        Message::Simple("Hello {player}, you have {gold} coins".into()),
                    ),
                    ("es", Message::Simple("Hola, tienes {gold} monedas".into())),
                    (
                        "fr",
                        Message::Simple("Bonjour {player}, {gold} pièces {extra}".into()),
                    ),
                ],
                "Quest dialog",
            ),
        )
        .unwrap();
    // A clean entry: de present but placeholders complete for another key.
    catalog
        .upsert_entry(
            1,
            entry(
                "quest.done",
                &[
                    ("en", Message::Simple("Done, {player}".into())),
                    ("es", Message::Simple("Hecho, {player}".into())),
                    ("fr", Message::Simple("Fait, {player}".into())),
                    ("de", Message::Simple("Fertig, {player}".into())),
                ],
                "Quest done toast",
            ),
        )
        .unwrap();

    let report = catalog.placeholder_report(Scope::Game, &tag("en")).unwrap();
    let kinds: Vec<(String, String, PlaceholderIssueKind)> = report
        .issues
        .iter()
        .map(|i| (i.key.clone(), i.locale.to_string(), i.kind))
        .collect();
    // Deterministic order by (key, locale, kind).
    assert_eq!(
        kinds,
        vec![
            (
                "quest.offer".to_string(),
                "de".to_string(),
                PlaceholderIssueKind::MissingTranslation
            ),
            (
                "quest.offer".to_string(),
                "es".to_string(),
                PlaceholderIssueKind::MissingPlaceholders
            ),
            (
                "quest.offer".to_string(),
                "fr".to_string(),
                PlaceholderIssueKind::ExtraPlaceholders
            ),
        ]
    );
    let es_issue = report
        .issues
        .iter()
        .find(|i| i.locale == tag("es"))
        .unwrap();
    assert_eq!(es_issue.names, vec!["player".to_string()]);
    let fr_issue = report
        .issues
        .iter()
        .find(|i| i.locale == tag("fr"))
        .unwrap();
    assert_eq!(fr_issue.names, vec!["extra".to_string()]);
    let de_issue = report
        .issues
        .iter()
        .find(|i| i.locale == tag("de"))
        .unwrap();
    assert_eq!(
        de_issue.names,
        vec!["gold".to_string(), "player".to_string()]
    );

    // A complete catalog reports clean.
    let clean = fixture_catalog();
    let report = clean.placeholder_report(Scope::Game, &tag("en")).unwrap();
    // hud.items: ru/fr/ja forms all carry {count} like en; hud.title
    // locales en/es/en-GB all carry {name}; ui.literal only exists in en.
    // Missing translations for locales in use DO surface, so assert the
    // specific expectation instead of blanket-clean:
    assert!(
        report
            .issues
            .iter()
            .all(|i| i.kind == PlaceholderIssueKind::MissingTranslation),
        "fixture should only have missing-translation gaps, got {:?}",
        report.issues
    );
}

#[test]
fn roundtrip_json_yaml_full_catalog_equality() {
    let catalog = fixture_catalog();

    let json = catalog.to_json().unwrap();
    let parsed = LocalizationCatalog::from_json(&json).unwrap();
    assert_eq!(
        parsed, catalog,
        "JSON roundtrip must reproduce the model exactly"
    );

    let yaml = catalog.to_yaml();
    let parsed = LocalizationCatalog::from_yaml(&yaml).unwrap();
    assert_eq!(
        parsed, catalog,
        "YAML roundtrip must reproduce the model exactly"
    );

    // Double roundtrip is stable.
    let yaml2 = parsed.to_yaml();
    assert_eq!(yaml2, yaml);
    let json2 = parsed.to_json().unwrap();
    assert_eq!(json2, json);
}

/// The locale slice of `catalog` for `locale`, as PO/XLIFF parsing
/// reconstructs it (revision 0, only that locale's messages/review).
fn expected_slice(catalog: &LocalizationCatalog, locale: &LocaleTag) -> LocalizationCatalog {
    let mut slice = LocalizationCatalog::new(catalog.scope, catalog.default_locale.clone());
    for (key, src) in &catalog.entries {
        if let Some(message) = src.translations.get(locale) {
            let mut e = LocalizationEntry::new(key.clone());
            e.context = src.context.clone();
            e.translations.insert(locale.clone(), message.clone());
            let status = src.review_status(locale);
            if status != ReviewStatus::Draft {
                e.review.insert(locale.clone(), status);
            }
            slice.entries.insert(key.clone(), e);
        }
    }
    slice
}

#[test]
fn roundtrip_po_xliff_locale_slice_equality() {
    let catalog = fixture_catalog();
    for locale_str in ["en", "es", "ru", "fr", "ja"] {
        let locale = tag(locale_str);
        let expected = expected_slice(&catalog, &locale);

        let po = catalog.to_po(&locale);
        let parsed = LocalizationCatalog::from_po(&po).unwrap();
        assert_eq!(
            parsed, expected,
            "PO slice roundtrip failed for {locale_str}"
        );
        assert_eq!(
            parsed.to_po(&locale),
            po,
            "PO emission must be stable for {locale_str}"
        );

        let xliff = catalog.to_xliff(&locale);
        let parsed = LocalizationCatalog::from_xliff(&xliff).unwrap();
        assert_eq!(
            parsed, expected,
            "XLIFF slice roundtrip failed for {locale_str}"
        );
        assert_eq!(
            parsed.to_xliff(&locale),
            xliff,
            "XLIFF emission must be stable for {locale_str}"
        );
    }
}

#[test]
fn batch_import_export_stable_and_merges_one_locale() {
    let catalog = fixture_catalog();
    for format in [LocalizationFormat::Po, LocalizationFormat::Xliff] {
        let text = catalog.export_locale(&tag("es"), format).unwrap();
        // Import into an empty catalog of the same scope.
        let mut target = LocalizationCatalog::new(Scope::Game, tag("en"));
        let touched = target.import_batch(&text, format, 0).unwrap();
        assert_eq!(touched, 1, "only hud.title has an es translation");
        assert_eq!(target.revision, 1);
        // Re-export is byte-stable.
        let again = target.export_locale(&tag("es"), format).unwrap();
        assert_eq!(again, text, "{format} import→export must be stable");

        // Wrong-scope batch is refused.
        let mut editor = LocalizationCatalog::new(Scope::Editor, tag("en"));
        let err = editor.import_batch(&text, format, 0).unwrap_err();
        assert!(
            matches!(err, LocalizationError::ScopeMismatch { .. }),
            "got {err:?}"
        );

        // Stale revision is refused.
        let err = target.import_batch(&text, format, 0).unwrap_err();
        assert!(
            matches!(err, LocalizationError::RevisionConflict { .. }),
            "got {err:?}"
        );
    }

    // Full-format batch (JSON) merges and bumps revision once.
    let mut target = LocalizationCatalog::new(Scope::Game, tag("en"));
    let json = catalog.to_json().unwrap();
    let touched = target
        .import_batch(&json, LocalizationFormat::Json, 0)
        .unwrap();
    assert_eq!(touched, catalog.len());
    assert_eq!(target.entries, catalog.entries);
}

#[test]
fn search_is_deterministic_and_sorted() {
    let catalog = fixture_catalog();
    let hits = catalog.search(Scope::Game, "hello").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].key, "hud.title");
    assert_eq!(hits[0].locales, vec![tag("en"), tag("en-GB")]);

    // Key search returns all locales of the entry.
    let hits = catalog.search(Scope::Game, "HUD.ITEMS").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].key, "hud.items");
    assert_eq!(hits[0].locales.len(), 4);

    // No match -> empty; empty query -> empty.
    assert!(
        catalog
            .search(Scope::Game, "nonexistent-string")
            .unwrap()
            .is_empty()
    );
    assert!(catalog.search(Scope::Game, "").unwrap().is_empty());

    // Order is by key regardless of insertion.
    let hits = catalog.search(Scope::Game, "hud").unwrap();
    let keys: Vec<&str> = hits.iter().map(|h| h.key.as_str()).collect();
    assert_eq!(keys, vec!["hud.items", "hud.title"]);
}

#[test]
fn pseudo_deterministic_expansion_and_hud_overflow() {
    let opts = PseudoOptions {
        expansion_percent: 30,
        accentuate: true,
        wrap: true,
    };
    let a = pseudolocalize("Hello {name}, you won", &opts);
    let b = pseudolocalize("Hello {name}, you won", &opts);
    assert_eq!(a, b, "same input must give same output");
    assert!(a.starts_with("[["), "wrapped: {a}");
    assert!(a.ends_with("]]"), "wrapped: {a}");
    assert!(a.contains("{name}"), "placeholder untouched: {a}");
    assert!(
        a.chars().count() > "Hello {name}, you won".chars().count(),
        "expanded: {a}"
    );
    assert!(a.contains('ó'), "accented vowels present: {a}");

    // Zero expansion + no accent + no wrap is the identity on literals.
    let plain = PseudoOptions {
        expansion_percent: 0,
        accentuate: false,
        wrap: false,
    };
    assert_eq!(pseudolocalize("Hello {name}", &plain), "Hello {name}");

    // HUD: short text fits; pseudoexpansion overflows the same box.
    let hud_box = HudBox {
        width: 60.0,
        height: 20.0,
    };
    let fits = preview_hud("You won", 16.0, 20.0, &hud_box);
    assert!(!fits.overflow, "short text must fit: {fits:?}");
    let pseudo = pseudolocalize("You won the grand prize today", &opts);
    let overflows = preview_hud(&pseudo, 16.0, 20.0, &hud_box);
    assert!(
        overflows.overflow,
        "pseudoexpanded text must overflow: {overflows:?} (pseudo={pseudo})"
    );

    // A single word wider than the box overflows by width.
    let wide = preview_hud("Superlongwordwithoutspaces", 16.0, 20.0, &hud_box);
    assert!(wide.overflow, "single long word must overflow: {wide:?}");

    // Empty text never overflows.
    let empty = preview_hud("", 16.0, 20.0, &hud_box);
    assert!(!empty.overflow && empty.lines == 0);
}

#[test]
fn review_transitions_valid_and_invalid() {
    let mut catalog = fixture_catalog();
    let rev = catalog.revision;
    let en = tag("en");

    // Draft -> Approved is invalid (must pass through Reviewed).
    let err = catalog
        .set_review_status(rev, "hud.title", &en, ReviewStatus::Approved)
        .unwrap_err();
    assert_eq!(
        err,
        LocalizationError::InvalidReviewTransition {
            from: ReviewStatus::Draft,
            to: ReviewStatus::Approved
        }
    );
    assert_eq!(
        catalog.revision, rev,
        "failed transition must not bump revision"
    );

    // Draft -> Reviewed -> Approved works.
    let rev = catalog
        .set_review_status(rev, "hud.title", &en, ReviewStatus::Reviewed)
        .unwrap();
    let rev = catalog
        .set_review_status(rev, "hud.title", &en, ReviewStatus::Approved)
        .unwrap();
    assert_eq!(
        catalog.get_entry("hud.title").unwrap().review_status(&en),
        ReviewStatus::Approved
    );

    // Approved -> Reviewed is invalid; Approved -> Draft (reopen) works.
    let err = catalog
        .set_review_status(rev, "hud.title", &en, ReviewStatus::Reviewed)
        .unwrap_err();
    assert!(matches!(
        err,
        LocalizationError::InvalidReviewTransition { .. }
    ));
    let rev = catalog
        .set_review_status(rev, "hud.title", &en, ReviewStatus::Draft)
        .unwrap();
    assert_eq!(
        catalog.get_entry("hud.title").unwrap().review_status(&en),
        ReviewStatus::Draft
    );

    // Same-state is invalid too.
    let err = catalog
        .set_review_status(rev, "hud.title", &en, ReviewStatus::Draft)
        .unwrap_err();
    assert!(matches!(
        err,
        LocalizationError::InvalidReviewTransition { .. }
    ));

    // Missing entry -> EntryNotFound.
    let err = catalog
        .set_review_status(rev, "nope", &en, ReviewStatus::Reviewed)
        .unwrap_err();
    assert_eq!(err, LocalizationError::EntryNotFound { key: "nope".into() });
}

#[test]
fn revision_guard_and_sparse_mutations() {
    let mut catalog = LocalizationCatalog::new(Scope::Game, tag("en"));
    // Wrong expected revision -> conflict, nothing stored.
    let err = catalog
        .upsert_entry(7, entry("a.b", &[("en", Message::Simple("x".into()))], ""))
        .unwrap_err();
    assert_eq!(
        err,
        LocalizationError::RevisionConflict {
            expected: 7,
            actual: 0
        }
    );
    assert!(catalog.is_empty());

    let rev = catalog
        .upsert_entry(0, entry("a.b", &[("en", Message::Simple("x".into()))], ""))
        .unwrap();
    assert_eq!(rev, 1);
    let rev = catalog
        .set_translation(rev, "a.b", tag("es"), Message::Simple("y".into()))
        .unwrap();
    assert_eq!(rev, 2);
    let err = catalog
        .set_translation(rev, "missing.key", tag("es"), Message::Simple("y".into()))
        .unwrap_err();
    assert_eq!(
        err,
        LocalizationError::EntryNotFound {
            key: "missing.key".into()
        }
    );
    let removed = catalog.remove_entry(rev, "a.b").unwrap();
    assert_eq!(removed.key, "a.b");
    assert!(catalog.is_empty());
}

#[test]
fn errors_invalid_locale_placeholder_and_malformed_formats() {
    // Invalid locales.
    for bad in [
        "",
        "e",
        "english",
        "en_US",
        "en-",
        "en--US",
        "en-4199",
        "123",
        "en-Latn-US-x",
        "en-UKK1",
    ] {
        let err = LocaleTag::parse(bad).unwrap_err();
        assert!(
            matches!(err, LocalizationError::InvalidLocale { .. }),
            "{bad:?} -> {err:?}"
        );
    }
    // Valid normalizations.
    assert_eq!(tag("EN").to_string(), "en");
    assert_eq!(tag("zh-hans-cn").to_string(), "zh-Hans-CN");
    assert_eq!(tag("es-419").to_string(), "es-419");
    assert_eq!(tag("EN-latn-us").to_string(), "en-Latn-US");

    // Malformed placeholder saves are refused at upsert time.
    let mut catalog = LocalizationCatalog::new(Scope::Game, tag("en"));
    for bad_text in [
        "Hello {name",
        "Hello {}",
        "Hello {na-me}",
        "Hello }",
        "Hello {name} {name}",
        "Hello {1abc}",
    ] {
        let err = catalog
            .upsert_entry(
                0,
                entry("k.x", &[("en", Message::Simple(bad_text.into()))], ""),
            )
            .unwrap_err();
        assert!(
            matches!(
                err,
                LocalizationError::InvalidPlaceholder { .. }
                    | LocalizationError::DuplicatePlaceholder { .. }
            ),
            "{bad_text:?} -> {err:?}"
        );
        assert!(catalog.is_empty(), "nothing may be stored for {bad_text:?}");
    }
    // Duplicate specifically.
    let err = catalog
        .upsert_entry(
            0,
            entry("k.x", &[("en", Message::Simple("Hi {n} {n}".into()))], ""),
        )
        .unwrap_err();
    assert_eq!(
        err,
        LocalizationError::DuplicatePlaceholder { name: "n".into() }
    );

    // Plural without `other` is refused.
    let err = catalog
        .upsert_entry(
            0,
            entry(
                "k.p",
                &[(
                    "en",
                    Message::Plural {
                        forms: BTreeMap::from([(PluralCategory::One, "one".into())]),
                    },
                )],
                "",
            ),
        )
        .unwrap_err();
    assert_eq!(
        err,
        LocalizationError::MissingPluralOther { key: "k.p".into() }
    );

    // Malformed format inputs.
    assert!(matches!(
        LocalizationCatalog::from_json("{not json").unwrap_err(),
        LocalizationError::MalformedFormat { .. }
    ));
    assert!(matches!(
        LocalizationCatalog::from_yaml("scope: [unclosed\n").unwrap_err(),
        LocalizationError::MalformedFormat { .. }
    ));
    assert!(matches!(
        LocalizationCatalog::from_po("msgid \"x\"\n").unwrap_err(),
        LocalizationError::MalformedFormat { .. }
    ));
    assert!(matches!(
        LocalizationCatalog::from_xliff("<xliff><file></xliff>").unwrap_err(),
        LocalizationError::MalformedFormat { .. }
    ));
    assert!(matches!(
        LocalizationCatalog::from_xliff("not xml at all").unwrap_err(),
        LocalizationError::MalformedFormat { .. }
    ));

    // Invalid entry key.
    let err = catalog
        .upsert_entry(
            0,
            entry("bad key#1", &[("en", Message::Simple("x".into()))], ""),
        )
        .unwrap_err();
    assert!(
        matches!(err, LocalizationError::InvalidKey(_)),
        "got {err:?}"
    );
}
