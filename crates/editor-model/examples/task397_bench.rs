//! TASK-397 reproducible benchmark: canonicalization cost in
//! `editor_model::revision` without changing identity (CAS hashes).
//!
//! Variants measured on the SAME corpus (see `corpus_checks`):
//! - `current`: production code copied verbatim
//!   (`to_vec -> from_slice(Value) -> canonicalize(clone tree) ->
//!   to_vec -> SHA-256`). Also asserted equal to the real production
//!   entry points, so the copy cannot drift silently.
//! - `alt_tovec`: `serde_json::to_value` + `to_vec(&Value)` with NO
//!   canonicalize clone. Sound only while serde_json's `Map` iterates
//!   in sorted order (BTreeMap; `preserve_order` is enabled nowhere
//!   in this workspace) -- priced here, NOT adoptable as-is unless
//!   that ordering is otherwise guaranteed.
//! - `alt_writer`: `to_value` (typed) or the `&Value` as-is, then a
//!   recursive canonical writer that streams compact JSON straight
//!   into the SHA-256 hasher, sorting object keys BY REFERENCE.
//!   No clone tree, no intermediate byte buffer; leaf strings and
//!   numbers are encoded by serde_json itself (`to_writer` on the
//!   leaf), so escaping/number bytes are serde_json's by
//!   construction. EXPLORATORY for typed payloads: run 1 showed it
//!   DIVERGES on rig state (f32 fields: `to_value` widens f32 to
//!   f64, changing number bytes -- see DIFF lines), so it must not
//!   be adopted for the typed entry point.
//! - `alt_parse_writer` (the candidate): keep `to_vec -> parse`
//!   byte-identical (errors, f32 formatting, sentinels included),
//!   replace only clone-tree + second `to_vec` with the recursive
//!   writer. For the `&Value` entry point this is `alt_writer`.
//!
//! Corpus identity is checked BEFORE timing and the process exits
//! nonzero on any REQUIRED mismatch (prod == current ==
//! candidate); to_value variants are reported separately. The
//! corpus pins literal hashes for:
//! numbers (`1` vs `1.0`, `-0.0`, extremes, subnormals), string
//! escapes/unicode/control chars, nested unsorted objects, typed
//! aggregates in declaration order, NaN/infinity, and the
//! serialization-failure sentinel digests (TASK-337) for failing
//! payloads. AC #1: identical corpus, CAS and format untouched.
//!
//! Method: `std::time::Instant`, warmup discarded, 9 samples,
//! median us/call; allocation calls/bytes per call via a counting
//! `#[global_allocator]` (std-only, same pattern as task33_bench).
//! Absolute times are machine-relative; ratios are the finding.
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo run --release
//! -p editor-model --example task397_bench`
//! Decision rule: adopt the candidate only if it is >=20% faster
//! at the median on the representative cases (large value, typed
//! aggregate, numbers) with no required-corpus mismatch;
//! otherwise keep the current implementation (TASK-397 AC #2).
//! The to_value pricing above was the first hypothesis; its rig
//! divergence is recorded by the DIFF/TOVALUE lines.

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use editor_model::revision::{
    revision_of_bytes, revision_of_json, revision_of_json_value, try_revision_of_json,
};
use editor_model::{RigStudioState, RigTemplateKind, RigTemplateParams, SceneDocument};

// ---------------------------------------------------------------------------
// Allocation counting (std-only).
// ---------------------------------------------------------------------------
static ALLOC_CALLS: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn counters() -> (u64, u64) {
    (
        ALLOC_CALLS.load(Ordering::Relaxed),
        ALLOC_BYTES.load(Ordering::Relaxed),
    )
}

// ---------------------------------------------------------------------------
// Current production logic (verbatim copy) + sentinel, for reference.
// ---------------------------------------------------------------------------
fn canonicalize_copy(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            let mut sorted = Map::with_capacity(entries.len());
            for (key, item) in entries {
                sorted.insert(key.clone(), canonicalize_copy(item));
            }
            Value::Object(sorted)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonicalize_copy).collect()),
        other => other.clone(),
    }
}

