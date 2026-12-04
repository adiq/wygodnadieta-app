<script lang="ts">
  import type { RatingSlot } from '$lib/types';
  import Icon from './Icon.svelte';

  // Ocena dania jak na stronie „Twoje menu”: kliknięcie gwiazdki zapisuje od razu,
  // uwagi (do 200 znaków) zapisuje przycisk.
  let { slot, onrate }: { slot: RatingSlot; onrate: (rating: number, comment: string) => Promise<void> } = $props();

  let hover = $state(0);
  let busy = $state(false);
  // svelte-ignore state_referenced_locally
  let comment = $state(slot.comment);
  // svelte-ignore state_referenced_locally
  let noteOpen = $state(!!slot.comment);
  let lastId = '';

  $effect(() => {
    if (slot.menu_name_id !== lastId) {
      lastId = slot.menu_name_id;
      comment = slot.comment;
      noteOpen = !!slot.comment;
    }
  });

  const shown = $derived(hover || slot.rating);
  const dirty = $derived(comment.trim() !== slot.comment.trim());
  const LABELS = ['', 'Słabe', 'Takie sobie', 'W porządku', 'Dobre', 'Świetne'];

  async function rate(n: number) {
    if (busy || !slot.editable) return;
    busy = true;
    try {
      await onrate(n, comment.trim());
    } finally {
      busy = false;
      hover = 0;
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="rate" class:readonly={!slot.editable} onclick={(e) => e.stopPropagation()}>
  <div class="line">
    <div class="stars" role="group" aria-label="Twoja ocena" onmouseleave={() => (hover = 0)}>
      {#each [1, 2, 3, 4, 5] as n}
        <button
          class="star" class:on={n <= shown} aria-pressed={slot.rating === n} aria-label={`${n} / 5`}
          disabled={busy || !slot.editable} onmouseenter={() => slot.editable && (hover = n)} onclick={() => rate(n)}
        ><Icon name="star" size={19} stroke={1.6} /></button>
      {/each}
    </div>
    <span class="lbl">
      {#if busy}<span class="spinner"></span>
      {:else if shown}{LABELS[shown]}
      {:else if slot.editable}Oceń danie
      {:else}Bez oceny{/if}
    </span>
    {#if slot.editable && slot.rating > 0 && !noteOpen}
      <button class="link" onclick={() => (noteOpen = true)}>Dodaj uwagi</button>
    {/if}
  </div>

  {#if noteOpen && slot.editable}
    <div class="note">
      <textarea class="input" maxlength="200" rows="2" placeholder="Masz uwagi do tego dania? Wpisz je tutaj." bind:value={comment}></textarea>
      <div class="noteline">
        <span class="count">{comment.length}/200</span>
        <button class="btn sm primary" disabled={busy || !dirty || slot.rating === 0} onclick={() => rate(slot.rating)}>
          {slot.comment ? 'Zapisz zmiany' : 'Zapisz uwagi'}
        </button>
      </div>
    </div>
  {:else if slot.comment}
    <p class="saved">„{slot.comment}”</p>
  {/if}
</div>

<style>
  .rate { display: flex; flex-direction: column; gap: 8px; padding: 10px 12px; border-radius: 12px; background: var(--amber-soft); cursor: default; }
  .rate.readonly { background: var(--gray-soft); }
  .line { display: flex; align-items: center; gap: 8px; min-height: 24px; }
  .stars { display: flex; gap: 1px; }
  .star { width: 24px; height: 24px; padding: 0; border: none; background: none; display: grid; place-items: center; color: color-mix(in srgb, var(--amber) 28%, var(--surface)); transition: transform .1s, color .1s; }
  .star.on { color: var(--amber); }
  .star:not(:disabled):hover { transform: scale(1.18); }
  .star:disabled { cursor: default; }
  .readonly .star { color: color-mix(in srgb, var(--muted) 25%, var(--surface)); }
  .readonly .star.on { color: var(--muted); }
  .lbl { font-size: 12px; font-weight: 650; color: var(--text); display: inline-flex; align-items: center; }
  .link { margin-left: auto; border: none; background: none; padding: 0; font-size: 12px; font-weight: 650; color: var(--primary-strong); }
  .note { display: flex; flex-direction: column; gap: 6px; }
  textarea { width: 100%; height: auto; resize: vertical; min-height: 52px; padding: 8px 10px; font: inherit; font-size: 12.5px; line-height: 1.4; user-select: text; }
  .noteline { display: flex; align-items: center; justify-content: space-between; }
  .count { font-size: 11px; color: var(--muted); }
  .saved { margin: 0; font-size: 12px; color: var(--muted); font-style: italic; user-select: text; }
</style>
