<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { onMount, untrack } from "svelte";
  import { api, entryOf, errorText, type Account, type EngineKind } from "./api";
  import EngineIcon from "./EngineIcon.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import {
    CAN_CREATE,
    CAN_INVITE,
    lines,
    onProgress,
    onSettingsChanged,
    PROGRAM_INFO,
    PROGRAM_KINDS,
    settingsApi,
    type Defaults,
    type EnginePreset,
    type Namespace,
    type NewProjectResult,
    type Program,
    type Progress,
    type Role,
    type StepId,
    type Template,
  } from "./settingsApi";

  let {
    onClose,
    onCreated,
    onAdded,
  }: { onClose: () => void; onCreated: (path: string) => void; onAdded: (path: string) => void } = $props();

  type Stage = "template" | "project" | "hosting" | "summary" | "running" | "done";
  const STAGES: { id: Stage; label: string }[] = [
    { id: "template", label: "Program & template" },
    { id: "project", label: "Project" },
    { id: "hosting", label: "Hosting & team" },
    { id: "summary", label: "Create" },
  ];

  let stage = $state<Stage>("template");
  let templates = $state<Template[]>([]);
  let programs = $state<Program[]>([]);
  let accounts = $state<Account[]>([]);
  let defaults = $state<Defaults | null>(null);
  let loadError = $state<string | null>(null);

  // Step 1: program -> version -> engine preset or own template.
  type Choice = { type: "preset" | "template"; id: string };
  let kind = $state<EngineKind>("unreal");
  let installationId = $state<string | null>(null);
  let choice = $state<Choice | null>(null);
  let presets = $state<EnginePreset[]>([]);
  let presetsLoading = $state(false);
  let thumbs = $state<Record<string, string>>({});
  // Step 2
  let name = $state("");
  let folderName = $state("");
  let folderTouched = $state(false);
  let parentDir = $state("");
  let targetProblem = $state<string | null>(null);
  // Step 3
  let accountId = $state<string | null>(null);
  // Until the user picks an account by hand, follow the default account so a
  // star set in the settings window updates this dialog even while it is open.
  let accountTouched = $state(false);
  let hosted = $state(true);
  let namespaces = $state<Namespace[]>([]);
  let namespacesError = $state<string | null>(null);
  let loadingNamespaces = $state(false);
  let namespace = $state<string>("");
  let repoName = $state("");
  let repoTouched = $state(false);
  let description = $state("");
  let isPrivate = $state(true);
  let inviteText = $state("");
  let role = $state<Role>("write");
  // Run
  let steps = $state<Partial<Record<StepId, Progress>>>({});
  let result = $state<NewProjectResult | null>(null);
  let runError = $state<string | null>(null);

  /** Engine presets sit on top of the program's built-in template (folders, ignores, LFS). */
  const baseTemplateId = $derived(`builtin.${kind}`);
  const template = $derived(
    templates.find((t) => t.id === (choice?.type === "template" ? choice.id : baseTemplateId)) ?? null,
  );
  const preset = $derived(choice?.type === "preset" ? presets.find((p) => p.id === choice!.id) ?? null : null);
  const program = $derived(programs.find((p) => p.kind === kind) ?? null);
  /** Own templates for the program; with engine presets the built-in one is their base, not a choice. */
  const ownTemplates = $derived(
    templates.filter((t) => t.program === kind && !(presets.length && t.id === baseTemplateId)),
  );
  /** One card per template; Unreal's Blueprint and C++ versions of it share a card. */
  type PresetCard = { key: string; bp: EnginePreset | null; cpp: EnginePreset | null };
  const presetGroups = $derived.by(() => {
    const groups: { label: string | null; cards: PresetCard[] }[] = [];
    for (const p of presets) {
      let g = groups.find((x) => x.label === p.category);
      if (!g) groups.push((g = { label: p.category, cards: [] }));
      const key = `${p.category}|${p.name}`;
      let card = g.cards.find((c) => c.key === key && !(p.cpp ? c.cpp : c.bp));
      if (!card) g.cards.push((card = { key, bp: null, cpp: null }));
      if (p.cpp) card.cpp = p;
      else card.bp = p;
    }
    return groups;
  });
  /** Blueprint / C++ picked on a card that is not selected right now. */
  let cardVariant = $state<Record<string, "bp" | "cpp">>({});
  function shown(c: PresetCard): EnginePreset {
    if (choice?.type === "preset" && c.cpp?.id === choice.id) return c.cpp;
    if (choice?.type === "preset" && c.bp?.id === choice.id) return c.bp;
    return (cardVariant[c.key] === "cpp" ? c.cpp : c.bp) ?? c.cpp ?? c.bp!;
  }
  function pickVariant(c: PresetCard, v: "bp" | "cpp") {
    cardVariant = { ...cardVariant, [c.key]: v };
    const p = v === "cpp" ? c.cpp : c.bp;
    if (p) choice = { type: "preset", id: p.id };
  }
  const installation = $derived(program?.installations.find((i) => i.id === installationId) ?? null);
  const account = $derived(accounts.find((a) => a.id === accountId) ?? null);
  const canHost = $derived(!!account && CAN_CREATE.has(account.provider) && account.hasToken);
  const willHost = $derived(canHost && hosted);
  const canInvite = $derived(willHost && !!account && CAN_INVITE.has(account.provider));
  const people = $derived(lines(inviteText.replace(/[,;]/g, "\n")));
  const path = $derived(parentDir && folderName ? `${parentDir.replace(/[\\/]+$/, "")}${sep()}${folderName}` : "");
  const needsUnity = $derived(
    kind === "unity" && !installation && (!!preset || (!!template && template.createEngineProject && !template.sourceDir)),
  );
  const kinds = $derived(PROGRAM_KINDS.filter((k) => templates.some((t) => t.program === k)));

  /** `autofocus` is ignored for elements added after page load. */
  function focus(el: HTMLInputElement) {
    requestAnimationFrame(() => el.focus());
  }

  function sep() {
    return parentDir.includes("\\") ? "\\" : "/";
  }

  onMount(() => {
    load();
    const unSettings = onSettingsChanged(() => reload());
    const unProgress = onProgress((p) => (steps = { ...steps, [p.step]: p }));
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && stage !== "running" && onClose();
    window.addEventListener("keydown", onKey);
    return () => {
      unSettings.then((f) => f());
      unProgress.then((f) => f());
      window.removeEventListener("keydown", onKey);
    };
  });

  async function load() {
    try {
      await reload();
      const d = defaults!;
      parentDir = d.projectsDir ?? "";
      isPrivate = d.privateRepos;
      const last = templates.find((t) => t.id === d.lastTemplateId);
      pickKind(last?.program ?? "unreal", last && !last.builtin ? { type: "template", id: last.id } : null);
    } catch (e) {
      loadError = errorText(e);
    }
  }

  /** Refreshes lists, e.g. after an account was added in the settings window. */
  async function reload() {
    [templates, programs, accounts, defaults] = await Promise.all([
      settingsApi.templates(),
      settingsApi.programs(true),
      api.listAccounts(),
      settingsApi.defaults(),
    ]);
    // Preselect the default account (mount and later settings changes) until the
    // user overrides it; an unknown id falls back to "no account".
    if (!accountTouched) {
      accountId = accounts.some((a) => a.id === defaults!.defaultAccountId) ? defaults!.defaultAccountId : null;
    }
  }

  function pickKind(k: EngineKind, initial: Choice | null = null) {
    kind = k;
    const p = programs.find((x) => x.kind === k);
    installationId = p?.defaultInstallation ?? p?.installations[0]?.id ?? null;
    choice = initial;
  }

  // Presets of the chosen program version. Keeps the choice if this version has it, else Blank.
  let presetsToken = 0;
  $effect(() => {
    const [k, inst] = [kind, installationId];
    const token = ++presetsToken;
    presetsLoading = true;
    settingsApi
      .enginePresets(k, inst)
      .then((list) => {
        if (token !== presetsToken) return;
        presets = list;
        const current = untrack(() => choice);
        const keep =
          (current?.type === "preset" && list.some((p) => p.id === current.id)) ||
          (current?.type === "template" && templates.some((t) => t.id === current.id && t.program === k));
        if (!keep) {
          const first = list.find((p) => p.blank) ?? list[0];
          const own = templates.filter((t) => t.program === k);
          choice = first
            ? { type: "preset", id: first.id }
            : own.length
              ? { type: "template", id: (own.find((t) => t.builtin) ?? own[0]).id }
              : null;
        }
        for (const p of list.filter((p) => p.hasThumbnail)) {
          const key = `${inst}:${p.id}`;
          if (untrack(() => thumbs[key])) continue;
          settingsApi.enginePresetThumbnail(k, inst, p.id).then((url) => {
            if (url) thumbs = { ...thumbs, [key]: url };
          });
        }
      })
      .catch((e) => {
        if (token === presetsToken) presets = [];
        console.error(e);
      })
      .finally(() => {
        if (token === presetsToken) presetsLoading = false;
      });
  });

  // Folder and repository names follow the project name until edited by hand.
  $effect(() => {
    const n = name;
    settingsApi.slug(n).then((s) => {
      if (!folderTouched) folderName = s;
      if (!repoTouched) repoName = s;
    });
  });

  $effect(() => {
    const [p, f] = [parentDir, folderName];
    settingsApi.checkTarget(p, f).then((r) => (targetProblem = r));
  });

  // Namespaces of the chosen account.
  $effect(() => {
    const a = account;
    namespaces = [];
    namespacesError = null;
    namespace = "";
    if (!a || !CAN_CREATE.has(a.provider) || !a.hasToken) return;
    loadingNamespaces = true;
    settingsApi
      .namespaces(a.id)
      .then((ns) => {
        if (account?.id !== a.id) return;
        namespaces = ns;
        namespace = ns[0]?.id ?? "";
      })
      .catch((e) => (namespacesError = errorText(e)))
      .finally(() => (loadingNamespaces = false));
  });

  async function browse() {
    const p = await open({ directory: true, title: "Create the project in…", defaultPath: parentDir || undefined });
    if (typeof p === "string") parentDir = p;
  }

  const stageOk = $derived.by(() => {
    switch (stage) {
      case "template":
        return !!template && !!choice && !presetsLoading && !needsUnity;
      case "project":
        return !!name.trim() && !targetProblem;
      case "hosting":
        return !willHost || (!!repoName.trim() && !namespacesError && (account?.provider !== "bitbucket" || !!namespace));
      default:
        return true;
    }
  });

  function next() {
    const i = STAGES.findIndex((s) => s.id === stage);
    if (i < STAGES.length - 1) stage = STAGES[i + 1].id;
  }
  function back() {
    const i = STAGES.findIndex((s) => s.id === stage);
    if (i > 0) stage = STAGES[i - 1].id;
  }

  async function create() {
    if (!template) return;
    stage = "running";
    steps = {};
    runError = null;
    try {
      result = await settingsApi.createProject({
        name: name.trim(),
        parentDir,
        folderName,
        templateId: template.id,
        installationId,
        presetId: preset?.id ?? null,
        accountId,
        remote: willHost ? { namespace: namespace || null, repoName: repoName.trim(), description, private: isPrivate } : null,
        invites: canInvite ? people : [],
        role,
      });
      // List it right away, even if the dialog is closed without opening it.
      onAdded(result.path);
      stage = "done";
    } catch (e) {
      runError = errorText(e);
    }
  }

  const RUN_STEPS: { id: StepId; label: string }[] = [
    { id: "folder", label: "Project folder from template" },
    { id: "git", label: "Git repository and first commit" },
    { id: "remote", label: "Repository on the host" },
    { id: "push", label: "Upload" },
    { id: "invite", label: "Invitations" },
  ];
  const ROLE_LABEL: Record<Role, string> = {
    read: "Read (clone & pull)",
    write: "Write (push)",
    maintain: "Maintain",
    admin: "Admin",
  };
