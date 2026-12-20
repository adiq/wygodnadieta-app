<script lang="ts">
  import type { Variant } from '$lib/types';
  import { attrIcon, photoUrl } from '$lib/format';
  import Icon from './Icon.svelte';
  import RatingStars from './RatingStars.svelte';

  let { v, editable, busy, onpick, onzoom, label = null, delivered = false, onrate = null }: {
    v: Variant; editable: boolean; busy: boolean; onpick: () => void; onzoom: (url: string) => void;
    /** Nazwa posiłku nad kartą (widok „Twoje menu”, gdzie każda karta to inny posiłek). */
    label?: string | null;
    /** Dzień po terminie: zaznaczone danie to to, które jest w dostawie. */
    delivered?: boolean;
    onrate?: ((rating: number, comment: string) => Promise<void>) | null;
  } = $props();

  let open = $state(false);
  let imgFailed = $state(false);

  const name = $derived(v.full_name ?? v.name);
  const photo = $derived(photoUrl(v));
  const canPick = $derived(editable && !busy && !v.active);
  const macro = $derived.by(() => {
    const p = (v.proteins ?? 0) * 4, f = (v.fat ?? 0) * 9, c = (v.carbo ?? 0) * 4;
    const t = p + f + c || 1;
    return { p: (p / t) * 100, f: (f / t) * 100, c: (c / t) * 100 };
  });
  const fmt = (n: number | null) => (n == null ? '-' : n.toLocaleString('pl-PL', { maximumFractionDigits: 1 }));
</script>

<div
  class="card"
  class:active={v.active}
  class:locked={!editable}
  class:plain={!!label}
  role="button"
  tabindex={editable ? 0 : -1}
  aria-pressed={v.active}
  onclick={() => canPick && onpick()}
  onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && e.target === e.currentTarget && canPick && onpick()}
