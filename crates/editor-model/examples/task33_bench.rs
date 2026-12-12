//! TASK-33 discriminating benchmark harness (measurement only, no src changes).
//!
//! Corpus is generated in-code from fixed seeds (SplitMix64): no data files.
//! Variants:
//! - `current`: the production editor-model paths (kernel + dialects, model
//!   validation helpers, `TileLayer` HashMap) exactly as they exist today.
//! - `precomputed` / `indexed` / `single_pass` / `dense_vec`: the plausible
//!   alternative each hot path would adopt (adjacency cached at dialect bind
//!   time, id->index map for hierarchy depth, one-pass validation, dense
//!   tile grid), implemented here only to price the alternative.
//!
//! Method: warmup reps discarded, then fixed sample count per case; wall
//! time via `std::time::Instant`, p50/p95 over samples (nearest-rank).
//! Allocations counted with a `#[global_allocator]` wrapper (std-only):
//! alloc calls and cumulative allocated bytes during the timed closure.
//! Run with `--release`: `cargo run --release --example task33_bench -p editor-model`
//! No criterion dependency (none exists in the workspace; a std harness keeps
//! `Cargo.toml` untouched and is sufficient for variant discrimination).

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::{HashMap, HashSet, VecDeque};
use std::hint::black_box;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use editor_model::LayerId;
use editor_model::document::{Entity, SceneDocument};
use editor_model::graph_kernel::query::Query;
use editor_model::graph_kernel::{
    Graph, LogicGraphDialect, NodeIndex, descendants, topological_sort,
};
use editor_model::ids::{LocalId, StableId};
use editor_model::logic_graph::{
    LogicEdge, LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
    find_dangling_edge_nodes, find_duplicate_node_id,
};
use editor_model::tile_layer::TileLayer;
use editor_model::tileset::{TileCoord, TileRef, TilesetId};

// ---------------------------------------------------------------------------
// Alloc counting (std-only).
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
// Seeded PRNG (SplitMix64) — deterministic on every platform.
// ---------------------------------------------------------------------------
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, bound: usize) -> usize {
        (self.next_u64() % bound as u64) as usize
    }
}

// ---------------------------------------------------------------------------
// Corpus generators.
// ---------------------------------------------------------------------------
const SEED_DAG: u64 = 0x33DA_6001;
const SEED_HIER: u64 = 0x33DA_6002;
const SEED_TILE: u64 = 0x33DA_6003;

/// Layered DAG logic graph: a chain (guarantees reachability from node 0)
/// plus seeded forward edges to the next 1..=3 layers.
fn logic_dag_asset(v: usize, width: usize, seed: u64) -> LogicGraphAsset {
    let mut rng = Rng::new(seed);
    let layers = v.div_ceil(width);
    let mut nodes = Vec::with_capacity(v);
    for i in 0..v {
        let role = match (i / width) % 3 {
            0 => LogicNodeRole::Sensor,
            1 => LogicNodeRole::Controller,
            _ => LogicNodeRole::Actuator,
        };
        nodes.push(LogicNode {
            node_id: NodeId::new(format!("n{i:05}")),
            role,
            node_type_id: NodeTypeId::new("sensor.generic"),
            field_values: serde_json::Value::Null,
            controller_id: None,
        });
    }
    let mut seen: HashSet<(u32, u32)> = HashSet::new();
    let mut edges = Vec::new();
    let push_edge =
        |edges: &mut Vec<LogicEdge>, seen: &mut HashSet<(u32, u32)>, a: usize, b: usize| {
            if a != b && seen.insert((a as u32, b as u32)) {
                edges.push(LogicEdge {
                    from_node: NodeId::new(format!("n{a:05}")),
                    from_port: PortId::new("out"),
                    to_node: NodeId::new(format!("n{b:05}")),
                    to_port: PortId::new("in"),
                });
            }
        };
    for i in 0..v.saturating_sub(1) {
        push_edge(&mut edges, &mut seen, i, i + 1);
    }
    for i in 0..v {
        let layer = i / width;
        if layer + 1 >= layers {
            continue;
        }
        for _ in 0..2 {
            let ahead = 1 + rng.below((layers - layer - 1).min(3));
            let target_layer = (layer + ahead).min(layers - 1);
            let base = target_layer * width;
            let span = width.min(v - base);
            if span > 0 {
                push_edge(&mut edges, &mut seen, i, base + rng.below(span));
            }
        }
    }
    LogicGraphAsset {
        asset_id: "task33_bench".to_string(),
        logical_path: "logic/task33-bench".to_string(),
        version: 1,
        nodes,
        edges,
        ..Default::default()
    }
}

