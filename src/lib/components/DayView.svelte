<script lang="ts">
  import type { DayMenu, DayStatus, FlexOptions } from '$lib/types';
  import { api } from '$lib/api';
  import { MEAL_SHORT, deadlineLabel, hoursLeft, longDate, plural, relTime, shortDate, timeLeft, toYmd, ymd } from '$lib/format';
  import Icon from './Icon.svelte';
  import VariantCard from './VariantCard.svelte';

  let { day, options, now, locked, onchanged, onmove, ontoast, onloaded }: {
    day: DayStatus;
    options: FlexOptions | null;
    now: number;
    locked: string | null;
    onchanged: (m: DayMenu) => void;
    onmove: () => void;
    ontoast: (msg: string, kind?: 'ok' | 'err') => void;
    onloaded: () => void;
  } = $props();

  let menu = $state<DayMenu | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  /** Indeks posiłku albo -1 = „Twoje menu” (wszystkie dania z dostawy na jednym ekranie). */
  let tab = $state(0);
  let busy = $state<string | null>(null);
  let zoom = $state<string | null>(null);
  let loadedKey = '';
  let tabsEl = $state<HTMLElement | null>(null);

  function goTab(i: number) {
    tab = i;
    const scroller = tabsEl?.closest('.main');
    if (scroller && tabsEl && scroller.scrollTop > tabsEl.offsetTop - 12) {
      scroller.scrollTo({ top: Math.max(0, tabsEl.offsetTop - 12), behavior: 'smooth' });
    }
  }

  $effect(() => {
    const k = `${day.date}|${day.pid}`;
    if (k !== loadedKey) {
      loadedKey = k;
      load(false);
    }
  });

  async function load(fresh: boolean) {
    loading = true;
    error = null;
    const k = loadedKey;
    try {
      const m = await api.dayMenu(day.date, day.pid, fresh);
      if (k !== loadedKey) return;
      menu = m;
      onloaded();
      if (!fresh) {
        const firstOpen = m?.meals.findIndex((x) => !x.variants.some((v) => v.active)) ?? -1;
        const closed = !day.editable && !!m?.meals.some((x) => x.variants.some((v) => v.active));
        tab = closed ? -1 : firstOpen >= 0 ? firstOpen : 0;
      }
    } catch (e) {
      error = String(e);
    } finally {
      loading = false;
    }
  }

  const editable = $derived(day.editable && !locked && menu?.source !== 'delivered');
  const meal = $derived(tab >= 0 ? (menu?.meals[tab] ?? null) : null);
  const past = $derived(day.state === 'delivered');
  /** Dania, które są (albo były) w dostawie - po jednym na posiłek. */
  const delivered = $derived(
    menu && (!day.editable || menu.source === 'delivered')
      ? menu.meals.flatMap((m) => m.variants.filter((v) => v.active).map((v) => ({ meal: m, v })))
      : []
  );
  /** Samo „Twoje menu”, bez pozostałych wariantów - nie ma czego przeglądać w zakładkach. */
  const deliveredOnly = $derived(menu?.source === 'delivered');
  const slots = $derived(delivered.map((d) => d.v.my_rating).filter((r) => !!r && r.editable));
  const rated = $derived(slots.filter((r) => r!.rating > 0).length);
  const chosen = $derived(menu ? menu.meals.filter((m) => m.variants.some((v) => v.active)).length : (day.chosen ?? 0));
  const total = $derived(menu?.meals.length ?? day.total ?? 0);
  const kcalSum = $derived(menu ? menu.meals.reduce((s, m) => s + (m.variants.find((v) => v.active)?.kcal ?? 0), 0) : 0);
  const left = $derived(day.deadline ? hoursLeft(day.deadline, now) : null);
  const availableFrom = $derived.by(() => {
    if (!options) return null;
    const max = ymd(options.maximum_date).getTime();
    const today = new Date(now); today.setHours(0, 0, 0, 0);
    const span = Math.round((max - today.getTime()) / 86400000);
    const d = ymd(day.date); d.setDate(d.getDate() - span);
    return toYmd(d);
  });

  async function pick(mealId: number, variantId: string) {
    busy = variantId;
    try {
      const m = await api.chooseMeal(day.date, day.pid, mealId, variantId);
      menu = m;
      onchanged(m);
      const next = m.meals.findIndex((x, i) => i > tab && !x.variants.some((v) => v.active));
      const anyOpen = m.meals.findIndex((x) => !x.variants.some((v) => v.active));
      if (next >= 0 || anyOpen >= 0) setTimeout(() => goTab(next >= 0 ? next : anyOpen), 450);
      else ontoast(`Menu na ${shortDate(day.date)} kompletne ✓`);
    } catch (e) {
      ontoast(String(e), 'err');
      load(true);
    } finally {
      busy = null;
    }
  }

  async function rate(menuNameId: string, rating: number, comment: string) {
    try {
      menu = await api.rateMeal(day.date, day.pid, menuNameId, rating, comment);
      ontoast(comment ? 'Ocena i uwagi zapisane ✓' : 'Ocena zapisana ✓');
      onloaded();
    } catch (e) {
      ontoast(String(e), 'err');
    }
  }

  async function toggleDefault() {
    await api.setAcceptDefault(day.date, day.pid, !day.local.accept_default);
  }
