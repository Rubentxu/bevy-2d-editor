import { useEffect, useState } from "react";
import { getBridgeFn } from "../services/EditorGateway";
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
  const [diagnostic, setDiagnostic] = useState<TextureProfileDiagnostic | null>(
    null,
  );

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

  // TASK-68: poll the texture-profile diagnostics so the applied state
  // and the fallback reasons (`source_changed`, `derived_missing`) are
  // named as visible text next to the select, never only in `title`.
  // Polling also clears a stale reason in place once the cause is fixed.
  useEffect(() => {
    let alive = true;
    const poll = async () => {
      const bridgeFn = getBridgeFn("get_texture_profile_diagnostics");
      if (typeof bridgeFn !== "function") return;
      try {
        const raw = await (bridgeFn as () => Promise<unknown> | unknown)();
        const parsed: unknown = typeof raw === "string" ? JSON.parse(raw) : raw;
        const list = Array.isArray(parsed) ? parsed : [];
        const hit = list.find(
          (d) =>
            typeof d === "object" &&
            d !== null &&
            (d as { asset?: unknown }).asset === assetId,
        ) as Record<string, unknown> | undefined;
        if (!alive) return;
        setDiagnostic(
          hit
            ? {
                profile: String(hit.profile ?? ""),
                applied: hit.applied === true,
                filter: String(hit.filter ?? ""),
                reason: String(hit.reason ?? ""),
              }
            : null,
        );
      } catch {
        // Keep the last known diagnostic; the next poll retries.
      }
    };
    void poll();
    const id = window.setInterval(() => void poll(), 1500);
    const onSceneChanged = () => void poll();
    window.addEventListener("bevy-scene-changed", onSceneChanged);
    return () => {
      alive = false;
      window.clearInterval(id);
      window.removeEventListener("bevy-scene-changed", onSceneChanged);
    };
  }, [assetId]);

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
