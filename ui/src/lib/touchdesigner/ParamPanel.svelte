<script lang="ts">
  import type { ToeDataChange, ToeLink, ToeNode, ToeParam } from "../api";
  import { DATA_LABEL, familyColor, opPath } from "./td";

  // The selected operator's parameters, laid out like TouchDesigner's
  // parameter dialog: name on the left, value field on the right; values
  // that evaluate an expression are blue. Changed parameters show the old
  // value above the new one. DAT contents show as a line diff.
  let {
    node,
    links = [],
    single = false,
    settings = null,
  }: {
    node: ToeNode | null;
    /** Wires of the network the node is in. */
    links?: ToeLink[];
    single?: boolean;
    /** Project-wide settings, shown instead of a node. */
    settings?: ToeDataChange[] | null;
  } = $props();

  let showAll = $state(false);
  /** The whole operator was added or removed: its parameters are just listed. */
  const whole = $derived(node?.status === "added" || node?.status === "removed");
  const changedParams = $derived(node?.params.filter((p) => p.changed) ?? []);
  const params = $derived(
    single || showAll || whole ? (node?.params ?? []) : changedParams,
  );
  const inputs = $derived(
    node ? links.filter((l) => l.to === node.name).sort((a, b) => Number(a.comp) - Number(b.comp) || a.index - b.index) : [],
  );
  const content = $derived(node?.data.filter((d) => d.content) ?? []);
  const stored = $derived(node?.data.filter((d) => !d.content) ?? []);
  const SIGN = { added: "+", removed: "−", changed: "~" } as const;
</script>

