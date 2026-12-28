import { useEffect, useState } from "react";
import { useDiagnosticList } from "../hooks/useDiagnostics";
import { DIAGNOSTICS_CAPABILITY } from "../services/diagnostics-observation";
import {
  getTextureProfile,
  setTextureProfile,
  type TextureProfileKind,
  type TextureProfileMetadata,
} from "../services/asset-files";

/**
 * TextureProfileControl (TASK-63) — minimal authoring surface for texture
 * profiles, rendered by ComponentCard next to the Sprite2D `asset` field
 * (the place where the asset reference is authored today).
 *
 * The profile is per-asset sidecar metadata: choosing one records the
 * source fingerprint and changes only the effective sampling filter in
 * preview (pixel-art → nearest, illustration → linear). The scene keeps
 * referencing the original asset; no entity values are modified here.
 */
interface TextureProfileDiagnostic {
  profile: string;
  applied: boolean;
  filter: string;
  reason: string;
}

export default function TextureProfileControl({
  assetId,
}: {
  assetId: string;
}) {
  const [profile, setProfile] = useState<TextureProfileMetadata | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const textureDiagnostics = useDiagnosticList(DIAGNOSTICS_CAPABILITY.textures);

  useEffect(() => {
    let alive = true;
    setLoaded(false);
    setError(null);
    getTextureProfile(assetId)
      .then((p) => {
        if (alive) {
          setProfile(p);
          setLoaded(true);
        }
      })
      .catch((e) => {
        if (alive) {
          setError(e instanceof Error ? e.message : String(e));
          setLoaded(true);
        }
      });
    return () => {
      alive = false;
    };
  }, [assetId]);

  // TASK-68/TASK-721: the texture-profile diagnostics come from the shared
  // observation (single-flight per getter, invalidated by scene event or
  // revision, slow fallback) so the applied state and the fallback reasons
  // (`source_changed`, `derived_missing`) stay visible as text next to the
  // select and clear in place once the cause is fixed; a failed read keeps
  // the last valid diagnostic stale.
  const diagnosticHit = textureDiagnostics.items.find(
    (d) => typeof d === "object" && d !== null && d.asset === assetId,
  );
  const diagnostic: TextureProfileDiagnostic | null = diagnosticHit
    ? {
        profile: String(diagnosticHit.profile ?? ""),
        applied: diagnosticHit.applied === true,
        filter: String(diagnosticHit.filter ?? ""),
        reason: String(diagnosticHit.reason ?? ""),
      }
    : null;

  const handleChange = async (value: string) => {
    const next = (value || null) as TextureProfileKind | null;
    try {
      const result = await setTextureProfile(assetId, next);
      setProfile(result);
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <div
      className="texture-profile-control"
      data-testid="texture-profile-control"
    >
      <span className="field-label">Texture profile</span>
      <select
        value={profile?.profile ?? ""}
        disabled={!loaded}
        onChange={(e) => void handleChange(e.target.value)}
        aria-label="Texture profile"
        title={
          profile
            ? `source: ${profile.source}, fingerprint: ${profile.fingerprint}`
            : undefined
        }
        data-testid="texture-profile-select"
      >
        <option value="">None (default sampling)</option>
        <option value="pixel_art">Pixel art (nearest)</option>
        <option value="illustration">Illustration (linear)</option>
      </select>
      <span data-testid="texture-profile-status">
        {loaded
          ? profile
            ? `${profile.profile} v${profile.profile_version}`
            : "none"
          : "…"}
      </span>
      {diagnostic && (
        <span
          data-testid="texture-profile-diagnostic"
          role={diagnostic.applied ? "status" : "alert"}
        >
          {diagnostic.applied
            ? `Texture profile ${diagnostic.profile} applied (${diagnostic.filter}).`
            : diagnostic.reason === "source_changed"
              ? `Texture profile ${diagnostic.profile} not applied (source_changed): source changed since the profile was recorded — showing original with default sampling.`
              : diagnostic.reason === "derived_missing"
                ? `Texture profile ${diagnostic.profile} not applied (derived_missing): derived asset missing — showing original with default sampling.`
                : `Texture profile ${diagnostic.profile} not applied (${diagnostic.reason}): showing original with default sampling.`}
        </span>
      )}
      {error && (
        <span data-testid="texture-profile-error" role="alert" title={error}>
          {error}
        </span>
      )}
    </div>
  );
}
