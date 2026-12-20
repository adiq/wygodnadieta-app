<script lang="ts">
  import type { DayStatus } from '$lib/types';
  import { dayNum, deadlineLabel, hoursLeft, monthShort, weekdayShort } from '$lib/format';
  import Ring from './Ring.svelte';
  import Icon from './Icon.svelte';

  let { days, past = [], selected, onselect }: {
    days: DayStatus[]; past?: DayStatus[]; selected: string | null; onselect: (d: DayStatus) => void;
  } = $props();

  /** Ile minionych dni pokazać bez rozwijania. */
  const PAST_SHORT = 4;
  let allPast = $state(false);
  const shownPast = $derived(allPast ? past : past.slice(0, PAST_SHORT));
  const toRate = (d: DayStatus) => d.rate_total - d.rate_done;

  const key = (d: DayStatus) => `${d.date}|${d.pid}`;

  function color(d: DayStatus): string {
    switch (d.state) {
      case 'done': return 'var(--primary)';
      case 'partial': return 'var(--amber)';
      case 'todo': return 'var(--red)';
      case 'accepted_default': return 'var(--blue)';
      case 'delivered': return toRate(d) > 0 ? 'var(--amber)' : 'var(--muted)';
      default: return 'var(--faint)';
    }
  }

  function label(d: DayStatus): string {
    switch (d.state) {
      case 'done': return 'Menu wybrane';
      case 'partial': return `Wybrano ${d.chosen} z ${d.total}`;
      case 'todo': return 'Nic nie wybrano';
      case 'accepted_default': return 'Zostawiam domyślne';
      case 'locked': return d.chosen ? `Zamknięte · ${d.chosen}/${d.total}` : 'Zamknięte';
      case 'not_yet_available': return 'Menu wkrótce';
      case 'delivered': return toRate(d) > 0 ? `Do oceny: ${toRate(d)}` : d.rate_total > 0 ? 'Ocenione' : 'Dostarczone';
      default: return 'Bez wyboru menu';
    }
  }

  const kcal = (diet: string) => diet.match(/(\d+)\s*kcal/)?.[1] ?? '';
</script>

