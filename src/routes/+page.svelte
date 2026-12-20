<script lang="ts">
  import { onMount } from 'svelte';
  import { api, isTauri, on, openPanel } from '$lib/api';
  import type { DayMenu, DayStatus, Overview, UpdateInfo } from '$lib/types';
  import { deadlineLabel, plural, relTime, shortDate, timeLeft } from '$lib/format';
  import DayList from '$lib/components/DayList.svelte';
  import DayView from '$lib/components/DayView.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import LoginForm from '$lib/components/LoginForm.svelte';
  import SettingsPanel from '$lib/components/SettingsPanel.svelte';
  import NoticesPanel from '$lib/components/NoticesPanel.svelte';
  import MoveDayDialog from '$lib/components/MoveDayDialog.svelte';

  let ov = $state<Overview | null>(null);
  let selected = $state<string | null>(null);
  let settingsOpen = $state(false);
  let noticesOpen = $state(false);
  let moveOpen = $state(false);
  let refreshing = $state(false);
  let now = $state(Date.now());
  let toasts = $state<{ id: number; msg: string; kind: 'ok' | 'err' }[]>([]);
  let update = $state<UpdateInfo | null>(null);
  let installing = $state(false);

  const key = (d: DayStatus) => `${d.date}|${d.pid}`;
  const day = $derived(ov?.days.find((d) => key(d) === selected) ?? ov?.past.find((d) => key(d) === selected) ?? null);
  const firstToRate = $derived([...(ov?.days ?? []), ...(ov?.past ?? [])].find((d) => d.rate_total > d.rate_done) ?? null);
  const needsAction = $derived(ov?.days.filter((d) => (d.state === 'todo' || d.state === 'partial') && d.editable) ?? []);
  const lastOpenDay = $derived(ov?.days.filter((d) => d.in_window).at(-1) ?? null);

  function setOverview(o: Overview) {
    ov = o;
    if (!selected || ![...o.days, ...o.past].some((d) => key(d) === selected)) {
      const first = o.days.find((d) => (d.state === 'todo' || d.state === 'partial') && d.editable) ?? o.days.find((d) => d.in_window) ?? o.days[0];
      selected = first ? key(first) : null;
    }
  }

  function toast(msg: string, kind: 'ok' | 'err' = 'ok') {
    const id = Math.random();
    toasts = [...toasts, { id, msg, kind }];
    setTimeout(() => (toasts = toasts.filter((t) => t.id !== id)), kind === 'err' ? 7000 : 3500);
  }

  async function refresh() {
    refreshing = true;
    try {
      setOverview(await api.refresh());
    } catch (e) {
      toast(String(e), 'err');
      setOverview(await api.overview());
    } finally {
      refreshing = false;
    }
  }

  async function installUpdate() {
    installing = true;
    try {
      toast(`Pobieram wersję ${update?.latest}…`);
      await api.installUpdate();
    } catch (e) {
      toast(String(e), 'err');
      installing = false;
    }
  }

  function navigate(date: string, pid: string) {
    selected = `${date}|${pid}`;
  }

  onMount(() => {
    const unsub: (() => void)[] = [];
    (async () => {
      const o = await api.overview();
      setOverview(o);
      const nav = await api.takePendingNavigation();
      if (nav) navigate(nav[0], nav[1]);
      if (!o.updated_at && o.has_credentials) refresh();
      unsub.push(await on<Overview>('overview', (x) => setOverview(x)));
      unsub.push(await on<{ date: string; pid: string }>('navigate', (x) => navigate(x.date, x.pid)));
      unsub.push(await on('open-settings', () => (settingsOpen = true)));
      unsub.push(await on<UpdateInfo>('update', (x) => (update = x)));
      update = await api.updateStatus();
    })();
    const t = setInterval(() => (now = Date.now()), 30000);
    return () => { clearInterval(t); unsub.forEach((u) => u()); };
  });

  function onMenuChanged(m: DayMenu) {
    if (!ov) return;
    const d = ov.days.find((x) => x.date === m.date && x.pid === m.pid);
    if (!d) return;
    d.chosen = m.meals.filter((x) => x.variants.some((v) => v.active)).length;
    d.total = m.meals.length;
    d.server_flag = true;
    d.local.changed_at = new Date().toISOString();
    if (d.chosen === d.total) d.state = 'done';
    else if (d.chosen > 0 && d.state === 'todo') d.state = 'partial';
    ov.pending_count = ov.days.filter((x) => (x.state === 'todo' || x.state === 'partial') && x.editable).length;
    if (!isTauri) api.overview().then(setOverview);
  }
