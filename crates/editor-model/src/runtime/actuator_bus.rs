//! Actuator output bus — pure (no Bevy, no WASM) types.
//!
//! Actuator nodes produce outputs (field=value pairs) that need to be applied
//! back to Bevy entity components. The pure ActuatorBus lives here in
//! editor-model so EditorSession can own it without depending on editor-bevy.
//!
//! TASK-724: typed interpretation layer over the unchanged wire type.
//! `ActuatorOutput { entity_bits, field: String, value: PortValue }` stays
//! the serialized/delivered shape (backwards compatible); above it,
//! `ActuatorIntent` names each known actuation as a typed variant and
//! `ActuatorIntent::from_output` / `to_output` are the wire adapters.
//! Unknown fields survive as [`ActuatorIntent::Extension`] (validated:
//! non-empty field name) instead of being dropped or misrouted.
//!
//! Trigger matrix (TASK-724 AC2, characterized before consolidating the
//! producer gates in `logic_evaluator`): the first evaluator output is
//! interpreted by [`Trigger::from_first`] for every actuator except
//! `actuator.emit_signal`, which uses the historically distinct
//! [`Trigger::from_first_signal`]:
//!
//! | first output        | `from_first` (standard) | `from_first_signal` (emit_signal) |
//! |---------------------|-------------------------|-----------------------------------|
//! | `Action(non-empty)` | fired                   | fired                             |
//! | `Action("")`        | not fired               | not fired                         |
//! | `Bool(true)`        | fired (`"always"`)      | **not fired (distinct legacy)**   |
//! | `Bool(false)`       | not fired               | not fired                         |
//! | other / missing     | not fired               | not fired                         |
//!
//! `emit_signal` is distinct because its payload is the signal *name*
//! carried by an `Action`; a `Bool(true)` from `sensor.always` carries
//! no action name, so it never emitted a signal. The standard gate
//! treats `Bool(true)` as fired (`sensor.always` chains rely on it for
//! impulse/health/animation/translate). `actuator.set_velocity` is a
//! further documented exception at the producer: it submits its axis
//! on *every* evaluation — the signed speed while fired, `0.0` when
//! not — so the release edge stops movement.

use super::port_value::PortValue;
use serde::{Deserialize, Serialize};
use std::fmt;

/// The output produced by an actuator node evaluation.
///
/// Wire type (unchanged by TASK-724): `field` is the target field name
/// and `value` its typed payload. Interpret it through
/// [`ActuatorIntent::from_output`] instead of matching `field` strings
/// at each consumer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActuatorOutput {
    /// Bevy Entity encoded as u64 bits (from Entity::to_bits()).
    pub entity_bits: u64,
    /// The field name on the target component to write.
    pub field: String,
    /// The typed value to write to the field.
    pub value: PortValue,
}

/// Internal bus queue for actuator outputs.
#[derive(Debug, Clone, Default)]
pub struct ActuatorBus {
    pending: Vec<ActuatorOutput>,
}

impl ActuatorBus {
    /// Construct a new empty actuator output bus.
    pub fn new() -> Self {
        Self {
            pending: Vec::new(),
        }
    }

    /// Push one actuator output onto the pending queue.
    pub fn submit(&mut self, output: ActuatorOutput) {
        self.pending.push(output);
    }

    /// Drain all pending outputs and return them.
    pub fn drain(&mut self) -> Vec<ActuatorOutput> {
        std::mem::take(&mut self.pending)
    }
}

/// Why an [`ActuatorIntent`] could not be built from a wire output or
/// validated at construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActuatorIntentError {
    /// A signal id was empty or whitespace-only.
    EmptySignalId,
    /// An animation intent carried no usable clip name.
    EmptyClipName,
    /// An extension intent carried an empty or whitespace-only field.
    EmptyField,
    /// A known field carried a value shape its consumer never accepted.
    WrongValueType {
        /// The wire field name that was rejected.
        field: String,
        /// Human-readable accepted shapes (e.g. `"Float"`).
        expected: &'static str,
    },
}

impl fmt::Display for ActuatorIntentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySignalId => write!(f, "signal id must not be empty"),
            Self::EmptyClipName => write!(f, "animation clip name must not be empty"),
            Self::EmptyField => write!(f, "actuator field name must not be empty"),
            Self::WrongValueType { field, expected } => {
                write!(f, "actuator field '{field}' expects {expected} value")
            }
        }
    }
}

impl std::error::Error for ActuatorIntentError {}

