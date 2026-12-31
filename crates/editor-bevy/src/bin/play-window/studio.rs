//! Optional native authoring tools. Scene JSON stays authoritative in Edit.
//! Play and Stop re-enter the player's own level boundary, never serialize a
//! simulated world back to disk, and never start another process.
use super::*;
use bevy::picking::hover::Hovered;
use bevy::window::{FileDragAndDrop, WindowCloseRequested};
use editor_bevy::PlayMode;
use serde_json::Value;
use std::{fs, io::Write, thread::JoinHandle};

#[path = "studio_ui.rs"]
mod ui;

fn project_scenes(dir: &Path) -> Result<(Vec<PathBuf>, usize), String> {
    let file = dir.join("project.json");
    let manifest: Value =
        serde_json::from_slice(&fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?)
            .map_err(|e| e.to_string())?;
    let ids = manifest["scenes"]
        .as_array()
        .ok_or("Missing project scenes")?;
    let mut list = Vec::new();
    let mut first = 0;
    for id in ids {
        let name = id.as_str().ok_or("Expected scene id")?;
        if Path::new(name).file_name() != Some(std::ffi::OsStr::new(name)) || name.contains('\\') {
            return Err("Invalid scene id".into());
        }
        if *id == manifest["active_scene"] {
            first = list.len();
        }
        list.push(dir.join("scenes").join(format!("{name}.scene.json")));
    }
    if list.is_empty() {
        return Err("Empty project".into());
    }
    Ok((list, first))
}

pub(super) fn entry(dir: &Path) -> Result<PathBuf, String> {
    let (list, index) = project_scenes(dir)?;
    Ok(list[index].clone())
}

pub(super) fn simulation_enabled(mode: Option<Res<PlayMode>>) -> bool {
    mode.is_none_or(|m| *m == PlayMode::Playing)
}
pub(super) fn player_only(state: Option<Res<Studio>>) -> bool {
    state.is_none()
}

pub(super) fn open(identity: PlayerIdentity, doc: SceneAssetDocument) -> Result<(), String> {
    let state = Studio::read(&identity.scene_path)?;
    let (mut app, _) = build_windowed_app(identity, doc, None, None, true);
    app.insert_resource(state).add_plugins(StudioPlugin);
    app.run();
    Ok(())
}

struct StudioPlugin;
impl Plugin for StudioPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PlayMode::Edit);
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        app.world_mut().resource_mut::<PlayerWindowState>().paused = true;
        app.add_systems(Startup, ui::setup);
        app.add_systems(
            Update,
            (ui::input, apply, ui::refresh, ui::outline)
                .chain()
                .after(clear_restart_suppress),
        );
    }
}

#[derive(Resource)]
pub(super) struct Studio {
    // The full envelope, including opaque extension fields omitted in gameplay.
    json: Value,
    baseline: Vec<u8>,
    selected: usize,
    dirty: bool,
    confirm_close: bool,
    status: String,
    next: Option<Action>,
    build: Option<JoinHandle<Result<String, String>>>,
    history: Vec<(usize, Value)>,
}

#[derive(Clone, Debug)]
enum Action {
    Toggle,
    Save,
    Build,
    Reload,
    Open(PathBuf),
    Scene(i32),
    Next,
    Select(String),
    Move(Vec2),
    Undo,
    Quit,
}

fn translation(entity: &Value) -> Option<&Value> {
    entity["components"]
        .as_array()?
        .iter()
        .find(|c| c["type_id"] == "editor.Transform2D")?
        .pointer("/values/translation")
}

