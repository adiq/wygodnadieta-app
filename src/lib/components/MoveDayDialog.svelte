<script lang="ts">
  import { api } from '$lib/api';
  import type { DayStatus, FlexOptions, MoveResult, MoveSimulation } from '$lib/types';
  import { longDate, shortDate, toYmd, ymd } from '$lib/format';
  import Icon from './Icon.svelte';

  let { day, orderDays, options, onclose, ondone }: {
    day: DayStatus; orderDays: string[]; options: FlexOptions | null; onclose: () => void; ondone: (msg: string) => void;
  } = $props();

  const minDate = $derived(options?.minimum_date ?? toYmd(new Date(Date.now() + 86400000)));
  const maxDate = $derived.by(() => { const d = ymd(minDate); d.setDate(d.getDate() + 94); return toYmd(d); });

  // svelte-ignore state_referenced_locally
  let month = $state(((d) => { d.setDate(1); return d; })(ymd(day.date)));
  let target = $state<string | null>(null);
  let step = $state<'pick' | 'sim' | 'done'>('pick');
  let busy = $state(false);
  let sim = $state<MoveSimulation | null>(null);
  let result = $state<MoveResult | null>(null);
  let error = $state<string | null>(null);

  const MONTHS = ['Styczeń', 'Luty', 'Marzec', 'Kwiecień', 'Maj', 'Czerwiec', 'Lipiec', 'Sierpień', 'Wrzesień', 'Październik', 'Listopad', 'Grudzień'];
  const cells = $derived.by(() => {
    const first = new Date(month);
    const offset = (first.getDay() + 6) % 7;
    const start = new Date(first); start.setDate(1 - offset);
    return Array.from({ length: 42 }, (_, i) => { const d = new Date(start); d.setDate(start.getDate() + i); return d; });
  });

  function status(d: Date): 'source' | 'order' | 'disabled' | 'free' {
    const s = toYmd(d);
    if (s === day.date) return 'source';
    if (orderDays.includes(s)) return 'order';
    if (s < minDate || s > maxDate) return 'disabled';
    return 'free';
  }

  function shift(n: number) { const m = new Date(month); m.setMonth(m.getMonth() + n); month = m; }

  async function simulate() {
    if (!target) return;
    busy = true; error = null;
    try {
      sim = await api.simulateMove(day.pid, day.date, target);
      step = 'sim';
    } catch (e) { error = String(e); } finally { busy = false; }
  }

  async function confirm() {
    if (!target) return;
    busy = true; error = null;
    try {
      result = await api.confirmMove(day.pid, day.date, target);
      step = 'done';
      if (result.verified) ondone(`Przeniesiono ${shortDate(day.date)} → ${shortDate(target)}`);
    } catch (e) { error = String(e); } finally { busy = false; }
  }

  const money = (n: number) => Math.abs(n).toLocaleString('pl-PL', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  const isSunday = $derived(target ? ymd(target).getDay() === 0 : false);
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={() => !busy && onclose()}></div>
<div class="dialog" role="dialog" aria-modal="true">
  <header>
    <div>
      <h2>Przenieś dzień</h2>
      <p>{longDate(day.date)} · {day.diet}</p>
    </div>
    <button class="btn ghost sm" onclick={onclose} disabled={busy} aria-label="Zamknij"><Icon name="x" size={16} /></button>
  </header>

  {#if step === 'pick'}
    <div class="cal">
      <div class="calhead">
        <button class="btn ghost sm" onclick={() => shift(-1)} aria-label="Poprzedni miesiąc"><Icon name="chevronLeft" size={16} /></button>
        <b>{MONTHS[month.getMonth()]} {month.getFullYear()}</b>
        <button class="btn ghost sm" onclick={() => shift(1)} aria-label="Następny miesiąc"><Icon name="chevron" size={16} /></button>
      </div>
      <div class="wd">{#each ['pn', 'wt', 'śr', 'czw', 'pt', 'sob', 'nd'] as w}<span>{w}</span>{/each}</div>
      <div class="days">
        {#each cells as c (c.getTime())}
          {@const st = status(c)}
          {@const s = toYmd(c)}
          <button
            class="d {st}" class:other={c.getMonth() !== month.getMonth()} class:sel={target === s}
            disabled={st !== 'free'} onclick={() => (target = s)}
          >{c.getDate()}</button>
        {/each}
      </div>
      <div class="legend">
        <span><i class="source"></i> przenoszony dzień</span>
        <span><i class="order"></i> już w zamówieniu</span>
        <span><i class="sel"></i> nowy termin</span>
      </div>
    </div>
    {#if isSunday}<div class="warn"><Icon name="info" size={14} /> Dostawy na niedzielę realizowane są w sobotę.</div>{/if}
    {#if error}<div class="error"><Icon name="alert" size={14} /> {error}</div>{/if}
    <footer>
      <span class="sum">{#if target}{shortDate(day.date)} → <b>{shortDate(target)}</b>{:else}Wybierz nowy dzień w kalendarzu{/if}</span>
      <button class="btn" onclick={onclose}>Anuluj</button>
      <button class="btn primary" disabled={!target || busy} onclick={simulate}>{#if busy}<span class="spinner"></span>{/if} Sprawdź skutki</button>
    </footer>
  {:else if step === 'sim' && sim}
    <div class="simbox">
      <div class="route"><span>{shortDate(day.date)}</span><Icon name="chevron" size={18} /><span>{shortDate(target!)}</span></div>
      {#if !sim.ok}
        <div class="error big"><Icon name="alert" size={18} />
          {#if sim.info === 'moveday_flex_day_exists'}
            Na ten dzień masz już inną dietę z wyborem menu. Jeden użytkownik nie może mieć dwóch takich diet tego samego dnia — wybierz inny termin.
          {:else}
            Serwer nie pozwala na tę zmianę{sim.info ? ` (${sim.info})` : ''}.
          {/if}
        </div>
      {:else}
        <div class="impact" class:pay={sim.price_delta < 0}>
          {#if sim.crm_without_price_simulation}
            {#if sim.promo}
              To zamówienie jest objęte promocją „{sim.promo}”, więc zmiana może wpłynąć na saldo Twojego rachunku lub Twoich znajomych.
            {:else}
              Panel nie podaje wpływu na cenę dla tego zamówienia.
            {/if}
          {:else if sim.price_delta > 0}
            Zmiana <b>zmniejszy</b> należność o <b>{money(sim.price_delta)} zł</b>.
          {:else if sim.price_delta < 0}
            Zmiana <b>zwiększy</b> należność o <b>{money(sim.price_delta)} zł</b>. Potwierdzając, zobowiązujesz się do dopłaty.
          {:else}
            Zmiana nie wpływa na cenę zamówienia.
          {/if}
        </div>
        <p class="fine">Po potwierdzeniu aplikacja ponownie pobierze zamówienia i sprawdzi, czy przeniesiono dokładnie ten dzień, a liczba dni i status zamówienia się nie zmieniły.</p>
      {/if}
      {#if error}<div class="error"><Icon name="alert" size={14} /> {error}</div>{/if}
    </div>
    <footer>
      <button class="btn" onclick={() => { step = 'pick'; sim = null; }} disabled={busy}>Wróć</button>
      {#if sim.ok}
        <button class="btn primary" onclick={confirm} disabled={busy}>{#if busy}<span class="spinner"></span>{/if} Potwierdź przeniesienie</button>
      {/if}
    </footer>
  {:else if step === 'done' && result}
    <div class="simbox">
      {#if result.verified}
        <div class="okbox"><div class="okicon"><Icon name="check" size={26} stroke={3} /></div><b>Dzień przeniesiony</b><span>{shortDate(day.date)} → {shortDate(target!)} · zweryfikowano w panelu</span></div>
      {:else}
        <div class="error big"><Icon name="alert" size={18} />
          <div><b>Weryfikacja po zmianie wykazała problem — dalsze zapisy zostały zablokowane do restartu aplikacji.</b>
            <ul>{#each result.problems as p}<li>{p}</li>{/each}</ul>
            Sprawdź zamówienie w panelu WWW.</div>
        </div>
      {/if}
    </div>
    <footer><button class="btn primary" onclick={onclose}>Gotowe</button></footer>
  {/if}
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgba(10, 14, 12, .38); z-index: 40; animation: fade-in .15s ease; }
  .dialog {
    position: fixed; z-index: 41; left: 50%; top: 50%; transform: translate(-50%, -50%); width: 440px; max-width: calc(100vw - 32px);
    background: var(--surface); border-radius: 20px; box-shadow: var(--shadow-lg); padding: 22px; display: flex; flex-direction: column; gap: 16px;
    animation: pop .2s cubic-bezier(.2, .8, .2, 1);
  }
  @keyframes pop { from { opacity: 0; transform: translate(-50%, -48%) scale(.98); } }
  header { display: flex; justify-content: space-between; align-items: flex-start; }
  h2 { font-size: 19px; }
  header p { margin: 4px 0 0; color: var(--muted); font-size: 12.5px; }
  .calhead { display: flex; align-items: center; justify-content: space-between; margin-bottom: 8px; }
  .wd, .days { display: grid; grid-template-columns: repeat(7, 1fr); gap: 4px; text-align: center; }
  .wd span { font-size: 11px; font-weight: 700; color: var(--faint); text-transform: uppercase; padding: 4px 0; }
  .d { height: 40px; border-radius: 10px; border: 1px solid transparent; background: var(--surface-2); font-weight: 600; transition: background .1s; }
  .d.free:hover { background: var(--primary-soft); }
  .d.other { opacity: .45; }
  .d.disabled { background: transparent; color: var(--faint); cursor: default; }
  .d.order { background: var(--gray-soft); color: var(--faint); cursor: default; position: relative; }
  .d.order::after { content: ''; position: absolute; left: 50%; bottom: 5px; width: 4px; height: 4px; margin-left: -2px; border-radius: 50%; background: var(--primary); }
  .d.source { background: var(--amber-soft); color: var(--amber); border-color: var(--amber); cursor: default; }
  .d.sel { background: var(--primary); color: #fff; }
  .legend { display: flex; gap: 14px; margin-top: 10px; font-size: 11.5px; color: var(--muted); }
  .legend span { display: inline-flex; align-items: center; gap: 6px; }
  .legend i { width: 10px; height: 10px; border-radius: 3px; display: inline-block; }
  .legend i.source { background: var(--amber); }
  .legend i.order { background: var(--gray-soft); border: 1px solid var(--border); }
  .legend i.sel { background: var(--primary); }
  footer { display: flex; justify-content: flex-end; align-items: center; gap: 8px; }
  .sum { margin-right: auto; color: var(--muted); font-size: 13px; }
  .warn { display: flex; gap: 8px; align-items: center; font-size: 12.5px; color: var(--blue); background: var(--blue-soft); padding: 8px 10px; border-radius: 10px; }
  .error { display: flex; gap: 8px; align-items: flex-start; font-size: 12.5px; color: var(--red); background: var(--red-soft); padding: 8px 10px; border-radius: 10px; user-select: text; }
  .error.big { font-size: 13.5px; padding: 12px 14px; }
  .error ul { margin: 6px 0; padding-left: 18px; }
  .simbox { display: flex; flex-direction: column; gap: 14px; }
  .route { display: flex; align-items: center; justify-content: center; gap: 14px; font-family: var(--font-display); font-size: 20px; font-weight: 650; padding: 8px 0; }
  .route :global(svg) { color: var(--faint); }
  .impact { padding: 14px 16px; border-radius: 12px; background: var(--primary-soft); font-size: 14px; }
  .impact.pay { background: var(--amber-soft); }
  .fine { margin: 0; font-size: 12px; color: var(--faint); }
  .okbox { display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 16px 0; }
  .okicon { width: 56px; height: 56px; border-radius: 50%; background: var(--primary); color: #fff; display: grid; place-items: center; margin-bottom: 6px; }
  .okbox b { font-size: 17px; }
  .okbox span { color: var(--muted); }
</style>