/// Typed identifier of a signal emitted by `actuator.emit_signal`.
///
/// Validated at construction: empty or whitespace-only ids are
/// rejected (the legacy producer submitted them verbatim as an empty
/// wire field; the typed producer submits nothing for them). The id
/// is stored verbatim otherwise, and serializes as a plain string, so
/// the wire shape is unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SignalId(String);

impl SignalId {
    /// Validate and wrap a raw signal id.
    pub fn new(raw: impl Into<String>) -> Result<Self, ActuatorIntentError> {
        let raw = raw.into();
        if raw.trim().is_empty() {
            Err(ActuatorIntentError::EmptySignalId)
        } else {
            Ok(Self(raw))
        }
    }

    /// The signal id as stored (verbatim, never trimmed).
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Consume the id back into its raw string.
    pub fn into_string(self) -> String {
        self.0
    }
}

impl fmt::Display for SignalId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::str::FromStr for SignalId {
    type Err = ActuatorIntentError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::new(raw.to_string())
    }
}

/// Interpreted trigger of an actuator evaluation: what the first
/// evaluator output says about whether the governing condition fired.
///
/// See the module-level matrix: [`from_first`](Self::from_first) is
/// the standard gate shared by impulse, set_velocity, modify_health,
/// set_animation and translate; [`from_first_signal`](Self::from_first_signal)
/// preserves `actuator.emit_signal`'s distinct legacy semantics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trigger {
    /// A fired `Action` payload (the originating sensor's text).
    Action(String),
    /// `Bool(true)` — the `sensor.always` chain delivers this.
    Always,
    /// Empty `Action`, `Bool(false)`, any other value, or no output.
    NotFired,
}

impl Trigger {
    /// Standard gate (module matrix, middle column): a non-empty
    /// `Action`, or `Bool(true)` from `sensor.always`, fires.
    pub fn from_first(outputs: &[PortValue]) -> Self {
        match outputs.first() {
            Some(PortValue::Action(s)) if !s.is_empty() => Trigger::Action(s.clone()),
            Some(PortValue::Bool(true)) => Trigger::Always,
            _ => Trigger::NotFired,
        }
    }

    /// `emit_signal` gate (module matrix, right column): only a
    /// non-empty `Action` fires. `Bool(true)` deliberately does NOT
    /// fire here — characterizing the distinct legacy semantics is
    /// TASK-724 AC2; changing it would start emitting signals from
    /// `sensor.always` chains that never emitted before.
    pub fn from_first_signal(outputs: &[PortValue]) -> Self {
        match outputs.first() {
            Some(PortValue::Action(s)) if !s.is_empty() => Trigger::Action(s.clone()),
            _ => Trigger::NotFired,
        }
    }

    /// Whether the trigger fired.
    pub fn is_fired(&self) -> bool {
        !matches!(self, Trigger::NotFired)
    }

    /// The originating-sensor explanation kept on decided outputs:
    /// the `Action` text, or `"always"` for `Bool(true)`.
    pub fn explanation(&self) -> Option<&str> {
        match self {
            Trigger::Action(s) => Some(s.as_str()),
            Trigger::Always => Some("always"),
            Trigger::NotFired => None,
        }
    }
}

/// One typed actuation intent — the producer/consumer contract above
/// the [`ActuatorOutput`] wire type.
///
/// Known wire fields become variants; anything else is preserved as
/// [`Extension`](Self::Extension) (validated non-empty field) so
/// extensions routed through the bus are conserved, never dropped
/// or misinterpreted. `to_output`/`from_output` are exact inverses
/// for every variant except `EmitSignal` (producer-side typed; its
/// wire read-back is an `Extension` — see the ambiguity note below),
/// which is what makes the same intent produce the same wire output
/// in Preview, Player and headless profiles (TASK-724 AC3).
///
/// Declared wire ambiguity (preserved, not introduced): an
/// [`EmitSignal`](Self::EmitSignal) whose signal id collides with a
/// reserved field name (`"impulse"`, `"translation"`, …) is read back
/// by `from_output` as that field's intent — for an `Action` payload
/// that yields [`ActuatorIntentError::WrongValueType`], exactly the
/// shapes the legacy consumers silently ignored. Typed producers
/// keep the distinction; the wire never carried it.
#[derive(Debug, Clone, PartialEq)]
pub enum ActuatorIntent {
    /// Absolute `Transform.translation` assignment (`Vec2`, or legacy
    /// `Float` setting only x — both shapes the consumer accepted).
    Translation {
        /// Wire payload (`Vec2` or `Float`).
        value: PortValue,
    },
    /// Z `rotation` assignment (`Float` radians).
    Rotation {
        /// Wire payload (`Float`).
        value: PortValue,
    },
    /// `scale` assignment (`Vec2`, or legacy uniform `Float`).
    Scale {
        /// Wire payload (`Vec2` or `Float`).
        value: PortValue,
    },
    /// Sprite `color` assignment (legacy `Vec2 { r, g }` or `Float`
    /// intensity shapes).
    Color {
        /// Wire payload (`Vec2` or `Float`).
        value: PortValue,
    },
    /// One-shot velocity delta (`Vec2`, or legacy vertical `Float`).
    Impulse {
        /// Wire payload (`Vec2` or `Float`).
        value: PortValue,
    },
    /// Continuous-drive absolute x velocity (px/s).
    VelocityX(f32),
    /// Continuous-drive absolute y velocity (px/s).
    VelocityY(f32),
    /// Health-pool delta for the bound actor.
    HealthDelta(f32),
    /// Switch the bound actor's animation clip.
    SetAnimation {
        /// Clip name (validated non-empty at construction).
        clip: String,
    },
    /// Emit a named signal on the bound actor.
    EmitSignal {
        /// Validated signal id; on the wire it is both the field
        /// name and the `Action` payload.
        signal: SignalId,
    },
    /// Any other field, conserved verbatim.
    Extension {
        /// Wire field name (validated non-empty at construction).
        field: String,
        /// Wire payload, conserved as-is.
        value: PortValue,
    },
}