impl Studio {
    fn read(path: &Path) -> Result<Self, String> {
        let baseline = fs::read(path).map_err(|e| e.to_string())?;
        let json: Value = serde_json::from_slice(&baseline).map_err(|e| e.to_string())?;
        let entities = json["entities"].as_array().ok_or("Invalid scene")?;
        let selected = entities
            .iter()
            .position(|e| {
                e["components"]
                    .as_array()
                    .is_some_and(|cs| cs.iter().any(|c| c["type_id"] == "game.PlayerController"))
            })
            .unwrap_or_default();
        Ok(Self {
            json,
            baseline,
            selected,
            dirty: false,
            confirm_close: false,
            status: "Drop project.json or a scene to open".into(),
            next: None,
            build: None,
            history: vec![],
        })
    }
    fn entity(&self) -> &Value {
        &self.json["entities"][self.selected]
    }
    fn position(&self) -> Option<Vec2> {
        let t = translation(self.entity())?;
        Some(Vec2::new(t["x"].as_f64()? as f32, t["y"].as_f64()? as f32))
    }
    fn edit(&mut self, world: &mut World, pos: Vec2) -> Result<(), String> {
        let id = self.entity()["id"]
            .as_str()
            .ok_or("Select an entity")?
            .to_owned();
        let mut query = world.query::<(&SceneStableId, &mut Transform)>();
        let (_, mut transform) = query
            .iter_mut(world)
            .find(|(k, _)| k.0 == id)
            .ok_or("Entity unavailable")?;
        let t = self.json["entities"][self.selected]["components"]
            .as_array_mut()
            .and_then(|cs| cs.iter_mut().find(|c| c["type_id"] == "editor.Transform2D"))
            .and_then(|c| c.pointer_mut("/values/translation"))
            .ok_or("Missing transform")?;
        t["x"] = pos.x.into();
        t["y"] = pos.y.into();
        transform.translation.x = pos.x;
        transform.translation.y = pos.y;
        self.dirty = true;
        self.status = "Unsaved   Ctrl+S to save".into();
        println!("studio: moved {id} x={} y={}", pos.x, pos.y);
        Ok(())
    }
    fn save(&mut self, path: &Path) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        let mut bytes = serde_json::to_vec_pretty(&self.json).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        write_checked(path, &self.baseline, &bytes)?;
        self.baseline = bytes;
        self.dirty = false;
        self.status = "Saved".into();
        println!("studio: saved {}", path.display());
        Ok(())
    }
    fn switch(&mut self, world: &mut World, path: &Path) -> Result<(), String> {
        if self.dirty {
            return Err("Save your changes before switching".into());
        }
        let path = if path.is_dir() {
            entry(path)?
        } else if path.ends_with("project.json") {
            entry(path.parent().ok_or("Missing project")?)?
        } else {
            path.to_owned()
        };
        let (doc, id, name, declared) = load_scene_document(&path)?;
        let mut identity = resolve_identity(&path, None, &name, &id);
        let version = declared_project_rules_version(&identity.project_dir)?;
        if declared.is_some() && version.is_some() && declared != version {
            return Err("Inconsistent simulation rules".into());
        }
        identity.simulation_rules_version = declared
            .or(version)
            .unwrap_or(SimulationRulesVersion::Historical10Hz);
        identity.profile = profile_label_for_doc(&doc).into();
        let next = Self::read(&path)?;
        let store = editor_application::adapters::filesystem::FilesystemProjectStore::new(
            &identity.project_dir,
        )
        .map_err(|e| e.to_string())?;
        let issues = prepare_logic_graphs(&identity.project_dir, &doc);
        if !issues.is_empty() {
            return Err(issues.join(", "));
        }
        editor_model::ports::register_project_store(Arc::new(store));
        world.insert_resource(editor_bevy::preview_runtime::SpriteDiagnostics::default());
        world.insert_resource(editor_bevy::preview_runtime::SpriteImageCache::default());
        let tick = identity.simulation_rules_version.tick_dt();
        world.insert_resource(Time::<Fixed>::from_duration(tick));
        gameplay_runtime::set_world_step_tick_dt(world, tick);
        world.insert_resource(identity);
        campaign::replace_level(world, &doc);

        *self = next;
        println!("studio: opened {}", path.display());
        Ok(())
    }
    fn dispatch(&mut self, world: &mut World, a: Action) -> Result<(), String> {
        let playing = world.resource::<PlayMode>() == &PlayMode::Playing;
        let identity = world.resource::<PlayerIdentity>().clone();
        let path = &identity.scene_path;
        if !matches!(a, Action::Quit) {
            self.confirm_close = false;
        }
        if self.build.is_some() {
            return Err("Building game...".into());
        }
        match a {
            Action::Quit => {
                if self.dirty && !self.confirm_close {
                    if playing {
                        self.dispatch(world, Action::Toggle)?;
                    }
                    self.confirm_close = true;
                    return Err("Unsaved: Ctrl+S or Esc again to discard".into());
                }
                world.write_message(AppExit::Success);
            }
            Action::Toggle => {
                let (doc, _, _, _) = parse_scene_document(self.json.clone(), path)?;
                campaign::replace_level(world, &doc);

                world.insert_resource(PlayerWindowState {
                    paused: playing,
                    ..default()
                });
                if playing {
                    world.insert_resource(PlayMode::Edit);
                    world.resource_mut::<Time<Virtual>>().pause();
                } else {
                    world.insert_resource(PlayMode::Playing);
                    world.resource_mut::<Time<Virtual>>().unpause();
                }
                println!(
                    "studio: {} scene={} tick={} player={:?}",
                    if playing { "Edit" } else { "Play" },
                    identity.scene_id,
                    world.resource::<MatchState>().tick,
                    player_position_in_world(world)
                );
            }
            _ if playing => return Err("F5 to stop before editing".into()),
            Action::Save => self.save(path)?,
            Action::Reload => self.switch(world, path)?,
            Action::Open(path) => self.switch(world, &path)?,
            Action::Scene(step) => {
                let (list, _) = project_scenes(&identity.project_dir)?;
                let idx = list
                    .iter()
                    .position(|p| p.file_name() == path.file_name())
                    .ok_or("Scene outside project")?;
                let next = (idx as i32 + step).rem_euclid(list.len() as i32) as usize;
                self.switch(world, &list[next])?;
            }
            Action::Next => {
                self.selected = (self.selected + 1)
                    % self.json["entities"]
                        .as_array()
                        .map_or(1, |a| a.len().max(1));
            }
            Action::Select(id) => {
                if let Some(idx) = self.json["entities"]
                    .as_array()
                    .and_then(|a| a.iter().position(|e| e["id"] == id))
                {
                    self.selected = idx
                }
            }
            Action::Move(delta) => {
                let original = self.position().ok_or("No transform")?;
                let previous = translation(self.entity()).ok_or("No transform")?.clone();
                self.edit(world, original + delta)?;
                self.history.push((self.selected, previous));
            }
            Action::Undo => {
                if let Some((id, pos)) = self.history.pop() {
                    self.selected = id;
                    let coord = Vec2::new(
                        pos["x"].as_f64().unwrap_or_default() as f32,
                        pos["y"].as_f64().unwrap_or_default() as f32,
                    );
                    self.edit(world, coord)?;
                    if let Some(t) = self.json["entities"][id]["components"]
                        .as_array_mut()
                        .and_then(|cs| cs.iter_mut().find(|c| c["type_id"] == "editor.Transform2D"))
                        .and_then(|c| c.pointer_mut("/values/translation"))
                    {
                        *t = pos;
                    }
                    self.dirty = serde_json::from_slice::<Value>(&self.baseline)
                        .ok()
                        .as_ref()
                        != Some(&self.json);
                    if !self.dirty {
                        self.status = "Restored".into()
                    }
                }
            }
            Action::Build => {
                if self.dirty {
                    return Err("Save before building".into());
                }
                if fs::read(path).map_err(|e| e.to_string())? != self.baseline {
                    return Err("Scene changed on disk. Reload first".into());
                }
                self.status = "Building game...".into();
                self.build = Some(std::thread::spawn(move || {
                    export::export(&identity.project_dir, &identity.scene_path)
                }));
            }
        }
        Ok(())
    }
}

