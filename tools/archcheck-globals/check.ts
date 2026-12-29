#!/usr/bin/env -S node --import tsx
/**
 * Rust global/thread-local scanner for the H0.3 architecture ratchet.
 *
 * Walks the workspace's `crates/` tree looking for static and
 * thread-local declarations and reports any candidate that is NOT
 * already documented in `globals-inventory.yaml`. The inventory is
 * the ratchet baseline: any new global that ships without being added
 * to the inventory fails CI, while the inventory itself only shrinks
 * when an entry is deliberately removed from the codebase AND the
 * inventory entry is deleted in the same change.
 *
 * Run modes:
 *   npm run check                       # scan + diff against inventory
 *   npm run seed                        # regenerate inventory from scratch
 *   tsx check.ts --list                 # print scanned declarations
 *   tsx check.ts --inventory <path>     # diff against a different inventory file
 */

import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parse as parseYaml, stringify as stringifyYaml } from "yaml";

const selfDir = dirname(fileURLToPath(import.meta.url));

// ── Source scanning ─────────────────────────────────────────────────────────

export interface Declaration {
  name: string;
  kind: "static" | "thread_local" | "static_mut";
  file: string; // repo-relative path
  line: number; // 1-indexed line in the file
}

/**
 * A declaration entry in the inventory YAML. Only `name` is matched
 * by the ratchet; the other fields document the entry for humans and
 * for future removal milestones.
 */
export interface InventoryEntry {
  name: string;
  kind: "static" | "thread_local" | "static_mut";
  declared_at: string;
  owner: string;
  reason: string;
}

export interface Inventory {
  schema_version: 1;
  entries: InventoryEntry[];
}

const DECL_RE = /^(?<lead>\s*)(?:(?<vis>pub(?:\([^)]*\))?)\s+)?static\s+(?<mut>mut\s+)?(?<name>[A-Z][A-Z0-9_]*)\s*(?::|=)/;

/**
 * Strips Rust comments (line/doc/block) and string-literal contents from
 * one line while preserving the structural code (braces, attributes and
 * declarations). Used only for scope tracking in the scanner.
 */
function codeLine(line: string, state: { blockDepth: number }): string {
  let out = "";
  let i = 0;
  while (i < line.length) {
    const c = line[i];
    const c2 = line[i + 1];
    if (state.blockDepth > 0) {
      if (c === "/" && c2 === "*") {
        state.blockDepth += 1;
        i += 2;
      } else if (c === "*" && c2 === "/") {
        state.blockDepth -= 1;
        i += 2;
      } else {
        i += 1;
      }
      continue;
    }
    if (c === "/" && c2 === "/") break;
    if (c === "/" && c2 === "*") {
      state.blockDepth = 1;
      i += 2;
      continue;
    }
    if (c === '"') {
      out += '""';
      i += 1;
      while (i < line.length) {
        if (line[i] === "\\" && i + 1 < line.length) {
          i += 2;
          continue;
        }
        if (line[i] === '"') {
          i += 1;
          break;
        }
        i += 1;
      }
      continue;
    }
    out += c;
    i += 1;
  }
  return out;
}

interface Scope {
  test: boolean;
  threadLocal: boolean;
}

