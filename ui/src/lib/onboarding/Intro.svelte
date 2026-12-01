<script lang="ts">
  import "@fontsource/bitcount-single/latin-500.css";
  import { onMount } from "svelte";
  import { expoOut } from "svelte/easing";
  import { fade } from "svelte/transition";

  let { onDone }: { onDone: () => void } = $props();

  // One logo for the whole intro: it never leaves the screen. The definition is
  // built around it (it is the headword), and the word family types on it.
  type Phase = "logo" | "define" | "family";
  let phase = $state<Phase>("logo");
  /** Bumped on every phase change: a running animation stops when it no longer matches. */
  let run = 0;
  let alive = true;
  onMount(() => () => {
    alive = false;
  });

  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
  const reduced = typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;

  function go(next: Phase) {
    phase = next;
    const token = ++run;
    const live = () => alive && run === token;
    if (next === "define") define(live);
    else if (next === "family") family(live);
  }

  // ---- the logo ------------------------------------------------------------

  let markEl = $state<HTMLElement | null>(null);
  let suffixEl = $state<HTMLElement | null>(null);
  /** Width of the "." slot, locked once the endings start changing so "werk" stays put. */
  let slot = $state<number | null>(null);
  /** Moves the logo left while the longer words are shown, so "werkstatt" still fits. */
  let shift = $state(0);

  // ---- definition ----------------------------------------------------------

  type Seg = { t: string; b?: boolean; i?: boolean; hl?: boolean };
  const SEGS: Seg[] = [
    { t: "Werk", b: true },
    { t: " (noun, neuter; " },
    { t: "das Werk", i: true },
    { t: ", genitive " },
    { t: "des Werks/Werkes", i: true },
    { t: ", plural " },
    { t: "die Werke", i: true },
    { t: ") means above all " },
    { t: "a factory: a production plant where raw material is turned into finished work", hl: true },
    { t: ", step by step, by people and machines working together." },
  ];
  const TOTAL = SEGS.reduce((n, s) => n + s.t.length, 0);
  const OFFSETS = SEGS.map((_, i) => SEGS.slice(0, i).reduce((n, s) => n + s.t.length, 0));
  /** The highlighted part types faster. */
  const HL_FROM = OFFSETS[SEGS.findIndex((s) => s.hl)];
  const MEANINGS = [
    { word: "a works", text: "the plant itself – Stahlwerk (steelworks), Sägewerk (sawmill)" },
    { word: "a mechanism", text: "the machinery inside – Triebwerk (engine), Uhrwerk (clockwork)" },
    { word: "ex works", text: "as it leaves the factory – ab Werk, Werkseinstellungen (factory settings)" },
  ];

  let typed = $state(0);
  let meanings = $state(0);
  let defineDone = $state(false);

  async function define(live: () => boolean) {
    typed = 0;
    meanings = 0;
    defineDone = false;
    // Let the logo glide up and the badge/phonetic settle first.
    await sleep(reduced ? 0 : 900);
    while (live() && typed < TOTAL) {
      // A little uneven, like someone typing; faster through the long highlighted part.
      typed += reduced ? TOTAL : 1;
      await sleep(typed > HL_FROM ? 11 : 16 + Math.random() * 18);
    }
    for (let i = 0; i < MEANINGS.length; i++) {
      await sleep(320);
      if (!live()) return;
      meanings = i + 1;
    }
    await sleep(500);
    if (!live()) return;
    defineDone = true;
    await sleep(2600);
    if (live()) go("family");
  }

  // ---- word family ---------------------------------------------------------

  const FAMILY = [
    { suffix: "", gloss: "a factory · a works" },
    { suffix: "en", gloss: "to work, to craft with your hands" },
    { suffix: "eln", gloss: "to tinker, to potter about" },
    { suffix: "zeug", gloss: "a tool – literally “work stuff”" },
    { suffix: "statt", gloss: "a workshop – the place where it all happens" },
  ];
  const LONGEST = Math.max(...FAMILY.map((w) => w.suffix.length));
  /** How long one ending takes to roll out while the next rolls in. */
  const ROLL = reduced ? 0 : 620;

  /** The shown ending; a new `id` rolls the old one out and this one in. */
  let ending = $state({ id: 0, text: "." });
  let gloss = $state({ id: 0, text: "" });
  let finale = $state(false);

  function show(text: string) {
    ending = { id: ending.id + 1, text };
  }
  function explain(text: string) {
    gloss = { id: gloss.id + 1, text };
  }

  async function family(live: () => boolean) {
    finale = false;
    // Lock the dot's slot so the stem never moves while endings come and go,
    // and make room on the right for the longest word.
    if (suffixEl && markEl) {
      slot = suffixEl.offsetWidth;
      const perChar = (markEl.offsetWidth - slot) / 4;
      shift = -((LONGEST - 1) * perChar) / 2;
    }
    // The definition fades while the logo glides back; the first ending
    // already goes while it is still settling.
    await sleep(reduced ? 0 : 300);
    for (const w of FAMILY) {
      if (!live()) return;
      show(w.suffix);
      explain(w.gloss);
      await sleep(w.suffix === "" ? 650 : ROLL + 1100);
    }
    if (!live()) return;
    // Back to the mark: the dot rolls in as the logo glides home.
    shift = 0;
    show(".");
    explain("");
    await sleep(ROLL);
    if (live()) finale = true;
  }

  /** The new ending drops in from above and settles. */
  function rollIn(_: Element, { dist = 0.55 }: { dist?: number } = {}) {
    return {
      duration: ROLL,
      easing: expoOut,
      css: (t: number, u: number) => `transform: translateY(${-u * dist}em); opacity: ${t}; filter: blur(${u * 4}px)`,
    };
  }
  /** The old one leaves downwards, picking up speed (expoOut run backwards). */
  function rollOut(_: Element, { dist = 0.55 }: { dist?: number } = {}) {
    return {
      duration: ROLL * 0.7,
      easing: expoOut,
      css: (t: number, u: number) => `transform: translateY(${u * dist}em); opacity: ${t}; filter: blur(${u * 4}px)`,
    };
  }

  function skip() {
    run++;
    onDone();
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape") skip();
    else if (e.key === "Enter" && phase === "logo") go("define");
  }}