</script>

<div class="backdrop" role="presentation">
  <div class="dialog" role="dialog" aria-modal="true" aria-label="New project">
    <header>
      <h2>New project</h2>
      {#if stage !== "running" && stage !== "done"}
        <ol class="stages">
          {#each STAGES as s, i}
            <li class:active={stage === s.id} class:past={STAGES.findIndex((x) => x.id === stage) > i}>
              <span class="num">{i + 1}</span>{s.label}
            </li>
          {/each}
        </ol>
      {/if}
      <span class="grow"></span>
      <button class="ghost" onclick={onClose} disabled={stage === "running" && !runError} title="Close">×</button>
    </header>

    <div class="body">
      {#if loadError}
        <div class="msg">{loadError}</div>
      {:else if stage === "template"}
        <div class="prog-tabs" role="tablist">
          {#each kinds as k (k)}
            <button role="tab" class="prog-tab" class:active={kind === k} aria-selected={kind === k} onclick={() => pickKind(k)}>
              <EngineIcon kind={k} size={16} />{#if k === "generic"}<span class="dim">◇</span>{/if}
              {PROGRAM_INFO[k].label}
            </button>
          {/each}
        </div>

        {#if program && kind !== "generic"}
          <div class="version">
            <label class="field">{PROGRAM_INFO[kind].label} version
              <select bind:value={installationId}>
                {#each program.installations as i (i.id)}
                  <option value={i.id}>{i.version ?? "unknown version"} — {i.path}</option>
                {/each}
                <option value={null}>{program.installations.length ? "Don't record a version" : "No installation found"}</option>
              </select>
            </label>
            <button class="ghost linkish" onclick={() => settingsApi.openSettings("programs")}>Manage programs ↗</button>
          </div>
        {/if}

        {#if presetsLoading && !presets.length}
          <p class="dim small">Reading the templates of this version…</p>
        {/if}
        {#each presetGroups as g (g.label)}
          {#if g.label && presetGroups.length > 1}<h3 class="group">{g.label}</h3>{:else}<div class="gap"></div>{/if}
          <div class="cards">
            {#each g.cards as c (c.key)}
              {@const p = shown(c)}
              {@const thumb = thumbs[`${installationId}:${(c.bp ?? c.cpp)!.id}`] ?? thumbs[`${installationId}:${p.id}`]}
              {@const active = choice?.type === "preset" && (choice.id === c.bp?.id || choice.id === c.cpp?.id)}
              <div
                class="card"
                class:active
                role="button"
                tabindex="0"
                aria-pressed={active}
                onclick={() => (choice = { type: "preset", id: p.id })}
                onkeydown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    choice = { type: "preset", id: p.id };
                  }
                }}
              >
                <span class="card-head">
                  {#if thumb}<img class="thumb" src={thumb} alt="" />{:else}<EngineIcon {kind} size={18} />{/if}
                  <b class="grow">{p.name}</b>
                  {#if c.bp && c.cpp}
                    <span class="variant" role="group" aria-label="Blueprint or C++">
                      {#each [["bp", "BP"], ["cpp", "C++"]] as [v, label] (v)}
                        <button
                          class:on={(v === "cpp") === p.cpp}
                          title={v === "cpp" ? "C++ (needs Visual Studio or Rider)" : "Blueprint (no compiler needed)"}
                          onclick={(e) => {
                            e.stopPropagation();
                            pickVariant(c, v as "bp" | "cpp");
                          }}>{label}</button
                        >
                      {/each}
                    </span>
                  {:else if p.cpp}<span class="badge">C++</span>{/if}
                </span>
                <span class="dim small desc">{p.description}</span>
              </div>
            {/each}
          </div>
        {/each}

        {#if ownTemplates.length}
          <h3 class="group">{presets.length ? "Your templates" : "Templates"}</h3>
          <div class="cards">
            {#each ownTemplates as t (t.id)}
              <button
                class="card"
                class:active={choice?.type === "template" && choice.id === t.id}
                onclick={() => (choice = { type: "template", id: t.id })}
              >
                <span class="card-head">
                  <EngineIcon kind={t.program} size={18} />{#if t.program === "generic"}<span class="dim">◇</span>{/if}
                  <b>{t.name}</b>
                  {#if !t.builtin}<span class="badge">custom</span>{/if}
                </span>
                <span class="dim small desc">{t.description}</span>
              </button>
            {/each}
          </div>
        {/if}

        {#if needsUnity}
          <div class="msg">Unity creates this project, but no Unity editor is selected. Add one under Settings › Programs, or pick another template.</div>
        {/if}
        {#if preset?.cpp}
          <p class="dim small">C++ template: Unreal builds the code the first time you open the project. This needs Visual Studio or Rider with the C++ game development tools.</p>
        {/if}
        <p class="dim small foot">
          Templates are managed in <button class="ghost linkish inline" onclick={() => settingsApi.openSettings("templates")}>Settings › Templates</button>.
        </p>

      {:else if stage === "project"}
        <label class="field">Project name
          <input bind:value={name} placeholder="e.g. Moonfall" use:focus />
        </label>
        <div class="cols">
          <label class="field">Location
            <div class="row">
              <input class="grow" bind:value={parentDir} placeholder="Choose a folder" />
              <button onclick={browse}>Browse…</button>
            </div>
          </label>
          <label class="field">Folder name
            <input bind:value={folderName} oninput={() => (folderTouched = true)} />
          </label>
        </div>
        {#if path}
          <div class="path mono" class:bad={!!targetProblem}>{path}</div>
        {/if}
        {#if targetProblem && name.trim()}<div class="msg">{targetProblem}</div>{/if}

      {:else if stage === "hosting"}
        <label class="field">Git account
          <div class="row">
            <select class="grow" bind:value={accountId} onchange={() => (accountTouched = true)}>
              <option value={null}>None (local project with your system git identity)</option>
              {#each accounts as a (a.id)}
                <option value={a.id}>{a.label} — {a.username} @ {a.host}{a.hasToken ? "" : " (not connected)"}</option>
              {/each}
            </select>
            <button class="ghost linkish" onclick={() => settingsApi.openSettings("accounts")}>Add account ↗</button>
          </div>
        </label>

        {#if account}
          <p class="dim small">Commits use <b>{account.authorName || "?"}</b> &lt;{account.authorEmail || "?"}&gt;. Fetch and push use this account's login.</p>
          {#if !CAN_CREATE.has(account.provider)}
            <div class="note">werk. cannot create repositories on this server. Create the repository there and add it as a remote afterwards.</div>
          {:else if !account.hasToken}
            <div class="note">This account has no token stored, so werk. cannot create repositories with it. Reconnect it under Settings › Git accounts.</div>
          {:else}
            <label class="check">
              <input type="checkbox" bind:checked={hosted} />
              <ProviderIcon name={entryOf(account).icons[0]} size={16} /> Create the repository on {account.host} and push
            </label>
            {#if hosted}
              <div class="section">
                <div class="cols">
                  <label class="field">Owner
                    <select bind:value={namespace} disabled={loadingNamespaces}>
                      {#if loadingNamespaces}<option value="">Loading…</option>{/if}
                      {#each namespaces as ns (ns.id + ns.path)}
                        <option value={ns.id}>{ns.displayName}{ns.personal ? " (you)" : ""}</option>
                      {/each}
                    </select>
                  </label>
                  <label class="field">Repository name
                    <input bind:value={repoName} oninput={() => (repoTouched = true)} />
                  </label>
                </div>
                {#if namespacesError}<div class="msg">{namespacesError}</div>{/if}
                <label class="field">Description (optional)
                  <input bind:value={description} />
                </label>
                <div class="row vis">
                  <label class="check"><input type="radio" bind:group={isPrivate} value={true} /> Private</label>
                  <label class="check"><input type="radio" bind:group={isPrivate} value={false} /> Public</label>
                </div>
              </div>

              <div class="section">
                <h3>Invite people</h3>
                {#if canInvite}
                  <p class="hint dim">
                    {account.provider === "gitlab" ? "GitLab usernames or email addresses" : "Usernames on " + account.host}, one per line or comma-separated.
                  </p>
                  <div class="cols invite">
                    <textarea rows="3" bind:value={inviteText} placeholder={account.provider === "gitlab" ? "alex\nsam@studio.com" : "alex\nsam"}></textarea>
                    <label class="field">Access
                      <select bind:value={role}>
                        {#each Object.entries(ROLE_LABEL) as [r, l]}<option value={r}>{l}</option>{/each}
                      </select>
                    </label>
                  </div>
                {:else}
                  <p class="hint dim">{account.provider === "bitbucket" ? "Bitbucket" : "This provider"} has no API for invitations. Invite people on the website after creating the project.</p>
                {/if}
              </div>
            {/if}
          {/if}
        {/if}

      {:else if stage === "summary"}
        <div class="summary">
          <div><span class="dim">Template</span> {preset ? `${preset.name}${preset.cpp ? " (C++)" : ""}` : template?.name}</div>
          {#if installation}<div><span class="dim">Version</span> {PROGRAM_INFO[kind].label} {installation.version ?? ""}</div>{/if}
          <div><span class="dim">Name</span> {name}</div>
          <div><span class="dim">Folder</span> <span class="mono">{path}</span></div>
          <div><span class="dim">Account</span> {account ? `${account.label} (${account.username} @ ${account.host})` : "System git identity"}</div>
          <div>
            <span class="dim">Hosting</span>
            {#if willHost}
              {namespaces.find((n) => n.id === namespace)?.path ?? account?.username}/{repoName} · {isPrivate ? "private" : "public"}
            {:else}Local only{/if}
          </div>
          {#if canInvite && people.length}<div><span class="dim">Invite</span> {people.join(", ")} · {ROLE_LABEL[role]}</div>{/if}
        </div>
        {#if kind === "unity" && (preset || (template?.createEngineProject && !template.sourceDir))}
          <p class="dim small">Unity creates the project in batch mode. This can take a few minutes.</p>
        {/if}

      {:else}
        <ul class="progress">
          {#each RUN_STEPS as s (s.id)}
            {@const p = steps[s.id]}
            <li class={p?.state ?? "pending"}>
              <span class="dot">
                {#if p?.state === "done"}✓{:else if p?.state === "failed"}!{:else if p?.state === "skipped"}–{:else if p?.state === "running"}<span class="spin"></span>{:else}·{/if}
              </span>
              <span class="grow">
                <span>{s.label}</span>
                {#if p?.message}<span class="dim small step-msg">{p.message}</span>{/if}
              </span>
            </li>
          {/each}
        </ul>
        {#if runError}<div class="msg">{runError}</div>{/if}
        {#if result}
          {#if result.warnings.length}
            <div class="note">
              {#each result.warnings as w}<div>{w}</div>{/each}
            </div>
          {:else}
            <div class="msg ok">Project created{result.remote ? " and published" : ""}.</div>
          {/if}
          {#if result.remote}
            <button class="ghost linkish" onclick={() => openUrl(result!.remote!.webUrl)}>Open {result.remote.fullName} on the web ↗</button>
          {/if}
        {/if}
      {/if}
    </div>

    <footer>
      {#if stage === "done" && result}
        <span class="grow"></span>
        <button onclick={onClose}>Close</button>
        <button class="primary" onclick={() => onCreated(result!.path)}>Open project</button>
      {:else if stage === "running"}
        <span class="grow"></span>
        {#if runError}<button onclick={() => (stage = "summary")}>Back</button>{/if}
      {:else}
        {#if stage !== "template"}<button onclick={back}>Back</button>{/if}
        <span class="grow"></span>
        <button class="ghost" onclick={onClose}>Cancel</button>
        {#if stage === "summary"}
          <button class="primary" onclick={create}>Create project</button>
        {:else}
          <button class="primary" disabled={!stageOk} onclick={next}>Next</button>
        {/if}
      {/if}
    </footer>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.6);
    display: grid;
    place-items: center;
    z-index: 50;
  }
  .dialog {
    width: min(820px, calc(100vw - 48px));
    height: min(680px, calc(100vh - 48px));
    display: flex;
    flex-direction: column;
    background: var(--bg-2);
    border: 1px solid var(--border);
    border-radius: 12px;
    box-shadow: 0 20px 60px rgba(0, 0, 0, 0.6);
  }
  header,
  footer {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 16px;
  }
  header {
    border-bottom: 1px solid var(--border);
  }
  footer {
    border-top: 1px solid var(--border);
  }
  h2 {
    margin: 0;
    font-size: 15px;
  }
  h3 {
    margin: 0 0 4px;
    font-size: 13px;
  }
  .stages {
    display: flex;
    gap: 14px;
    list-style: none;
    margin: 0 0 0 18px;
    padding: 0;
    font-size: 12px;
    color: var(--text-dim);
  }
  .stages li {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .stages li.active {
    color: var(--text);
    font-weight: 600;
  }
  .num {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    border: 1px solid var(--border-hover);
    display: inline-grid;
    place-items: center;
    font-size: 10px;
  }
  .active .num {
    background: var(--accent);
    color: var(--accent-fg);
    border-color: var(--accent);
  }
  .past .num {
    border-color: var(--text-dim);
  }
  .body {
    flex: 1;
    overflow: auto;
    padding: 18px 22px;
  }
  .lead {
    margin: 0 0 12px;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 8px;
  }
  .card {
    text-align: left;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 12px;
    background: var(--bg);
  }
  div.card {
    border: 1px solid var(--border);
    border-radius: 5px;
    cursor: pointer;
  }
  div.card:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .variant {
    display: inline-flex;
    flex: none;
    border: 1px solid var(--border);
    border-radius: 4px;
    overflow: hidden;
  }
  .variant button {
    border: 0;
    border-radius: 0;
    padding: 1px 6px;
    font-size: 10px;
    background: transparent;
    color: var(--text-dim);
  }
  .variant button + button {
    border-left: 1px solid var(--border);
  }
  .variant button.on {
    background: var(--accent);
    color: var(--accent-fg);
  }
  .card:hover {
    background: var(--accent-soft);
  }
  .card.active {
    border-color: var(--accent);
    background: var(--selection);
  }
  .prog-tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .prog-tab {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    background: var(--bg);
  }
  .prog-tab.active {
    border-color: var(--accent);
    background: var(--selection);
  }
  .group {
    margin: 18px 0 8px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-dim);
  }
  .gap {
    height: 14px;
  }
  .thumb {
    width: 32px;
    height: 32px;
    border-radius: 4px;
    object-fit: cover;
    flex: none;
  }
  .desc {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .card-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .version {
    display: flex;
    align-items: flex-end;
    gap: 10px;
    margin-top: 18px;
  }
  .version .field {
    flex: 1;
    margin-bottom: 0;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-bottom: 12px;
    color: var(--text-dim);
    font-size: 12px;
  }
  .field input,
  .field select,
  textarea {
    color: var(--text);
    font-size: 13px;
  }
  select {
    font: inherit;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 6px 8px;
  }
  .cols {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
  }
  .invite {
    grid-template-columns: 2fr 1fr;
    align-items: start;
  }
  textarea {
    resize: vertical;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .vis {
    gap: 18px;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 6px 0 10px;
  }
  .section {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 12px 14px;
    margin: 8px 0 12px;
    background: var(--bg);
  }
  .hint {
    margin: 0 0 8px;
    font-size: 12px;
  }
  .path {
    font-size: 12px;
    padding: 8px 10px;
    border-radius: 6px;
    background: var(--bg);
    border: 1px solid var(--border);
    color: var(--text-dim);
  }
  .path.bad {
    border-color: var(--deleted);
  }
  .linkish {
    color: var(--text);
    text-decoration: underline;
    text-underline-offset: 3px;
    white-space: nowrap;
  }
  .inline {
    padding: 0;
  }
  .foot {
    margin-top: 18px;
  }
  .badge {
    font-size: 10px;
    text-transform: uppercase;
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 0 4px;
    color: var(--text-dim);
  }
  .small {
    font-size: 11px;
  }
  .note {
    padding: 8px 10px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--modified);
    margin: 8px 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .msg {
    padding: 8px 10px;
    border-radius: 5px;
    background: var(--deleted-bg);
    color: var(--deleted);
    margin: 10px 0;
    white-space: pre-wrap;
  }
  .msg.ok {
    background: var(--added-bg);
    color: var(--added);
  }
  .summary {
    display: grid;
    gap: 8px;
  }
  .summary > div {
    display: grid;
    grid-template-columns: 90px 1fr;
    gap: 10px;
  }
  .progress {
    list-style: none;
    padding: 0;
    margin: 0 0 12px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .progress li {
    display: flex;
    gap: 12px;
    align-items: flex-start;
  }
  .progress li .grow {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .progress li.pending,
  .progress li.skipped {
    color: var(--text-dim);
  }
  .dot {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    border: 1px solid var(--border-hover);
    display: grid;
    place-items: center;
    font-size: 11px;
    flex: none;
  }
  .done .dot {
    background: var(--accent);
    color: var(--accent-fg);
    border-color: var(--accent);
  }
  .failed .dot {
    border-color: var(--deleted);
    color: var(--deleted);
  }
  .step-msg {
    word-break: break-all;
  }
  .spin {
    width: 10px;
    height: 10px;
    border: 2px solid var(--text-dim);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