/// Precomputed adjacency (the alternative variant): built once per timed rep
/// from the same asset, so build cost is inside the measurement for both sides.
#[allow(dead_code)]
struct Adjacency {
    out_edges: Vec<Vec<u32>>,
    in_degree: Vec<usize>,
    index_of: HashMap<String, u32>,
}

fn build_adjacency(asset: &LogicGraphAsset) -> Adjacency {
    let mut index_of: HashMap<String, u32> = HashMap::with_capacity(asset.nodes.len());
    for (i, n) in asset.nodes.iter().enumerate() {
        index_of.insert(n.node_id.as_str().to_string(), i as u32);
    }
    let mut out_edges: Vec<Vec<u32>> = vec![Vec::new(); asset.nodes.len()];
    let mut in_degree = vec![0usize; asset.nodes.len()];
    for e in &asset.edges {
        if let (Some(&a), Some(&b)) = (
            index_of.get(e.from_node.as_str()),
            index_of.get(e.to_node.as_str()),
        ) {
            out_edges[a as usize].push(b);
            in_degree[b as usize] += 1;
        }
    }
    Adjacency {
        out_edges,
        in_degree,
        index_of,
    }
}

fn topo_precomputed(asset: &LogicGraphAsset) -> u64 {
    let adj = build_adjacency(asset);
    let mut in_degree = adj.in_degree.clone();
    let mut queue: VecDeque<u32> = (0..adj.in_degree.len() as u32)
        .filter(|&i| in_degree[i as usize] == 0)
        .collect();
    let mut checksum: u64 = 0;
    let mut pos: u64 = 0;
    while let Some(n) = queue.pop_front() {
        checksum = checksum.wrapping_add((n as u64 + 1) * (pos + 1));
        pos += 1;
        for &t in &adj.out_edges[n as usize] {
            in_degree[t as usize] -= 1;
            if in_degree[t as usize] == 0 {
                queue.push_back(t);
            }
        }
    }
    checksum
}

fn descendants_precomputed(asset: &LogicGraphAsset, root: u32) -> u64 {
    let adj = build_adjacency(asset);
    let mut visited = vec![false; asset.nodes.len()];
    let mut queue: VecDeque<u32> = VecDeque::new();
    let mut checksum: u64 = 0;
    queue.push_back(root);
    while let Some(n) = queue.pop_front() {
        if visited[n as usize] {
            continue;
        }
        visited[n as usize] = true;
        checksum = checksum.wrapping_add(n as u64 + 1);
        for &t in &adj.out_edges[n as usize] {
            if !visited[t as usize] {
                queue.push_back(t);
            }
        }
    }
    checksum
}

/// Hierarchy corpus shaped like the frontend `HierarchyPanel` data
/// (`SceneDocument.entities[].parent`). `branching=0` means a chain.
fn hierarchy_doc(n: usize, branching: usize, seed: u64) -> SceneDocument {
    let mut rng = Rng::new(seed);
    // Seeded shuffle of sibling order keeps ids uncorrelated with tree shape.
    let mut parents: Vec<Option<usize>> = Vec::with_capacity(n);
    for i in 0..n {
        let parent = match branching {
            0 => {
                if i == 0 {
                    None
                } else {
                    Some(i - 1)
                }
            }
            b => {
                if i == 0 {
                    None
                } else {
                    Some((i - 1) / b)
                }
            }
        };
        parents.push(parent);
    }
    let _ = rng.next_u64(); // seed consumed deterministically; shape is structural
    let entities = (0..n)
        .map(|i| Entity {
            id: StableId::new(format!("e{i:05}")),
            local_id: LocalId::new(format!("e{i:05}")),
            name: format!("Entity {i}"),
            parent: parents[i].map(|p| StableId::new(format!("e{p:05}"))),
            components: Vec::new(),
            extension_data: Default::default(),
        })
        .collect();
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "task33_hierarchy".to_string(),
        name: "TASK-33 hierarchy".to_string(),
        entities,
        ..Default::default()
    }
}

