//! Motion Doctor checks over C08 bone clips sampled through C04
//! FK: loop seam, event integrity, joint limits (C10/C11), and
//! foot contacts/sliding/penetration against the declared C11
//! terrain. Every quantitative finding carries the sampled value
//! and the declared threshold from [`DoctorConfig`].

use std::collections::{BTreeMap, BTreeSet};

use editor_model::bone_clip::{BoneClip, LoopMode};
use editor_model::rig::{BoneRoleKind, Skeleton, evaluate_fk};
use editor_model::rig_ik::JointLimit;
use editor_model::rig_motion::{FootContact, Terrain, foot_contacts, pose_limit_violations};
use editor_model::rig_studio::RigStudioState;

use super::{
    ArtifactKind, ArtifactRef, DoctorCategory, DoctorConfig, Finding, Measurement,
    is_snake_case_name,
};

fn wrap_angle(delta: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    (delta + std::f32::consts::PI).rem_euclid(tau) - std::f32::consts::PI
}

fn clip_artifact(clip: &BoneClip) -> ArtifactRef {
    ArtifactRef::new(ArtifactKind::Clip, clip.name.clone())
}

/// Run all motion checks over a rig studio aggregate.
pub fn check_rig_studio(
    rig: &RigStudioState,
    config: &DoctorConfig,
    measured: &mut Vec<Finding>,
    judgment: &mut Vec<Finding>,
) {
    // TASK-258: canonical reads — the selected instance's
    // clips/pose over its definition's skeleton/limits.
    let Some((def, inst)) = rig.selected_pair() else {
        return;
    };
    let skeleton = &def.skeleton;
    check_clip_references(rig, measured);
    for clip in &inst.clips {
        check_clip(
            skeleton,
            &def.joint_limits,
            clip,
            config,
            measured,
            judgment,
        );
    }
    // Current studio pose: joints + penetration (no motion, so no
    // sliding measurement is meaningful here).
    if !def.joint_limits.is_empty() {
        if let Ok(violations) = pose_limit_violations(skeleton, &inst.pose, &def.joint_limits) {
            for violation in violations {
                push_joint_violation(
                    measured,
                    &violation.bone,
                    violation.rotation_rel_rad,
                    &violation.limit,
                    "studio current pose",
                    None,
                );
            }
        }
    }
    if let Some(terrain) = effective_terrain(skeleton, config) {
        if let Ok(contacts) =
            foot_contacts(skeleton, &inst.pose, &terrain, config.contact_tolerance)
        {
            push_penetration(measured, &contacts, config, "studio current pose");
        }
    }
}

/// Dangling clip tracks only (TASK-787): every clip track whose
/// bone is absent from the selected skeleton, as a measured
/// `DanglingReference` finding whose related ref is the missing
/// bone. Factored out of [`check_rig_studio`] so the scoped
/// reference-integrity revalidation can run it without sampling.
pub fn check_clip_references(rig: &RigStudioState, measured: &mut Vec<Finding>) {
    let Some((def, inst)) = rig.selected_pair() else {
        return;
    };
    let bone_ids: BTreeSet<&str> = def
        .skeleton
        .bones
        .iter()
        .map(|b| b.id.as_str())
        .collect();
    for clip in &inst.clips {
        for track in &clip.tracks {
            if !bone_ids.contains(track.bone.as_str()) {
                measured.push(
                    Finding::measured(
                        DoctorCategory::DanglingReference,
                        clip_artifact(clip),
                        Some(Measurement {
                            value: 1.0,
                            unit: "missing_refs".to_string(),
                            threshold: Some(0.0),
                        }),
                        format!(
                            "clip '{}' track bone '{bone}' scanned against skeleton bones",
                            clip.name,
                            bone = track.bone
                        ),
                        "clip track references a bone that does not exist in the skeleton",
                    )
                    .with_subkey(track.bone.as_str())
                    .with_related(vec![ArtifactRef::new(
                        ArtifactKind::Bone,
                        track.bone.as_str(),
                    )]),
                );
            }
        }
    }
}

