<script lang="ts">
  import type { Snippet } from "svelte";
  import type { FileDiff } from "./api";
  import { highlightLines, languageFor } from "./highlight";

  let {
    diff,
    loading = false,
    actions,
  }: { diff: FileDiff | null; loading?: boolean; actions?: Snippet } = $props();

  /**
   * Highlighted HTML per hunk line, or null for plain text. Each hunk's old side
   * (context + deletions) and new side (context + additions) is highlighted as
   * one piece, so strings and comments spanning lines are coloured correctly.
   */
  const highlighted = $derived.by(() => {
    if (!diff || diff.isBinary) return null;
    const lang = languageFor(diff.path);
    if (!lang) return null;
    return diff.hunks.map((hunk) => {
      const oldIdx: number[] = [];
      const newIdx: number[] = [];
      hunk.lines.forEach((l, i) => {
        if (l.origin !== "+") oldIdx.push(i);
        if (l.origin !== "-") newIdx.push(i);
      });
      const oldHtml = highlightLines(oldIdx.map((i) => hunk.lines[i].content), lang);
      const newHtml = highlightLines(newIdx.map((i) => hunk.lines[i].content), lang);
      if (!oldHtml || !newHtml) return null;
      const out: string[] = new Array(hunk.lines.length);
      oldIdx.forEach((i, k) => (out[i] = oldHtml[k]));
      newIdx.forEach((i, k) => (out[i] = newHtml[k]));
      return out;
    });
  });
</script>

<div class="diff">
  {#if loading}
    <div class="empty dim">Loading…</div>
  {:else if !diff}
    <div class="empty dim">Select a file to see its changes</div>
  {:else}
    <div class="header">
      <span class="kind kind-{diff.kind}">{diff.kind[0].toUpperCase()}</span>
      {#if diff.oldPath}<span class="dim">{diff.oldPath} →</span>{/if}
      <span>{diff.path}</span>
      {#if actions}<span class="spacer"></span>{@render actions()}{/if}
    </div>
    {#if diff.isBinary}
      <div class="empty dim">Binary file — no text diff available</div>
    {:else if diff.hunks.length === 0}
      <div class="empty dim">No content changes</div>
    {:else}
      <div class="body mono">
        {#each diff.hunks as hunk, h}
          {@const hl = highlighted?.[h]}
          <div class="hunk-header">{hunk.header}</div>
          {#each hunk.lines as line, i}
            <div class="line" class:add={line.origin === "+"} class:del={line.origin === "-"}>
              <span class="no">{line.oldLineno ?? ""}</span>
              <span class="no">{line.newLineno ?? ""}</span>
              <span class="origin">{line.origin}</span>
              {#if hl}
                <span class="content">{@html hl[i]}</span>
              {:else}
                <span class="content">{line.content}</span>
              {/if}
            </div>
          {/each}
        {/each}
        {#if diff.truncated}
          <div class="empty dim">Diff truncated — file is too large to show completely</div>
        {/if}
      </div>
    {/if}
  {/if}
</div>

<style>
  .diff {
    height: 100%;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .header {
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-2);
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .spacer {
    flex: 1;
  }
  .empty {
    padding: 24px;
    text-align: center;
  }
  .body {
    flex: 1;
    overflow: auto;
    font-size: 12px;
    line-height: 1.55;
  }
  .hunk-header {
    color: var(--text-dim);
    background: var(--bg-2);
    padding: 2px 12px;
    position: sticky;
    left: 0;
  }
  .line {
    display: flex;
    white-space: pre;
    min-width: max-content;
  }
  .line.add {
    background: var(--added-bg);
  }
  .line.del {
    background: var(--deleted-bg);
  }
  .no {
    width: 48px;
    flex: none;
    text-align: right;
    padding-right: 8px;
    color: var(--text-dim);
    user-select: none;
    opacity: 0.7;
  }
  .origin {
    width: 18px;
    flex: none;
    text-align: center;
    user-select: none;
  }
  .add .origin {
    color: var(--added);
  }
  .del .origin {
    color: var(--deleted);
  }
  .content {
    padding-right: 16px;
  }
</style>
