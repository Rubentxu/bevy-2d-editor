//! Ejemplo aislado para crates/examples-bevy-harness/examples/studio_bsn.rs.
//! Solo escribe dentro de un directorio temporal nuevo. No interpreta Rust del usuario.
use bevy::{
    app::TaskPoolPlugin,
    asset::AssetPlugin,
    prelude::*,
    scene::{Ready, ScenePlugin},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};

struct Project(PathBuf);
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn main() {
    let cli = std::env::args_os()
        .nth(1)
        .expect("Indica el binario editor-scene-cli de confianza");
    let dir = std::env::temp_dir().join(format!("studio-bsn-{}", std::process::id()));
    fs::create_dir(&dir).expect("Se necesita una carpeta nueva");
    let project = Project(dir);
    let path = "scenes/probe.scene.json";
    let call = |op: &str, args: &[&str], code: i32| {
        let mut cmd = Command::new(&cli);
        cmd.arg(op);
        if op != "capabilities" {
            cmd.arg("--project-dir")
                .arg(&project.0)
                .args(["--path", path]);
        }
        let out = cmd.args(args).output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(code),
            "{op}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let data = if out.stdout.is_empty() {
            out.stderr
        } else {
            out.stdout
        };
        serde_json::from_slice::<Value>(&data).unwrap()
    };
    let catalog = call("capabilities", &[], 0);
    let caps = catalog["capabilities"].as_array().unwrap();
    let op = caps
        .iter()
        .find(|x| x["id"] == "rig.set_ik_target")
        .unwrap();
    assert_eq!(op["status"], "available");
    assert_eq!(op["effect"], "external-write");
    call("create", &["--scene-id", "probe"], 0);
    let base = call(
        "rig-create",
        &[
            "--slug",
            "biped",
            "--size",
            "180",
            "--expected-revision",
            "",
        ],
        0,
    );
    let rev = base["rig_revision"].as_str().unwrap();
    let solve = |x, y, r, code| {
        call(
            "rig-set-ik-target",
            &["--x", x, "--y", y, "--expected-revision", r],
            code,
        )
    };
    let far = solve("-15", "70", rev, 0);
    assert_eq!(far["ok"], true);
    assert_eq!(far["ik"]["status"], "UnreachableTooFar");
    assert_ne!(far["rig_revision"], base["rig_revision"]);
    let before = fs::read(project.0.join(path)).unwrap();
    let stale = solve("-35", "93", rev, 4);
    assert_eq!(stale["error"]["code"], "revision_conflict");
    assert_eq!(before, fs::read(project.0.join(path)).unwrap());
    let hit = solve("-35", "93", far["rig_revision"].as_str().unwrap(), 0);
    assert_eq!(hit["ik"]["status"], "Reached");
    assert!(hit["ik"]["error"].as_f64().unwrap() < 0.001);
    let summary = call("rig-get", &[], 0);
    assert_eq!(summary["rig"]["rig_revision"], hit["rig_revision"]);
    let source = summary["rig"]["selected_instance"]
        .as_str()
        .unwrap()
        .to_owned();
    let reached = |v: &Value| {
        Vec2::new(
            v["ik"]["achieved_x"].as_f64().unwrap() as f32,
            v["ik"]["achieved_y"].as_f64().unwrap() as f32,
        )
    };
    let mut app = App::new();
    app.add_plugins((
        TaskPoolPlugin::default(),
        AssetPlugin::default(),
        ScenePlugin,
    ));
    app.init_resource::<Seen>()
        .add_observer(|ev: On<Ready>, mut seen: ResMut<Seen>| {
            seen.0.push(ev.entity);
        });
    let world = app.world_mut();
    for (tag, obs, equipped) in [("before", &far, false), ("after", &hit, true)] {
        let id = format!("{source}/{tag}");
        let xy = reached(obs);
        world
            .spawn_scene(bsn! {
                @actor(id,xy)
                Kit { equipped: equipped }
            })
            .expect("Immediate BSN spawn failed");
    }
    world.flush();
    let seen = world.resource::<Seen>().0.clone();
    let mut actors = world.query::<(Entity, &Source, &Kit, &Children)>();
    let mut checked = vec![];
    for (entity, id, kit, children) in actors.iter(world) {
        assert!(seen.contains(&entity));
        assert_eq!(kit.layer, 7, "El parche parcial perdió el valor heredado");
        let after = id.0 == format!("{source}/after");
        assert_eq!(kit.equipped, after);
        assert_eq!(children.len(), 1);
        let hand = children[0];
        assert!(seen.contains(&hand));
        assert_eq!(world.get::<ChildOf>(hand).unwrap().parent(), entity);
        assert_eq!(world.get::<Name>(hand).unwrap().as_str(), "hand_left");
        let pos = world.get::<Transform>(hand).unwrap().translation.truncate();
        assert_eq!(pos, reached(if after { &hit } else { &far }));
        checked.push(id.0.clone());
    }
    checked.sort();
    assert_eq!(
        checked,
        [format!("{source}/after"), format!("{source}/before")]
    );
    println!(
        "{}",
        json!({"capabilities_seen":caps.len(),"operation":op["id"],"first":far["ik"],"stale":stale["error"]["code"],"stale_unchanged":true,"retry":hit["ik"],"revision":hit["rig_revision"],"bsn":{"instances":checked,"ready":seen.len(),"layer":7,"anchor":"hand_left"},"render":"NOT_RUN"})
    );
}

#[derive(Resource, Default)]
struct Seen(Vec<Entity>);
#[derive(Component, Default, Clone)]
struct Source(String);
#[derive(Component, Default, Clone)]
struct Kit {
    layer: u32,
    equipped: bool,
}

fn actor(id: String, xy: Vec2) -> impl Scene {
    bsn! {
      Source(id)
      Kit {layer:7,equipped:false}
      Children [
         #hand_left Transform {translation:{xy.extend(0.)}}
      ]
    }
}
