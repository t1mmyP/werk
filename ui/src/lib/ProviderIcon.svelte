<script lang="ts" module>
  import { siBitbucket, siForgejo, siGit, siGitea, siGithub, siGitlab } from "simple-icons";

  export type IconName = "github" | "gitlab" | "gitea" | "forgejo" | "bitbucket" | "git";

  // Brand logos from Simple Icons (CC0). GitHub's near-black brand colour is
  // replaced by the text colour so it stays visible on the dark theme.
  const ICONS: Record<IconName, { path: string; color: string; title: string }> = {
    github: { path: siGithub.path, color: "currentColor", title: siGithub.title },
    gitlab: { path: siGitlab.path, color: `#${siGitlab.hex}`, title: siGitlab.title },
    gitea: { path: siGitea.path, color: `#${siGitea.hex}`, title: siGitea.title },
    forgejo: { path: siForgejo.path, color: `#${siForgejo.hex}`, title: siForgejo.title },
    bitbucket: { path: siBitbucket.path, color: "#2684FF", title: siBitbucket.title },
    git: { path: siGit.path, color: `#${siGit.hex}`, title: siGit.title },
  };
</script>

<script lang="ts">
  /** `mono` draws the logo in the text colour instead of the brand colour. */
  let { name, size = 18, mono = false }: { name: IconName; size?: number; mono?: boolean } = $props();
  const icon = $derived(ICONS[name]);
</script>

<svg
  class="provider-icon"
  role="img"
  aria-label={icon.title}
  viewBox="0 0 24 24"
  width={size}
  height={size}
  fill={mono ? "currentColor" : icon.color}
>
  <path d={icon.path} />
</svg>

<style>
  .provider-icon {
    flex: none;
    display: inline-block;
    vertical-align: middle;
  }
</style>