/// Frontend algorithm port (`HierarchyPanel.entityDepth`): walk the parent
/// chain, resolving each parent with a linear `find` scan over all entities.
fn depths_linear_find(doc: &SceneDocument) -> u64 {
    let mut sum: u64 = 0;
    let mut max: u64 = 0;
    // Reference walk (no id clones), mirroring the TS semantics where
    // `current = parent.parent` is a reference assignment, not a copy.
    for entity in &doc.entities {
        let mut depth: u64 = 0;
        let mut current = entity.parent.as_ref();
        while let Some(cur) = current {
            let Some(parent) = doc.entities.iter().find(|e| &e.id == cur) else {
                break;
            };
            depth += 1;
            current = parent.parent.as_ref();
        }
        sum = sum.wrapping_add(depth);
        max = max.max(depth);
    }
    sum.wrapping_add(max << 32)
}

/// Alternative: build id -> index once; walk indices.
fn depths_indexed(doc: &SceneDocument) -> u64 {
    let mut index_of: HashMap<&str, usize> = HashMap::with_capacity(doc.entities.len());
    for (i, e) in doc.entities.iter().enumerate() {
        index_of.insert(e.id.as_str(), i);
    }
    let parent_idx: Vec<Option<usize>> = doc
        .entities
        .iter()
        .map(|e| {
            e.parent
                .as_ref()
                .and_then(|p| index_of.get(p.as_str()).copied())
        })
        .collect();
    let mut sum: u64 = 0;
    let mut max: u64 = 0;
    for start in 0..doc.entities.len() {
        let mut depth: u64 = 0;
        let mut cur = parent_idx[start];
        while let Some(p) = cur {
            depth += 1;
            cur = parent_idx[p];
        }
        sum = sum.wrapping_add(depth);
        max = max.max(depth);
    }
    sum.wrapping_add(max << 32)
}

// ---------------------------------------------------------------------------
// Tile corpus + dense alternative.
// ---------------------------------------------------------------------------
const TILE_W: i32 = 400;
const TILE_H: i32 = 250; // 100_000 cells

fn tile_ref_for(x: i32, y: i32) -> TileRef {
    TileRef {
        tileset_id: "ts_grass".to_string(),
        local_index: ((x * 7 + y * 13).rem_euclid(256)) as u32,
    }
}

/// Seeded shuffle of all cell coords (paint order uncorrelated with position).
fn shuffled_cells(seed: u64) -> Vec<(i32, i32)> {
    let mut cells: Vec<(i32, i32)> = Vec::with_capacity((TILE_W * TILE_H) as usize);
    for y in 0..TILE_H {
        for x in 0..TILE_W {
            cells.push((x, y));
        }
    }
    let mut rng = Rng::new(seed);
    for i in (1..cells.len()).rev() {
        let j = rng.below(i + 1);
        cells.swap(i, j);
    }
    cells
}

fn tile_paint_hashmap(cells: &[(i32, i32)]) -> u64 {
    let mut layer = TileLayer::with_dimensions(
        LayerId::new("bench_layer".to_string()),
        "Bench".to_string(),
        TilesetId::new("ts_grass".to_string()),
        TILE_W as u32,
        TILE_H as u32,
    );
    let mut checksum: u64 = 0;
    for &(x, y) in cells {
        let r = tile_ref_for(x, y);
        checksum = checksum.wrapping_add(r.local_index as u64 + 1);
        layer.paint_tile(TileCoord::new(x, y), r);
    }
    checksum.wrapping_add(layer.tile_count() as u64)
}

