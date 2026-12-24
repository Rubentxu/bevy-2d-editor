// Release candidate builder: builds ONCE per revision and stages the exact
// candidate bytes in dist/ (gitignored). Publishes NOTHING: there is no
// upload/publish stage here on purpose. After this run succeeds, the
// supervisor verifies dist/ and uploads dist/*.tar.gz + dist/SHA256SUMS to
// a GitHub Release by hand (see docs/distribution-plan.md, "Publicacion").
// Local PipelineK stays the CI authority (0 GitHub Actions dependency);
// archiveArtifacts would only stage locally anyway, never publish.
//
// Flow: preflight -> native release build (all 8 shipped binaries in one
// cargo invocation) -> web bundle (release-profile WASM via the justfile
// wasm-release route under bld, then tsc + vite; deliberately NOT the dev
// route ci/full uses through tools/wasm-build ensure, see web-bundle) ->
// package (scripts/package-release.sh:
// tarballs with LICENSE + README + BUILD-INFO, aggregate SHA256SUMS) ->
// consumer smoke from the extracted candidate bytes in a clean temp dir
// (scripts/verify-release-candidate.sh) -> checksum self-check.
// Versioning: scripts/package-release.sh resolves RELEASE_VERSION or the
// next patch after the newest git tag; binaries keep their crate version.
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
            // adapter) + examples-bevy-harness (play-scene). Heavy builds
            // only via bld per repo policy; target dir pinned to the repo target/.
            sh("export CARGO_TARGET_DIR=\$PWD/target; bld rust cargo build --release --locked -p ai-proxy -p editor-application -p editor-bevy -p examples-bevy-harness")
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
                // Same node_modules reuse guard as ci/full frontend-build.
                sh("k=\$(sha256sum package-lock.json package.json | sha256sum | cut -c1-64); if [ \"\$(cat node_modules/.pipeline-key 2>/dev/null)\" = \"\$k\" ]; then echo 'node_modules key match, skipping npm ci'; else npm ci && echo \"\$k\" > node_modules/.pipeline-key; fi")
                sh("test -f src/wasm/editor_application.js && test -f src/wasm/editor_application_bg.wasm")
                // Same production bundle command as ci/full frontend-build,
                // budget check included (release WASM passes it amply).
                sh("npx tsc && npx vite build && node scripts/check-bundle-size.mjs")
            }
        }

        stage("package") {
            // Stages dist/<native>.tar.gz + dist/<web>.tar.gz (each with
            // LICENSE-MIT, LICENSE-APACHE, README install snippet and
            // BUILD-INFO.txt: version/commit/target) and dist/SHA256SUMS.
            sh("bash scripts/package-release.sh")
        }

        stage("consumer-smoke") {
            // Extracts the candidate tarballs into a fresh temp dir outside
            // the repo and smokes the extracted bytes per product.
            sh("bash scripts/verify-release-candidate.sh dist")
        }

        stage("checksums") {
            sh("ls -l dist; cat dist/SHA256SUMS; sh -c 'cd dist && sha256sum -c SHA256SUMS'")
        }
    }
}
