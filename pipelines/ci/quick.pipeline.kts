// Quick gate: suite inventory, pipeline validate, frontend node proofs, editor-model lib, receipt. Warm target <=15 s.
pipeline {
    stages {
        // Capture start tree first; receipt minting refuses if the tree changed (TASK-402).
        // TASK-694: the stamp is a per-run identity (runId + HEAD inicial +
        // huella + herramienta/target/perfil + origen); a second concurrent
        // quick run on the same stamp path is refused at capture.
        stage("suite-inventory") {
            sh(
            """
            set -e
            tools/pipeline-receipts/capture-start-tree.sh target/pipeline-receipts/.quick-start.tree pipelines/ci/quick.pipeline.kts quick || { echo "ERROR suite-inventory: cannot capture start tree fingerprint; gate aborted (no receipt will be minted)"; exit 1; }
            node tools/pipeline-inventory/inventory.mjs
            """
            )
        }

        // This pipeline only; the rest validate in contracts.
        stage("pipelines-validate") {
            sh("pipelinek validate --compile-only pipelines/ci/quick.pipeline.kts")
        }

        // Shared Node runner (TASK-403): same tool as the selector, explicit profile.
        stage("frontend-node-tests") {
            sh("node tools/pipeline-inventory/node-proofs.mjs --profile quick")
        }

        // Lib tests only; the full editor-model suite runs in contracts.
        // TASK-717: a valid contracts receipt for this exact HEAD+tree
        // whose editor-model-tests check (lib+tests+doc, dev/default,
        // same target dir) is a superset of editor-model-lib accredits
        // this stage (check-superset-receipt over the shared contract;
        // a failed/NOT_RUN or subset check never accredits). Any doubt
        // runs the lib tests below — the mandatory route, unchanged.
        // The check keeps its own identity in the quick receipt.
        stage("editor-model-lib") {
            sh(
            """
            set -o pipefail
            head=${'$'}(git rev-parse HEAD) || head=''
            tree=${'$'}(tools/pipeline-receipts/tree-key.sh) || tree=''
            td=${'$'}{CARGO_TARGET_DIR:-${'$'}PWD/target}
            case "${'$'}td" in /*) ;; *) td="${'$'}PWD/${'$'}td" ;; esac
            if [ -n "${'$'}head" ] && [ -n "${'$'}tree" ] && node tools/pipeline-receipts/check-superset-receipt.mjs target/pipeline-receipts/contracts.json "${'$'}head" "${'$'}tree" pipelines/gates/contracts.pipeline.kts editor-model-lib editor-model-tests "${'$'}td"; then
              echo "REUSE editor-model-lib: contracts receipt editor-model-tests superset (lib+tests+doc, dev/default) already green at head=${'$'}head tree=${'$'}tree target=${'$'}td; lib segment not repeated (TASK-717)"
            else
              echo "RUN editor-model-lib: no valid contracts superset receipt at head=${'$'}head tree=${'$'}tree (missing, stale, failed, subset, or other revision/target); running lib tests"
              bld rust cargo test -p editor-model --lib --locked || exit 1
            fi
            """
            )
        }

        // Minted only on green through the shared receipt contract (TASK-402).
        stage("record-quick-receipt") {
            sh(
            """
            set -e
            tools/pipeline-receipts/record-receipt.sh target/pipeline-receipts/quick.json pipelines/ci/quick.pipeline.kts '["inventory","pipelines-validate","frontend-node-tests","editor-model-lib"]' '' target/pipeline-receipts/.quick-start.tree quick || { echo "ERROR record-quick-receipt: receipt NOT recorded (see cause above); quick evidence NOT minted"; exit 1; }
            """
            )
        }
    }
}
