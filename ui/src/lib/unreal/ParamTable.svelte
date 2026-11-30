<script lang="ts">
  import type { ParameterChange, ParameterKind } from "../api";
  import { assetName, swatch } from "./values";

  // Material instance parameters: one row per parameter, before and after.
  // A missing value means the parameter is not overridden and uses the parent's.
  let { rows, single = false }: { rows: ParameterChange[]; single?: boolean } = $props();

  const changed = $derived(rows.filter((r) => r.status));
  let onlyChanges = $state(true);
  const shown = $derived(single || !onlyChanges ? rows : changed);

  const KIND: Record<ParameterKind, string> = {
    parent: "Parent",
    scalar: "Scalar",
    vector: "Vector",
    doubleVector: "Vector",
    texture: "Texture",
    textureCollection: "Texture collection",
    runtimeVirtualTexture: "Virtual texture",
    sparseVolumeTexture: "Volume texture",
    font: "Font",
    staticSwitch: "Static switch",
    componentMask: "Component mask",
  };
  const SIGN = { added: "+", removed: "−", changed: "~" } as const;
</script>

<section>
  <h4>
    Parameters <span class="count">{single ? rows.length : `${changed.length} changed`}</span>
    {#if !single && changed.length < rows.length}
      <button class="ghost tiny" onclick={() => (onlyChanges = !onlyChanges)}>
        {onlyChanges ? `Show all ${rows.length}` : "Only changes"}
      </button>
    {/if}
  </h4>
  {#if shown.length}
    <table>
      <thead>
        <tr>
          <th class="name">Parameter</th>
          {#if !single}<th>Before</th>{/if}
          <th>{single ? "Value" : "After"}</th>
        </tr>
      </thead>
      <tbody>
        {#each shown as r (r.kind + r.name)}
          <tr class={r.status ?? ""}>
            <td class="name">
              <div class="name-cell">
                <span class="sign">{r.status ? SIGN[r.status] : ""}</span>
                <span class="pname" title={r.name}>{r.kind === "parent" ? "Parent material" : r.name}</span>
                {#if r.kind !== "parent"}<span class="ptype">{KIND[r.kind]}</span>{/if}
              </div>
            </td>
            {#if !single}<td class="value before">{@render value(r.before)}</td>{/if}
            <td class="value after">{@render value(r.after)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {:else}
    <p class="hint dim">No parameter changed.</p>
  {/if}
</section>

{#snippet value(v: string | null)}
  {#if v === null}
    <span class="dim inherit">parent value</span>
  {:else}
    {@const color = swatch(v)}
    {#if color}<span class="swatch" style="background: {color}"></span>{/if}
    <span class="mono val" title={v}>{assetName(v)}</span>
  {/if}
{/snippet}

<style>
  section {
    padding: 8px 0;
  }
  h4 {
    margin: 0;
    padding: 4px 12px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-dim);
    display: flex;
    gap: 8px;
    align-items: center;
  }
  h4 button {
    margin-left: auto;
    text-transform: none;
    letter-spacing: 0;
    font-weight: normal;
  }
  .count {
    font-weight: normal;
  }
  table {
    width: calc(100% - 24px);
    margin: 4px 12px;
    border-collapse: collapse;
    font-size: 12px;
    table-layout: fixed;
  }
  th {
    text-align: left;
    font-weight: normal;
    color: var(--text-dim);
    font-size: 11px;
    padding: 2px 8px;
    border-bottom: 1px solid var(--border);
  }
  td {
    padding: 4px 8px;
    border-bottom: 1px solid var(--border);
    vertical-align: middle;
    overflow-wrap: anywhere;
  }
  td.value {
    border-left: 1px solid var(--border);
  }
  th.name {
    width: 40%;
  }
  .name-cell {
    display: flex;
    gap: 6px;
    align-items: baseline;
    min-width: 0;
  }
  .pname {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sign {
    width: 10px;
    flex: none;
  }
  .ptype {
    flex: none;
    font-size: 11px;
    color: var(--text-dim);
  }
  tr.added .sign {
    color: var(--added);
  }
  tr.removed .sign {
    color: var(--deleted);
  }
  tr.changed .sign {
    color: var(--modified);
  }
  tr.added td.after,
  tr.changed td.after {
    background: var(--added-bg);
  }
  tr.removed td.before,
  tr.changed td.before {
    background: var(--deleted-bg);
  }
  .inherit {
    font-style: italic;
  }
  .swatch {
    display: inline-block;
    width: 12px;
    height: 12px;
    margin-right: 6px;
    border: 1px solid var(--border);
    border-radius: 2px;
    vertical-align: -2px;
  }
  .hint {
    padding: 4px 12px;
    margin: 0;
    font-size: 12px;
  }
</style>
