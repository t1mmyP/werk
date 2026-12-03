<script lang="ts">
  import DOMPurify from "dompurify";
  import { marked } from "marked";
  import { onMount } from "svelte";
  import { errorText } from "../lib/api";
  import {
    onUpdateAvailable,
    onUpdateProgress,
    updateApi,
    type UpdateProgress,
    type UpdateStatus,
  } from "../lib/updateApi";

  let status = $state<UpdateStatus | null>(null);
  let checking = $state(false);
  /** Result of the last manual check that found nothing. */
  let upToDate = $state(false);
  let progress = $state<UpdateProgress | null>(null);
  let installing = $state(false);
  let error = $state<string | null>(null);

  onMount(() => {
    updateApi.status().then(
      (s) => {
        status = s;
        // Opened from the hint, or for the first time: look right away.
        if (s.enabled && !s.available) check();
      },
      (e) => (error = errorText(e)),
    );
    const unAvailable = onUpdateAvailable(() => updateApi.status().then((s) => (status = s)));
    const unProgress = onUpdateProgress((p) => (progress = p));
    return () => {
      unAvailable.then((f) => f());
      unProgress.then((f) => f());
    };
  });

  async function check() {
    checking = true;
    error = null;
    upToDate = false;
    try {
      status = await updateApi.check();
      upToDate = !status.available;
    } catch (e) {
      error = errorText(e);
    } finally {
      checking = false;
    }
  }

  let switching = $state(false);

  async function setNightly(nightly: boolean) {
    switching = true;
    error = null;
    upToDate = false;
    try {
      status = await updateApi.setChannel(nightly ? "nightly" : "stable");
    } catch (e) {
      error = errorText(e);
      status = await updateApi.status();
      return;
    } finally {
      switching = false;
    }
    if (status.enabled) await check();
  }

  /** Nightly builds carry a `-nightly.` pre-release suffix in their version. */
  const runningNightly = $derived(status?.currentVersion.includes("-nightly") ?? false);

  async function download() {
    error = null;
    progress = { downloaded: 0, total: null };
    if (status) status.downloading = true;
    try {
      status = await updateApi.download();
    } catch (e) {
      error = errorText(e);
      status = await updateApi.status();
    } finally {
      progress = null;
    }
  }

  async function install() {
    installing = true;
    error = null;
    try {
      await updateApi.apply(); // restarts werk. on success
    } catch (e) {
      error = errorText(e);
    } finally {
      installing = false;
    }
  }

  const notes = $derived.by(() => {
    const md = status?.available?.notes;
    if (!md) return "";
    return DOMPurify.sanitize(marked.parse(md, { async: false, gfm: true }) as string);
  });

  const percent = $derived(
    progress?.total ? Math.min(100, Math.round((progress.downloaded / progress.total) * 100)) : null,
  );

  function mb(n: number) {
    return `${(n / 1024 / 1024).toFixed(1)} MB`;
  }
  function formatDate(seconds: number) {
    return new Date(seconds * 1000).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
  }
</script>

<div class="pane-body">
  <div class="inner">
    <h2>Updates</h2>
    <p class="lead dim">werk. looks for new versions on start-up and every few hours.</p>

    {#if status}
      <div class="section">
        <h3>Installed version</h3>
        <div class="row">
          <span class="version mono">{status.currentVersion}</span>
          <span class="badge" class:nightly={runningNightly}>{runningNightly ? "Nightly" : "Stable"}</span>
          <span class="grow"></span>
          {#if status.enabled}
            <button disabled={checking || switching || status.downloading || installing} onclick={check}>
              {checking ? "Checking…" : "Check for updates"}
            </button>
          {/if}
        </div>
        {#if !status.enabled}
          <p class="hint dim">This build cannot update itself. Updates are only available in released builds.</p>
        {:else if upToDate}
          <p class="hint dim">werk. is up to date.</p>
        {/if}
      </div>

      <div class="section">
        <h3>Channel</h3>
        <label class="check">
          <input
            type="checkbox"
            checked={status.channel === "nightly"}
            disabled={!status.enabled || switching || checking || status.downloading || installing}
            onchange={(e) => setNightly(e.currentTarget.checked)}
          />
          Get nightly builds
        </label>
        <p class="hint dim">
          Nightly builds are made automatically from the latest development state, at most once a day. They bring new
          features early but are less tested. You also still get stable releases when they are newer.
        </p>
        {#if status.channel === "stable" && runningNightly}
          <p class="hint dim">
            You are running a nightly build. werk. does not go back to an older version by itself: you get the next
            stable release as soon as it is newer than this build. To go back right away, install the latest stable
            release from GitHub.
          </p>
        {/if}
      </div>

      {#if status.available}
        {@const a = status.available}
        <div class="section">
          <h3>werk. {a.version} is available</h3>
          {#if a.date}<p class="hint dim">Released {formatDate(a.date)}</p>{/if}

          {#if notes}
            <div class="notes markdown">{@html notes}</div>
          {/if}

          {#if status.downloading}
            <div class="progress" aria-label="Download progress">
              <div class="bar" class:indeterminate={percent === null} style:width={percent === null ? "30%" : `${percent}%`}></div>
            </div>
            <p class="hint dim">
              Downloading…
              {#if progress?.total}{mb(progress.downloaded)} of {mb(progress.total)}{:else if progress}{mb(progress.downloaded)}{/if}
            </p>
          {/if}

          <div class="actions">
            <span class="grow"></span>
            {#if status.downloaded}
              <button class="primary" disabled={installing} onclick={install}>
                {installing ? "Installing…" : "Install and restart"}
              </button>
            {:else}
              <button class="primary" disabled={status.downloading} onclick={download}>Download update</button>
            {/if}
          </div>
        </div>
      {/if}
    {/if}

    {#if error}<div class="msg">{error}</div>{/if}
  </div>
</div>

<style>
  .badge.nightly {
    color: var(--nightly);
    background: var(--nightly-bg);
    border-color: color-mix(in srgb, var(--nightly) 55%, transparent);
  }
  .version {
    font-size: 15px;
    font-weight: 600;
  }
  .row + .hint {
    margin: 10px 0 0;
  }
  .notes {
    max-height: 320px;
    overflow: auto;
    border: 1px solid var(--border);
    background: var(--bg);
    padding: 10px 14px;
    margin: 0 0 12px;
    font-size: 13px;
  }
  .progress {
    height: 4px;
    background: var(--bg-3);
    overflow: hidden;
    margin: 4px 0 6px;
  }
  .bar {
    height: 100%;
    background: var(--accent);
    transition: width 0.2s;
  }
  .bar.indeterminate {
    animation: slide 1.2s ease-in-out infinite;
  }
  @keyframes slide {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(340%);
    }
  }
</style>