fn tile_paint_dense(cells: &[(i32, i32)]) -> u64 {
    let mut grid: Vec<Option<TileRef>> = vec![None; (TILE_W * TILE_H) as usize];
    let mut checksum: u64 = 0;
    for &(x, y) in cells {
        let r = tile_ref_for(x, y);
        checksum = checksum.wrapping_add(r.local_index as u64 + 1);
        grid[(y * TILE_W + x) as usize] = Some(r);
    }
    checksum.wrapping_add(grid.iter().filter(|c| c.is_some()).count() as u64)
}

fn tile_lookup_hashmap(layer: &TileLayer, cells: &[(i32, i32)]) -> u64 {
    let mut checksum: u64 = 0;
    for &(x, y) in cells {
        if let Some(r) = layer.get_tile(&TileCoord::new(x, y)) {
            checksum = checksum.wrapping_add(r.local_index as u64 + 1);
        }
    }
    checksum
}

fn tile_lookup_dense(grid: &[Option<TileRef>], cells: &[(i32, i32)]) -> u64 {
    let mut checksum: u64 = 0;
    for &(x, y) in cells {
        if let Some(r) = &grid[(y * TILE_W + x) as usize] {
            checksum = checksum.wrapping_add(r.local_index as u64 + 1);
        }
    }
    checksum
}

// ---------------------------------------------------------------------------
// Logic validation: editor-model parts vs one-pass single traversal.
// Production `validate_logic_graph` (editor-bevy, TASK-24 owns the move)
// calls find_duplicate_node_id + find_dangling_edge_nodes +
// Query::has_cycle (LogicGraphDialect) plus port-type/controller checks
// against a registry that lives in editor-bevy; those registry checks are
// O(E) HashMap lookups and are characterized, not measured, here.
// Checksum encoding (both variants): dup*1_000_000 + dangling*1_000 + cycle.
// ---------------------------------------------------------------------------
fn validation_checksum_current(asset: &LogicGraphAsset) -> u64 {
    let dup = find_duplicate_node_id(asset).len() as u64;
    let dangling = find_dangling_edge_nodes(asset).len() as u64;
    let dialect = LogicGraphDialect::new(asset);
    let cycle = Query::new(&dialect).has_cycle().unwrap_or(false) as u64;
    dup * 1_000_000 + dangling * 1_000 + cycle
}

fn validation_checksum_single_pass(asset: &LogicGraphAsset) -> u64 {
    let mut index_of: HashMap<&str, u32> = HashMap::with_capacity(asset.nodes.len());
    let mut dup: u64 = 0;
    for (i, n) in asset.nodes.iter().enumerate() {
        if index_of.insert(n.node_id.as_str(), i as u32).is_some() {
            dup += 1;
        }
    }
    let mut out_edges: Vec<Vec<u32>> = vec![Vec::new(); asset.nodes.len()];
    let mut in_degree = vec![0usize; asset.nodes.len()];
    let mut dangling: u64 = 0;
    for e in &asset.edges {
        match (
            index_of.get(e.from_node.as_str()),
            index_of.get(e.to_node.as_str()),
        ) {
            (Some(&a), Some(&b)) => {
                out_edges[a as usize].push(b);
                in_degree[b as usize] += 1;
            }
            _ => dangling += 1,
        }
    }
    let mut queue: VecDeque<u32> = (0..asset.nodes.len() as u32)
        .filter(|&i| in_degree[i as usize] == 0)
        .collect();
    let mut seen: usize = 0;
    while let Some(n) = queue.pop_front() {
        seen += 1;
        for &t in &out_edges[n as usize] {
            in_degree[t as usize] -= 1;
            if in_degree[t as usize] == 0 {
                queue.push_back(t);
            }
        }
    }
    let cycle = (seen != asset.nodes.len()) as u64;
    dup * 1_000_000 + dangling * 1_000 + cycle
}

// ---------------------------------------------------------------------------
// Harness.
// ---------------------------------------------------------------------------
struct Row {
    case: &'static str,
    p50_ms: f64,
    p95_ms: f64,
    min_ms: f64,
    samples: usize,
    allocs_p50: u64,
    alloc_bytes_p50: u64,
    checksum: u64,
}