/// Effective terrain: declared, or flat at the feet's rest height
/// (the same derivation the C12 walk bake uses).
fn effective_terrain(skeleton: &Skeleton, config: &DoctorConfig) -> Option<Terrain> {
    if let Some(terrain) = &config.terrain {
        return Some(terrain.clone());
    }
    let world = evaluate_fk(skeleton, None).ok()?;
    let mut min_y: Option<f32> = None;
    for bone in &skeleton.bones {
        if bone.role == BoneRoleKind::Foot || bone.role == BoneRoleKind::Paw {
            if let Some(affine) = world.get(&bone.id) {
                min_y = Some(min_y.map_or(affine.f, |m: f32| m.min(affine.f)));
            }
        }
    }
    min_y.map(Terrain::flat)
}

fn push_joint_violation(
    measured: &mut Vec<Finding>,
    bone: &editor_model::ids::StableId,
    rel_rad: f32,
    limit: &JointLimit,
    evidence_prefix: &str,
    sample_time_ms: Option<f32>,
) {
    let excess = match (limit.min_rel_rad, limit.max_rel_rad) {
        (Some(lo), Some(hi)) => {
            if rel_rad > hi {
                rel_rad - hi
            } else if rel_rad < lo {
                lo - rel_rad
            } else {
                0.0
            }
        }
        (Some(lo), None) => (lo - rel_rad).max(0.0),
        (None, Some(hi)) => (rel_rad - hi).max(0.0),
        (None, None) => 0.0,
    };
    let when = sample_time_ms
        .map(|t| format!(" at sample t={t} ms"))
        .unwrap_or_default();
    measured.push(
        Finding::measured(
            DoctorCategory::JointLimitViolation,
            ArtifactRef::new(ArtifactKind::Bone, bone.as_str()),
            Some(Measurement {
                value: f64::from(excess),
                unit: "rad_beyond_limit".to_string(),
                threshold: Some(0.0),
            }),
            format!(
                "{evidence_prefix}{when}: relative rotation {rel_rad} rad vs declared limit [{:?}, {:?}] rad",
                limit.min_rel_rad, limit.max_rel_rad
            ),
            "sampled pose exceeds the declared joint limit",
        )
        .with_subkey(evidence_prefix),
    );
}

fn push_penetration(
    measured: &mut Vec<Finding>,
    contacts: &[FootContact],
    config: &DoctorConfig,
    evidence_prefix: &str,
) {
    for contact in contacts {
        if contact.error < -config.penetration_tolerance {
            measured.push(Finding::measured(
                DoctorCategory::ContactPenetration,
                ArtifactRef::new(ArtifactKind::Bone, contact.foot.as_str()),
                Some(Measurement {
                    value: f64::from(contact.error),
                    unit: "units_below_terrain".to_string(),
                    threshold: Some(f64::from(-config.penetration_tolerance)),
                }),
                format!(
                    "{evidence_prefix}: foot '{}' world ({}, {}) vs terrain height {} (error {} units)",
                    contact.foot,
                    contact.position.x,
                    contact.position.y,
                    contact.terrain_height,
                    contact.error
                ),
                "foot penetrates the declared terrain beyond the penetration tolerance",
            ));
        }
    }
}

/// All checks for one clip. Public so callers can diagnose a
/// standalone C08 clip against a skeleton without a document.
pub fn check_clip(
    skeleton: &Skeleton,
    limits: &BTreeMap<editor_model::ids::StableId, JointLimit>,
    clip: &BoneClip,
    config: &DoctorConfig,
    measured: &mut Vec<Finding>,
    judgment: &mut Vec<Finding>,
) {
    let artifact = clip_artifact(clip);
    if !is_snake_case_name(&clip.name) {
        judgment.push(Finding::judgment(
            DoctorCategory::NamingStyle,
            artifact.clone(),
            None,
            format!(
                "clip name '{}' inspected against declared snake_case style",
                clip.name
            ),
            "clip name does not follow the declared snake_case naming style",
        ));
    }
    // Structural validity (C08 seam) — direct field scans below
    // still run, so event/seam evidence survives an invalid clip.
    if let Err(error) = clip.validate() {
        measured.push(Finding::measured(
            DoctorCategory::ClipInvalid,
            artifact.clone(),
            Some(Measurement {
                value: 1.0,
                unit: "invalid_clips".to_string(),
                threshold: Some(0.0),
            }),
            format!(
                "BoneClip::validate() rejected clip '{}': {error}",
                clip.name
            ),
            "bone clip fails C08 structural validation",
        ));
    }
    check_events(clip, &artifact, measured);
    check_seam(clip, config, measured);
    check_key_density(clip, config, judgment);
    check_samples(skeleton, limits, clip, config, measured);
}

