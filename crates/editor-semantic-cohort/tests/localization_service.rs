//! TASK-227 (C21): focal tests for the localization application service.
//!
//! The service is the shared semantic surface (resolve / search /
//! placeholder report / batch / pseudolocalized HUD preview) that CLI,
//! MCP and Code Mode would call; GUI/SDK/MCP/DSL/WebMCP dispatch itself
//! is NOT_RUN for this task (declared in `localization_service` docs).

use std::collections::BTreeMap;

use editor_application::{
    LocalizationService, LocalizationServiceError, LocalizationWindowRequest, MeasurementKind,
};
use editor_model::localization::{
    FallbackSource, HudBox, LocaleTag, LocalizationCatalog, LocalizationEntry, LocalizationFormat,
    Message, PlaceholderIssueKind, PluralCategory, PseudoOptions, Scope,
};

fn tag(s: &str) -> LocaleTag {
    LocaleTag::parse(s).expect("test locale")
}

fn fixture() -> LocalizationService {
    let mut catalog = LocalizationCatalog::new(Scope::Game, tag("en"));
    let mut e = LocalizationEntry::new("hud.items");
    e.translations.insert(
        tag("en"),
        Message::Plural {
            forms: BTreeMap::from([
                (PluralCategory::One, "You have {count} item".into()),
                (PluralCategory::Other, "You have {count} items".into()),
            ]),
        },
    );
    e.translations
        .insert(tag("es"), Message::Simple("Tienes {count} objetos".into()));
    catalog.upsert_entry(0, e).unwrap();
    LocalizationService::new(catalog)
}

#[test]
fn resolve_search_and_report_through_service() {
    let service = fixture();
    let p: BTreeMap<String, String> = [("count".into(), "5".into())].into_iter().collect();

    let r = service
        .resolve("hud.items", &tag("en"), Some(5), &p)
        .unwrap();
    assert_eq!(r.source, FallbackSource::Exact);
    assert_eq!(r.text, "You have 5 items");
    assert_eq!(r.plural_category, Some(PluralCategory::Other));

    // es-MX falls back to base es (simple message ignores the count).
    let r = service
        .resolve("hud.items", &tag("es-MX"), Some(5), &p)
        .unwrap();
    assert_eq!(r.source, FallbackSource::BaseLanguage);
    assert_eq!(r.text, "Tienes 5 objetos");

    let hits = service.search("items").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].key, "hud.items");

    let report = service.placeholder_report(&tag("en")).unwrap();
    assert!(
        report.is_clean(),
        "both locales carry {{count}}: {:?}",
        report.issues
    );

    // Missing interpolation value surfaces with the shared code.
    let err = service
        .resolve("hud.items", &tag("en"), Some(1), &BTreeMap::new())
        .unwrap_err();
    assert_eq!(err.code().as_str(), "model_error");
    assert!(err.message().contains("count"), "got {}", err.message());
    let object = err.error_object();
    assert_eq!(object["code"], "model_error");
}

#[test]
fn batch_export_import_and_revision_conflict_codes() {
    let mut service = fixture();
    let po = service
        .export_batch(&tag("es"), LocalizationFormat::Po)
        .unwrap();
    assert!(po.contains("msgctxt \"hud.items\""), "PO slice:\n{po}");

    // Correct revision: merges, bumps once.
    let touched = service
        .import_batch(&po, LocalizationFormat::Po, 1)
        .unwrap();
    assert_eq!(touched, 1);
    assert_eq!(service.catalog().revision, 2);

    // Stale revision: shared revision_conflict code with both revisions.
    let err = service
        .import_batch(&po, LocalizationFormat::Po, 1)
        .unwrap_err();
    assert_eq!(err.code().as_str(), "revision_conflict");
    let object = err.error_object();
    assert_eq!(object["expected_revision"], 1);
    assert_eq!(object["actual_revision"], 2);
    assert!(matches!(
        err,
        LocalizationServiceError::RevisionConflict { .. }
    ));

    // Malformed batch: invalid_input.
    let err = service
        .import_batch("this is not a po file", LocalizationFormat::Po, 2)
        .unwrap_err();
    assert_eq!(err.code().as_str(), "invalid_input");
}

