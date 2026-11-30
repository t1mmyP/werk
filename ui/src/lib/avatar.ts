// Author pictures for the history: GitHub's avatar for its noreply addresses,
// Gravatar for everything else, coloured initials when neither has one.

/** MD5 of a string (UTF-8), as lowercase hex. Gravatar addresses pictures by it. */
export function md5(text: string): string {
  const bytes = new TextEncoder().encode(text);
  // Padding: 0x80, zeros, then the bit length (little endian) to a multiple of 64 bytes.
  const len = ((bytes.length + 8) >>> 6) + 1;
  const words = new Uint32Array(len * 16);
  for (let i = 0; i < bytes.length; i++) words[i >> 2] |= bytes[i] << ((i % 4) * 8);
  words[bytes.length >> 2] |= 0x80 << ((bytes.length % 4) * 8);
  words[len * 16 - 2] = (bytes.length * 8) >>> 0;
  words[len * 16 - 1] = Math.floor(bytes.length / 0x20000000);

  const S = [7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21];
  const K = Array.from({ length: 64 }, (_, i) => Math.floor(Math.abs(Math.sin(i + 1)) * 2 ** 32) >>> 0);
  let [a0, b0, c0, d0] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];

  for (let off = 0; off < words.length; off += 16) {
    let [a, b, c, d] = [a0, b0, c0, d0];
    for (let i = 0; i < 64; i++) {
      let f: number;
      let g: number;
      if (i < 16) [f, g] = [(b & c) | (~b & d), i];
      else if (i < 32) [f, g] = [(d & b) | (~d & c), (5 * i + 1) % 16];
      else if (i < 48) [f, g] = [b ^ c ^ d, (3 * i + 5) % 16];
      else [f, g] = [c ^ (b | ~d), (7 * i) % 16];
      const sum = (a + f + K[i] + words[off + g]) | 0;
      const s = S[(i >> 4) * 4 + (i % 4)];
      [a, d, c] = [d, c, b];
      b = (b + ((sum << s) | (sum >>> (32 - s)))) | 0;
    }
    [a0, b0, c0, d0] = [(a0 + a) | 0, (b0 + b) | 0, (c0 + c) | 0, (d0 + d) | 0];
  }

  return [a0, b0, c0, d0]
    .map((w) => Array.from({ length: 4 }, (_, i) => ((w >>> (i * 8)) & 0xff).toString(16).padStart(2, "0")).join(""))
    .join("");
}

const urls = new Map<string, string | null>();
/** Pictures that failed to load (no Gravatar, offline ...): show initials from then on. */
const failed = new Set<string>();

/**
 * Picture address for a commit author (`size` in CSS pixels; twice that is
 * requested for sharp HiDPI rendering). Cached per address for the session.
 */
export function avatarUrl(email: string, size = 20): string | null {
  const key = `${email.trim().toLowerCase()}|${size}`;
  if (urls.has(key)) return urls.get(key)!;
  const e = email.trim().toLowerCase();
  const px = size * 2;
  let url: string | null = null;
  // GitHub noreply: "<id>+<login>@users.noreply.github.com" or the older "<login>@...".
  const gh = /^(?:(\d+)\+)?([^@+]+)@users\.noreply\.github\.com$/.exec(e);
  if (gh) {
    url = gh[1]
      ? `https://avatars.githubusercontent.com/u/${gh[1]}?s=${px}&v=4`
      : `https://avatars.githubusercontent.com/${encodeURIComponent(gh[2])}?s=${px}`;
  } else if (e.includes("@")) {
    // d=404: no picture -> load error -> initials, which read better than identicons.
    url = `https://www.gravatar.com/avatar/${md5(e)}?s=${px}&d=404`;
  }
  urls.set(key, url);
  return url;
}

export function avatarFailed(url: string): boolean {
  return failed.has(url);
}

export function markAvatarFailed(url: string) {
  failed.add(url);
}

/** Up to two initials: "Ada Lovelace" -> "AL", "tim" -> "T". */
export function initials(name: string, email = ""): string {
  const words = (name.trim() || email.split("@")[0]).split(/[\s._-]+/).filter(Boolean);
  const letters = words.length > 1 ? words[0][0] + words[words.length - 1][0] : (words[0]?.[0] ?? "?");
  return letters.toUpperCase();
}

const COLORS = ["#5b9dff", "#4fbf6a", "#e3b341", "#e5605a", "#b386f0", "#3fc1c9", "#f78c6c", "#8fb35a"];

/** A stable colour per person for the initials fallback. */
export function avatarColor(key: string): string {
  let h = 0;
  for (let i = 0; i < key.length; i++) h = (h * 31 + key.charCodeAt(i)) | 0;
  return COLORS[Math.abs(h) % COLORS.length];
}