fn check_events(clip: &BoneClip, artifact: &ArtifactRef, measured: &mut Vec<Finding>) {
    let cyclic = clip.loop_mode != LoopMode::Once;
    let in_range = |t: f32| {
        t.is_finite()
            && t >= 0.0
            && (if cyclic {
                t < clip.duration_ms
            } else {
                t <= clip.duration_ms
            })
    };
    let mut name_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for marker in &clip.markers {
        *name_counts.entry(marker.name.as_str()).or_default() += 1;
        if !in_range(marker.time_ms) {
            measured.push(event_finding(
                artifact,
                format!("marker:{}", marker.name),
                f64::from(marker.time_ms),
                "ms",
                Some(f64::from(clip.duration_ms)),
                format!(
                    "marker '{}' time {} ms is outside the valid range for a {:?} clip of duration {} ms",
                    marker.name, marker.time_ms, clip.loop_mode, clip.duration_ms
                ),
            ));
        }
    }
    for event in &clip.events {
        *name_counts.entry(event.name.as_str()).or_default() += 1;
        if !in_range(event.time_ms) {
            measured.push(event_finding(
                artifact,
                format!("event:{}", event.name),
                f64::from(event.time_ms),
                "ms",
                Some(f64::from(clip.duration_ms)),
                format!(
                    "event '{}' time {} ms is outside the valid range for a {:?} clip of duration {} ms",
                    event.name, event.time_ms, clip.loop_mode, clip.duration_ms
                ),
            ));
        }
    }
    for (name, count) in &name_counts {
        if *count > 1 {
            measured.push(event_finding(
                artifact,
                format!("duplicate:{name}"),
                *count as f64,
                "entries",
                Some(1.0),
                format!(
                    "name '{name}' is declared {count} times across markers/events (names must be unique)"
                ),
            ));
        }
    }
    // Authored order must be chronological within each list.
    let order_check = |times: Vec<(String, f32)>, kind: &str, measured: &mut Vec<Finding>| {
        for pair in times.windows(2) {
            let (prev_name, prev_t) = &pair[0];
            let (name, t) = &pair[1];
            if *t < *prev_t {
                measured.push(event_finding(
                    artifact,
                    format!("order:{kind}:{name}"),
                    f64::from(*t),
                    "ms",
                    Some(f64::from(*prev_t)),
                    format!(
                        "{kind} '{name}' at {t} ms follows '{prev_name}' at {prev_t} ms (authored order is not chronological)"
                    ),
                ));
            }
        }
    };
    order_check(
        clip.events
            .iter()
            .map(|e| (e.name.clone(), e.time_ms))
            .collect(),
        "event",
        measured,
    );
    order_check(
        clip.markers
            .iter()
            .map(|m| (m.name.clone(), m.time_ms))
            .collect(),
        "marker",
        measured,
    );
}

fn event_finding(
    artifact: &ArtifactRef,
    subkey: String,
    value: f64,
    unit: &str,
    threshold: Option<f64>,
    message: String,
) -> Finding {
    Finding::measured(
        DoctorCategory::ClipEvents,
        artifact.clone(),
        Some(Measurement {
            value,
            unit: unit.to_string(),
            threshold,
        }),
        format!("clip event/marker fields scanned directly (subkey {subkey})"),
        message,
    )
    .with_subkey(subkey)
}

