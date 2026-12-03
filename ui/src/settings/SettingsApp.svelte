<script lang="ts">
  import "@fontsource/bitcount-single/latin-500.css";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import AccountsView from "../lib/AccountsView.svelte";
  import Icon, { type IconName } from "../lib/Icon.svelte";
  import ProviderIcon from "../lib/ProviderIcon.svelte";
  import WindowControls from "../lib/WindowControls.svelte";
  import { dragRegion, isMac } from "../lib/window";
  import { announceSettingsChanged, parseTeamPrefill, type SettingsSection, type TeamPrefill } from "../lib/settingsApi";
  import GeneralPane from "./GeneralPane.svelte";
  import ProgramsPane from "./ProgramsPane.svelte";
  import TeamPane from "./TeamPane.svelte";
  import TemplatesPane from "./TemplatesPane.svelte";
  import UpdatesPane from "./UpdatesPane.svelte";

  // "git" is the Git logo (drawn in the text colour), the rest are line icons.
  const SECTIONS: { id: SettingsSection; label: string; icon: IconName | "git"; desc: string }[] = [
    { id: "general", label: "General", icon: "settings", desc: "Locations and defaults" },
    { id: "accounts", label: "Git accounts", icon: "git", desc: "GitHub, GitLab, …" },
    { id: "team", label: "Team", icon: "users", desc: "People you work with" },
    { id: "programs", label: "Programs", icon: "appWindow", desc: "Engines and git setup" },
    { id: "templates", label: "Templates", icon: "template", desc: "Starting points for projects" },
    { id: "updates", label: "Updates", icon: "fetch", desc: "New versions of werk." },
  ];

  /** "team?provider=github&username=alex" -> section + Team prefill. */
  function parse(raw: string): { section: SettingsSection | null; prefill: TeamPrefill | null } {
    const [id, query = ""] = raw.split("?", 2) as [SettingsSection, string?];
    if (!SECTIONS.some((s) => s.id === id)) return { section: null, prefill: null };
    return { section: id, prefill: id === "team" ? parseTeamPrefill(query) : null };
  }

  const initial = parse(location.hash.slice(1));
  let section = $state<SettingsSection>(initial.section ?? "general");
  let teamPrefill = $state<TeamPrefill | null>(initial.prefill);

  onMount(() => {
    // The main window asks an open settings window to switch sections.
    const un = listen<string>("werk://settings-section", (e) => {
      const p = parse(e.payload);
      if (!p.section) return;
      section = p.section;
      // A fresh object, so asking twice for the same person starts over.
      if (p.prefill) teamPrefill = { ...p.prefill };
    });
    return () => {
      un.then((f) => f());
    };
  });

  $effect(() => {
    history.replaceState(null, "", `#${section}`);
  });
</script>

<header class="titlebar" class:mac={isMac} use:dragRegion>
  <span class="wordmark">werk.</span>
  <span class="dim">Settings</span>
  <span class="spacer"></span>
  <WindowControls />
</header>
<div class="window">
  <nav>
    <div class="title">Settings</div>
    {#each SECTIONS as s (s.id)}
      <button class="nav-item" class:active={section === s.id} onclick={() => { section = s.id; teamPrefill = null; }}>
        <span class="icon">
          {#if s.icon === "git"}<ProviderIcon name="git" size={16} mono />{:else}<Icon name={s.icon} size={16} />{/if}
        </span>
        <span class="nav-text">
          <span class="nav-label">{s.label}</span>
          <span class="dim small">{s.desc}</span>
        </span>
      </button>
    {/each}
  </nav>
  <main>
    {#if section === "general"}
      <GeneralPane />
    {:else if section === "accounts"}
      <AccountsView onChanged={() => announceSettingsChanged("accounts")} />
    {:else if section === "team"}
      <TeamPane prefill={teamPrefill} />
    {:else if section === "programs"}
      <ProgramsPane />
    {:else if section === "templates"}
      <TemplatesPane />
    {:else}
      <UpdatesPane />
    {/if}
  </main>
</div>

<style>
  .titlebar {
    height: 36px;
    display: flex;
    align-items: center;
    gap: 8px;
    padding-left: 14px;
    background: var(--bg-2);
    border-bottom: 1px solid var(--border);
    font-size: 12px;
    user-select: none;
  }
  .titlebar.mac {
    padding-left: 80px;
  }
  .wordmark {
    font-family: "Bitcount Single", var(--mono);
    font-size: 17px;
    font-weight: 500;
    line-height: 1;
    color: #fff;
    text-shadow: 0 0 12px rgba(255, 255, 255, 0.25);
  }
  .spacer {
    flex: 1;
    align-self: stretch;
  }
  .window {
    height: calc(100% - 36px);
    display: flex;
  }
  nav {
    width: 210px;
    flex: none;
    background: var(--bg-2);
    border-right: 1px solid var(--border);
    padding: 10px 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .title {
    font-size: 15px;
    font-weight: 700;
    padding: 6px 10px 14px;
  }
  .nav-item {
    display: flex;
    align-items: center;
    gap: 10px;
    text-align: left;
    background: transparent;
    border-color: transparent;
    padding: 8px 10px;
  }
  .nav-item:hover {
    background: var(--accent-soft);
  }
  .nav-item.active {
    background: var(--selection);
  }
  .icon {
    width: 18px;
    display: flex;
    justify-content: center;
    flex: none;
    color: var(--text-dim);
  }
  .nav-item.active .icon {
    color: var(--accent);
  }
  .nav-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .nav-label {
    font-weight: 600;
  }
  main {
    flex: 1;
    min-width: 0;
    min-height: 0;
  }
</style>
