//! TASK-227 (C21): focal tests for the localization application service.
//!
//! The service is the shared semantic surface (resolve / search /
//! placeholder report / batch / pseudolocalized HUD preview) that CLI,
//! MCP and Code Mode would call; GUI/SDK/MCP/DSL/WebMCP dispatch itself
//! is NOT_RUN for this task (declared in `localization_service` docs).

use std::collections::BTreeMap;

use editor_application::{LocalizationService, LocalizationServiceError};
use editor_model::localization::{
    FallbackSource, HudBox, LocaleTag, LocalizationCatalog, LocalizationEntry, LocalizationFormat,
    Message, PluralCategory, PseudoOptions, Scope,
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
}