fn percentile_ms(sorted: &[f64], pct: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (pct * sorted.len() as f64).ceil() as usize;
    let idx = rank.saturating_sub(1).min(sorted.len() - 1);
    sorted[idx]
}

fn median_u64(values: &[u64]) -> u64 {
    if values.is_empty() {
        return 0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    sorted[sorted.len() / 2]
}

fn run_case<F: FnMut() -> u64>(case: &'static str, warmup: usize, samples: usize, mut f: F) -> Row {
    let mut checksum: u64 = 0;
    for _ in 0..warmup {
        checksum = checksum.wrapping_add(f());
    }
    let mut durations: Vec<f64> = Vec::with_capacity(samples);
    let mut alloc_calls: Vec<u64> = Vec::with_capacity(samples);
    let mut alloc_bytes: Vec<u64> = Vec::with_capacity(samples);
    for _ in 0..samples {
        let (c0, b0) = counters();
        let start = Instant::now();
        let out = f();
        let elapsed = start.elapsed();
        let (c1, b1) = counters();
        checksum = checksum.wrapping_add(black_box(out));
        durations.push(elapsed.as_secs_f64() * 1_000.0);
        alloc_calls.push(c1 - c0);
        alloc_bytes.push(b1 - b0);
    }
    durations.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Row {
        case,
        p50_ms: percentile_ms(&durations, 0.50),
        p95_ms: percentile_ms(&durations, 0.95),
        min_ms: durations.first().copied().unwrap_or(0.0),
        samples,
        allocs_p50: median_u64(&alloc_calls),
        alloc_bytes_p50: median_u64(&alloc_bytes),
        checksum,
    }
}

fn check_pair(name: &str, a: u64, b: u64) {
    assert_eq!(a, b, "variant checksum mismatch in {name}: {a} != {b}");
    println!("check {name}: PASS (checksum {a})");
}

fn cpu_model() -> String {
    std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("model name"))
                .map(|l| l.split(':').nth(1).unwrap_or("").trim().to_string())
        })
        .unwrap_or_else(|| "unknown".to_string())
}

