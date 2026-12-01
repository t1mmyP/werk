/** Display helpers for values as werk-unity formats them. */

/** Friendlier names for path segments (after dropping the `m_` prefix). */
const LABEL: Record<string, string> = {
  TexEnvs: "Textures",
  ValidKeywords: "Keywords",
  InvalidKeywords: "Invalid keywords",
  CustomRenderQueue: "Render queue",
  Shader: "Shader",
};

/**
 * `m_SavedProperties.m_TexEnvs._MainTex.m_Texture` → `Textures › _MainTex › Texture`.
 * The full name stays available as a tooltip.
 */
export function prettyProperty(name: string): string {
  return name
    .split(".")
    .filter((s) => s !== "m_SavedProperties")
    .map((s) => s.replace(/^m_/, ""))
    .map((s) => LABEL[s] ?? s)
    .join(" › ");
}

/** CSS color for `RGBA(r, g, b, a)`. Unity stores colors as shown in its color picker (sRGB). */
export function unityColor(v: string): string | null {
  const m = v.match(/^RGBA\(([-\d.e]+), ([-\d.e]+), ([-\d.e]+), ([-\d.e]+)\)$/);
  if (!m) return null;
  const [r, g, b] = m.slice(1, 4).map((c) => Math.round(255 * Math.min(1, Math.max(0, Number(c)))));
  return `rgb(${r}, ${g}, ${b})`;
}

/** `Assets/Textures/T_Wall.png › #2100000` → name, folder and sub-asset. */
export function assetPath(v: string): { name: string; folder: string; sub: string | null } | null {
  const m = v.match(/^((?:Assets|Packages)\/.+?)(?: › (.+))?$/);
  if (!m) return null;
  const path = m[1];
  const cut = path.lastIndexOf("/");
  return { name: path.slice(cut + 1), folder: path.slice(0, cut), sub: m[2] ?? null };
}
