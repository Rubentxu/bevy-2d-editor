// Release candidate builder: builds ONCE per revision and stages the exact
// candidate bytes in dist/candidates/<candidate-id>/ (gitignored; one
// isolated dir per version/commit/target, TASK-520). Publishes NOTHING:
// there is no upload/publish stage here on purpose. After this run
// succeeds, the supervisor verifies that candidate dir and uploads its
// tarballs + SHA256SUMS to a GitHub Release by hand (see
// docs/distribution-plan.md, "Publicacion").
// Local PipelineK stays the CI authority (0 GitHub Actions dependency);
// archiveArtifacts would only stage locally anyway, never publish.
//
// Flow: preflight -> native release build (all 8 shipped binaries in one
// cargo invocation) -> web bundle (release-profile WASM via the justfile
// wasm-release route under bld, then tsc + vite; deliberately NOT the dev
// route ci/full uses through tools/wasm-build ensure, see web-bundle) ->
// package (scripts/package-release.sh:
// tarballs with LICENSE + README + BUILD-INFO into the isolated
// candidate dir, per-candidate SHA256SUMS + CANDIDATE-MANIFEST.json) ->
// consumer smoke from the extracted candidate bytes in a clean temp dir
// (scripts/verify-release-candidate.sh, explicit candidate dir only) ->
// draft promotion beta with SBOM (scripts/promote-release.sh,
// dist/releases/beta/<candidate-id>/; TASK-525) -> checksum self-check.
// Promotion is LOCAL only: no tags, no remotes, no publish (see the
// release-promotion stage and docs/distribution-plan.md §12).
// Versioning: the workspace Cargo.toml version is the only SemVer
// source (TASK-520); scripts/package-release.sh refuses mismatches
// between workspace/frontend/SDK/RELEASE_VERSION and dirty trees
// (unless RELEASE_ALLOW_DIRTY=1 declares the patch in the candidate).
pipeline {
    stages {
        stage("preflight") {
            sh("git rev-parse HEAD; git describe --tags --always; command -v bld pipelinek wasm-pack node cargo rustc curl python3 tar; rustc --version; wasm-pack --version; node --version; pipelinek version --json")
        }

        stage("native-build") {
            // One release build for the whole native portfolio:
            // ai-proxy (1 bin) + editor-application (2 bins: code-mode,
            // doctor-cli) + editor-bevy (4 bins: scene-cli, mcp-server,
            // sdk-server, playtest-cli — TASK-283 borde moved to the
            // adapter) + examples-bevy-harness (play-scene).
            //
            // TASK-521/DIST-02: the build runs on the declared minimum
            // platform — Ubuntu 24.04 LTS container (glibc 2.39, image
            // pinned by digest in docker/baseline-build/) with the pinned
            // host Rust toolchain mounted read-only — via
            // scripts/build-baseline.sh. Building on the glibc-2.44 host
            // linked libm atan2f at GLIBC_2.43 and three binaries failed
            // to start on glibc 2.41 (v0.110.13). The script builds in the
            // isolated target/baseline dir, copies the eight finished
            // binaries to target/release/ (where package-release.sh
            // stages them, unchanged) and gates on scripts/check-abi.sh:
            // any GLIBC_* reference above 2.39 fails this stage naming
            // the binary and symbol. Requires podman/docker + the pinned
            // toolchain (1.99.0) + a primed cargo registry cache on the
            // runner; heavy build wrapped in bld by the script.
            sh("bash scripts/build-baseline.sh")
        }

        stage("web-bundle") {
            // Release-profile WASM (justfile wasm-release route, under bld).
            // A distribution bundle must not ship the dev-profile WASM that
            // CI exercises daily via tools/wasm-build ensure: on this tree
            // it measures 27.34 MB gzip, over the 27 MB ADR-0029 budget
            // enforced by check-bundle-size below (first candidate run
            // failed there). Release WASM is ~7 MB gzip. The vite wasm-pack
            // plugin only acts on the dev server (configureServer), so
            // `vite build` bundles these bytes untouched. Side effect,
            // self-healing: the dev stamp in frontend/src/wasm no longer
            // matches, so the next CI `ensure` repackages the dev profile.
            sh("cd crates/editor-wasm && bld rust wasm-pack build --target web --release --out-dir ../../frontend/src/wasm")
            dir("frontend") {
                // node_modules reuse via tools/npm-ci-if-stale.sh (TASK-396).
                sh("bash ../tools/npm-ci-if-stale.sh")
                sh("test -f src/wasm/editor_application.js && test -f src/wasm/editor_application_bg.wasm")
                // Same production bundle command as ci/full frontend-build,
                // budget check included (release WASM passes it amply).
                sh("npx tsc && npx vite build && node scripts/check-bundle-size.mjs")
            }
        }

        stage("package") {
            // Stages dist/candidates/<candidate-id>/ with the native and
            // web tarballs (each with LICENSE-MIT, LICENSE-APACHE, README
            // install snippet and BUILD-INFO.txt), a per-candidate
            // SHA256SUMS (only this candidate's tarballs, never an
            // aggregate) and CANDIDATE-MANIFEST.json generated from the
            // real staged bytes. The chosen candidate dir is recorded in
            // dist/.candidate-dir so later stages never glob/pick one.
            sh("bash scripts/package-release.sh > dist/package.log 2>&1; ec=\$?; cat dist/package.log; [ \$ec -eq 0 ] || exit \$ec; grep '^CANDIDATE_DIR=' dist/package.log | tail -n 1 | cut -d= -f2- > dist/.candidate-dir; test -s dist/.candidate-dir")
        }

        stage("consumer-smoke") {
            // Validates the candidate manifest against the actual bytes,
            // extracts exactly the declared tarballs into a fresh temp dir
            // outside the repo and smokes the extracted bytes per product.
            sh("bash scripts/verify-release-candidate.sh \"$(cat dist/.candidate-dir)\"")
        }

        stage("consumer-certification") {
            // TASK-524/DIST-05: real consumer journeys on the candidate
            // bytes (not presence smoke): CLI create/edit/read with
            // revision chain, SDK NDJSON runtime and MCP scene.get over
            // the SAME explicit temp project inside the bare Ubuntu
            // 24.04 container (--network none), doctor check, scripted
            // play-scene, the TASK-522 autonomous-bundle Playwright
            // journey pointed at the extracted web tarball, plus the
            // TASK-520 verifier re-run as its first gate. Per-surface
            // PASS/FAIL/NOT_RUN with candidate, environment and duration
            // lands in dist/certifications/<candidate-id>/CERTIFICATION.json
            // (the candidate dir stays untouched: undeclared files are
            // refused by TASK-520 identity). Exit 3 tolerates named
            // NOT_RUN surfaces (real WebMCP, OpenSandbox Code Mode) so
            // byte certification can proceed; those NOT_RUNs are
            // recorded in the report and block promotion (TASK-525),
            // while any FAIL (exit 1) fails this stage. The verifier
            // re-run duplicates consumer-smoke on purpose: certification
            // must stay runnable standalone against a downloaded
            // candidate directory.
            sh("bash scripts/certify-candidate.sh \"$(cat dist/.candidate-dir)\"; ec=\\$?; [ \\$ec -eq 0 ] || [ \\$ec -eq 3 ] || exit \\$ec")
        }

        stage("release-promotion") {
            // TASK-525/DIST-06: promote the CERTIFIED candidate (same
            // bytes, never rebuilt) to a local draft release directory
            // dist/releases/beta/<candidate-id>/ with an exact asset
            // list, a CycloneDX SBOM generated from the archived HEAD
            // tree (§7 procedure), the certification digest bound in
            // RELEASE-MANIFEST.json and hashes recomputed at promotion
            // time. Channel beta is deliberate in-pipeline: stable
            // requires a pre-existing tag pointing at the candidate
            // commit plus a certification with zero NOT_RUN surfaces
            // (supervisor act after tagging, still without rebuilding;
            // see §12). A FAIL certification rejects here and fails
            // the stage; named NOT_RUN surfaces promote as beta with
            // stable_blockers recorded. Publishes NOTHING: no tags, no
            // remotes, no gh — the publish act stays with the operator.
            sh("C=\$(cat dist/.candidate-dir); V=\$(grep -o '\"version\": \"[^\"]*\"' \$C/CANDIDATE-MANIFEST.json | head -n 1 | cut -d'\"' -f4); W=\$(mktemp -d); git archive HEAD | tar -x -C \$W; node scripts/generate-sbom.mjs --src \$W --commit \"\$(git rev-parse HEAD)\" --version \"\$V\" --out \"\$W/sbom.cdx.json\" && bash scripts/promote-release.sh \"\$C\" --channel beta --sbom \"\$W/sbom.cdx.json\" --sbom-scope 'CycloneDX from git archive of HEAD (candidate commit tree lockfiles+manifests); when tree_state=dirty-declared the dirty patch source edits beyond lockfiles are NOT covered'; ec=\$?; rm -rf \$W; exit \$ec")
        }

        stage("checksums") {
            sh("C=\$(cat dist/.candidate-dir); ls -l \$C; cat \$C/SHA256SUMS; (cd \$C && sha256sum -c SHA256SUMS); python3 -m json.tool \$C/CANDIDATE-MANIFEST.json > /dev/null && echo manifest-json-ok; cat \$C/CANDIDATE-MANIFEST.json")
        }
    }
}