<div class="list">
  {#each days as d, i (key(d))}
    {@const urgent = d.editable && (d.state === 'todo' || d.state === 'partial') && d.deadline && hoursLeft(d.deadline) < 24}
    {@const newMonth = i === 0 || monthShort(days[i - 1].date) !== monthShort(d.date)}
    {#if newMonth && i > 0}
      <div class="month">{monthShort(d.date)}</div>
    {/if}
    <button class="row" class:active={selected === key(d)} class:dim={d.state === 'not_yet_available' || d.state === 'locked'} onclick={() => onselect(d)}>
      <div class="date" class:weekend={['sob', 'nd'].includes(weekdayShort(d.date))}>
        <span class="wd">{weekdayShort(d.date)}</span>
        <span class="num">{dayNum(d.date)}</span>
      </div>
      <div class="mid">
        <div class="status" style="color:{color(d)}">
          {#if urgent}<span class="pulse" style="background:{color(d)}"></span>{/if}
          {label(d)}
        </div>
        <div class="meta">
          {#if d.editable && d.deadline && d.state !== 'done'}
            <span class:urgent><Icon name="clock" size={12} /> do {deadlineLabel(d.deadline)}</span>
          {:else if d.state === 'locked' && toRate(d) > 0}
            <span class="rate"><Icon name="star" size={11} /> oceń dania ({toRate(d)})</span>
          {:else if d.state === 'locked'}
            <span><Icon name="lock" size={12} /> {d.delivery_hour ? `dostawa ${d.delivery_hour}` : 'po terminie'}</span>
          {:else}
            <span>{kcal(d.diet)} kcal</span>
          {/if}
        </div>
      </div>
      <div class="ind">
        {#if d.total}
          <Ring value={d.chosen ?? 0} total={d.total} size={32} color={color(d)}>
            {#if d.chosen === d.total}<span style="color:{color(d)}"><Icon name="check" size={14} stroke={3} /></span>{:else}{d.chosen}{/if}
          </Ring>
        {:else if d.state === 'not_yet_available'}
          <span class="soon"><Icon name="hourglass" size={15} /></span>
        {/if}
        <div class="flags">
          <span class="flag" class:on={d.server_flag} title={d.server_flag ? 'Serwer: menu na ten dzień było zmieniane' : 'Serwer: brak zmian w menu tego dnia'}><Icon name="cloud" size={11} stroke={2.4} /></span>
          <span class="flag" class:on={!!d.local.opened_at} title={d.local.opened_at ? 'Oglądane w aplikacji' : 'Jeszcze nie oglądane w aplikacji'}><Icon name="eye" size={11} stroke={2.4} /></span>
        </div>
      </div>
    </button>
  {/each}

  {#if past.length}
    <div class="month hist">Historia</div>
    {#each shownPast as d (key(d))}
      <button class="row" class:active={selected === key(d)} class:dim={toRate(d) === 0} onclick={() => onselect(d)}>
        <div class="date">
          <span class="wd">{weekdayShort(d.date)}</span>
          <span class="num">{dayNum(d.date)}</span>
        </div>
        <div class="mid">
          <div class="status" style="color:{color(d)}">{label(d)}</div>
          <div class="meta"><span>{monthShort(d.date)}{kcal(d.diet) ? ` · ${kcal(d.diet)} kcal` : ''}</span></div>
        </div>
        <div class="ind">
          <span class="soon" class:amber={toRate(d) > 0} class:rated={d.rate_total > 0 && toRate(d) === 0}>
            <Icon name={d.rate_total > 0 ? 'star' : 'truck'} size={15} />
          </span>
        </div>
      </button>
    {/each}
    {#if past.length > PAST_SHORT}
      <button class="more" onclick={() => (allPast = !allPast)}>
        {allPast ? 'Zwiń historię' : `Pokaż starsze (${past.length - PAST_SHORT})`}
      </button>
    {/if}
  {/if}
</div>

<style>
  .list { display: flex; flex-direction: column; gap: 4px; padding: 4px 10px 16px; }
  .month { margin: 10px 8px 2px; font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: .08em; color: var(--faint); }
  .row {
    display: flex; align-items: center; gap: 12px; width: 100%; padding: 9px 10px; text-align: left;
    background: transparent; border: 1px solid transparent; border-radius: 12px; transition: background .12s, border-color .12s;
  }
  .row:hover { background: var(--surface-2); }
  .row.active { background: var(--surface); border-color: var(--border); box-shadow: var(--shadow-sm); }
  .row.dim { opacity: .62; }
  .row.dim.active { opacity: 1; }
  .date { width: 40px; display: flex; flex-direction: column; align-items: center; flex: none; line-height: 1.05; }
  .wd { font-size: 10.5px; font-weight: 700; text-transform: uppercase; letter-spacing: .06em; color: var(--muted); }
  .num { font-family: var(--font-display); font-size: 21px; font-weight: 650; }
  .weekend .wd { color: var(--faint); }
  .mid { flex: 1; min-width: 0; }
  .status { display: flex; align-items: center; gap: 6px; font-weight: 650; font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .meta { margin-top: 2px; font-size: 11.5px; color: var(--muted); display: flex; gap: 8px; }
  .meta span { display: inline-flex; align-items: center; gap: 4px; }
  .meta .urgent { color: var(--red); font-weight: 650; }
  .meta .rate { color: var(--amber); font-weight: 650; }
  .month.hist { margin-top: 18px; padding-top: 12px; border-top: 1px solid var(--border); }
  .soon.amber { color: var(--amber); }
  .soon.rated { color: var(--primary); }
  .more { margin: 4px 8px 0; height: 30px; border: none; border-radius: 9px; background: transparent; color: var(--primary-strong); font-size: 12px; font-weight: 650; }
  .more:hover { background: var(--surface-2); }
  .ind { display: flex; flex-direction: column; align-items: center; gap: 3px; flex: none; }
  .soon { width: 32px; height: 32px; display: grid; place-items: center; color: var(--faint); }
  .flags { display: flex; gap: 3px; }
  .flag { width: 15px; height: 15px; border-radius: 50%; display: grid; place-items: center; color: var(--faint); background: var(--gray-soft); }
  .flag.on { color: var(--primary-strong); background: var(--primary-soft); }
  .pulse { width: 7px; height: 7px; border-radius: 50%; flex: none; animation: pulse 1.6s ease-in-out infinite; }
  @keyframes pulse { 0%, 100% { opacity: 1; transform: scale(1); } 50% { opacity: .35; transform: scale(.75); } }
</style>