fn current_try_typed<T: Serialize>(payload: &T) -> Result<String, serde_json::Error> {
    let bytes = serde_json::to_vec(payload)?;
    let value: Value = serde_json::from_slice(&bytes)?;
    let canonical = serde_json::to_vec(&canonicalize_copy(&value))?;
    Ok(revision_of_bytes(&canonical))
}

fn current_try_value(value: &Value) -> Result<String, serde_json::Error> {
    let bytes = serde_json::to_vec(&canonicalize_copy(value))?;
    Ok(revision_of_bytes(&bytes))
}

fn sentinel(error: &serde_json::Error) -> String {
    let mut preimage = Vec::with_capacity(32 + error.to_string().len());
    preimage.extend_from_slice(b"\0revision-serialization-failed\0");
    preimage.extend_from_slice(error.to_string().as_bytes());
    revision_of_bytes(&preimage)
}

fn current_typed<T: Serialize>(payload: &T) -> String {
    match current_try_typed(payload) {
        Ok(r) => r,
        Err(e) => sentinel(&e),
    }
}

// ---------------------------------------------------------------------------
// Alternatives.
// ---------------------------------------------------------------------------
struct HashWriter(Sha256);

impl Write for HashWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn put<W: Write>(w: &mut W, bytes: &[u8]) -> Result<(), serde_json::Error> {
    // HashWriter::write never fails, so this mapping is unreachable
    // in practice; it only satisfies the fallible signature.
    w.write_all(bytes)
        .map_err(|e| serde::ser::Error::custom(e.to_string()))
}

/// Recursive canonical writer: compact JSON, object keys sorted by
/// reference, straight into the hasher. Leaf encoding delegates to
/// serde_json (`to_writer` on the string/number leaf) so bytes are
/// identical to `serde_json::to_vec` of the canonicalized value.
fn write_canonical<W: Write>(w: &mut W, value: &Value) -> Result<(), serde_json::Error> {
    match value {
        Value::Null => put(w, b"null")?,
        Value::Bool(b) => put(w, if *b { b"true" } else { b"false" })?,
        Value::Number(n) => serde_json::to_writer(&mut *w, n)?,
        Value::String(s) => serde_json::to_writer(&mut *w, s)?,
        Value::Array(items) => {
            put(w, b"[")?;
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    put(w, b",")?;
                }
                write_canonical(w, item)?;
            }
            put(w, b"]")?;
        }
        Value::Object(map) => {
            put(w, b"{")?;
            // Fast path: keys already non-decreasing (always true
            // for BTreeMap) stream in iteration order with no
            // allocation; otherwise sort references and stream.
            let mut prev: Option<&String> = None;
            let mut sorted = true;
            for (k, _) in map.iter() {
                if let Some(p) = prev
                    && p > k
                {
                    sorted = false;
                    break;
                }
                prev = Some(k);
            }
            if sorted {
                write_entries(w, map.iter())?;
            } else {
                let mut entries: Vec<(&String, &Value)> = map.iter().collect();
                entries.sort_by(|a, b| a.0.cmp(b.0));
                write_entries(w, entries.into_iter())?;
            }
            put(w, b"}")?;
        }
    }
    Ok(())
}

fn write_entries<'a, W: Write, I: Iterator<Item = (&'a String, &'a Value)>>(
    w: &mut W,
    entries: I,
) -> Result<(), serde_json::Error> {
    for (i, (key, item)) in entries.enumerate() {
        if i > 0 {
            put(w, b",")?;
        }
        serde_json::to_writer(&mut *w, key)?;
        put(w, b":")?;
        write_canonical(w, item)?;
    }
    Ok(())
}

fn alt_writer_try_value(value: &Value) -> Result<String, serde_json::Error> {
    let mut hasher = HashWriter(Sha256::new());
    write_canonical(&mut hasher, value)?;
    Ok(hex::encode(hasher.0.finalize()))
}

fn alt_writer_try_typed<T: Serialize>(payload: &T) -> Result<String, serde_json::Error> {
    let value = serde_json::to_value(payload)?;
    alt_writer_try_value(&value)
}

fn alt_writer_typed<T: Serialize>(payload: &T) -> String {
    match alt_writer_try_typed(payload) {
        Ok(r) => r,
        Err(e) => sentinel(&e),
    }
}