#[test]
fn pseudo_hud_preview_reports_normal_fit_and_pseudo_overflow() {
    let service = fixture();
    let p: BTreeMap<String, String> = [("count".into(), "5".into())].into_iter().collect();
    let preview = service
        .preview_pseudo_hud(
            "hud.items",
            &tag("en"),
            Some(5),
            &p,
            &PseudoOptions {
                expansion_percent: 60,
                accentuate: true,
                wrap: true,
            },
            16.0,
            20.0,
            &HudBox {
                width: 200.0,
                height: 20.0,
            },
        )
        .unwrap();
    assert_eq!(preview.text, "You have 5 items");
    assert!(
        preview.pseudo_text.starts_with("[["),
        "{}",
        preview.pseudo_text
    );
    assert!(
        !preview.normal.overflow,
        "real text fits: {:?}",
        preview.normal
    );
    assert!(
        preview.pseudo.overflow,
        "pseudo expansion overflows: {:?}",
        preview.pseudo
    );
    // TASK-777 AC1: the Rust layout numbers are an estimate, labelled
    // as such — never presented as a real (font-shaped) measurement.
    assert_eq!(preview.measurement_kind, MeasurementKind::Estimate);
}

// ---------------------------------------------------------------------------
// TASK-777: HUD-context review through the public Rust adapter.
// ---------------------------------------------------------------------------

fn window_request(
    query: &str,
    locales: &[&str],
    selected: Option<&str>,
    params: &[(&str, &str)],
) -> LocalizationWindowRequest {
    LocalizationWindowRequest {
        query: query.to_string(),
        locales: locales.iter().copied().map(tag).collect(),
        selected_key: selected.map(|s| s.to_string()),
        count: Some(5),
        params: params
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        pseudo: PseudoOptions {
            expansion_percent: 60,
            accentuate: true,
            wrap: true,
        },
        font_size: 16.0,
        line_height: 20.0,
        hud_box: HudBox {
            width: 200.0,
            height: 20.0,
        },
    }
}

/// AC2: repeat import_batch -> resolve -> placeholder_report ->
/// export_batch through the public adapter and compare values,
/// fallback provenance and variables in two languages.
#[test]
fn adapter_roundtrip_two_languages_values_fallback_and_variables() {
    let source = LocalizationService::hud_review_seed();
    let es_po = source
        .export_batch(&tag("es"), LocalizationFormat::Po)
        .unwrap();
    assert!(
        es_po.contains("msgctxt \"hud.items\""),
        "PO slice:\n{es_po}"
    );

    // import_batch through the adapter into an empty same-scope catalog.
    let mut target = LocalizationService::new(LocalizationCatalog::new(Scope::Game, tag("en")));
    let outcome = target
        .import_batch_idempotent(&es_po, LocalizationFormat::Po, 0)
        .unwrap();
    assert!(outcome.changed, "first import changes the empty catalog");
    assert_eq!(outcome.revision, 1);

    // Re-export must reproduce the imported slice byte-for-byte.
    let re_exported = target
        .export_batch(&tag("es"), LocalizationFormat::Po)
        .unwrap();
    assert_eq!(re_exported, es_po);

    // resolve in two languages: es exact; es-MX falls back to base es;
    // en exact with its plural form.
    let params: BTreeMap<String, String> = [("count".into(), "5".into())].into_iter().collect();
    let comparisons = target.compare_locales(
        "hud.items",
        &[tag("en"), tag("es"), tag("es-MX")],
        Some(5),
        &params,
    );
    assert_eq!(comparisons.len(), 3);
    assert!(comparisons.iter().all(|c| c.ok), "{comparisons:?}");
    // en has no translation in the es-only slice: default-locale
    // fallback would need en text — the slice carries none, so en
    // resolves to the key (never silently to the es text).
    assert_eq!(comparisons[0].source, Some(FallbackSource::Key));
    assert_eq!(comparisons[0].text.as_deref(), Some("hud.items"));
    assert_eq!(comparisons[1].source, Some(FallbackSource::Exact));
    assert_eq!(comparisons[1].text.as_deref(), Some("Tienes 5 objetos"));
    assert_eq!(comparisons[2].source, Some(FallbackSource::BaseLanguage));
    assert_eq!(comparisons[2].resolved_locale, Some(tag("es")));
    assert_eq!(comparisons[2].text.as_deref(), Some("Tienes 5 objetos"));

    // Full seed: en plural resolves exactly, es-MX falls back to es.
    let full = LocalizationService::hud_review_seed();
    let comparisons =
        full.compare_locales("hud.items", &[tag("en"), tag("es-MX")], Some(5), &params);
    assert_eq!(comparisons[0].text.as_deref(), Some("You have 5 items"));
    assert_eq!(comparisons[0].source, Some(FallbackSource::Exact));
    assert_eq!(comparisons[0].plural_category, Some(PluralCategory::Other));
    assert_eq!(comparisons[1].text.as_deref(), Some("Tienes 5 objetos"));
    assert_eq!(comparisons[1].source, Some(FallbackSource::BaseLanguage));

    // placeholder_report over the imported es-only slice against its
    // es source: the slice carries no en text, so every key reports
    // its missing en translation (never a silent clean bill).
    let report = target.placeholder_report(&tag("es")).unwrap();
    assert_eq!(report.issues.len(), 4, "{:?}", report.issues);
    assert!(
        report
            .issues
            .iter()
            .all(|i| i.locale == tag("en") && i.kind == PlaceholderIssueKind::MissingTranslation),
        "{:?}",
        report.issues
    );
    // Against the en source the same slice has nothing to compare.
    let report = target.placeholder_report(&tag("en")).unwrap();
    assert!(report.is_clean(), "{:?}", report.issues);
}

