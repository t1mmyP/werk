import hljs from "highlight.js/lib/common";
import glsl from "highlight.js/lib/languages/glsl";
import cmake from "highlight.js/lib/languages/cmake";
import dockerfile from "highlight.js/lib/languages/dockerfile";
import powershell from "highlight.js/lib/languages/powershell";
import gradle from "highlight.js/lib/languages/gradle";
import dos from "highlight.js/lib/languages/dos";

hljs.registerLanguage("glsl", glsl);
hljs.registerLanguage("cmake", cmake);
hljs.registerLanguage("dockerfile", dockerfile);
hljs.registerLanguage("powershell", powershell);
hljs.registerLanguage("gradle", gradle);
hljs.registerLanguage("dos", dos);

/** File extension (or whole file name) → highlight.js language. */
const BY_EXT: Record<string, string> = {
  // C family, engines and shaders
  c: "c", h: "cpp", cc: "cpp", cpp: "cpp", cxx: "cpp", hpp: "cpp", hh: "cpp", hxx: "cpp", inl: "cpp", ipp: "cpp",
  cs: "csharp", m: "objectivec", mm: "objectivec",
  hlsl: "cpp", hlsli: "cpp", fx: "cpp", fxh: "cpp", cginc: "cpp", compute: "cpp", usf: "cpp", ush: "cpp",
  shader: "cpp", metal: "cpp", cu: "cpp",
  glsl: "glsl", vert: "glsl", frag: "glsl", geom: "glsl", tesc: "glsl", tese: "glsl", comp: "glsl", vs: "glsl", fs: "glsl",
  gdshader: "glsl",
  // Unity's text assets are YAML
  unity: "yaml", prefab: "yaml", asset: "yaml", meta: "yaml", mat: "yaml", anim: "yaml", controller: "yaml",
  physicmaterial: "yaml", overridecontroller: "yaml", mask: "yaml", lighting: "yaml",
  asmdef: "json", asmref: "json", uproject: "json", uplugin: "json", inputactions: "json",
  // Scripting
  js: "javascript", mjs: "javascript", cjs: "javascript", jsx: "javascript",
  ts: "typescript", mts: "typescript", cts: "typescript", tsx: "typescript",
  py: "python", pyw: "python", gd: "python", rb: "ruby", lua: "lua", luau: "lua", php: "php", pl: "perl", pm: "perl",
  r: "r", swift: "swift", kt: "kotlin", kts: "kotlin", java: "java", go: "go", rs: "rust", scala: "scala",
  vb: "vbnet", gradle: "gradle",
  sh: "bash", bash: "bash", zsh: "bash", ps1: "powershell", psm1: "powershell", psd1: "powershell",
  bat: "dos", cmd: "dos",
  // Markup, data, config
  html: "xml", htm: "xml", xml: "xml", xaml: "xml", svg: "xml", csproj: "xml", vcxproj: "xml", props: "xml",
  targets: "xml", plist: "xml", uxml: "xml", dae: "xml", resx: "xml", config: "xml", tscn: "ini", tres: "ini",
  godot: "ini", css: "css", scss: "scss", less: "less", uss: "css",
  json: "json", jsonc: "json", json5: "json", gltf: "json", webmanifest: "json",
  yml: "yaml", yaml: "yaml", toml: "ini", ini: "ini", cfg: "ini", properties: "ini", editorconfig: "ini",
  gitconfig: "ini", uplugininfo: "ini",
  md: "markdown", markdown: "markdown", sql: "sql", graphql: "graphql", gql: "graphql",
  diff: "diff", patch: "diff", makefile: "makefile", mk: "makefile", cmake: "cmake",
  dockerfile: "dockerfile", svelte: "xml", vue: "xml",
};

const BY_NAME: Record<string, string> = {
  makefile: "makefile",
  dockerfile: "dockerfile",
  "cmakelists.txt": "cmake",
  ".gitattributes": "bash",
  ".gitignore": "bash",
  ".gitmodules": "ini",
};

export function languageFor(path: string): string | null {
  const name = (path.split("/").pop() ?? path).toLowerCase();
  if (BY_NAME[name]) return BY_NAME[name];
  const dot = name.lastIndexOf(".");
  const ext = dot >= 0 ? name.slice(dot + 1) : name;
  const lang = BY_EXT[ext];
  return lang && hljs.getLanguage(lang) ? lang : null;
}

/** Above this, highlighting gets slow enough to notice, so text stays plain. */
const MAX_CHARS = 512 * 1024;

const escapeHtml = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/**
 * Highlights `lines` as one piece of code (so comments and strings spanning
 * lines come out right) and returns safe HTML per line, with every span closed
 * at the end of its line and reopened on the next.
 * Returns null when there is no language for the file or it is too large.
 */
export function highlightLines(lines: string[], lang: string | null): string[] | null {
  if (!lang) return null;
  const code = lines.join("\n");
  if (code.length > MAX_CHARS) return null;
  let html: string;
  try {
    html = hljs.highlight(code, { language: lang, ignoreIllegals: true }).value;
  } catch {
    return lines.map(escapeHtml);
  }
  const out: string[] = [];
  const open: string[] = [];
  let cur = "";
  // hljs output only contains text, entities, `<span class="…">` and `</span>`.
  const re = /<span[^>]*>|<\/span>|\n|[^<\n]+/g;
  for (const [tok] of html.matchAll(re)) {
    if (tok === "\n") {
      out.push(cur + "</span>".repeat(open.length));
      cur = open.join("");
    } else if (tok === "</span>") {
      open.pop();
      cur += tok;
    } else if (tok.startsWith("<span")) {
      open.push(tok);
      cur += tok;
    } else {
      cur += tok;
    }
  }
  out.push(cur + "</span>".repeat(open.length));
  // A trailing newline in `code` would add an extra empty line; keep counts aligned.
  return out.slice(0, lines.length);
}
