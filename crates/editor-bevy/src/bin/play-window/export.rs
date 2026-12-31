//! Native Studio ships the exact engine it is running. The application
//! service owns validation, template probing, staging and publication.
use editor_application::adapters::filesystem::FilesystemProjectStore;
use editor_application::doctor::game_build::{GameBuildRequest, build_game};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn export(project: &Path, scene: &Path) -> Result<String, String> {
    let root = project.canonicalize().map_err(|e| e.to_string())?;
    let scene = scene.canonicalize().map_err(|e| e.to_string())?;
    let start_scene = scene
        .strip_prefix(&root)
        .map_err(|_| "Scene is outside this project")?
        .to_str()
        .ok_or("Scene path is not UTF-8")?
        .replace(std::path::MAIN_SEPARATOR, "/");
    let store = FilesystemProjectStore::new(&root).map_err(|e| e.to_string())?;
    let template = std::env::current_exe().map_err(|e| e.to_string())?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let folder = format!("build-{timestamp}");
    let out_dir = root.parent().ok_or("Missing project parent")?.join(&folder);
    // Reserve a fresh sibling atomically. Never replace a previous export.
    std::fs::create_dir(&out_dir).map_err(|e| format!("Cannot create {folder}: {e}"))?;
    let request = GameBuildRequest {
        project_root: root,
        out_dir,
        template: Some(template),
        profile: Some("desktop".into()),
        target: Some("linux".into()),
        start_scene: Some(start_scene),
        expected_template_digest: None,
    };
    match build_game(&store, &request) {
        Ok(report) => {
            println!(
                "Studio export: {}",
                report.out_dir.join(&report.executable).display()
            );
            Ok(format!("../{folder}/{}", report.executable))
        }
        Err(error) => {
            // Only remove an empty reservation. Never delete user files.
            let _ = std::fs::remove_dir(&request.out_dir);
            Err(error.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn refuses_export_of_unrelated_scene_before_creating_output() {
        let project = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let scene = project.parent().unwrap().join("Cargo.toml");
        assert_eq!(
            super::export(&project, &scene).unwrap_err(),
            "Scene is outside this project"
        );
    }
}