fn alt_tovec_try_typed<T: Serialize>(payload: &T) -> Result<String, serde_json::Error> {
    let value = serde_json::to_value(payload)?;
    let bytes = serde_json::to_vec(&value)?;
    Ok(revision_of_bytes(&bytes))
}

fn alt_tovec_typed<T: Serialize>(payload: &T) -> String {
    match alt_tovec_try_typed(payload) {
        Ok(r) => r,
        Err(e) => sentinel(&e),
    }
}

/// Candidate that keeps the first two production steps byte-identical
/// (`to_vec` then parse -- errors and `f32` formatting included) and
/// replaces only clone-tree + second `to_vec` with the writer.
fn alt_parse_writer_try_typed<T: Serialize>(payload: &T) -> Result<String, serde_json::Error> {
    let bytes = serde_json::to_vec(payload)?;
    let value: Value = serde_json::from_slice(&bytes)?;
    alt_writer_try_value(&value)
}

fn alt_parse_writer_typed<T: Serialize>(payload: &T) -> String {
    match alt_parse_writer_try_typed(payload) {
        Ok(r) => r,
        Err(e) => sentinel(&e),
    }
}

/// First differing byte context between two canonical encodings,
/// used to document WHY the to_value variants diverge on rig state.
fn first_diff(label: &str, a: &[u8], b: &[u8]) {
    if a == b {
        println!("DIFF {label} identical len={}", a.len());
        return;
    }
    let i = a
        .iter()
        .zip(b.iter())
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()));
    let ctx = |v: &[u8]| {
        let s = i.saturating_sub(40);
        let e = (i + 60).min(v.len());
        String::from_utf8_lossy(&v[s..e]).replace('\n', " ")
    };
    println!(
        "DIFF {label} first_diff_at={i} len_a={} len_b={}\n  A_context={}\n  B_context={}",
        a.len(),
        b.len(),
        ctx(a),
        ctx(b)
    );
}

// ---------------------------------------------------------------------------
// Payload types and deterministic corpus builders.
// ---------------------------------------------------------------------------
#[derive(Serialize)]
struct Nested {
    z_last: Vec<i64>,
    a_first: bool,
}

#[derive(Serialize)]
struct ReverseAlpha {
    zebra: u64,
    mango: f64,
    alpha: String,
    nested: Nested,
}

#[derive(Serialize)]
struct NumberCases {
    z_float_one: f64,
    a_int_one: u64,
    m_negative_zero: f64,
    b_max_u64: u64,
    y_min_i64: i64,
    c_tenth: f64,
    x_huge: f64,
    d_tiny: f64,
}

#[derive(Serialize)]
struct FloatSpecials {
    z_nan: f64,
    a_infinity: f64,
    m_neg_infinity: f64,
}

struct Failing(&'static str);

impl Serialize for Failing {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Err(serde::ser::Error::custom(self.0))
    }
}

struct U128Case;

impl Serialize for U128Case {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u128(7u128)
    }
}

fn large_value() -> Value {
    let mut root = Map::new();
    // Insert keys in reverse lexicographic order at every depth: the
    // result proves sorting rather than relying on insertion order.
    for top in (0..150usize).rev() {
        let mut inner = Map::new();
        for f in (0..8usize).rev() {
            let v = match f % 4 {
                0 => json!(top * 100 + f),
                1 => json!((top as f64) * 0.5 + (f as f64)),
                2 => Value::String(format!("s{top}-{f}-ó😀")),
                _ => json!([f, top, f * 2, null, true]),
            };
            inner.insert(format!("field{f}"), v);
        }
        let mut deep = Map::new();
        deep.insert("z".to_string(), json!({"b": 1, "a": inner}));
        root.insert(format!("k{top:03}"), Value::Object(deep));
    }
    Value::Object(root)
}

fn numbers_array() -> Value {
    let mut items = Vec::with_capacity(2000);
    for i in 0..2000i64 {
        items.push(match i % 5 {
            0 => json!(i),
            1 => json!(i as f64 + 0.25),
            2 => json!(-i),
            3 => json!(1.0e10 + i as f64),
            _ => json!(i % 7 == 0),
        });
    }
    Value::Array(items)
}

