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
        stage("editor-model-lib") {
            sh("bld rust cargo test -p editor-model --lib --locked")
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