/// AC3: a lost variable points at its key — in the placeholder report
/// and in the per-locale comparison outcome, without aborting the
/// other locale.
#[test]
fn lost_variable_signals_key_in_report_and_comparison() {
    let service = LocalizationService::hud_review_seed();
    let params: BTreeMap<String, String> = [("score".into(), "1200".into())].into_iter().collect();

    // No {lives} value supplied: en fails naming hud.lives + lives,
    // while es (whose text dropped the variable) still resolves.
    let comparisons =
        service.compare_locales("hud.lives", &[tag("en"), tag("es")], Some(5), &params);
    assert!(!comparisons[0].ok, "{:?}", comparisons[0]);
    assert_eq!(comparisons[0].key, "hud.lives");
    assert_eq!(comparisons[0].missing_variable.as_deref(), Some("lives"));
    let error = comparisons[0].error.as_deref().expect("error message");
    assert!(error.contains("hud.lives"), "names the key: {error}");
    assert!(error.contains("lives"), "names the variable: {error}");
    assert!(
        comparisons[1].ok,
        "es text needs no variable: {:?}",
        comparisons[1]
    );
    assert_eq!(comparisons[1].text.as_deref(), Some("Vidas"));

    // The report against the en source flags the same key/locale/name.
    let report = service.placeholder_report(&tag("en")).unwrap();
    let flagged: Vec<_> = report
        .issues
        .iter()
        .filter(|i| i.key == "hud.lives")
        .collect();
    assert_eq!(flagged.len(), 1, "{:?}", report.issues);
    assert_eq!(flagged[0].locale, tag("es"));
    assert_eq!(flagged[0].kind, PlaceholderIssueKind::MissingPlaceholders);
    assert_eq!(flagged[0].names, vec!["lives".to_string()]);
}

/// AC3: a stale revision import refuses and never overwrites the
/// stored translation, even when the incoming batch differs.
#[test]
fn stale_revision_does_not_overwrite_translation() {
    let mut service = LocalizationService::hud_review_seed();
    let revision = service.catalog().revision;
    let es_po = service
        .export_batch(&tag("es"), LocalizationFormat::Po)
        .unwrap();
    let tampered = es_po.replace("Tienes {count} objetos", "ALTERADO {count}");
    assert_ne!(tampered, es_po, "fixture actually changes the batch");

    let err = service
        .import_batch_idempotent(&tampered, LocalizationFormat::Po, revision - 1)
        .unwrap_err();
    assert_eq!(err.code().as_str(), "revision_conflict");
    assert_eq!(service.catalog().revision, revision);

    // The stored es translation is untouched.
    let params: BTreeMap<String, String> = [("count".into(), "5".into())].into_iter().collect();
    let resolved = service
        .resolve("hud.items", &tag("es"), Some(5), &params)
        .unwrap();
    assert_eq!(resolved.text, "Tienes 5 objetos");

    // The same guard applies to a direct translation write.
    let err = service
        .catalog_mut()
        .set_translation(
            revision - 1,
            "hud.items",
            tag("es"),
            Message::Simple("ALTERADO {count}".into()),
        )
        .map_err(|e| LocalizationServiceError::from(e))
        .unwrap_err();
    assert_eq!(err.code().as_str(), "revision_conflict");
    let resolved = service
        .resolve("hud.items", &tag("es"), Some(5), &params)
        .unwrap();
    assert_eq!(resolved.text, "Tienes 5 objetos");
}