/>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="intro phase-{phase}" onclick={() => phase === "define" && defineDone && go("family")}>
  <div class="wrap">
    {#if phase === "define"}
      <span class="lang" title="A German word" transition:fade={{ duration: 300 }}>DE</span>
    {/if}

    <h1 class="mark" class:finale bind:this={markEl} aria-label="werk." style:transform="translateX({shift}px)">
      {#each "werk".split("") as c, i (i)}<span class="ch" style="--i:{i}">{c}</span>{/each}<span
        class="slot"
        bind:this={suffixEl}
        style:width={slot === null ? null : `${slot}px`}
        ><span class="sizer" aria-hidden="true">.</span><span class="roll"
          >{#key ending.id}<span class="ending" class:dot={ending.text === "."} in:rollIn out:rollOut
              >{ending.text}</span
            >{/key}</span
        ></span
      >
    </h1>

    <!-- Everything else hangs below the logo, so changing it never moves the logo. -->
    <div class="below">
      {#if phase === "logo"}
        <div class="layer center" out:fade={{ duration: 250 }}>
          <p class="tag">Version control for people who make things.</p>
          <button class="primary start" onclick={() => go("define")}>Get started</button>
        </div>
      {:else if phase === "define"}
        <article class="layer definition" in:fade={{ duration: 300, delay: 350 }} out:fade={{ duration: 300 }}>
          <div class="phonetic">/vɛʁk/ · <em>noun, neuter</em></div>
          <p class="body">
            {#each SEGS as s, i (i)}{@const shown = s.t.slice(0, Math.max(0, typed - OFFSETS[i]))}{#if shown}<span
                  class:b={s.b}
                  class:i={s.i}
                  class:hl={s.hl}>{shown}</span
                >{/if}{/each}{#if typed < TOTAL}<span class="caret"></span>{/if}
          </p>
          {#if meanings > 0}
            <h2 class="sub">Main meanings</h2>
            <ol class="meanings">
              {#each MEANINGS.slice(0, meanings) as m (m.word)}
                <li><strong>{m.word}</strong> – {m.text}</li>
              {/each}
            </ol>
          {/if}
        </article>
      {:else}
        <div class="layer center">
          <div class="glosses">
            {#key gloss.id}
              {#if gloss.text}<p class="gloss" in:rollIn={{ dist: 1.1 }} out:rollOut={{ dist: 1.1 }}>{gloss.text}</p>{/if}
            {/key}
          </div>
          {#if finale}
            <div class="finale-text" in:fade={{ duration: 400, delay: 250 }}>
              <p>Let's set up your <em>Werkstatt</em>.</p>
              <button class="primary start" onclick={() => onDone()}>Set up werk.</button>
            </div>
          {/if}
        </div>
      {/if}
    </div>
  </div>

  <div class="hint" class:show={phase === "define" && defineDone}>Click to continue</div>
  {#if phase !== "logo" && !finale}
    <button class="ghost skip" onclick={(e) => (e.stopPropagation(), skip())}>Skip intro</button>
  {/if}
</div>

<style>
  .intro {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    /* The logo sits a little above the middle, leaving room for what hangs below it. */
    padding-bottom: 12vh;
  }
  .intro::before {
    /* A faint pixel grid, like the logo's font. */
    content: "";
    position: absolute;
    inset: 0;
    background-image: radial-gradient(rgba(255, 255, 255, 0.05) 1px, transparent 1px);
    background-size: 14px 14px;
    mask-image: radial-gradient(ellipse at center, #000 10%, transparent 70%);
    pointer-events: none;
  }
  .phase-define {
    cursor: default;
  }
  .wrap {
    position: relative;
    transition: transform 0.8s cubic-bezier(0.65, 0, 0.35, 1);
  }
  /* The definition needs room below: the logo glides up, it does not change. */
  .phase-define .wrap {
    transform: translateY(calc(-1 * min(22vh, 190px)));
  }

  /* ---- logo ---- */
  .mark {
    margin: 0;
    display: flex;
    align-items: baseline;
    font-family: "Bitcount Single", var(--mono);
    font-weight: 500;
    font-size: clamp(64px, 11vw, 156px);
    line-height: 1;
    color: #fff;
    letter-spacing: 0.01em;
    white-space: nowrap;
    text-shadow: 0 0 40px rgba(255, 255, 255, 0.25);
    user-select: none;
    transition: transform 0.7s cubic-bezier(0.65, 0, 0.35, 1);
  }
  .ch {
    display: inline-block;
    opacity: 0;
    animation: pixel-in 0.7s cubic-bezier(0.2, 0.9, 0.2, 1) forwards;
    animation-delay: calc(0.15s + var(--i) * 0.09s);
  }
  .slot {
    position: relative;
    display: inline-block;
  }
  /* An invisible dot sizes the slot; the endings roll on top of it. */
  .sizer {
    visibility: hidden;
  }
  .roll {
    position: absolute;
    /* Reaches past the slot so the glow is not cut off at its left edge. */
    left: -0.5em;
    top: -0.6em;
    bottom: -0.6em;
    width: 8.5em;
    /* Endings fade out above and below the line instead of popping; the line
       itself (incl. ascenders) stays fully visible. */
    mask-image: linear-gradient(to bottom, transparent 0, #000 0.55em, #000 calc(100% - 0.55em), transparent 100%);
    pointer-events: none;
  }
  .ending {
    position: absolute;
    left: 0.5em;
    top: 0.6em;
    white-space: pre;
  }
  .dot {
    display: inline-block;
    animation:
      dot-drop 0.55s cubic-bezier(0.3, 1.6, 0.5, 1) 0.75s backwards,
      glow 2.4s ease-in-out 1.4s infinite;
  }
  /* The dot coming back at the end rolls in; it only glows afterwards. */
  .phase-family .dot {
    animation: glow 2.4s ease-in-out 0.6s infinite;
  }
  @keyframes pixel-in {
    0% {
      opacity: 0;
      filter: blur(14px);
      transform: translateY(18px) scale(1.25);
    }
    60% {
      opacity: 1;
      filter: blur(0);
    }
    100% {
      opacity: 1;
      filter: blur(0);
      transform: none;
    }
  }
  @keyframes dot-drop {
    0% {
      opacity: 0;
      transform: translateY(-1.2em);
    }
    100% {
      opacity: 1;
      transform: none;
    }
  }
  @keyframes glow {
    50% {
      text-shadow: 0 0 34px rgba(255, 255, 255, 0.8);
    }
  }
  @keyframes blink {
    50% {
      opacity: 0;
    }
  }

  /* ---- what hangs around the logo ---- */
  .below {
    position: absolute;
    top: 100%;
    left: 50%;
    width: min(660px, calc(100vw - 48px));
    transform: translateX(-50%);
    display: grid;
  }
  .layer {
    grid-area: 1 / 1;
  }
  .center {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
  }
  .tag {
    margin: 18px 0 0;
    color: var(--text-dim);
    font-size: 14px;
    animation: rise 0.6s ease 1.15s backwards;
  }
  .start {
    margin-top: 32px;
    padding: 9px 26px;
    font-size: 14px;
    border-radius: 8px;
    animation: rise 0.6s ease 1.35s backwards;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(10px);
    }
  }

  /* ---- definition ---- */
  /* Where a dictionary puts its speaker button: the word's language. */
  .lang {
    position: absolute;
    top: 50%;
    right: calc(100% + 28px);
    width: 48px;
    height: 48px;
    margin-top: -24px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: #fff;
    color: var(--accent-fg);
    font-size: 14px;
    font-weight: 800;
    letter-spacing: 0.04em;
    user-select: none;
  }
  .phonetic {
    margin-top: 14px;
    text-align: center;
    color: var(--text-dim);
    font-size: 14px;
  }
  .phonetic em {
    font-style: italic;
  }
  .body {
    margin: 22px 0 0;
    font-size: 16px;
    line-height: 1.75;
    min-height: 5.25em;
  }
  .b {
    font-weight: 700;
    color: #fff;
  }
  .i {
    font-style: italic;
  }
  .hl {
    background: rgba(255, 255, 255, 0.92);
    color: var(--accent-fg);
    padding: 1px 3px;
    border-radius: 3px;
    box-decoration-break: clone;
    -webkit-box-decoration-break: clone;
  }
  .caret {
    display: inline-block;
    width: 2px;
    height: 1.1em;
    margin-left: 1px;
    vertical-align: -0.18em;
    background: #fff;
    animation: blink 0.9s steps(1) infinite;
  }
  .sub {
    margin: 22px 0 8px;
    font-size: 18px;
    font-weight: 600;
    color: #fff;
    animation: rise 0.35s ease;
  }
  .meanings {
    margin: 0;
    padding-left: 22px;
    font-size: 14px;
    line-height: 1.7;
  }
  .meanings li {
    animation: rise 0.35s ease;
  }
  .meanings strong {
    color: #fff;
  }
  .hint {
    position: absolute;
    bottom: 28px;
    left: 0;
    right: 0;
    text-align: center;
    color: var(--text-dim);
    font-size: 12px;
    opacity: 0;
    transition: opacity 0.4s;
    pointer-events: none;
  }
  .hint.show {
    opacity: 1;
    animation: blink 2s ease-in-out infinite;
  }

  /* ---- word family ---- */
  .glosses {
    display: grid;
    min-height: calc(1.4em + 22px);
    overflow: hidden;
  }
  .gloss {
    grid-area: 1 / 1;
    margin: 22px 0 0;
    font-size: 16px;
    color: var(--text-dim);
  }
  .finale-text {
    display: flex;
    flex-direction: column;
    align-items: center;
    margin-top: 22px;
  }
  .finale-text p {
    margin: 0;
    font-size: 16px;
  }
  .finale-text em {
    color: #fff;
    font-style: normal;
    font-weight: 600;
  }
  .finale-text .start {
    animation-delay: 0.5s;
  }

  .skip {
    position: absolute;
    right: 20px;
    bottom: 18px;
    color: var(--text-dim);
    font-size: 12px;
  }
  .skip:hover:not(:disabled) {
    color: var(--text);
  }

  @media (prefers-reduced-motion: reduce) {
    .ch,
    .dot,
    .tag,
    .start,
    .wrap,
    .mark {
      animation-duration: 0.01s !important;
      animation-delay: 0s !important;
      transition-duration: 0.01s !important;
    }
  }
</style>
