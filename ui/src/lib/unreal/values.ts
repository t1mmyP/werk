/** Display helpers for values as werk-uasset formats them. */

/** CSS color for values like `(R=1,G=0.5,B=0,A=1)` (A optional); linear colors are converted to sRGB. */
export function swatch(v: string | null): string | null {
  const m = v?.match(/^(?:Constant )?\(R=([-\d.e]+),G=([-\d.e]+),B=([-\d.e]+)(?:,A=([-\d.e]+))?\)$/);
  if (!m) return null;
  const [r, g, b] = m.slice(1, 4).map(Number);
  // FColor values are bytes (0–255), FLinearColor values linear floats.
  const bytes = [r, g, b].some((c) => c > 1 && Number.isInteger(c));
  const srgb = (c: number) => {
    if (bytes) return Math.round(Math.min(255, Math.max(0, c)));
    const x = Math.min(1, Math.max(0, c));
    return Math.round(255 * (x <= 0.0031308 ? 12.92 * x : 1.055 * Math.pow(x, 1 / 2.4) - 0.055));
  };
  return `rgb(${srgb(r)}, ${srgb(g)}, ${srgb(b)})`;
}

/** `/Game/Textures/T_Brick.T_Brick` → `T_Brick`; other values unchanged. */
export function assetName(v: string): string {
  if (!v.startsWith("/")) return v;
  const last = v.split("/").pop() ?? v;
  const [pkg, obj] = last.split(".");
  return obj && obj.split(":")[0] === pkg ? pkg : last;
}
