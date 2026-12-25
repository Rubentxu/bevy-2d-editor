//! TASK-285: the single content-revision rule and its
//! canonicalizations, pinned by equivalence tests. The same
//! payload must yield the same revision from every delegating
//! caller, JSON payloads differing only in key order or
//! whitespace must collide under the JSON rule, and byte
//! payloads differing in any byte must not.

use serde::{Serialize, Serializer};
use serde_json::{Value, json};

use editor_model::revision::{
    revision_of_bytes, revision_of_json, revision_of_json_value, try_revision_of_json,
    try_revision_of_json_value,
};
use editor_model::{
    RigStudioState, RigTemplateKind, RigTemplateParams, SceneAssetCatalog, SceneDocument,
    catalog_revision, document_revision, rig_revision,
};

#[test]
fn bytes_rule_is_plain_sha256_hex() {
    assert_eq!(
        revision_of_bytes(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        revision_of_bytes(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn bytes_payloads_differ_when_any_byte_differs() {
    // Byte payloads are hashed exactly: key order and whitespace
    // are part of the payload (contrast with the JSON rule below).
    assert_ne!(
        revision_of_bytes(b"{\"a\":1,\"b\":2}"),
        revision_of_bytes(b"{\"b\":2,\"a\":1}")
    );
    assert_ne!(
        revision_of_bytes(b"{\"a\":1}"),
        revision_of_bytes(b"{ \"a\" : 1 }")
    );
}

#[test]
fn json_values_differing_only_in_key_order_collide() {
    let left: Value = serde_json::from_str("{\"b\":1,\"a\":{\"y\":2,\"x\":3}}").unwrap();
    let right: Value = serde_json::from_str("{\"a\":{\"x\":3,\"y\":2},\"b\":1}").unwrap();
    assert_eq!(
        revision_of_json_value(&left),
        revision_of_json_value(&right)
    );
    // The generic entry point agrees with the Value entry point.
    assert_eq!(revision_of_json(&left), revision_of_json(&right));
    assert_eq!(revision_of_json(&left), revision_of_json_value(&left));
}

#[test]
fn json_canonical_bytes_are_compact_with_sorted_keys() {
    // Known answer: the canonical bytes are exactly the compact,
    // key-sorted text (hashed by the pinned byte rule).
    assert_eq!(
        revision_of_json_value(&json!({"b": 1, "a": 2})),
        revision_of_bytes(b"{\"a\":2,\"b\":1}")
    );
    // Whitespace in the source text never reaches the revision.
    let spaced: Value = serde_json::from_str("{\n  \"a\" : 1 }").unwrap();
    assert_eq!(
        revision_of_json_value(&spaced),
        revision_of_bytes(b"{\"a\":1}")
    );
}

#[derive(Serialize)]
struct FieldOrder {
    zebra: u32,
    alpha: u32,
}

#[test]
fn typed_json_hashes_sorted_keys_not_declaration_order() {
    let payload = FieldOrder { zebra: 1, alpha: 2 };
    assert_eq!(
        revision_of_json(&payload),
        revision_of_bytes(b"{\"alpha\":2,\"zebra\":1}")
    );
    assert_ne!(
        revision_of_json(&payload),
        revision_of_bytes(b"{\"zebra\":1,\"alpha\":2}")
    );
}

#[test]
fn json_array_order_matters_but_nested_object_key_order_does_not() {
    assert_ne!(
        revision_of_json_value(&json!([1, 2])),
        revision_of_json_value(&json!([2, 1]))
    );
    assert_eq!(
        revision_of_json_value(&json!([{"b": 1, "a": 2}])),
        revision_of_json_value(&json!([{"a": 2, "b": 1}]))
    );
}

#[test]
fn json_number_representation_is_part_of_the_payload() {
    // Documented canonicalization: numbers encode as held, so 1
    // and 1.0 are different payloads.
    assert_ne!(
        revision_of_json_value(&json!(1)),
        revision_of_json_value(&json!(1.0))
    );
}

#[test]
fn aggregate_revision_helpers_delegate_to_the_single_rule() {
    // Same payload, same revision, from every delegating caller.
    let rig = RigStudioState::from_template(
        RigTemplateKind::Biped,
        &RigTemplateParams {
            size: 180.0,
            segments: 2,
            limb_pairs: 0,
            limb_segments: 0,
        },
        7,
    )
    .unwrap();
    assert_eq!(rig_revision(&rig), revision_of_json(&rig));

    let doc = SceneDocument::default();
    assert_eq!(document_revision(&doc), revision_of_json(&doc));

    let catalog = SceneAssetCatalog::new();
    assert_eq!(catalog_revision(&catalog), revision_of_json(&catalog));
}

/// A payload whose `Serialize` impl always fails (TASK-337).
struct FailingSerialize(&'static str);

impl Serialize for FailingSerialize {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Err(serde::ser::Error::custom(self.0))
    }
}

#[test]
fn failing_serialize_never_yields_empty_payload_revision() {
    // TASK-337: a serialization failure must not alias the
    // empty-payload revision (SHA-256 of zero bytes), or two
    // distinct documents would share a revision and the
    // compare-and-swap check would accept the wrong write.
    let empty_payload_revision = revision_of_bytes(b"");
    assert_ne!(
        revision_of_json(&FailingSerialize("boom-a")),
        empty_payload_revision
    );
    assert_ne!(
        revision_of_json(&FailingSerialize("boom-b")),
        empty_payload_revision
    );
    // Distinct failures (distinct errors) do not alias each other.
    assert_ne!(
        revision_of_json(&FailingSerialize("boom-a")),
        revision_of_json(&FailingSerialize("boom-b"))
    );
    // The fallible entry point propagates the error instead of
    // minting any revision at all.
    assert!(try_revision_of_json(&FailingSerialize("boom-a")).is_err());
    assert!(try_revision_of_json_value(&json!({"a": 1})).is_ok());
}

/// TASK-397: literal corpus captured from the pre-optimization
/// implementation (`to_vec -> parse -> canonicalize` clone ->
/// `to_vec`). The streaming canonical writer must reproduce every
/// digest bit-for-bit, numbers and failure sentinels included.
/// The rig pin also guards `f32` formatting, which a naive
/// `to_value` rewrite would change (0.8f32 -> "0.800000011920929").
#[test]
fn task397_corpus_hashes_match_pre_optimization_literals() {
    assert_eq!(
        revision_of_json_value(&json!(1)),
        "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b"
    );
    assert_eq!(
        revision_of_json_value(&json!(1.0)),
        "d0ff5974b6aa52cf562bea5921840c032a860a91a3512f7fe8f768f6bbe005f6"
    );
    assert_eq!(
        revision_of_json_value(&json!(-0.0)),
        "c26617c7ccbcaa6631b45d851b8cf56e21d2ca624bdb1193afdbd4b560702cec"
    );
    assert_eq!(
        revision_of_json_value(&json!(u64::MAX)),
        "2cdb26265b4dc65e3b44d694f121fd6de99b9e4b8ae7f08d84bfa9537635ae43"
    );
    assert_eq!(
        revision_of_json_value(&json!(i64::MIN)),
        "85386477f3af47e4a0b308ee3b3a688df16e8b2228105dd7d4dcd42a9807cb78"
    );
    assert_eq!(
        revision_of_json_value(&json!(5.0e-324)),
        "c46e7ca1be4c8734f373a56530787288fa2058d73d07855e9247e949f811a42a"
    );
    assert_eq!(
        revision_of_json_value(&json!(
            "quote\" back\\ tab\t nl\n cr\r ctrl\u{1} unicode ó😀"
        )),
        "72ee0924b7ccbe777af9c34febd81675056bab707583216f062ac65e6f0d73a9"
    );
    let nested: Value =
        serde_json::from_str("{\"b\":1,\"a\":{\"y\":2,\"x\":[3,{\"d\":4,\"c\":5}]}}").unwrap();
    assert_eq!(
        revision_of_json_value(&nested),
        "76cb9be55828713a5162c6f7d65c6828f2d297194c54de2e58990b8cd559edbf"
    );
    assert_eq!(
        revision_of_json(&SceneDocument::default()),
        "0ed7294fb3a2adfc73f9527cffc1a755d9caf765bb13ec649a541a8b765400b8"
    );
    let rig = RigStudioState::from_template(
        RigTemplateKind::Biped,
        &RigTemplateParams {
            size: 180.0,
            segments: 2,
            limb_pairs: 0,
            limb_segments: 0,
        },
        7,
    )
    .unwrap();
    assert_eq!(
        revision_of_json(&rig),
        "5225ae040b151c908abf6ec55b02581bf6416d50ef4bc7d11858a38ce5f127c6"
    );
    assert_eq!(
        revision_of_json(&FailingSerialize("boom-a")),
        "5d3b5717a7bd865696d30ddedb716ecaa5362ec2f1853d076c382f3520baf6e7"
    );
    assert_eq!(
        revision_of_json(&FailingSerialize("boom-b")),
        "7f27edf9194e5aad09683a1c0b21c7b951ec80d10bfc817597851158d69cc58b"
    );
    assert_eq!(
        revision_of_json(&U128Case397),
        "7902699be42c8a8e46fbbb4501726517e86b22c56a189f7625a6da49081b2451"
    );
    assert_eq!(
        revision_of_json(&FloatSpecials397 {
            z_nan: f64::NAN,
            a_infinity: f64::INFINITY,
            m_neg_infinity: f64::NEG_INFINITY,
        }),
        "e634a3b2cc6fb02b639501436dbb829540146e031d0c1a4029b00e57162e488e"
    );
}

struct U128Case397;

impl Serialize for U128Case397 {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u128(7u128)
    }
}

#[derive(Serialize)]
struct FloatSpecials397 {
    z_nan: f64,
    a_infinity: f64,
    m_neg_infinity: f64,
}