/// AC3: reimporting without changes preserves the content — entries
/// identical, no revision bump, changed=false through the adapter.
/// A genuinely changed batch still lands and bumps once.
#[test]
fn reimport_without_changes_preserves_content() {
    let mut service = LocalizationService::hud_review_seed();
    let revision = service.catalog().revision;
    let entries_before = service.catalog().entries.clone();
    let es_po = service
        .export_batch(&tag("es"), LocalizationFormat::Po)
        .unwrap();

    let outcome = service
        .import_batch_idempotent(&es_po, LocalizationFormat::Po, revision)
        .unwrap();
    assert!(!outcome.changed, "unchanged reimport reports no change");
    assert_eq!(outcome.touched, 0);
    assert_eq!(outcome.revision, revision, "no revision bump");
    assert_eq!(service.catalog().revision, revision);
    assert_eq!(service.catalog().entries, entries_before);

    // A changed batch applies under the current revision, bumps once,
    // and only then is the old revision stale.
    let changed_po = es_po.replace("Puntuación {score}", "Marcador {score}");
    let outcome = service
        .import_batch_idempotent(&changed_po, LocalizationFormat::Po, revision)
        .unwrap();
    assert!(outcome.changed);
    assert_eq!(outcome.revision, revision + 1);
    let params: BTreeMap<String, String> = [("score".into(), "1200".into())].into_iter().collect();
    let resolved = service
        .resolve("hud.score", &tag("es"), None, &params)
        .unwrap();
    assert_eq!(resolved.text, "Marcador 1200");

    // Reimporting that same changed batch again is now a no-op.
    let outcome = service
        .import_batch_idempotent(&changed_po, LocalizationFormat::Po, revision + 1)
        .unwrap();
    assert!(!outcome.changed);
    assert_eq!(service.catalog().revision, revision + 1);
}

/// AC1 (adapter half): the window view carries the key tree, search
/// filtering, parallel-locale comparisons and pseudolocalized HUD
/// previews labelled as estimates.
#[test]
fn window_view_tree_search_parallel_and_pseudo_estimate() {
    let service = LocalizationService::hud_review_seed();
    let request = window_request("", &["en", "es"], Some("hud.items"), &[("count", "5")]);
    let view = service.window_view(&request).unwrap();
    assert_eq!(view.scope, Scope::Game);
    assert_eq!(view.default_locale, tag("en"));
    assert_eq!(view.locales, vec![tag("en"), tag("es")]);
    assert_eq!(view.locales_in_use, vec![tag("en"), tag("es")]);

    let keys: Vec<&str> = view.keys.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(
        keys,
        vec!["hud.items", "hud.lives", "hud.score", "hud.welcome"]
    );
    let items = view.keys.iter().find(|r| r.key == "hud.items").unwrap();
    assert_eq!(
        items.tree_path,
        vec!["hud".to_string(), "items".to_string()]
    );
    assert_eq!(items.locales_present, vec![tag("en"), tag("es")]);
    assert_eq!(
        items.placeholders[&tag("en")],
        vec!["count".to_string()],
        "plural en carries {{count}}"
    );
    assert!(
        items.usage.contains("inventory"),
        "context: {}",
        items.usage
    );
    assert!(
        items.issues.is_empty(),
        "hud.items is clean: {:?}",
        items.issues
    );

    let lives = view.keys.iter().find(|r| r.key == "hud.lives").unwrap();
    assert_eq!(lives.issues.len(), 1, "{:?}", lives.issues);
    assert_eq!(lives.issues[0].key, "hud.lives");
    assert_eq!(lives.issues[0].names, vec!["lives".to_string()]);

    let selected = view.selected.as_ref().expect("hud.items selected");
    assert_eq!(selected.key, "hud.items");
    assert_eq!(selected.comparisons.len(), 2, "parallel languages");
    assert_eq!(
        selected.comparisons[0].text.as_deref(),
        Some("You have 5 items")
    );
    assert_eq!(selected.comparisons[0].source, Some(FallbackSource::Exact));
    assert_eq!(
        selected.comparisons[1].text.as_deref(),
        Some("Tienes 5 objetos")
    );
    assert_eq!(selected.pseudo_previews.len(), 2);
    for preview in &selected.pseudo_previews {
        assert!(preview.ok, "{preview:?}");
        let p = preview.preview.as_ref().unwrap();
        assert_eq!(p.measurement_kind, MeasurementKind::Estimate);
        assert_eq!(p.normal.measurement_kind, MeasurementKind::Estimate);
        assert!(p.pseudo_text.starts_with("[["), "{}", p.pseudo_text);
    }

    // Search narrows the tree by key/text (service search semantics).
    let request = window_request(
        "puntuación",
        &["en", "es"],
        Some("hud.score"),
        &[("score", "1200")],
    );
    let view = service.window_view(&request).unwrap();
    let keys: Vec<&str> = view.keys.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys, vec!["hud.score"]);

    // A query with no hits yields an empty tree, selected key intact.
    let request = window_request(
        "no-existe",
        &["en"],
        Some("hud.score"),
        &[("score", "1200")],
    );
    let view = service.window_view(&request).unwrap();
    assert!(view.keys.is_empty());
    assert_eq!(view.selected.as_ref().unwrap().key, "hud.score");
}
