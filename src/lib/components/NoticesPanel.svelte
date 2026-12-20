<script lang="ts">
  import { api, openPanel } from '$lib/api';
  import type { Notice, Overview } from '$lib/types';
  import Icon from './Icon.svelte';

  let { onclose, onoverview, ontoast }: {
    onclose: () => void; onoverview: (o: Overview) => void; ontoast: (m: string, k?: 'ok' | 'err') => void;
  } = $props();

  let list = $state<Notice[] | null>(null);
  let busy = $state<string | null>(null);

  /** Zamyka komunikat także w panelu na stronie; znaczniki „nowy” zostają do zamknięcia listy. */
  async function dismiss(n: Notice) {
    busy = n.id;
    try {
      const fresh = await api.dismissNotice(n.id);
      const unread = new Set(list?.filter((x) => x.unread).map((x) => x.id));
      list = fresh.map((x) => ({ ...x, unread: unread.has(x.id) && x.id !== n.id }));
    } catch (e) {
      ontoast(String(e), 'err');
    } finally {
      busy = null;
    }
  }

  // Lista zostaje z oznaczeniami „nowy” do zamknięcia panelu; kropka przy dzwonku gaśnie od razu.
  $effect(() => {
    api.notices().then((x) => {
      list = x;
      if (x.some((n) => n.unread)) api.markNoticesSeen().then(onoverview);
    });
  });

  const date = (iso: string | null) =>
    iso ? new Date(iso).toLocaleDateString('pl-PL', { day: 'numeric', month: 'long', year: 'numeric' }) : '';
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && onclose()} />
<div class="backdrop" onclick={onclose} role="presentation"></div>
<div class="panel" role="dialog" aria-label="Komunikaty">
  <header>
    <h2>Komunikaty</h2>
    <button class="btn ghost sm icon" onclick={onclose} title="Zamknij"><Icon name="x" size={16} /></button>
  </header>
  <div class="scroll">
    {#if !list}
      <div class="empty"><span class="spinner"></span></div>
    {:else if list.length === 0}
      <div class="empty"><Icon name="bell" size={32} stroke={1.4} /><span>Brak komunikatów</span></div>
    {:else}
      {#each list as n (n.id)}
        <article class:unread={n.unread}>
          <div class="meta">
            {#if n.unread}<span class="new">nowy</span>{/if}
            <span class="src" class:app={n.source === 'app'}>{n.source === 'app' ? 'Od autorów aplikacji' : 'Wygodna Dieta'}</span>
            <span class="date">{date(n.published_at)}</span>
          </div>
          <h3>{n.title}</h3>
          {#if n.text}<p>{n.text}</p>{/if}
          {#if n.source === 'panel'}
            <div class="act">
              {#if n.dismissed}
                <span class="done"><Icon name="check" size={13} stroke={2.6} /> zamknięty w panelu</span>
              {:else}
                <button class="btn sm" onclick={() => dismiss(n)} disabled={busy !== null} title="Oznacza komunikat jako przeczytany także na stronie wygodnadieta.pl">
                  {#if busy === n.id}<span class="spinner"></span>{:else}<Icon name="check" size={14} />{/if} Zamknij w panelu
                </button>
              {/if}
            </div>
          {/if}
        </article>
      {/each}
    {/if}
  </div>
  <footer>
    <button class="btn ghost sm" onclick={() => openPanel('komunikaty')}><Icon name="external" size={14} /> Komunikaty w panelu WWW</button>
  </footer>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgba(10, 14, 12, .32); z-index: 30; animation: fade-in .15s ease; }
  .panel {
    position: fixed; right: 0; top: 0; bottom: 0; width: 440px; max-width: 100vw; z-index: 31;
    background: var(--surface); box-shadow: var(--shadow-lg); display: flex; flex-direction: column;
    animation: slide .22s cubic-bezier(.2, .8, .2, 1);
  }
  @keyframes slide { from { transform: translateX(30px); opacity: 0; } to { transform: none; opacity: 1; } }
  header, footer { display: flex; align-items: center; justify-content: space-between; padding: 18px 22px; }
  header { border-bottom: 1px solid var(--border); }
  footer { border-top: 1px solid var(--border); padding: 10px 14px; }
  h2 { font-size: 19px; }
  .icon { width: 32px; padding: 0; }
  .scroll { flex: 1; overflow: auto; padding: 14px 16px 22px; display: flex; flex-direction: column; gap: 10px; }
  .empty { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; color: var(--faint); }
  article { padding: 14px 16px; border-radius: 14px; background: var(--surface-2); border: 1px solid transparent; user-select: text; }
  article.unread { background: var(--blue-soft); border-color: color-mix(in srgb, var(--blue) 25%, transparent); }
  .meta { display: flex; align-items: center; gap: 8px; font-size: 11.5px; color: var(--muted); margin-bottom: 6px; }
  .date { margin-left: auto; }
  .new { background: var(--blue); color: #fff; font-weight: 700; padding: 1px 7px; border-radius: 999px; font-size: 10.5px; text-transform: uppercase; letter-spacing: .04em; }
  .src.app { color: var(--primary-strong); font-weight: 600; }
  h3 { font-size: 14.5px; margin: 0 0 6px; }
  .act { display: flex; justify-content: flex-end; margin-top: 10px; }
  .done { display: inline-flex; align-items: center; gap: 5px; font-size: 11.5px; color: var(--faint); }
  p { margin: 0; font-size: 13px; line-height: 1.5; white-space: pre-wrap; overflow-wrap: anywhere; color: var(--text); }
</style>