</script>

{#if !ov}
  <div class="splash"><span class="spinner"></span></div>
{:else if !ov.has_credentials && ov.days.length === 0}
  <main class="welcome">
    <div class="card">
      <img src="/logo.png" alt="" class="logo" />
      <h1>Wygodna Dieta - Przypominajka</h1>
      <p>Pilnuje, żebyś zawsze wybrał menu z wyprzedzeniem. Działa w tle i przypomina, zanim minie termin wyboru.</p>
      <LoginForm onsaved={(o) => { setOverview(o); toast('Zalogowano ✓'); }} />
    </div>
  </main>
{:else}
  <div class="app">
    <aside class="side">
      <div class="brand">
        <img src="/logo.png" alt="" />
        <div><b>Wygodna Dieta</b><span>Przypominajka</span></div>
        <button
          class="btn ghost sm icon bell" class:has={ov.notices_unread > 0} onclick={() => (noticesOpen = true)}
          title={ov.notices_unread > 0 ? `Komunikaty - ${ov.notices_unread} ${plural(ov.notices_unread, 'nowy', 'nowe', 'nowych')}` : 'Komunikaty'}
        >
          <Icon name="bell" size={15} />
          {#if ov.notices_unread > 0}<span class="dot"></span>{/if}
        </button>
        <button class="btn ghost sm icon" onclick={refresh} disabled={refreshing} title="Sprawdź teraz">
          {#if refreshing || ov.refreshing}<span class="spinner"></span>{:else}<Icon name="refresh" size={15} />{/if}
        </button>
      </div>

      {#if ov.pending_count > 0}
        {@const urgent = ov.next_deadline && (new Date(ov.next_deadline).getTime() - now) < 24 * 3600000}
        <button class="summary" class:urgent onclick={() => needsAction[0] && (selected = key(needsAction[0]))}>
          <div class="big">{ov.pending_count}</div>
          <div class="txt">
            <b>{plural(ov.pending_count, 'dzień czeka', 'dni czekają', 'dni czeka')} na wybór</b>
            {#if ov.next_deadline}<span>najbliższy termin za {timeLeft(ov.next_deadline, now)} ({deadlineLabel(ov.next_deadline)})</span>{/if}
          </div>
          <Icon name="chevron" size={16} />
        </button>
      {:else if ov.updated_at}
        <div class="summary ok">
          <div class="big"><Icon name="check" size={22} stroke={3} /></div>
          <div class="txt"><b>Wszystko wybrane</b><span>{lastOpenDay ? `menu dostępne do ${shortDate(lastOpenDay.date)}` : 'brak dni do wyboru'}</span></div>
        </div>
      {/if}

      {#if ov.rate_pending > 0 && firstToRate}
        <button class="ratebar" onclick={() => (selected = key(firstToRate))}>
          <Icon name="star" size={15} />
          <span><b>{ov.rate_pending} {plural(ov.rate_pending, 'danie czeka', 'dania czekają', 'dań czeka')} na ocenę</b></span>
          <Icon name="chevron" size={14} />
        </button>
      {/if}

      <div class="listwrap">
        {#if ov.days.length || ov.past.length}
          <DayList days={ov.days} past={ov.past} {selected} onselect={(d) => (selected = key(d))} />
        {:else}
          <div class="nolist">{ov.updated_at ? 'Brak nadchodzących dostaw.' : 'Brak danych - kliknij „Sprawdź teraz”.'}</div>
        {/if}
      </div>

      {#if update?.available}
        <div class="updatebar">
          <Icon name="sparkle" size={15} />
          <span><b>Nowa wersja {update.latest}</b></span>
          {#if update.can_install}
            <button class="btn sm primary" onclick={installUpdate} disabled={installing}>
              {#if installing}<span class="spinner"></span>{/if} Zainstaluj
            </button>
          {:else}
            <button class="btn sm" onclick={() => (settingsOpen = true)}>Szczegóły</button>
          {/if}
        </div>
      {/if}

      <div class="foot">
        <button class="btn ghost sm" onclick={() => (settingsOpen = true)}><Icon name="settings" size={15} /> Ustawienia</button>
        <button class="btn ghost sm" onclick={() => openPanel()} title="Otwórz panel w przeglądarce"><Icon name="external" size={14} /> Panel WWW</button>
        <span class="upd" title={ov.updated_at ?? ''}>{relTime(ov.updated_at)}</span>
      </div>
    </aside>

    <main class="main">
      {#if ov.writes_locked}
        <div class="banner red"><Icon name="lock" size={16} /> Zapisy zablokowane po nieudanej weryfikacji: {ov.writes_locked}. Sprawdź zamówienie w panelu WWW i uruchom aplikację ponownie.</div>
      {:else if ov.offline}
        <div class="banner blue"><Icon name="cloud" size={16} /> Brak połączenia - pokazuję dane zapisane lokalnie ({relTime(ov.updated_at)}). Podgląd menu działa, zapisy wymagają sieci.
          <button class="btn sm" onclick={refresh} disabled={refreshing}>Spróbuj ponownie</button>
        </div>
      {:else if ov.error}
        <div class="banner amber"><Icon name="alert" size={16} /> {ov.error}
          {#if !ov.has_credentials}<button class="btn sm" onclick={() => (settingsOpen = true)}>Ustaw login</button>{:else}<button class="btn sm" onclick={refresh}>Spróbuj ponownie</button>{/if}
        </div>
      {/if}
      {#if day}
        <DayView {day} options={ov.options} {now} locked={ov.writes_locked} onchanged={onMenuChanged} onmove={() => (moveOpen = true)} ontoast={toast} onloaded={() => api.overview().then(setOverview)} />
      {:else}
        <div class="placeholder"><Icon name="leaf" size={40} stroke={1.4} /><span>Wybierz dzień z listy</span></div>
      {/if}
    </main>
  </div>
{/if}

{#if settingsOpen && ov}
  <SettingsPanel overview={ov} {update} onupdate={(u) => (update = u)} oninstall={installUpdate} {installing} onclose={() => (settingsOpen = false)} onoverview={setOverview} ontoast={toast} />
{/if}

{#if noticesOpen}
  <NoticesPanel onclose={() => (noticesOpen = false)} onoverview={setOverview} ontoast={toast} />
{/if}

{#if moveOpen && day && ov}
  <MoveDayDialog
    {day}
    options={ov.options}
    orderDays={ov.days.filter((d) => d.pid === day.pid).map((d) => d.date)}
    onclose={() => (moveOpen = false)}
    ondone={(m) => { toast(m); refresh(); }}
  />
{/if}

<div class="toasts">
  {#each toasts as t (t.id)}
    <div class="toast" class:err={t.kind === 'err'}><Icon name={t.kind === 'err' ? 'alert' : 'check'} size={15} stroke={2.6} /> {t.msg}</div>
  {/each}
</div>

<style>
  .splash { height: 100vh; display: grid; place-items: center; color: var(--primary); }
  .splash .spinner { width: 28px; height: 28px; border-width: 3px; }

  .app { display: grid; grid-template-columns: 330px 1fr; height: 100vh; }
  .side { display: flex; flex-direction: column; background: var(--bg); border-right: 1px solid var(--border); min-height: 0; }
  .brand { display: flex; align-items: center; gap: 10px; padding: 18px 14px 12px 18px; }
  .brand .icon + .icon { margin-left: -8px; }
  .brand img { width: 34px; height: 34px; border-radius: 9px; }
  .brand div { display: flex; flex-direction: column; line-height: 1.15; flex: 1; }
  .brand b { font-family: var(--font-display); font-size: 15px; }
  .brand span { font-size: 12px; color: var(--muted); }
  .icon { width: 32px; padding: 0; }
  .bell { position: relative; }
  .bell.has { color: var(--blue); }
  .bell .dot { position: absolute; top: 5px; right: 6px; width: 8px; height: 8px; border-radius: 50%; background: var(--red); box-shadow: 0 0 0 2px var(--bg); }
  .bell .dot::after { content: ''; position: absolute; inset: 0; border-radius: 50%; background: var(--red); animation: ping 1.8s ease-out infinite; }
  @keyframes ping { from { transform: scale(1); opacity: .7; } to { transform: scale(2.8); opacity: 0; } }
  @media (prefers-reduced-motion: reduce) { .bell .dot::after { animation: none; } }

  .summary {
    margin: 4px 14px 10px; display: flex; align-items: center; gap: 12px; padding: 12px 14px; border-radius: 14px; border: none; text-align: left;
    background: linear-gradient(135deg, var(--amber-soft), color-mix(in srgb, var(--amber-soft) 50%, var(--surface)));
    color: var(--amber);
  }
  .summary.urgent { background: linear-gradient(135deg, var(--red-soft), color-mix(in srgb, var(--red-soft) 50%, var(--surface))); color: var(--red); }
  .summary.ok { background: linear-gradient(135deg, var(--primary-soft), color-mix(in srgb, var(--primary-soft) 50%, var(--surface))); color: var(--primary-strong); }
  .summary .big { font-family: var(--font-display); font-size: 30px; font-weight: 750; min-width: 34px; text-align: center; line-height: 1; display: grid; place-items: center; }
  .summary .txt { flex: 1; display: flex; flex-direction: column; line-height: 1.3; }
  .summary b { color: var(--text); font-size: 13.5px; }
  .summary span { font-size: 12px; color: var(--muted); }

  .ratebar, .updatebar { margin: 0 14px 10px; display: flex; align-items: center; gap: 9px; padding: 9px 12px; border-radius: 12px; border: none; text-align: left; font-size: 12.5px; }
  .ratebar { background: var(--amber-soft); color: var(--amber); }
  .ratebar span, .updatebar span { flex: 1; color: var(--text); }
  .updatebar { margin: 10px 14px 0; background: var(--blue-soft); color: var(--blue); }
  .listwrap { flex: 1; overflow-y: auto; min-height: 0; }
  .nolist { padding: 30px 20px; color: var(--muted); text-align: center; }
  .foot { display: flex; align-items: center; gap: 2px; padding: 10px 10px; border-top: 1px solid var(--border); }
  .upd { margin-left: auto; font-size: 11px; color: var(--faint); padding-right: 6px; }

  .main { overflow-y: auto; min-width: 0; background: var(--surface-2); position: relative; }
  .banner { display: flex; align-items: center; gap: 10px; margin: 16px 32px 0; padding: 10px 14px; border-radius: 12px; font-size: 13px; user-select: text; }
  .banner.amber { background: var(--amber-soft); color: var(--text); }
  .banner.amber :global(svg) { color: var(--amber); flex: none; }
  .banner.red { background: var(--red-soft); color: var(--red); }
  .banner.blue { background: var(--blue-soft); color: var(--text); }
  .banner.blue :global(svg) { color: var(--blue); flex: none; }
  .banner .btn { margin-left: auto; }
  .placeholder { height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; color: var(--faint); }

  .welcome { height: 100vh; display: grid; place-items: center; background: radial-gradient(1200px 600px at 20% -10%, var(--primary-soft), transparent), var(--bg); }
  .welcome .card { width: 400px; background: var(--surface); border-radius: 22px; padding: 32px; box-shadow: var(--shadow-lg); display: flex; flex-direction: column; gap: 10px; animation: fade-in .3s ease; }
  .welcome .logo { width: 56px; height: 56px; border-radius: 15px; }
  .welcome h1 { font-size: 22px; margin-top: 6px; }
  .welcome p { margin: 0 0 12px; color: var(--muted); }

  .toasts { position: fixed; bottom: 20px; left: 50%; transform: translateX(-50%); display: flex; flex-direction: column; gap: 8px; z-index: 60; pointer-events: none; }
  .toast { display: flex; align-items: center; gap: 8px; padding: 10px 16px; border-radius: 12px; background: #17201b; color: #fff; font-weight: 600; font-size: 13px; box-shadow: var(--shadow-lg); animation: fade-in .2s ease; max-width: 600px; }
  .toast :global(svg) { color: #4fd99b; flex: none; }
  .toast.err { background: #5a1a1e; }
  .toast.err :global(svg) { color: #ff9a9e; }
</style>