fn apply(world: &mut World) {
    world.resource_scope(|world, mut s: Mut<Studio>| {
        if s.build.as_ref().is_some_and(|b| b.is_finished())
            && let Some(b) = s.build.take()
        {
            s.status = match b.join() {
                Ok(Ok(path)) => format!("Built {path}"),
                Ok(Err(err)) => format!("Build error: {err}"),
                Err(_) => "Build failed".into(),
            };
            println!("studio: {}", s.status);
        }
        if let Some(a) = s.next.take()
            && let Err(e) = s.dispatch(world, a)
        {
            eprintln!("studio: {e}");
            s.status = e;
        }
    });
}

fn write_checked(path: &Path, baseline: &[u8], bytes: &[u8]) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.permissions().readonly() {
        return Err("Not a writable scene file".into());
    }
    let tmp = path.with_extension(format!("{}.studio-tmp", std::process::id()));
    let mut out = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let result = (|| -> Result<(), String> {
        out.set_permissions(meta.permissions())
            .map_err(|e| e.to_string())?;
        out.write_all(bytes)
            .and_then(|_| out.sync_all())
            .map_err(|e| e.to_string())?;
        if fs::read(path).map_err(|e| e.to_string())? != baseline {
            return Err("Scene changed externally. Save cancelled".into());
        }
        fs::rename(&tmp, path).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "studio-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn editor_accepts_project_or_scene_and_rejects_mixed_modes() {
        let parse = |a: &str| {
            cli::parse_cli_args(&a.split_whitespace().map(str::to_string).collect::<Vec<_>>())
        };
        assert!(parse("--editor --project folder").unwrap().unwrap().editor);
        assert!(parse("--editor --scene one.json").unwrap().unwrap().editor);
        assert!(parse("--editor --headless --scene a --inputs J").is_err());
        assert!(parse("--editor --campaign campana.json").is_err());
        assert!(parse("--editor").is_err());
    }
    #[test]
    fn entry_uses_active_scene_and_rejects_traversal() {
        let dir = scratch("entry");
        let p = dir.join("project.json");
        fs::write(&p, r#"{"scenes":["a","b"],"active_scene":"b"}"#).unwrap();
        assert_eq!(entry(&dir).unwrap(), dir.join("scenes/b.scene.json"));
        fs::write(&p, r#"{"scenes":["../x"]}"#).unwrap();
        assert!(entry(&dir).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn checked_save_does_not_replace_a_concurrent_edit() {
        let dir = scratch("conflict");
        let p = dir.join("test.scene.json");
        fs::write(&p, b"first").unwrap();
        write_checked(&p, b"first", b"second").unwrap();
        assert!(write_checked(&p, b"first", b"third").is_err());
        assert_eq!(fs::read(&p).unwrap(), b"second");
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn edit_undo_and_save_preserve_unknown_fields_and_integer_values() {
        let dir = scratch("undo");
        let path = dir.join("test.scene.json");
        let original = json!({"name":"Room","version":"0.1","custom":[1,2],"entities":[{"name":"Object","id":"obj","components":[{"type_id":"editor.Transform2D","values":{"translation":{"x":2,"y":3,"custom":99}}}]}]});
        fs::write(&path, original.to_string()).unwrap();
        let mut state = Studio::read(&path).unwrap();
        let mut world = World::new();
        world.insert_resource(PlayMode::Edit);
        world.insert_resource(resolve_identity(&path, Some(&dir), "Room", "test"));
        let id = world
            .spawn((SceneStableId("obj".into()), Transform::from_xyz(2., 3., 1.)))
            .id();
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        assert!(state.dirty);
        assert_eq!(
            world.get::<Transform>(id).unwrap().translation,
            Vec3::new(3., 3., 1.)
        );
        assert!(state.dispatch(&mut world, Action::Reload).is_err());
        state.dispatch(&mut world, Action::Undo).unwrap();
        assert!(!state.dirty);
        assert_eq!(state.json, original);
        state.dispatch(&mut world, Action::Move(Vec2::Y)).unwrap();
        state.dispatch(&mut world, Action::Save).unwrap();
        let persisted = Studio::read(&path).unwrap();
        assert_eq!(persisted.position(), Some(Vec2::new(2., 4.)));
        assert_eq!(persisted.json["custom"], original["custom"]);
        assert_eq!(translation(persisted.entity()).unwrap()["custom"], 99);
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn invalid_components_return_error_and_legacy_id_defaults_to_stem() {
        let p = Path::new("one.json");
        let (_, id, _, _) = parse_scene_document(json!({"entities":[]}), p).unwrap();
        assert_eq!(id, "one");
        assert!(
            parse_scene_document(
                json!({"entities":[{"id":"a","name":"A","components":[false]}]}),
                p
            )
            .is_err()
        );
    }
}