fn wrong_type(field: &str, expected: &'static str) -> ActuatorIntentError {
    ActuatorIntentError::WrongValueType {
        field: field.to_string(),
        expected,
    }
}

impl ActuatorIntent {
    /// Build a `SetAnimation` intent, rejecting empty clip names.
    pub fn set_animation(clip: impl Into<String>) -> Result<Self, ActuatorIntentError> {
        let clip = clip.into();
        if clip.trim().is_empty() {
            Err(ActuatorIntentError::EmptyClipName)
        } else {
            Ok(Self::SetAnimation { clip })
        }
    }

    /// Build an `Extension` intent, rejecting empty field names.
    pub fn extension(
        field: impl Into<String>,
        value: PortValue,
    ) -> Result<Self, ActuatorIntentError> {
        let field = field.into();
        if field.trim().is_empty() {
            Err(ActuatorIntentError::EmptyField)
        } else {
            Ok(Self::Extension { field, value })
        }
    }

    /// Wire field name of this intent.
    pub fn field(&self) -> &str {
        match self {
            Self::Translation { .. } => "translation",
            Self::Rotation { .. } => "rotation",
            Self::Scale { .. } => "scale",
            Self::Color { .. } => "color",
            Self::Impulse { .. } => "impulse",
            Self::VelocityX(_) => "velocity_x",
            Self::VelocityY(_) => "velocity_y",
            Self::HealthDelta(_) => "health_delta",
            Self::SetAnimation { .. } => "animation",
            Self::EmitSignal { signal } => signal.as_str(),
            Self::Extension { field, .. } => field.as_str(),
        }
    }

    /// Wire payload of this intent.
    pub fn value(&self) -> PortValue {
        match self {
            Self::Translation { value }
            | Self::Rotation { value }
            | Self::Scale { value }
            | Self::Color { value }
            | Self::Impulse { value } => value.clone(),
            Self::VelocityX(v) => PortValue::Float(*v),
            Self::VelocityY(v) => PortValue::Float(*v),
            Self::HealthDelta(delta) => PortValue::Float(*delta),
            Self::SetAnimation { clip } => PortValue::Action(clip.clone()),
            Self::EmitSignal { signal } => PortValue::Action(signal.as_str().to_string()),
            Self::Extension { value, .. } => value.clone(),
        }
    }

    /// Serialize this intent onto the wire type for `entity_bits`.
    pub fn to_output(&self, entity_bits: u64) -> ActuatorOutput {
        ActuatorOutput {
            entity_bits,
            field: self.field().to_string(),
            value: self.value(),
        }
    }