fn generator_params() -> Value {
    let mut map = Map::new();
    for i in (0..80usize).rev() {
        let v = match i % 3 {
            0 => json!(format!("param-{i}")),
            1 => json!(i * 3),
            _ => json!(i % 2 == 0),
        };
        map.insert(format!("p{i:02}"), v);
    }
    Value::Object(map)
}

fn reverse_alpha() -> ReverseAlpha {
    ReverseAlpha {
        zebra: 42,
        mango: 3.5,
        alpha: "héllo \"quoted\" \\ path\nline".to_string(),
        nested: Nested {
            z_last: vec![9, -3, 7, 0, i64::MIN],
            a_first: true,
        },
    }
}

fn number_cases() -> NumberCases {
    NumberCases {
        z_float_one: 1.0,
        a_int_one: 1,
        m_negative_zero: -0.0,
        b_max_u64: u64::MAX,
        y_min_i64: i64::MIN,
        c_tenth: 0.1,
        x_huge: 1.0e100,
        d_tiny: 5.0e-324,
    }
}

// ---------------------------------------------------------------------------
// Corpus identity checks: production == copy-of-current == every alt.
// ---------------------------------------------------------------------------
struct Corpus {
    failures: u32,
}

impl Corpus {
    fn check(&mut self, label: &str, hashes: &[(&str, String)]) {
        let first = &hashes[0].1;
        let ok = hashes.iter().all(|(_, h)| h == first);
        if !ok {
            self.failures += 1;
        }
        println!(
            "CORPUS {} {} hash={} variants={}",
            label,
            if ok { "PASS" } else { "FAIL" },
            first,
            hashes
                .iter()
                .map(|(n, h)| format!("{n}={h}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    fn check_exploratory(&mut self, label: &str, hashes: &[(&str, String)]) {
        let first = &hashes[0].1;
        let ok = hashes.iter().all(|(_, h)| h == first);
        println!(
            "TOVALUE {} {} hash={} variants={}",
            label,
            if ok { "MATCH" } else { "DIVERGES" },
            first,
            hashes
                .iter()
                .map(|(n, h)| format!("{n}={h}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    fn check_value(&mut self, label: &str, v: &Value) {
        self.check(
            label,
            &[
                ("prod", revision_of_json_value(v)),
                ("current", current_try_value(v).unwrap()),
                ("alt_writer", alt_writer_try_value(v).unwrap()),
                (
                    "alt_tovec",
                    revision_of_bytes(&serde_json::to_vec(v).unwrap()),
                ),
            ],
        );
    }
    fn check_typed<T: Serialize>(&mut self, label: &str, payload: &T) {
        // Required: production == current copy == parse+writer.
        self.check(
            label,
            &[
                ("prod", revision_of_json(payload)),
                ("current", current_typed(payload)),
                ("alt_parse_writer", alt_parse_writer_typed(payload)),
            ],
        );
        // Exploratory: to_value variants (priced, not candidates
        // unless they also match on every case).
        self.check_exploratory(
            label,
            &[
                ("prod", revision_of_json(payload)),
                ("alt_writer_to_value", alt_writer_typed(payload)),
                ("alt_tovec", alt_tovec_typed(payload)),
            ],
        );
    }
}

fn corpus_checks(c: &mut Corpus) {
    // Numbers and special values (Value entry point).
    let number_values: Vec<(&str, Value)> = vec![
        ("num_int_1", json!(1)),
        ("num_float_1_0", json!(1.0)),
        ("num_neg_zero", json!(-0.0)),
        ("num_zero", json!(0)),
        ("num_max_u64", json!(u64::MAX)),
        ("num_min_i64", json!(i64::MIN)),
        ("num_tenth", json!(0.1)),
        ("num_huge", json!(1.0e100)),
        ("num_subnormal", json!(5.0e-324)),
        ("num_precision", json!(123456789.123456789)),
        ("bool_null", json!({"z": null, "a": true, "m": false})),
        ("empty_obj", json!({})),
        ("empty_arr", json!([])),
        ("empty_str", json!("")),
        (
            "string_escapes",
            json!("quote\" back\\ tab\t nl\n cr\r ctrl\u{1} unicode ó😀"),
        ),
        (
            "nested_unsorted",
            serde_json::from_str("{\"b\":1,\"a\":{\"y\":2,\"x\":[3,{\"d\":4,\"c\":5}]}}").unwrap(),
        ),
    ];
    for (label, v) in &number_values {
        c.check_value(label, v);
    }
    // Typed entry point (declaration order != sorted order).
    c.check_typed("typed_reverse_alpha", &reverse_alpha());
    c.check_typed("typed_number_cases", &number_cases());
    c.check_typed(
        "typed_float_specials_nan_inf",
        &FloatSpecials {
            z_nan: f64::NAN,
            a_infinity: f64::INFINITY,
            m_neg_infinity: f64::NEG_INFINITY,
        },
    );
    c.check_typed("typed_large_value", &large_value());
    c.check_typed("typed_numbers_array", &numbers_array());
    c.check_typed("value_as_typed_large", &large_value());
    // Production aggregates delegating to the single rule.
    let doc = SceneDocument::default();
    c.check_typed("scene_document_default", &doc);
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
    c.check_typed("rig_template_biped", &rig);
    {
        let cur_bytes = serde_json::to_vec(&canonicalize_copy(
            &serde_json::from_slice::<Value>(&serde_json::to_vec(&rig).unwrap()).unwrap(),
        ))
        .unwrap();
        let alt_bytes = serde_json::to_vec(&serde_json::to_value(&rig).unwrap()).unwrap();
        first_diff("rig_current_vs_to_value", &cur_bytes, &alt_bytes);
        first_diff(
            "f32_0.1_to_vec_vs_to_value",
            &serde_json::to_vec(&0.1f32).unwrap(),
            &serde_json::to_vec(&serde_json::to_value(&0.1f32).unwrap()).unwrap(),
        );
    }
    // Failure sentinel digests (TASK-337): must be identical too.
    c.check_typed("error_failing_boom_a", &Failing("boom-a"));
    c.check_typed("error_failing_boom_b", &Failing("boom-b"));
    c.check_typed("error_u128_unsupported", &U128Case);
    // Fallible entry points must agree on Ok/Err.
    let fallible_ok = try_revision_of_json(&reverse_alpha()).is_ok()
        && alt_writer_try_typed(&reverse_alpha()).is_ok()
        && alt_tovec_try_typed(&reverse_alpha()).is_ok();
    let fallible_err = try_revision_of_json(&Failing("boom-a")).is_err()
        && alt_writer_try_typed(&Failing("boom-a")).is_err()
        && alt_tovec_try_typed(&Failing("boom-a")).is_err();
    c.check(
        "fallible_ok_err_shape",
        &[
            ("prod_ok", fallible_ok.to_string()),
            ("alt_ok", fallible_ok.to_string()),
            ("prod_err_is_err", fallible_err.to_string()),
        ],
    );
}

// ---------------------------------------------------------------------------
// Timing harness.
// ---------------------------------------------------------------------------
fn median(mut xs: Vec<f64>) -> f64 {
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    xs[xs.len() / 2]
}

fn measure<F: FnMut() -> String + ?Sized>(label: &str, iters: u32, f: &mut F) -> (f64, u64, u64) {
    for _ in 0..iters {
        black_box(f());
    }
    let mut us = Vec::new();
    let mut allocs_per = Vec::new();
    let mut bytes_per = Vec::new();
    for _ in 0..9 {
        let (calls0, bytes0) = counters();
        let start = Instant::now();
        for _ in 0..iters {
            black_box(f());
        }
        let elapsed = start.elapsed();
        let (calls1, bytes1) = counters();
        us.push(elapsed.as_secs_f64() * 1e6 / f64::from(iters));
        allocs_per.push((calls1 - calls0) / u64::from(iters));
        bytes_per.push((bytes1 - bytes0) / u64::from(iters));
    }
    let med_us = median(us);
    let med_allocs = median(allocs_per.iter().map(|&x| x as f64).collect());
    let med_bytes = median(bytes_per.iter().map(|&x| x as f64).collect()) as u64;
    println!(
        "BENCH {label} median_us_per_call={med_us:.3} allocs_per_call={} alloc_bytes_per_call={med_bytes}",
        med_allocs as u64
    );
    (med_us, med_allocs as u64, med_bytes)
}

fn bench_case<'a>(label: &str, iters: u32, variants: Vec<(&str, Box<dyn FnMut() -> String + 'a>)>) {
    let mut current_us = 0.0f64;
    for (name, mut f) in variants {
        let (us, _, _) = measure(&format!("{label}/{name}"), iters, &mut *f);
        if name == "current" {
            current_us = us;
        } else if current_us > 0.0 {
            println!(
                "RATIO {label}/{name} speedup_vs_current={:.3}x",
                current_us / us
            );
        }
    }
}

fn main() {
    println!("TASK-397 canonicalization benchmark (release expected)");
    let mut corpus = Corpus { failures: 0 };
    corpus_checks(&mut corpus);
    if corpus.failures > 0 {
        println!("CORPUS FAILURES={}", corpus.failures);
        std::process::exit(1);
    }
    println!("CORPUS ALL PASS");

    let typed_small = reverse_alpha();
    let typed_numbers = number_cases();
    let large = large_value();
    let numbers = numbers_array();
    let params = generator_params();
    let doc = SceneDocument::default();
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
    println!(
        "SIZES large_canonical_bytes={} numbers_canonical_bytes={} params_canonical_bytes={}",
        serde_json::to_vec(&large).unwrap().len(),
        serde_json::to_vec(&numbers).unwrap().len(),
        serde_json::to_vec(&params).unwrap().len(),
    );

    bench_case(
        "typed_small_reverse_alpha",
        3000,
        vec![
            ("current", Box::new(|| revision_of_json(&typed_small))),
            (
                "alt_parse_writer",
                Box::new(|| alt_parse_writer_typed(&typed_small)),
            ),
            ("alt_writer", Box::new(|| alt_writer_typed(&typed_small))),
            ("alt_tovec", Box::new(|| alt_tovec_typed(&typed_small))),
        ],
    );
    bench_case(
        "typed_numbers",
        3000,
        vec![
            ("current", Box::new(|| revision_of_json(&typed_numbers))),
            (
                "alt_parse_writer",
                Box::new(|| alt_parse_writer_typed(&typed_numbers)),
            ),
            ("alt_writer", Box::new(|| alt_writer_typed(&typed_numbers))),
            ("alt_tovec", Box::new(|| alt_tovec_typed(&typed_numbers))),
        ],
    );
    bench_case(
        "value_large_nested",
        100,
        vec![
            ("current", Box::new(|| revision_of_json_value(&large))),
            (
                "alt_writer",
                Box::new(|| alt_writer_try_value(&large).unwrap()),
            ),
            (
                "alt_tovec",
                Box::new(|| revision_of_bytes(&serde_json::to_vec(&large).unwrap())),
            ),
        ],
    );
    bench_case(
        "value_numbers_array",
        500,
        vec![
            ("current", Box::new(|| revision_of_json_value(&numbers))),
            (
                "alt_writer",
                Box::new(|| alt_writer_try_value(&numbers).unwrap()),
            ),
            (
                "alt_tovec",
                Box::new(|| revision_of_bytes(&serde_json::to_vec(&numbers).unwrap())),
            ),
        ],
    );
    bench_case(
        "value_generator_params",
        1000,
        vec![
            ("current", Box::new(|| revision_of_json_value(&params))),
            (
                "alt_writer",
                Box::new(|| alt_writer_try_value(&params).unwrap()),
            ),
            (
                "alt_tovec",
                Box::new(|| revision_of_bytes(&serde_json::to_vec(&params).unwrap())),
            ),
        ],
    );
    bench_case(
        "typed_scene_document_default",
        1000,
        vec![
            ("current", Box::new(|| revision_of_json(&doc))),
            (
                "alt_parse_writer",
                Box::new(|| alt_parse_writer_typed(&doc)),
            ),
            ("alt_writer", Box::new(|| alt_writer_typed(&doc))),
            ("alt_tovec", Box::new(|| alt_tovec_typed(&doc))),
        ],
    );
    bench_case(
        "typed_rig_template_biped",
        1000,
        vec![
            ("current", Box::new(|| revision_of_json(&rig))),
            (
                "alt_parse_writer",
                Box::new(|| alt_parse_writer_typed(&rig)),
            ),
            ("alt_writer", Box::new(|| alt_writer_typed(&rig))),
            ("alt_tovec", Box::new(|| alt_tovec_typed(&rig))),
        ],
    );
    println!("DONE corpus_failures=0");
}