export function scanFile(file: string, repoRoot: string): Declaration[] {
  const content = readFileSync(file, "utf8");
  const lines = content.split("\n");
  const out: Declaration[] = [];
  const commentState = { blockDepth: 0 };
  const scopes: Scope[] = [];
  let pendingTest = false;
  let pendingThreadLocal = false;

  for (let i = 0; i < lines.length; i++) {
    const code = codeLine(lines[i], commentState);
    const current = scopes[scopes.length - 1];
    const inTestScope = pendingTest || Boolean(current?.test);
    const inThreadLocalScope =
      Boolean(current?.threadLocal) || pendingThreadLocal;

    const hasCfgTest =
      /#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]/.test(code);
    if (hasCfgTest) pendingTest = true;
    const codeWithoutAttrs = code
      .replace(/#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]/g, "")
      .trim();
    if (/\bthread_local!\s*\{?/.test(codeWithoutAttrs)) {
      pendingThreadLocal = true;
    }

    // Declarations under #[cfg(test)] are test-only and never ship; the
    // ratchet tracks shipped global state, so they are not charged.
    const m = DECL_RE.exec(codeWithoutAttrs);
    if (m && m.groups && !(pendingTest || inTestScope)) {
      const isMut = Boolean(m.groups.mut);
      const isThreadLocal =
        Boolean(current?.threadLocal) || pendingThreadLocal || inThreadLocalScope;
      out.push({
        name: m.groups.name!,
        kind: isMut ? "static_mut" : isThreadLocal ? "thread_local" : "static",
        file: relative(repoRoot, file),
        line: i + 1,
      });
    }

    // Track brace scopes so cfg(test) modules and thread_local! blocks
    // are classified from real structure, not a fixed line window.
    const structural = code.replace(
      /#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]/g,
      "",
    );
    let consumedPendingTest = false;
    let consumedPendingThreadLocal = false;
    for (const ch of structural) {
      if (ch === "{") {
        const parent = scopes[scopes.length - 1];
        scopes.push({
          test:
            pendingTest || consumedPendingTest || Boolean(parent?.test),
          threadLocal:
            pendingThreadLocal ||
            consumedPendingThreadLocal ||
            Boolean(parent?.threadLocal),
        });
        if (pendingTest) {
          consumedPendingTest = true;
          pendingTest = false;
        }
        if (pendingThreadLocal) {
          consumedPendingThreadLocal = true;
          pendingThreadLocal = false;
        }
      } else if (ch === "}") {
        scopes.pop();
      }
    }
    // A single-item #[cfg(test)] attribute (for example
    // #[cfg(test)] static X;) applies only to its item; clear it once
    // the item is seen so later production statics are still charged.
    if (pendingTest && (m || /;\s*$/.test(codeWithoutAttrs))) {
      pendingTest = false;
    }
  }
  return out;
}

export function scanWorkspace(repoRoot: string, crateDirs: string[]): Declaration[] {
  const all: Declaration[] = [];
  for (const crateDir of crateDirs) {
    const srcDir = join(repoRoot, crateDir, "src");
    if (!existsSync(srcDir)) continue;
    walkRust(srcDir, (file) => {
      all.push(...scanFile(file, repoRoot));
    });
  }
  // Deduplicate by name (a name may appear in `pub static` of a
  // thread_local block once and again as `pub static` in a follow-on
  // block; we keep the first occurrence).
  const seen = new Set<string>();
  const dedup: Declaration[] = [];
  for (const d of all) {
    if (seen.has(d.name)) continue;
    seen.add(d.name);
    dedup.push(d);
  }
  return dedup;
}

function walkRust(dir: string, onFile: (full: string) => void): void {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === "target" || entry.name === "node_modules" || entry.name.startsWith(".")) continue;
      walkRust(full, onFile);
    } else if (entry.isFile() && entry.name.endsWith(".rs")) {
      onFile(full);
    }
  }
}

// ── Inventory loading / writing ────────────────────────────────────────────

const INVENTORY_PATH = join(selfDir, "globals-inventory.yaml");

export function loadInventory(path: string): Inventory {
  if (!existsSync(path)) return { schema_version: 1, entries: [] };
  const raw = readFileSync(path, "utf8");
  const parsed = parseYaml(raw) as Partial<Inventory> | null;
  if (!parsed || typeof parsed !== "object") return { schema_version: 1, entries: [] };
  const entries = Array.isArray(parsed.entries) ? parsed.entries : [];
  const valid: InventoryEntry[] = [];
  for (const e of entries) {
    if (!e || typeof e !== "object") continue;
    const obj = e as Record<string, unknown>;
    if (
      typeof obj.name === "string" &&
      (obj.kind === "static" || obj.kind === "thread_local" || obj.kind === "static_mut") &&
      typeof obj.declared_at === "string" &&
      typeof obj.owner === "string" &&
      typeof obj.reason === "string"
    ) {
      valid.push({
        name: obj.name,
        kind: obj.kind,
        declared_at: obj.declared_at,
        owner: obj.owner,
        reason: obj.reason,
      });
    }
  }
  return { schema_version: 1, entries: valid };
}

export function writeInventory(path: string, inv: Inventory): void {
  const yaml = stringifyYaml(inv);
  writeFileSync(path, yaml);
}

// ── Ratchet check ───────────────────────────────────────────────────────────

export interface RatchetResult {
  newDeclarations: Array<{ decl: Declaration; existing: InventoryEntry | null }>;
  orphanEntries: InventoryEntry[];
}

export function ratchet(decls: Declaration[], inv: Inventory): RatchetResult {
  const byName = new Map<string, InventoryEntry>();
  for (const e of inv.entries) byName.set(e.name, e);
  const scanned = new Set<string>();
  const newDeclarations: RatchetResult["newDeclarations"] = [];
  for (const d of decls) {
    scanned.add(d.name);
    const existing = byName.get(d.name) ?? null;
    if (!existing) {
      newDeclarations.push({ decl: d, existing });
    }
  }
  const orphanEntries = inv.entries.filter((e) => !scanned.has(e.name));
  return { newDeclarations, orphanEntries };
}