    /// Interpret one wire output as a typed intent.
    ///
    /// Known fields validate the payload shape their consumer
    /// accepts (wrong shape → [`ActuatorIntentError::WrongValueType`],
    /// which legacy consumers treated as a silent no-op); unknown
    /// fields are conserved as [`Extension`](Self::Extension).
    pub fn from_output(output: &ActuatorOutput) -> Result<Self, ActuatorIntentError> {
        let field = output.field.as_str();
        let value = &output.value;
        Ok(match field {
            "translation" => match value {
                PortValue::Vec2 { .. } | PortValue::Float(_) => Self::Translation {
                    value: value.clone(),
                },
                _ => return Err(wrong_type(field, "Vec2 or Float")),
            },
            "rotation" => match value {
                PortValue::Float(_) => Self::Rotation {
                    value: value.clone(),
                },
                _ => return Err(wrong_type(field, "Float")),
            },
            "scale" => match value {
                PortValue::Vec2 { .. } | PortValue::Float(_) => Self::Scale {
                    value: value.clone(),
                },
                _ => return Err(wrong_type(field, "Vec2 or Float")),
            },
            "color" => match value {
                PortValue::Vec2 { .. } | PortValue::Float(_) => Self::Color {
                    value: value.clone(),
                },
                _ => return Err(wrong_type(field, "Vec2 or Float")),
            },
            "impulse" => match value {
                PortValue::Vec2 { .. } | PortValue::Float(_) => Self::Impulse {
                    value: value.clone(),
                },
                _ => return Err(wrong_type(field, "Vec2 or Float")),
            },
            "velocity_x" => match value {
                PortValue::Float(v) => Self::VelocityX(*v),
                _ => return Err(wrong_type(field, "Float")),
            },
            "velocity_y" => match value {
                PortValue::Float(v) => Self::VelocityY(*v),
                _ => return Err(wrong_type(field, "Float")),
            },
            "health_delta" => match value {
                PortValue::Float(delta) => Self::HealthDelta(*delta),
                _ => return Err(wrong_type(field, "Float")),
            },
            "animation" => match value {
                PortValue::Action(clip) if !clip.trim().is_empty() => {
                    Self::SetAnimation { clip: clip.clone() }
                }
                // Any other shape read as an empty clip name by the
                // legacy consumer (diagnosed no-op there).
                _ => return Err(ActuatorIntentError::EmptyClipName),
            },
            _ => {
                if field.trim().is_empty() {
                    return Err(ActuatorIntentError::EmptyField);
                }
                Self::Extension {
                    field: field.to_string(),
                    value: value.clone(),
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(field: &str, value: PortValue) -> ActuatorOutput {
        ActuatorOutput {
            entity_bits: 42,
            field: field.to_string(),
            value,
        }
    }

    // TASK-724 AC2: standard trigger matrix.
    #[test]
    fn trigger_standard_matrix() {
        let fired = [
            (PortValue::Action("pressed".to_string()), Some("pressed")),
            (PortValue::Bool(true), Some("always")),
        ];
        for (value, explanation) in fired {
            let trigger = Trigger::from_first(std::slice::from_ref(&value));
            assert!(trigger.is_fired(), "{value:?}");
            assert_eq!(trigger.explanation(), explanation);
        }
        for value in [
            PortValue::Action(String::new()),
            PortValue::Bool(false),
            PortValue::Float(1.0),
            PortValue::Vec2 { x: 0.0, y: 1.0 },
            PortValue::EntityRef("e".to_string()),
        ] {
            let trigger = Trigger::from_first(std::slice::from_ref(&value));
            assert_eq!(trigger, Trigger::NotFired, "{value:?}");
            assert_eq!(trigger.explanation(), None);
        }
        assert_eq!(Trigger::from_first(&[]), Trigger::NotFired);
    }

    // TASK-724 AC2: emit_signal's distinct gate — only a fired Action.
    #[test]
    fn trigger_signal_matrix_bool_true_does_not_fire() {
        assert_eq!(
            Trigger::from_first_signal(&[PortValue::Action("go".to_string())]),
            Trigger::Action("go".to_string())
        );
        for value in [
            PortValue::Bool(true),
            PortValue::Bool(false),
            PortValue::Action(String::new()),
            PortValue::Float(1.0),
        ] {
            assert_eq!(
                Trigger::from_first_signal(std::slice::from_ref(&value)),
                Trigger::NotFired,
                "{value:?}"
            );
        }
        assert_eq!(Trigger::from_first_signal(&[]), Trigger::NotFired);
    }

    #[test]
    fn signal_id_validation() {
        assert_eq!(
            SignalId::new("coin_collected").unwrap().as_str(),
            "coin_collected"
        );
        assert_eq!(SignalId::new(""), Err(ActuatorIntentError::EmptySignalId));
        assert_eq!(
            SignalId::new("  \t "),
            Err(ActuatorIntentError::EmptySignalId)
        );
        assert_eq!(
            "coin_collected".parse::<SignalId>().unwrap().into_string(),
            "coin_collected"
        );
        // Stored verbatim (wire-compatible), only emptiness is rejected.
        assert_eq!(SignalId::new(" coin ").unwrap().as_str(), " coin ");
    }

    // TASK-724 AC1/AC3: every variant round-trips intent -> wire -> intent.
    #[test]
    fn intent_wire_roundtrip_all_variants() {
        let intents = vec![
            ActuatorIntent::Translation {
                value: PortValue::Vec2 { x: 1.0, y: 2.0 },
            },
            ActuatorIntent::Translation {
                value: PortValue::Float(3.0),
            },
            ActuatorIntent::Rotation {
                value: PortValue::Float(0.5),
            },
            ActuatorIntent::Scale {
                value: PortValue::Vec2 { x: 2.0, y: 3.0 },
            },
            ActuatorIntent::Scale {
                value: PortValue::Float(2.0),
            },
            ActuatorIntent::Color {
                value: PortValue::Vec2 { x: 1.0, y: 0.0 },
            },
            ActuatorIntent::Color {
                value: PortValue::Float(0.5),
            },
            ActuatorIntent::Impulse {
                value: PortValue::Vec2 { x: 0.0, y: 1.0 },
            },
            ActuatorIntent::Impulse {
                value: PortValue::Float(1.0),
            },
            ActuatorIntent::VelocityX(220.0),
            ActuatorIntent::VelocityY(-40.0),
            ActuatorIntent::HealthDelta(-1.0),
            ActuatorIntent::set_animation("run").unwrap(),
            // EmitSignal is producer-side typed only: its wire field
            // is the raw signal id, indistinguishable from an
            // Extension on read-back (declared ambiguity, see enum
            // docs). Its wire shape is asserted separately below.
            ActuatorIntent::extension("custom_field", PortValue::Bool(true)).unwrap(),
        ];
        for intent in &intents {
            let wire = intent.to_output(42);
            assert_eq!(wire.entity_bits, 42);
            assert_eq!(wire.field, intent.field());
            assert_eq!(wire.value, intent.value());
            assert_eq!(
                ActuatorIntent::from_output(&wire),
                Ok(intent.clone()),
                "{intent:?}"
            );
        }
    }

    #[test]
    fn emit_signal_wire_shape_is_signal_id_field_and_action() {
        let intent = ActuatorIntent::EmitSignal {
            signal: SignalId::new("player_nearby").unwrap(),
        };
        let wire = intent.to_output(7);
        assert_eq!(wire.field, "player_nearby");
        assert_eq!(wire.value, PortValue::Action("player_nearby".to_string()));
    }

    // TASK-724 AC1: known fields validate payload shapes; extensions
    // are conserved verbatim; degenerate fields are rejected.
    #[test]
    fn from_output_validation_and_extension_preservation() {
        assert!(matches!(
            ActuatorIntent::from_output(&output("velocity_x", PortValue::Vec2 { x: 1.0, y: 2.0 })),
            Err(ActuatorIntentError::WrongValueType { .. })
        ));
        assert!(matches!(
            ActuatorIntent::from_output(&output("health_delta", PortValue::Action("x".into()))),
            Err(ActuatorIntentError::WrongValueType { .. })
        ));
        assert!(matches!(
            ActuatorIntent::from_output(&output("translation", PortValue::Bool(true))),
            Err(ActuatorIntentError::WrongValueType { .. })
        ));
        assert_eq!(
            ActuatorIntent::from_output(&output("animation", PortValue::Action(String::new()))),
            Err(ActuatorIntentError::EmptyClipName)
        );
        assert_eq!(
            ActuatorIntent::from_output(&output("animation", PortValue::Float(1.0))),
            Err(ActuatorIntentError::EmptyClipName)
        );
        assert_eq!(
            ActuatorIntent::from_output(&output("  ", PortValue::Float(1.0))),
            Err(ActuatorIntentError::EmptyField)
        );
        assert_eq!(
            ActuatorIntent::from_output(&output("future_field", PortValue::EntityRef("e".into()))),
            Ok(ActuatorIntent::Extension {
                field: "future_field".to_string(),
                value: PortValue::EntityRef("e".to_string()),
            })
        );
        // Declared ambiguity: a signal id colliding with a reserved
        // field reads back as that field (wrong shape for Action).
        assert!(matches!(
            ActuatorIntent::from_output(&output("impulse", PortValue::Action("impulse".into()))),
            Err(ActuatorIntentError::WrongValueType { .. })
        ));
    }

    #[test]
    fn intent_constructors_validate() {
        assert_eq!(
            ActuatorIntent::set_animation("  "),
            Err(ActuatorIntentError::EmptyClipName)
        );
        assert_eq!(
            ActuatorIntent::extension("", PortValue::Float(1.0)),
            Err(ActuatorIntentError::EmptyField)
        );
    }
}