fn check_seam(clip: &BoneClip, config: &DoctorConfig, measured: &mut Vec<Finding>) {
    // Only Loop declares wrap continuity. Once/PingPong clips are
    // measured-and-known-discontinuous by declaration: a delta
    // there is content, not a defect.
    if clip.loop_mode != LoopMode::Loop {
        return;
    }
    for track in &clip.tracks {
        let bone = ArtifactRef::new(ArtifactKind::Bone, track.bone.as_str());
        if let (Some(first), Some(last)) = (track.rotation.first(), track.rotation.last()) {
            if track.rotation.len() > 1 {
                let delta = wrap_angle(last.rotation_rad - first.rotation_rad).abs();
                if delta > config.seam_tolerance {
                    measured.push(
                        Finding::measured(
                            DoctorCategory::LoopSeam,
                            bone.clone(),
                            Some(Measurement {
                                value: f64::from(delta),
                                unit: "rad".to_string(),
                                threshold: Some(f64::from(config.seam_tolerance)),
                            }),
                            format!(
                                "clip '{}' loop seam rotation: first key {} rad at {} ms vs last key {} rad at {} ms (wrapped delta measured)",
                                clip.name, first.rotation_rad, first.time_ms, last.rotation_rad, last.time_ms
                            ),
                            "looping clip rotation is discontinuous at the seam",
                        )
                        .with_subkey(format!("{}:rotation", clip.name))
                        .with_related(vec![clip_artifact(clip)]),
                    );
                }
            }
        }
        if let (Some(first), Some(last)) = (track.translation.first(), track.translation.last()) {
            if track.translation.len() > 1 {
                let dx = last.translation.x - first.translation.x;
                let dy = last.translation.y - first.translation.y;
                let delta = (dx * dx + dy * dy).sqrt();
                if delta > config.seam_tolerance {
                    measured.push(
                        Finding::measured(
                            DoctorCategory::LoopSeam,
                            bone.clone(),
                            Some(Measurement {
                                value: f64::from(delta),
                                unit: "units".to_string(),
                                threshold: Some(f64::from(config.seam_tolerance)),
                            }),
                            format!(
                                "clip '{}' loop seam translation: first key ({}, {}) at {} ms vs last key ({}, {}) at {} ms (distance measured)",
                                clip.name,
                                first.translation.x,
                                first.translation.y,
                                first.time_ms,
                                last.translation.x,
                                last.translation.y,
                                last.time_ms
                            ),
                            "looping clip translation is discontinuous at the seam",
                        )
                        .with_subkey(format!("{}:translation", clip.name))
                        .with_related(vec![clip_artifact(clip)]),
                    );
                }
            }
        }
        if let (Some(first), Some(last)) = (track.scale.first(), track.scale.last()) {
            if track.scale.len() > 1 {
                let dx = last.scale.x - first.scale.x;
                let dy = last.scale.y - first.scale.y;
                let delta = (dx * dx + dy * dy).sqrt();
                if delta > config.seam_tolerance {
                    measured.push(
                        Finding::measured(
                            DoctorCategory::LoopSeam,
                            bone.clone(),
                            Some(Measurement {
                                value: f64::from(delta),
                                unit: "scale_units".to_string(),
                                threshold: Some(f64::from(config.seam_tolerance)),
                            }),
                            format!(
                                "clip '{}' loop seam scale: first key ({}, {}) vs last key ({}, {}) (distance measured)",
                                clip.name, first.scale.x, first.scale.y, last.scale.x, last.scale.y
                            ),
                            "looping clip scale is discontinuous at the seam",
                        )
                        .with_subkey(format!("{}:scale", clip.name))
                        .with_related(vec![clip_artifact(clip)]),
                    );
                }
            }
        }
    }
}

fn check_key_density(clip: &BoneClip, config: &DoctorConfig, judgment: &mut Vec<Finding>) {
    if !clip.duration_ms.is_finite() || clip.duration_ms <= 0.0 {
        return;
    }
    let duration_s = clip.duration_ms / 1000.0;
    for track in &clip.tracks {
        let keys = track.rotation.len() + track.translation.len() + track.scale.len();
        let density = keys as f32 / duration_s;
        if density > config.key_density_judgment_per_sec {
            judgment.push(
                Finding::judgment(
                    DoctorCategory::KeyDensity,
                    ArtifactRef::new(ArtifactKind::Bone, track.bone.as_str()),
                    Some(Measurement {
                        value: f64::from(density),
                        unit: "keys_per_sec".to_string(),
                        threshold: Some(f64::from(config.key_density_judgment_per_sec)),
                    }),
                    format!(
                        "clip '{}' track for bone '{}' carries {keys} keys over {duration_s} s",
                        clip.name, track.bone
                    ),
                    "key density exceeds the declared style threshold (advisory)",
                )
                .with_subkey(clip.name.clone()),
            );
        }
    }
}

