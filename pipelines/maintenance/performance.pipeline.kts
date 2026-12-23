// Daily performance cohort (playwright.performance.config.ts, TASK-110).
// Non-blocking by design: a budget regression downgrades to UNSTABLE via
// warnError instead of failing the run. Thresholds live in the specs.
// Single local workspace: installs are reused and the WASM build delegates invalidation to cargo fingerprints (TASK-183, TASK-188).
pipeline {
    stages {
        stage("wasm-artifact") {
            dir("frontend") {
                // Cargo fingerprints decide rebuilds for every crate in the wasm graph plus config/toolchain; reuse only when packaged bytes verify against the cargo artifact just built (TASK-188).
                sh("td=\$(bld rust cargo metadata --format-version 1 --no-deps | node -e 'let d=JSON.parse(require(\"fs\").readFileSync(0,\"utf8\"));process.stdout.write(d.target_directory)'); raw=\$td/wasm32-unknown-unknown/debug/editor_application.wasm; before=\$(sha256sum \$raw 2>/dev/null | cut -d' ' -f1); bld rust cargo build -p editor-wasm --target wasm32-unknown-unknown --locked || exit 1; after=\$(sha256sum \$raw | cut -d' ' -f1); if [ \"\$before\" = \"\$after\" ]; then echo 'cargo fresh: editor_application.wasm unchanged'; else echo \"cargo rebuilt editor_application.wasm: \$before -> \$after\"; fi; man=\$( { sha256sum ../Cargo.toml ../.cargo/config.toml ../crates/*/Cargo.toml; } | sha256sum | cut -c1-64 ); pkg=\$(sha256sum package.json | cut -d' ' -f1); wp=\$(wasm-pack --version); rc=\$(rustc --version); wsign=\$(sha256sum src/wasm/editor_application_bg.wasm 2>/dev/null | cut -d' ' -f1); jsign=\$(sha256sum src/wasm/editor_application.js 2>/dev/null | cut -d' ' -f1); dsign=\$(tr -d ' \\t\\r\\n' < src/wasm/editor_application.d.ts 2>/dev/null | sha256sum | cut -d' ' -f1); bsign=\$(tr -d ' \\t\\r\\n' < src/wasm/editor_application_bg.wasm.d.ts 2>/dev/null | sha256sum | cut -d' ' -f1); psign=\$(sha256sum src/wasm/package.json 2>/dev/null | cut -d' ' -f1); want=\$(printf '%s\\n' \"\$after\" \"\$wp\" \"\$rc\" \"\$pkg\" \"\$man\" \"\$wsign\" \"\$jsign\" \"\$dsign\" \"\$bsign\" \"\$psign\"); if [ \"\$(cat src/wasm/.pipeline-stamp 2>/dev/null)\" = \"\$want\" ]; then echo 'packaged wasm verified against the cargo artifact, skipping build:wasm'; else echo 'packaging inputs changed, rebuilding wasm package'; bld rust npm run build:wasm || exit 1; wsign=\$(sha256sum src/wasm/editor_application_bg.wasm | cut -d' ' -f1); jsign=\$(sha256sum src/wasm/editor_application.js | cut -d' ' -f1); dsign=\$(tr -d ' \\t\\r\\n' < src/wasm/editor_application.d.ts | sha256sum | cut -d' ' -f1); bsign=\$(tr -d ' \\t\\r\\n' < src/wasm/editor_application_bg.wasm.d.ts | sha256sum | cut -d' ' -f1); psign=\$(sha256sum src/wasm/package.json | cut -d' ' -f1); printf '%s\\n' \"\$after\" \"\$wp\" \"\$rc\" \"\$pkg\" \"\$man\" \"\$wsign\" \"\$jsign\" \"\$dsign\" \"\$bsign\" \"\$psign\" > src/wasm/.pipeline-stamp; rm -f src/wasm/.pipeline-key; fi")
                sh("test -f src/wasm/editor_application.js && test -f src/wasm/editor_application_bg.wasm")
            }
        }

        stage("performance") {
            dir("frontend") {
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && printf '%s\\n' \"\$k\" > node_modules/.pipeline-key; fi")
                // Local authority: browsers preinstalled; --with-deps needs
                // passwordless sudo, which this host lacks (see full pipeline).
                sh("bld e2e npx playwright install chromium")
                timeout(time = 30, unit = "MINUTES") {
                    warnError("performance budget regression is a perf bug, not a correctness bug") {
                        sh("bld e2e npx playwright test --config=playwright.performance.config.ts")
                    }
                }
            }
        }
    }
}