fn main() {
    println!("# TASK-33 benchmark harness (std-only, seeded corpus)");
    println!(
        "# cpu={} | cores={} | profile={}",
        cpu_model(),
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(0),
        if cfg!(debug_assertions) {
            "debug (NUMBERS MEANINGLESS - rerun --release)"
        } else {
            "release"
        }
    );
    println!("# seeds: dag={SEED_DAG:#x} hier={SEED_HIER:#x} tile={SEED_TILE:#x}");
    println!(
        "# corpus: logic_dag V=2000 width=25; hierarchy N=10000 branching=4 and chain N=1000; tiles 400x250=100000 cells"
    );

    // --- Corpus (construction outside every timed closure) ---
    let logic = logic_dag_asset(2000, 25, SEED_DAG);
    let hier10k = hierarchy_doc(10_000, 4, SEED_HIER);
    let hier_chain1k = hierarchy_doc(1_000, 0, SEED_HIER);
    let cells = shuffled_cells(SEED_TILE);
    let mut full_layer = TileLayer::with_dimensions(
        LayerId::new("bench_layer".to_string()),
        "Bench".to_string(),
        TilesetId::new("ts_grass".to_string()),
        TILE_W as u32,
        TILE_H as u32,
    );
    for &(x, y) in &cells {
        full_layer.paint_tile(TileCoord::new(x, y), tile_ref_for(x, y));
    }
    let mut full_dense: Vec<Option<TileRef>> = vec![None; (TILE_W * TILE_H) as usize];
    for &(x, y) in &cells {
        full_dense[(y * TILE_W + x) as usize] = Some(tile_ref_for(x, y));
    }
    let sparse_cells: Vec<(i32, i32)> = cells.iter().step_by(100).copied().collect(); // 1% density
    let mut sparse_layer = TileLayer::with_dimensions(
        LayerId::new("sparse_layer".to_string()),
        "Sparse".to_string(),
        TilesetId::new("ts_grass".to_string()),
        TILE_W as u32,
        TILE_H as u32,
    );
    for &(x, y) in &sparse_cells {
        sparse_layer.paint_tile(TileCoord::new(x, y), tile_ref_for(x, y));
    }
    let mut sparse_dense: Vec<Option<TileRef>> = vec![None; (TILE_W * TILE_H) as usize];
    for &(x, y) in &sparse_cells {
        sparse_dense[(y * TILE_W + x) as usize] = Some(tile_ref_for(x, y));
    }
    println!(
        "# corpus sizes: logic_nodes={} logic_edges={} hier10k={} chain1k={} tiles={} sparse_tiles={}",
        logic.nodes.len(),
        logic.edges.len(),
        hier10k.entities.len(),
        hier_chain1k.entities.len(),
        full_layer.tile_count(),
        sparse_layer.tile_count()
    );

    // --- Variant agreement checks (untimed) ---
    let topo_current = {
        let d = LogicGraphDialect::new(&logic);
        let v = topological_sort(&d).expect("layered DAG must sort");
        let mut position: HashMap<u32, usize> = HashMap::new();
        for (i, n) in v.iter().enumerate() {
            position.insert(n.0, i);
        }
        let mut valid = v.len() == logic.nodes.len();
        for e in &logic.edges {
            let a = d.node_index_of(&e.from_node).unwrap().0;
            let b = d.node_index_of(&e.to_node).unwrap().0;
            if position[&a] > position[&b] {
                valid = false;
            }
        }
        assert!(valid, "current topo output is not a valid order");
        let mut checksum: u64 = 0;
        for (i, n) in v.iter().enumerate() {
            checksum = checksum.wrapping_add((n.0 as u64 + 1) * (i as u64 + 1));
        }
        checksum
    };
    check_pair("kernel_topo", topo_current, topo_precomputed(&logic));
    {
        let d = LogicGraphDialect::new(&logic);
        let current: u64 = (0..d.node_count() as u32)
            .map(|i| {
                let n = NodeIndex(i);
                (d.incoming(n).count() + d.outgoing(n).count()) as u64
            })
            .sum();
        let adj = build_adjacency(&logic);
        let precomputed: u64 = adj.out_edges.iter().map(|v| v.len() as u64).sum::<u64>()
            + adj.in_degree.iter().sum::<usize>() as u64;
        check_pair("kernel_in_out_counts", current, precomputed);
    }
    check_pair(
        "hierarchy_depth10k",
        depths_linear_find(&hier10k),
        depths_indexed(&hier10k),
    );
    check_pair(
        "hierarchy_chain1k",
        depths_linear_find(&hier_chain1k),
        depths_indexed(&hier_chain1k),
    );
    check_pair(
        "logic_validation",
        validation_checksum_current(&logic),
        validation_checksum_single_pass(&logic),
    );
    {
        let d = LogicGraphDialect::new(&logic);
        let current: u64 = descendants(&d, NodeIndex(0))
            .iter()
            .map(|n| n.0 as u64 + 1)
            .sum();
        check_pair(
            "logic_descendants_count",
            current,
            descendants_precomputed(&logic, 0),
        );
    }
    check_pair(
        "tile_paint_full",
        tile_paint_hashmap(&cells),
        tile_paint_dense(&cells),
    );
    check_pair(
        "tile_lookup_full",
        tile_lookup_hashmap(&full_layer, &cells),
        tile_lookup_dense(&full_dense, &cells),
    );
    check_pair(
        "tile_lookup_sparse",
        tile_lookup_hashmap(&sparse_layer, &cells),
        tile_lookup_dense(&sparse_dense, &cells),
    );

    // --- Timed cases ---
    let mut rows: Vec<Row> = Vec::new();
    rows.push(run_case("kernel_topo_current", 2, 9, || {
        let d = LogicGraphDialect::new(&logic);
        let v = topological_sort(&d).expect("dag");
        let mut c: u64 = 0;
        for (i, n) in v.iter().enumerate() {
            c = c.wrapping_add((n.0 as u64 + 1) * (i as u64 + 1));
        }
        c
    }));
    rows.push(run_case("kernel_topo_precomputed_adjacency", 3, 15, || {
        topo_precomputed(&logic)
    }));
    rows.push(run_case("kernel_in_out_queries_current", 2, 9, || {
        let d = LogicGraphDialect::new(&logic);
        let mut c: u64 = 0;
        for i in 0..d.node_count() as u32 {
            let n = NodeIndex(i);
            c += (d.incoming(n).count() + d.outgoing(n).count()) as u64;
        }
        c
    }));
    rows.push(run_case("kernel_in_out_queries_precomputed", 3, 15, || {
        let adj = build_adjacency(&logic);
        adj.out_edges.iter().map(|v| v.len() as u64).sum::<u64>()
            + adj.in_degree.iter().sum::<usize>() as u64
    }));
    rows.push(run_case("hierarchy_depth10k_linear_find", 1, 5, || {
        depths_linear_find(&hier10k)
    }));
    rows.push(run_case("hierarchy_depth10k_indexed", 3, 15, || {
        depths_indexed(&hier10k)
    }));
    rows.push(run_case("hierarchy_chain1k_linear_find", 1, 5, || {
        depths_linear_find(&hier_chain1k)
    }));
    rows.push(run_case("hierarchy_chain1k_indexed", 3, 15, || {
        depths_indexed(&hier_chain1k)
    }));
    rows.push(run_case(
        "logic_validation_current_model_parts",
        2,
        9,
        || validation_checksum_current(&logic),
    ));
    rows.push(run_case("logic_validation_single_pass", 3, 15, || {
        validation_checksum_single_pass(&logic)
    }));
    rows.push(run_case("logic_descendants_current", 2, 9, || {
        let d = LogicGraphDialect::new(&logic);
        descendants(&d, NodeIndex(0))
            .iter()
            .map(|n| n.0 as u64 + 1)
            .sum()
    }));
    rows.push(run_case("logic_descendants_precomputed", 3, 15, || {
        descendants_precomputed(&logic, 0)
    }));
    rows.push(run_case("tile_paint100k_hashmap_current", 2, 11, || {
        tile_paint_hashmap(&cells)
    }));
    rows.push(run_case("tile_paint100k_dense_vec", 2, 11, || {
        tile_paint_dense(&cells)
    }));
    rows.push(run_case("tile_lookup100k_hashmap_current", 3, 15, || {
        tile_lookup_hashmap(&full_layer, &cells)
    }));
    rows.push(run_case("tile_lookup100k_dense_vec", 3, 15, || {
        tile_lookup_dense(&full_dense, &cells)
    }));
    rows.push(run_case(
        "tile_lookup_all_sparse1pct_hashmap",
        3,
        15,
        || tile_lookup_hashmap(&sparse_layer, &cells),
    ));
    rows.push(run_case(
        "tile_lookup_all_sparse1pct_dense_vec",
        3,
        15,
        || tile_lookup_dense(&sparse_dense, &cells),
    ));
    rows.push(run_case(
        "tile_serialize_json100k_current_only",
        1,
        7,
        || {
            let s = serde_json::to_string(&full_layer).expect("serialize");
            s.len() as u64 + s.bytes().map(|b| b as u64).sum::<u64>() % 1_000_003
        },
    ));

    println!();
    println!("| case | p50 ms | p95 ms | min ms | samples | allocs p50 | alloc bytes p50 |");
    println!("|---|---|---|---|---|---|---|");
    for r in &rows {
        println!(
            "| {} | {:.3} | {:.3} | {:.3} | {} | {} | {} |",
            r.case, r.p50_ms, r.p95_ms, r.min_ms, r.samples, r.allocs_p50, r.alloc_bytes_p50
        );
    }
    println!(
        "# tile footprints: hashmap capacity={} entries={} | dense vec len={} elem_bytes={}",
        full_layer.grid.capacity(),
        full_layer.grid.len(),
        full_dense.len(),
        std::mem::size_of::<Option<TileRef>>()
    );
    let _ = black_box(rows.iter().map(|r| r.checksum).sum::<u64>());
}