/// Sample the clip across its duration and measure joint-limit
/// violations, foot penetration and in-support sliding. Invalid
/// clips sample to errors and are skipped here (the ClipInvalid
/// finding already carries them).
fn check_samples(
    skeleton: &Skeleton,
    limits: &BTreeMap<editor_model::ids::StableId, JointLimit>,
    clip: &BoneClip,
    config: &DoctorConfig,
    measured: &mut Vec<Finding>,
) {
    if !clip.duration_ms.is_finite() || clip.duration_ms <= 0.0 {
        return;
    }
    let n = config.samples_per_clip.max(2);
    let times: Vec<f32> = (0..n)
        .map(|i| {
            if clip.loop_mode == LoopMode::Loop {
                clip.duration_ms * (i as f32 / n as f32)
            } else {
                clip.duration_ms * (i as f32 / (n - 1) as f32)
            }
        })
        .collect();
    // Joint limits: worst excess per bone across samples.
    if !limits.is_empty() {
        let mut worst: BTreeMap<editor_model::ids::StableId, (f32, f32, JointLimit, f32)> =
            BTreeMap::new();
        for &t in &times {
            let Ok(pose) = clip.sample(t) else { continue };
            let Ok(violations) = pose_limit_violations(skeleton, &pose, limits) else {
                continue;
            };
            for v in violations {
                let excess = match (v.limit.min_rel_rad, v.limit.max_rel_rad) {
                    (Some(lo), Some(hi)) => {
                        if v.rotation_rel_rad > hi {
                            v.rotation_rel_rad - hi
                        } else {
                            lo - v.rotation_rel_rad
                        }
                    }
                    (Some(lo), None) => (lo - v.rotation_rel_rad).max(0.0),
                    (None, Some(hi)) => (v.rotation_rel_rad - hi).max(0.0),
                    (None, None) => 0.0,
                };
                let entry =
                    worst
                        .entry(v.bone.clone())
                        .or_insert((0.0, v.rotation_rel_rad, v.limit, t));
                if excess > entry.0 {
                    *entry = (excess, v.rotation_rel_rad, v.limit, t);
                }
            }
        }
        for (bone, (excess, rel, limit, t)) in worst {
            if excess > 0.0 {
                measured.push(
                    Finding::measured(
                        DoctorCategory::JointLimitViolation,
                        ArtifactRef::new(ArtifactKind::Bone, bone.as_str()),
                        Some(Measurement {
                            value: f64::from(excess),
                            unit: "rad_beyond_limit".to_string(),
                            threshold: Some(0.0),
                        }),
                        format!(
                            "clip '{}' sampled {} times; worst relative rotation {rel} rad at t={t} ms vs declared limit [{:?}, {:?}] rad",
                            clip.name, n, limit.min_rel_rad, limit.max_rel_rad
                        ),
                        "sampled clip poses exceed the declared joint limit",
                    )
                    .with_subkey(clip.name.clone())
                    .with_related(vec![clip_artifact(clip)]),
                );
            }
        }
    }
    // Contacts: penetration (worst per foot) and sliding.
    //
    // Sliding semantics (declared): a foot counts as *supported*
    // only after dwelling in the contact band for ≥2 consecutive
    // sampled intervals (a swing foot transiting the band for one
    // sample is not support). During sustained support, slip is
    // measured two ways and the worst is reported:
    // - forward scuff: foot horizontal velocity relative to the
    //   root, in the facing direction (the plant mechanic itself
    //   moves the foot backward relative to the root — C11
    //   in-place gait bakes exactly that treadmill stance, and it
    //   is authored content, not a defect);
    // - world glide: foot world horizontal speed while the root
    //   itself translates faster than the threshold (rigid-leg
    //   locomotion that never plants).
    let Some(terrain) = effective_terrain(skeleton, config) else {
        return;
    };
    let root_bone = skeleton
        .bones
        .iter()
        .find(|b| b.parent.is_none())
        .map(|b| b.id.clone());
    let mut min_error: BTreeMap<editor_model::ids::StableId, (f32, f32)> = BTreeMap::new();
    // foot -> (worst slip speed, sample time, branch label)
    let mut max_slip: BTreeMap<editor_model::ids::StableId, (f32, f32, &'static str)> =
        BTreeMap::new();
    let mut support_run: BTreeMap<editor_model::ids::StableId, usize> = BTreeMap::new();
    let mut prev: Option<(f32, Vec<FootContact>, f32)> = None;
    let mut first_root_x: Option<f32> = None;
    for &t in &times {
        let Ok(pose) = clip.sample(t) else { continue };
        let Ok(contacts) = foot_contacts(skeleton, &pose, &terrain, config.contact_tolerance)
        else {
            continue;
        };
        let root_x = match (&root_bone, evaluate_fk(skeleton, Some(&pose))) {
            (Some(root), Ok(world)) => world.get(root).map(|a| a.e).unwrap_or(0.0),
            _ => 0.0,
        };
        if first_root_x.is_none() {
            first_root_x = Some(root_x);
        }
        for contact in &contacts {
            let entry = min_error
                .entry(contact.foot.clone())
                .or_insert((contact.error, t));
            if contact.error < entry.0 {
                *entry = (contact.error, t);
            }
        }
        // Facing: sign of overall root travel, default +x.
        let facing = match (first_root_x, Some(root_x)) {
            (Some(first), _) if root_x - first < -1e-4 => -1.0f32,
            _ => 1.0f32,
        };
        if let Some((prev_t, prev_contacts, prev_root_x)) = &prev {
            let dt_s = (t - prev_t) / 1000.0;
            if dt_s > 0.0 {
                let root_vx = (root_x - prev_root_x) / dt_s;
                for contact in &contacts {
                    let supported_before = prev_contacts
                        .iter()
                        .find(|c| c.foot == contact.foot)
                        .is_some_and(|c| c.in_contact);
                    if contact.in_contact && supported_before {
                        *support_run.entry(contact.foot.clone()).or_default() += 1;
                        let before = prev_contacts
                            .iter()
                            .find(|c| c.foot == contact.foot)
                            .expect("checked above");
                        let run = support_run[&contact.foot];
                        if run >= 2 {
                            let world_vx = (contact.position.x - before.position.x) / dt_s;
                            let rel_vx = world_vx - root_vx;
                            let forward_scuff = rel_vx * facing;
                            let world_glide =
                                if root_vx.abs() > config.sliding_threshold_units_per_sec {
                                    world_vx.abs()
                                } else {
                                    0.0
                                };
                            let (slip, branch) = if world_glide >= forward_scuff {
                                (world_glide, "world_glide")
                            } else {
                                (forward_scuff, "forward_scuff")
                            };
                            let entry = max_slip
                                .entry(contact.foot.clone())
                                .or_insert((slip, t, branch));
                            if slip > entry.0 {
                                *entry = (slip, t, branch);
                            }
                        }
                    } else {
                        support_run.insert(contact.foot.clone(), 0);
                    }
                }
            }
        }
        prev = Some((t, contacts, root_x));
    }
    for (foot, (error, t)) in &min_error {
        if *error < -config.penetration_tolerance {
            measured.push(
                Finding::measured(
                    DoctorCategory::ContactPenetration,
                    ArtifactRef::new(ArtifactKind::Bone, foot.as_str()),
                    Some(Measurement {
                        value: f64::from(*error),
                        unit: "units_below_terrain".to_string(),
                        threshold: Some(f64::from(-config.penetration_tolerance)),
                    }),
                    format!(
                        "clip '{}' sampled; worst foot error {error} units at t={t} ms (terrain {:?}, contact tolerance {})",
                        clip.name, terrain, config.contact_tolerance
                    ),
                    "foot penetrates the declared terrain beyond the penetration tolerance",
                )
                .with_subkey(clip.name.clone())
                .with_related(vec![clip_artifact(clip)]),
            );
        }
    }
    for (foot, (speed, t, branch)) in &max_slip {
        if *speed > config.sliding_threshold_units_per_sec {
            measured.push(
                Finding::measured(
                    DoctorCategory::ContactSliding,
                    ArtifactRef::new(ArtifactKind::Bone, foot.as_str()),
                    Some(Measurement {
                        value: f64::from(*speed),
                        unit: "units_per_sec".to_string(),
                        threshold: Some(f64::from(config.sliding_threshold_units_per_sec)),
                    }),
                    format!(
                        "clip '{}' sampled; foot dwell-supported (|error| <= {}) with worst {branch} slip speed {speed} units/s ending at t={t} ms",
                        clip.name, config.contact_tolerance
                    ),
                    "foot in sustained support slips (forward scuff or uncompensated world glide) above the declared threshold",
                )
                .with_subkey(clip.name.clone())
                .with_related(vec![clip_artifact(clip)]),
            );
        }
    }
}