>
  <div class="photo">
    {#if photo && !imgFailed}
      <img src={photo} alt={name} loading="lazy" onerror={() => (imgFailed = true)} />
    {:else}
      <div class="noimg"><Icon name="leaf" size={28} /></div>
    {/if}
    {#if label}<span class="meal">{label}</span>{/if}
    {#if v.rating && !label}
      <span class="rating"><Icon name="star" size={11} /> {v.rating.toFixed(2).replace('.', ',')}</span>
    {/if}
    {#if photo && !imgFailed}
      <button class="zoom" title="Powiększ zdjęcie" onclick={(e) => { e.stopPropagation(); onzoom(photo); }}>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><circle cx="11" cy="11" r="6.5"/><path d="M16 16l4 4M11 8.5v5M8.5 11h5"/></svg>
      </button>
    {/if}
    {#if v.active && !label}
      <span class="picked">
        {#if delivered}<Icon name="truck" size={14} /> W dostawie{:else}<Icon name="check" size={14} stroke={3} /> Wybrane{/if}
      </span>
    {/if}
    {#if busy}
      <div class="busy"><span class="spinner"></span></div>
    {/if}
  </div>

  <div class="body">
    <div class="name" title={name}>{name}</div>

    <div class="stats">
      <span class="kcal"><Icon name="flame" size={13} /> {v.kcal != null ? Math.round(v.kcal / 10) * 10 : '-'} kcal</span>
      <span class="m"><b>B</b> {fmt(v.proteins)} g</span>
      <span class="m"><b>T</b> {fmt(v.fat)} g</span>
      <span class="m"><b>W</b> {fmt(v.carbo)} g</span>
    </div>
    <div class="bar" title="Udział energii: białko / tłuszcz / węglowodany">
      <span style="width:{macro.p}%;background:var(--primary)"></span>
      <span style="width:{macro.f}%;background:var(--amber)"></span>
      <span style="width:{macro.c}%;background:var(--blue)"></span>
    </div>

    {#if v.attributes.length || v.reheat}
      <div class="attrs">
        {#each v.attributes as a (a.id)}
          <span class="attr" title={a.name}>{#if attrIcon(a)}<img src={attrIcon(a)} alt="" />{/if}{a.name}</span>
        {/each}
        {#if v.reheat}<span class="attr">do podgrzania</span>{/if}
      </div>
    {/if}

    {#if v.my_rating && onrate}
      <RatingStars slot={v.my_rating} {onrate} />
    {/if}

    <button class="more" onclick={(e) => { e.stopPropagation(); open = !open; }}>
      {open ? 'Zwiń' : 'Skład i alergeny'}
      <span class="chev" class:up={open}><Icon name="down" size={14} /></span>
    </button>
    {#if open}
      <div class="details">
        {#if v.allergens.length}
          <div class="al"><b>Alergeny:</b> {v.allergens.join(', ')}</div>
        {/if}
        {#if v.composition}
          <div class="comp"><b>Skład:</b> {v.composition}</div>
        {/if}
        <div class="nut">
          <span>w tym NKT</span><span>{fmt(v.fat_saturated)} g</span>
          <span>w tym cukry</span><span>{fmt(v.sugar)} g</span>
          <span>sól</span><span>{fmt(v.salt)} g</span>
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  .card {
    position: relative; display: flex; flex-direction: column; background: var(--surface);
    border: 1.5px solid var(--border); border-radius: var(--radius); overflow: hidden; cursor: pointer;
    box-shadow: var(--shadow-sm); transition: transform .15s ease, box-shadow .15s ease, border-color .15s;
    animation: fade-in .25s ease both; outline: none;
  }
  .card:hover { transform: translateY(-2px); box-shadow: var(--shadow); }
  .card:focus-visible { border-color: var(--primary); }
  .card.active { border-color: var(--primary); box-shadow: 0 0 0 3px color-mix(in srgb, var(--primary) 22%, transparent), var(--shadow); }
  .card.locked { cursor: default; }
  .card.locked:hover { transform: none; }
  .card.active { cursor: default; }
  .card.plain.active { border-color: var(--border); box-shadow: var(--shadow-sm); }

  .photo { position: relative; aspect-ratio: 4 / 3; background: var(--gray-soft); overflow: hidden; }
  .photo img { width: 100%; height: 100%; object-fit: cover; display: block; transition: transform .4s ease; }
  .card:hover .photo img { transform: scale(1.03); }
  .noimg { position: absolute; inset: 0; display: grid; place-items: center; color: var(--faint); }
  .meal {
    position: absolute; left: 10px; top: 10px; height: 24px; padding: 0 10px; border-radius: 999px; display: inline-flex; align-items: center;
    font-size: 11.5px; font-weight: 700; letter-spacing: .02em; background: rgba(20, 25, 22, .62); color: #fff; backdrop-filter: blur(6px);
  }
  .rating {
    position: absolute; left: 10px; top: 10px; display: inline-flex; align-items: center; gap: 4px;
    height: 24px; padding: 0 8px; border-radius: 999px; font-size: 12px; font-weight: 700;
    background: rgba(255, 255, 255, .92); color: #9a6a00; backdrop-filter: blur(6px);
  }
  .zoom {
    position: absolute; right: 10px; top: 10px; width: 28px; height: 28px; border-radius: 50%; border: none;
    display: grid; place-items: center; background: rgba(20, 25, 22, .45); color: #fff; opacity: 0; transition: opacity .15s;
  }
  .card:hover .zoom { opacity: 1; }
  .picked {
    position: absolute; left: 10px; bottom: 10px; display: inline-flex; align-items: center; gap: 5px;
    height: 26px; padding: 0 10px; border-radius: 999px; font-size: 12px; font-weight: 700;
    background: var(--primary); color: #fff; box-shadow: 0 4px 12px -2px rgba(0, 0, 0, .3);
  }
  .busy { position: absolute; inset: 0; display: grid; place-items: center; background: rgba(255, 255, 255, .55); color: var(--primary); }
  .busy .spinner { width: 28px; height: 28px; border-width: 3px; }

  .body { padding: 12px 14px 12px; display: flex; flex-direction: column; gap: 9px; flex: 1; }
  .name { font-weight: 650; font-size: 14px; line-height: 1.35; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; min-height: calc(1.35em * 2); }
  .stats { display: flex; align-items: center; gap: 8px; font-size: 11.5px; color: var(--muted); white-space: nowrap; }
  .kcal { display: inline-flex; align-items: center; gap: 3px; font-weight: 700; color: var(--text); font-size: 12.5px; margin-right: auto; }
  .kcal :global(svg) { color: #e2702b; }
  .m b { color: var(--text); font-weight: 700; }
  .bar { display: flex; height: 5px; border-radius: 5px; overflow: hidden; background: var(--gray-soft); gap: 2px; }
  .bar span { height: 100%; border-radius: 5px; }
  .attrs { display: flex; flex-wrap: wrap; gap: 5px; }
  .attr { display: inline-flex; align-items: center; gap: 4px; height: 22px; padding: 0 8px 0 4px; border-radius: 999px; background: var(--surface-2); border: 1px solid var(--border); font-size: 11px; color: var(--muted); }
  .attr img { width: 15px; height: 15px; }
  .more { margin-top: auto; align-self: flex-start; display: inline-flex; align-items: center; gap: 2px; background: none; border: none; padding: 2px 0; color: var(--primary-strong); font-size: 12px; font-weight: 650; }
  .chev { display: inline-flex; transition: transform .2s; }
  .chev.up { transform: rotate(180deg); }
  .details { font-size: 12px; color: var(--muted); display: flex; flex-direction: column; gap: 6px; user-select: text; animation: fade-in .2s ease; }
  .details b { color: var(--text); }
  .nut { display: grid; grid-template-columns: 1fr auto; gap: 2px 12px; padding-top: 4px; border-top: 1px dashed var(--border); }
</style>