</script>

<section class="view">
  <header class="head">
    <div class="title">
      <h1>{longDate(day.date)}</h1>
      <div class="sub">
        <span><Icon name="leaf" size={13} /> {day.diet}</span>
        {#if day.delivery_hour}<span><Icon name="truck" size={14} /> dostawa do {day.delivery_hour}</span>{/if}
      </div>
    </div>

    <div class="deadline" class:red={left !== null && left < 24 && day.state !== 'done' && editable} class:done={day.state === 'done'} class:closed={!day.editable}>
      {#if past}
        <Icon name="truck" size={18} />
        <div><b>Dostarczone</b><span>podgląd z danych zapisanych lokalnie</span></div>
      {:else if day.state === 'not_yet_available'}
        <Icon name="hourglass" size={18} />
        <div><b>Menu jeszcze niedostępne</b><span>pojawi się ok. {availableFrom ? shortDate(availableFrom) : '-'}</span></div>
      {:else if !day.editable}
        <Icon name="lock" size={18} />
        <div><b>Wybór zamknięty</b><span>termin minął{day.deadline ? ` (${deadlineLabel(day.deadline)})` : ''}</span></div>
      {:else if day.state === 'done'}
        <Icon name="check" size={18} stroke={3} />
        <div><b>Wszystko wybrane</b><span>zmiany możliwe do {deadlineLabel(day.deadline!)}</span></div>
      {:else if day.deadline}
        <Icon name="clock" size={18} />
        <div><b>Zostało {timeLeft(day.deadline, now)}</b><span>na wybór - do {deadlineLabel(day.deadline)}</span></div>
      {/if}
    </div>
  </header>

  <div class="toolbar">
    <div class="indicators">
      {#if day.editable}
        <span class="chip" class:green={chosen === total && total > 0} class:amber={chosen > 0 && chosen < total} class:red={chosen === 0 && editable && total > 0}>
          <Icon name="check" size={12} stroke={3} /> Posiłki {chosen}/{total || '-'}
        </span>
        <span class="chip" class:green={day.server_flag} title="Flaga z panelu (data-flex-changed-date). Ustawia się po pierwszym zapisie wyboru - samo otwarcie menu jej nie zmienia.">
          <Icon name="cloud" size={12} /> Serwer: {day.server_flag ? 'zmieniano' : 'bez zmian'}
        </span>
        <span class="chip" class:green={!!day.local.opened_at} title="Lokalny stan aplikacji">
          <Icon name="eye" size={12} /> {day.local.changed_at ? `zmieniono ${relTime(day.local.changed_at)}` : day.local.opened_at ? `oglądane ${relTime(day.local.opened_at)}` : 'nieoglądane'}
        </span>
      {:else if total > 0}
        <span class="chip"><Icon name="truck" size={12} /> {delivered.length} {plural(delivered.length, 'danie', 'dania', 'dań')} w dostawie</span>
      {/if}
      {#if slots.length > 0}
        <span class="chip" class:green={rated === slots.length} class:amber={rated < slots.length} title="Oceny trafiają do Wygodnej Diety - tak jak gwiazdki na stronie „Twoje menu”.">
          <Icon name="star" size={11} /> Oceny {rated}/{slots.length}
        </span>
      {/if}
      {#if menu?.source === 'archive'}
        <span class="chip blue" title="Panel nie zwraca już menu tego dnia (albo nie ma sieci) - to kopia zapisana przez aplikację.">
          <Icon name="cloud" size={12} /> Kopia lokalna{menu.fetched_at ? ` · ${relTime(menu.fetched_at)}` : ''}
        </span>
      {:else if deliveredOnly}
        <span class="chip blue" title="Aplikacja nie zdążyła zapisać pełnego menu tego dnia - widać tylko dania z dostawy ze strony „Twoje menu”.">
          <Icon name="info" size={12} /> Tylko dania z dostawy
        </span>
      {/if}
      {#if kcalSum > 0}
        <span class="chip"><Icon name="flame" size={12} /> {Math.round(kcalSum / 10) * 10} kcal</span>
      {/if}
    </div>
    <div class="actions">
      {#if editable && day.state !== 'done'}
        <button class="btn sm" class:on={day.local.accept_default} onclick={toggleDefault} title="Nie przypominaj o tym dniu - zostanie wybór wg Twojej preferencji">
          <Icon name="bell" size={14} /> {day.local.accept_default ? 'Przypominaj znowu' : 'Zostaw domyślne'}
        </button>
      {/if}
      {#if !past}
        <button class="btn sm" onclick={onmove} disabled={!!locked || day.state === 'locked'} title="Przenieś dostawę z tego dnia na inny">
          <Icon name="move" size={14} /> Przenieś dzień
        </button>
      {/if}
      <button class="btn sm ghost" onclick={() => load(true)} disabled={loading} title="Pobierz menu ponownie">
        {#if loading}<span class="spinner"></span>{:else}<Icon name="refresh" size={14} />{/if}
      </button>
    </div>
  </div>

  {#if menu}
    {#if !deliveredOnly}
      <nav class="tabs" bind:this={tabsEl}>
        {#if delivered.length > 0}
          <button class="tab mine" class:active={tab === -1} onclick={() => goTab(-1)}>
            <Icon name="truck" size={14} /> Twoje menu
          </button>
        {/if}
        {#each menu.meals as m, i (m.id)}
          {@const sel = m.variants.find((v) => v.active)}
          <button class="tab" class:active={tab === i} class:chosen={!!sel} onclick={() => goTab(i)}>
            <span class="dot">{#if sel}<Icon name="check" size={11} stroke={3.4} />{/if}</span>
            {MEAL_SHORT[m.name] ?? m.name}
          </button>
        {/each}
      </nav>
    {/if}

    {#if tab === -1 || deliveredOnly}
      <div class="grid">
        {#each delivered as d (d.meal.id)}
          <VariantCard
            v={d.v} editable={false} busy={false} label={MEAL_SHORT[d.meal.name] ?? d.meal.name} delivered
            onpick={() => {}} onzoom={(u) => (zoom = u)}
            onrate={d.v.my_rating ? (r, c) => rate(d.v.my_rating!.menu_name_id, r, c) : null}
          />
        {/each}
      </div>
      <p class="hint">
        {#if slots.length > 0}
          Kliknij gwiazdki, żeby ocenić danie - ocena zapisuje się od razu i trafia do Wygodnej Diety, jak na stronie „Twoje menu”.
        {:else if past}
          To było w dostawie. Panel przyjmuje oceny tylko przez kilka dni po dostawie.
        {:else}
          To będzie w dostawie - zmiany na ten dzień nie są już możliwe.
        {/if}
      </p>
    {:else if meal}
      <div class="grid">
        {#each meal.variants as v (v.id)}
          <VariantCard
            {v} {editable} busy={busy === v.id} delivered={!day.editable}
            onpick={() => pick(meal.id, v.id)} onzoom={(u) => (zoom = u)}
            onrate={v.my_rating ? (r, c) => rate(v.my_rating!.menu_name_id, r, c) : null}
          />
        {/each}
      </div>
      <p class="hint">
        {#if editable}
          Kliknij danie, aby je wybrać - zapisuje się od razu, jak w panelu. Zdjęcia poglądowe.
        {:else}
          Podgląd wszystkich dań, które były do wyboru - zmiany na ten dzień nie są już możliwe.
        {/if}
      </p>
    {/if}
  {:else if loading}
    <div class="empty"><span class="spinner"></span> Wczytuję menu…</div>
  {:else if error}
    <div class="empty err"><Icon name="alert" size={22} /> {error}<button class="btn sm" onclick={() => load(true)}>Spróbuj ponownie</button></div>
  {:else}
    <div class="empty">
      <div class="big"><Icon name="hourglass" size={34} stroke={1.6} /></div>
      {#if day.state === 'not_yet_available'}
        <b>Menu na ten dzień jeszcze nie zostało opublikowane</b>
        <span>Wygodna Dieta udostępnia menu ok. {options ? Math.round((ymd(options.maximum_date).getTime() - ymd(options.minimum_date).getTime()) / 86400000) + 1 : 9} dni naprzód. Dam znać powiadomieniem, gdy się pojawi.</span>
      {:else}
        <b>Brak menu do wyświetlenia</b>
        <span>Panel nie zwraca już menu dla tego dnia, a aplikacja nie zdążyła go zapisać. Kolejne dni zapisują się automatycznie.</span>
      {/if}
    </div>
  {/if}
</section>

{#if zoom}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="lightbox" onclick={() => (zoom = null)}>
    <img src={zoom} alt="" />
  </div>
{/if}

<style>
  .view { display: flex; flex-direction: column; min-height: 100%; padding: 26px 32px 32px; gap: 18px; animation: fade-in .2s ease; }
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 20px; }
  h1 { font-size: 28px; font-weight: 700; }
  .sub { display: flex; gap: 16px; margin-top: 6px; color: var(--muted); font-size: 13px; }
  .sub span { display: inline-flex; align-items: center; gap: 6px; }
  .deadline {
    display: flex; align-items: center; gap: 12px; padding: 10px 16px; border-radius: 14px; flex: none;
    background: var(--amber-soft); color: var(--amber);
  }
  .deadline div { display: flex; flex-direction: column; line-height: 1.25; }
  .deadline b { font-size: 15px; color: var(--text); }
  .deadline span { font-size: 12px; color: var(--muted); }
  .deadline.red { background: var(--red-soft); color: var(--red); }
  .deadline.red b { color: var(--red); }
  .deadline.done { background: var(--primary-soft); color: var(--primary-strong); }
  .deadline.closed { background: var(--gray-soft); color: var(--muted); }

  .toolbar { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; }
  .indicators, .actions { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; }
  .btn.on { background: var(--blue-soft); border-color: transparent; color: var(--blue); }

  .tabs { display: flex; gap: 4px; padding: 4px; background: var(--gray-soft); border-radius: 12px; align-self: flex-start; flex-wrap: wrap; position: sticky; top: 12px; z-index: 5; box-shadow: 0 0 0 6px var(--surface-2); }
  .tab { display: inline-flex; align-items: center; gap: 7px; height: 34px; padding: 0 14px 0 10px; border: none; border-radius: 9px; background: transparent; font-weight: 600; font-size: 13px; color: var(--muted); transition: background .12s, color .12s; }
  .tab:hover { color: var(--text); }
  .tab.active { background: var(--surface); color: var(--text); box-shadow: var(--shadow-sm); }
  .dot { width: 16px; height: 16px; border-radius: 50%; border: 1.5px dashed var(--faint); display: grid; place-items: center; }
  .tab.chosen .dot { border: none; background: var(--primary); color: #fff; }
  .tab.mine { padding-left: 12px; }
  .tab.mine.active { color: var(--primary-strong); }

  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(232px, 1fr)); gap: 16px; }
  .hint { margin: 0; color: var(--faint); font-size: 12px; }

  .empty { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; color: var(--muted); text-align: center; padding: 40px; }
  .empty b { color: var(--text); font-size: 16px; }
  .empty span { max-width: 420px; }
  .empty .big { width: 72px; height: 72px; border-radius: 50%; display: grid; place-items: center; background: var(--blue-soft); color: var(--blue); }
  .empty.err { color: var(--red); }

  .lightbox { position: fixed; inset: 0; z-index: 50; background: rgba(8, 12, 10, .78); display: grid; place-items: center; cursor: zoom-out; animation: fade-in .15s ease; }
  .lightbox img { max-width: 86vw; max-height: 86vh; border-radius: 16px; box-shadow: var(--shadow-lg); }
</style>