{#snippet value(p: ToeParam | null, cls: string)}
  {#if !p}
    <div class="field {cls} default">default</div>
  {:else}
    <div class="field {cls}" class:expr={p.expressionMode} title={p.expr ? `Expression: ${p.expr}` : p.value}>
      {#if p.expressionMode && p.expr}
        <span class="ex">{p.expr}</span>
        {#if p.value !== ""}<span class="evald">{p.value}</span>{/if}
      {:else}
        {p.value === "" ? " " : p.value}
        {#if p.expr}<span class="stored">ƒ {p.expr}</span>{/if}
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet dataBlock(d: ToeDataChange, label: string)}
  <section class="data">
    <h5 class={single ? "" : (d.status ?? "")}>
      {#if d.status && !single}<span class="sign">{SIGN[d.status]}</span>{/if}
      {label}
    </h5>
    {#if d.lines.length && !single}
      <div class="code mono">
        {#each d.lines as l, i (i)}
          {#if l.origin === "…"}
            <div class="skip">⋯</div>
          {:else}
            <div class="line" class:add={l.origin === "+"} class:del={l.origin === "-"}>
              <span class="no">{l.origin === "+" ? l.newNo : l.oldNo}</span>
              <span class="o">{l.origin}</span>
              <span class="t">{l.text}</span>
            </div>
          {/if}
        {/each}
      </div>
    {:else if d.text != null}
      <pre class="code mono plain">{d.text}{#if d.truncated}{"\n"}…{/if}</pre>
    {:else}
      <div class="dim small pad">Binary data</div>
    {/if}
  </section>
{/snippet}

<aside class="panel">
  {#if settings}
    <div class="head">
      <span class="chip" style="--fam: #777">TOE</span>
      <span class="title">Project settings</span>
    </div>
    <div class="scroll">
      {#each settings as d (d.kind)}
        {@render dataBlock(d, DATA_LABEL[d.kind] ?? d.kind)}
      {/each}
    </div>
  {:else if node}
    <div class="head">
      <span class="chip" style="--fam: {familyColor(node.family)}">{node.family}</span>
      <div class="titles">
        <span class="title">{node.name}</span>
        <span class="sub mono">{node.opType} · {opPath(node.path)}</span>
      </div>
      {#if node.status && !single}<span class="status {node.status}">{node.status}</span>{/if}
    </div>
    <div class="scroll">
      {#if node.props.length && !single}
        <section>
          <h5>Operator</h5>
          {#each node.props as p (p.name)}
            <div class="row">
              <span class="pname">{p.name}</span>
              <div class="vals">
                <div class="field before">{p.before ?? "—"}</div>
                <div class="field after">{p.after ?? "—"}</div>
              </div>
            </div>
          {/each}
        </section>
      {/if}

      <section>
        <h5>
          Parameters
          {#if !single && !whole}
            <span class="count">{changedParams.length} changed</span>
            <button class="ghost tiny toggle" onclick={() => (showAll = !showAll)}>{showAll ? "Changed only" : "Show all"}</button>
          {/if}
        </h5>
        {#each params as p (p.name)}
          <div class="row" class:changed={p.changed && !single && !whole}>
            <span class="pname" title={p.name}>{p.name}</span>
            <div class="vals">
              {#if p.changed && !single && !whole}
                {@render value(p.before, "before")}
                {@render value(p.after, "after")}
              {:else}
                {@render value(p.after ?? p.before, "")}
              {/if}
            </div>
          </div>
        {:else}
          <div class="dim small pad">
            {single || showAll ? "All parameters are at their defaults." : "No parameter changes."}
          </div>
        {/each}
      </section>

      {#if inputs.length}
        <section>
          <h5>Inputs</h5>
          {#each inputs as l (l.index + String(l.comp) + l.from + l.status)}
            <div class="row input {single ? '' : (l.status ?? '')}">
              <span class="pname">{l.comp ? "COMP in" : "in"} {l.index}</span>
              <span class="src mono">
                {#if l.status && !single}<span class="sign">{SIGN[l.status]}</span>{/if}
                {l.from}{#if l.fromOutput}/{l.fromOutput}{/if}
              </span>
            </div>
          {/each}
        </section>
      {/if}

      {#each content as d (d.kind)}
        {@render dataBlock(d, DATA_LABEL[d.kind] ?? d.kind)}
      {/each}

      {#if stored.length}
        <details class="state">
          <summary>
            Stored state
            {#if !single && stored.some((d) => d.status)}<span class="count">changed</span>{/if}
          </summary>
          <p class="dim small pad">Values TouchDesigner saves while it runs (panel values, channel data). They change without anyone editing the operator.</p>
          {#each stored as d (d.kind)}
            {@render dataBlock(d, DATA_LABEL[d.kind] ?? d.kind)}
          {/each}
        </details>
      {/if}
    </div>
  {:else}
    <div class="empty dim">Select an operator to see its parameters.</div>
  {/if}
</aside>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    min-height: 0;
    height: 100%;
    background: #1f1f1f;
    font-size: 12px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    background: #282828;
    border-bottom: 1px solid #111;
  }
  .chip {
    flex: none;
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.03em;
    padding: 2px 5px;
    border-radius: 2px;
    color: #fff;
    background: color-mix(in srgb, var(--fam) 70%, #111);
  }
  .titles {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .title {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    font-size: 11px;
    color: var(--text-dim);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .status {
    margin-left: auto;
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }
  .status.added {
    color: var(--added);
  }
  .status.removed {
    color: var(--deleted);
  }
  .status.changed {
    color: var(--modified);
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding-bottom: 12px;
  }
  section {
    padding: 4px 0 6px;
  }
  h5,
  summary {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    padding: 6px 10px 4px;
    font-size: 11px;
    font-weight: 600;
    color: #a9a9a9;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  summary {
    cursor: pointer;
  }
  h5.added .sign {
    color: var(--added);
  }
  h5.removed .sign {
    color: var(--deleted);
  }
  h5.changed .sign {
    color: var(--modified);
  }
  .count {
    font-weight: normal;
    text-transform: none;
    letter-spacing: 0;
    color: var(--text-dim);
  }
  .toggle {
    margin-left: auto;
    text-transform: none;
    letter-spacing: 0;
  }
  .row {
    display: grid;
    grid-template-columns: minmax(70px, 38%) 1fr;
    gap: 8px;
    padding: 2px 10px;
    align-items: start;
  }
  .row.changed {
    background: rgba(227, 179, 65, 0.06);
  }
  .pname {
    text-align: right;
    color: #bdbdbd;
    padding-top: 3px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .vals {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .field {
    background: #121212;
    border: 1px solid #2f2f2f;
    border-radius: 2px;
    padding: 2px 6px;
    color: #e6e6e6;
    font-family: var(--mono);
    font-size: 11.5px;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
    min-height: 20px;
  }
  .field.expr .ex {
    color: #6fb4ff;
  }
  .evald,
  .stored {
    display: block;
    color: #777;
    font-size: 10.5px;
  }
  .field.default {
    color: #6d6d6d;
    font-style: italic;
  }
  .field.before {
    background: color-mix(in srgb, var(--deleted) 14%, #121212);
    border-color: color-mix(in srgb, var(--deleted) 45%, #2f2f2f);
    text-decoration: line-through;
    text-decoration-color: color-mix(in srgb, var(--deleted) 70%, transparent);
  }
  .field.after {
    background: color-mix(in srgb, var(--added) 14%, #121212);
    border-color: color-mix(in srgb, var(--added) 45%, #2f2f2f);
  }
  .src {
    padding-top: 3px;
    overflow-wrap: anywhere;
  }
  .input.added .src {
    color: var(--added);
  }
  .input.removed .src {
    color: var(--deleted);
    text-decoration: line-through;
  }
  .sign {
    margin-right: 4px;
  }
  .code {
    margin: 0 10px;
    background: #121212;
    border: 1px solid #2f2f2f;
    border-radius: 2px;
    font-size: 11px;
    line-height: 1.5;
    max-height: 420px;
    overflow: auto;
  }
  .plain {
    padding: 4px 6px;
    white-space: pre;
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
    width: 34px;
    flex: none;
    text-align: right;
    padding-right: 6px;
    color: #666;
    user-select: none;
  }
  .o {
    width: 14px;
    flex: none;
    text-align: center;
    user-select: none;
  }
  .add .o {
    color: var(--added);
  }
  .del .o {
    color: var(--deleted);
  }
  .t {
    padding-right: 10px;
  }
  .skip {
    color: #666;
    text-align: center;
    background: #1a1a1a;
  }
  .state {
    margin-top: 4px;
  }
  .small {
    font-size: 11px;
  }
  .pad {
    padding: 2px 10px 6px;
    margin: 0;
  }
  .empty {
    padding: 24px;
    text-align: center;
  }
</style>