// ── CLI ─────────────────────────────────────────────────────────────────────

function findRepoRoot(start: string): string {
  let dir = resolve(start);
  for (;;) {
    if (existsSync(join(dir, "Cargo.toml")) && existsSync(join(dir, ".git"))) return dir;
    const parent = dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  return start;
}

function readCargoWorkspaceMembers(repoRoot: string): string[] {
  // Walk the workspace Cargo.toml and collect the `members = [...]` list.
  // If parsing fails, fall back to scanning any `crates/<name>` directory.
  const cargoToml = join(repoRoot, "Cargo.toml");
  if (!existsSync(cargoToml)) return [];
  const raw = readFileSync(cargoToml, "utf8");
  const m = /\[workspace\][\s\S]*?members\s*=\s*\[([\s\S]*?)\]/.exec(raw);
  if (!m) return [];
  return [...m[1].matchAll(/"([^"]+)"/g)].map((mm) => mm[1]!);
}

function main(): number {
  const args = process.argv.slice(2);
  let inventoryPath = INVENTORY_PATH;
  const positional: string[] = [];
  for (let i = 0; i < args.length; i++) {
    const arg = args[i]!;
    if (arg === "--inventory") {
      const value = args[i + 1];
      if (!value) {
        process.stderr.write("archcheck-globals: --inventory requires a path\n");
        return 2;
      }
      inventoryPath = resolve(value);
      i += 1;
    } else if (arg.startsWith("--inventory=")) {
      inventoryPath = resolve(arg.slice("--inventory=".length));
    } else {
      positional.push(arg);
    }
  }
  const wantsList = positional.includes("--list");
  const wantsSeed = positional.includes("--seed");
  const rootArg = positional.find((a) => !a.startsWith("--"));
  const repoRoot = rootArg ? resolve(rootArg) : findRepoRoot(process.cwd());

  const members = readCargoWorkspaceMembers(repoRoot);
  const decls = scanWorkspace(
    repoRoot,
    members.length > 0 ? members : readdirSync(join(repoRoot, "crates")).map((c) => `crates/${c}`),
  );

  if (wantsList) {
    process.stdout.write("scanned globals:\n");
    for (const d of decls) {
      process.stdout.write(`  [${d.kind.padEnd(13)}] ${d.name.padEnd(28)} ${d.file}:${d.line}\n`);
    }
    return 0;
  }

  const inv = loadInventory(inventoryPath);

  if (wantsSeed) {
    const seeded: Inventory = {
      schema_version: 1,
      entries: decls.map((d) => ({
        name: d.name,
        kind: d.kind,
        declared_at: `${d.file}:${d.line}`,
        owner: "TODO",
        reason: "TODO",
      })),
    };
    writeInventory(inventoryPath, seeded);
    process.stdout.write(
      `archcheck-globals: seeded ${seeded.entries.length} entries into ${relative(repoRoot, inventoryPath)}\n` +
        `Review and fill in owner / reason fields before committing.\n`,
    );
    return 0;
  }

  const { newDeclarations, orphanEntries } = ratchet(decls, inv);

  if (newDeclarations.length === 0 && orphanEntries.length === 0) {
    process.stdout.write(
      `archcheck-globals: ${decls.length} declarations, all match inventory (${inv.entries.length} entries)\n`,
    );
    return 0;
  }

  if (newDeclarations.length > 0) {
    process.stderr.write(
      `archcheck-globals: ${newDeclarations.length} undeclared global(s) found:\n`,
    );
    for (const { decl } of newDeclarations) {
      process.stderr.write(
        `  + [${decl.kind}] ${decl.name}  (${decl.file}:${decl.line})\n` +
          `      Add to globals-inventory.yaml with an owner and a reason.\n`,
      );
    }
  }
  if (orphanEntries.length > 0) {
    process.stderr.write(
      `archcheck-globals: ${orphanEntries.length} inventory entry/entries no longer present in code:\n`,
    );
    for (const entry of orphanEntries) {
      process.stderr.write(
        `  - [${entry.kind}] ${entry.name}  (was ${entry.declared_at})\n` +
          `      Remove the entry once the global is genuinely gone.\n`,
      );
    }
  }
  return 1;
}

// Only invoke main() when this file is the program entry point.
// Importing check.ts from check.test.ts must NOT trigger a scan.
const isEntry =
  typeof process.argv[1] === "string" &&
  resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isEntry) {
  process.exit(main());
}
