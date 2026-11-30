<script lang="ts">
  import type { GraphRow } from "./api";

  let {
    row,
    lanes,
    height = 26,
    worktree = false,
    head = false,
    dashed = false,
  }: {
    row: GraphRow;
    lanes: number;
    height?: number;
    /** The "Uncommitted changes" row: hollow dashed dot, dashed line down to HEAD. */
    worktree?: boolean;
    /** The commit HEAD points at: ringed dot. */
    head?: boolean;
    /** Lane 0 still carries the dashed worktree → HEAD link through this row. */
    dashed?: boolean;
  } = $props();

  const LANE = 14;
  const COLORS = ["#5b9dff", "#4fbf6a", "#e3b341", "#e5605a", "#b386f0", "#3fc1c9", "#f78c6c", "#c3e88d"];
  const x = (col: number) => col * LANE + LANE / 2;
  const color = (i: number) => COLORS[i % COLORS.length];
  const mid = $derived(height / 2);

  function path(from: number, to: number, y1: number, y2: number): string {
    const [x1, x2] = [x(from), x(to)];
    if (x1 === x2) return `M${x1},${y1} L${x2},${y2}`;
    const ym = (y1 + y2) / 2;
    return `M${x1},${y1} C${x1},${ym} ${x2},${ym} ${x2},${y2}`;
  }

  /** Segments of the worktree → HEAD link are drawn dashed and dimmed. */
  function isDashed(s: GraphRow["segments"][number]): boolean {
    if (worktree) return s.kind === "out";
    return dashed && s.from === 0 && s.to === 0 && s.kind !== "out";
  }
</script>

<svg width={Math.max(lanes, 1) * LANE} {height} class="graph">
  {#each row.segments as s}
    {@const [y1, y2] = s.kind === "pass" ? [0, height] : s.kind === "in" ? [0, mid] : [mid, height]}
    {@const d = isDashed(s)}
    <path
      d={path(s.from, s.to, y1, y2)}
      stroke={d ? "var(--text-dim)" : color(s.color)}
      stroke-width="2"
      stroke-dasharray={d ? "3 3" : undefined}
      fill="none"
    />
  {/each}
  {#if worktree}
    <circle cx={x(row.column)} cy={mid} r="4.5" fill="var(--bg)" stroke="var(--text)" stroke-width="1.5" stroke-dasharray="2.5 2" />
  {:else}
    {#if head}
      <circle cx={x(row.column)} cy={mid} r="7" fill="none" stroke={color(row.column)} stroke-width="1.5" opacity="0.6" />
    {/if}
    <circle
      cx={x(row.column)}
      cy={mid}
      r={row.commit.parents.length > 1 ? 3.5 : 4.5}
      fill={row.commit.parents.length > 1 ? "var(--bg)" : color(row.column)}
      stroke={color(row.column)}
      stroke-width="2"
    />
  {/if}
</svg>

<style>
  .graph {
    flex: none;
    display: block;
    overflow: visible;
  }
</style>
