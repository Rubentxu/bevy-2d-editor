import { useEffect, useState } from "react";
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
export default function TextureProfileControl({
  assetId,
}: {
  assetId: string;
}) {
  const [profile, setProfile] = useState<TextureProfileMetadata | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);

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
      {error && (
        <span data-testid="texture-profile-error" title={error}>
          {error}
        </span>
      )}
    </div>
  );
}
