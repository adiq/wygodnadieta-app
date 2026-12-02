// Dane testowe do podglądu UI w przeglądarce (bez Tauri). Pochodzą z zanonimizowanych
// fixture'ów wd-core (src-tauri/wd-core/tests/fixtures), wygenerowanych przez
// `cargo run --example dump_mock -- ../../src/lib/mock`.
import menuSelected from './mock/menu-selected.json';
import menuEmpty from './mock/menu-empty.json';
import orders from './mock/orders.json';
import type { DayMenu, DayStatus, Overview, Settings } from './types';
import { toYmd, ymd } from './format';

const params = new URLSearchParams(typeof location !== 'undefined' ? location.search : '');
/** ?now=2026-12-02T10:00 - pozwala „przestawić zegar” podglądu */
const NOW = params.get('now') ? new Date(params.get('now')!) : new Date('2026-12-02T10:40:00');
const noCreds = params.has('nocreds');

const opts = { back: 2, hour: 16, minute: 0, minimum_date: '2026-12-04', maximum_date: '2026-12-12' };
const clone = <T>(x: T): T => JSON.parse(JSON.stringify(x));

function deadline(day: string): string {
  const d = ymd(day);
  let back = opts.back + (d.getDay() === 0 ? 1 : 0);
  while (back > 0) {
    d.setDate(d.getDate() - 1);
    if (d.getDay() !== 0) back--;
  }
  d.setHours(opts.hour, opts.minute, 0, 0);
  return d.toISOString();
}

const menus = new Map<string, DayMenu>();
function menuFor(day: string, pid: string): DayMenu | null {
  if (day < opts.minimum_date || day > opts.maximum_date) return null;
  const key = `${day}|${pid}`;
  if (!menus.has(key)) {
    const base = clone((day === '2026-12-04' ? menuSelected : menuEmpty) as DayMenu);
    base.date = day;
    if (day === '2026-12-05') {
      base.meals[0].variants[2].active = true;
      base.meals[2].variants[1].active = true;
    }
    menus.set(key, base);
  }
  return menus.get(key)!;
}

const local = new Map<string, { accept_default: boolean; opened_at: string | null; changed_at: string | null }>();

function overview(): Overview {
  const days: DayStatus[] = [];
  const now = NOW.getTime();
  for (const d of (orders as any).days as any[]) {
    if (d.date < toYmd(NOW)) continue;
    const m = menuFor(d.date, d.pid);
    const chosen = m ? m.meals.filter((x) => x.variants.some((v) => v.active)).length : null;
    const total = m ? m.meals.length : null;
    const dl = deadline(d.date);
    const inWindow = d.date >= opts.minimum_date && d.date <= opts.maximum_date;
    const editable = inWindow && new Date(dl).getTime() > now;
    const loc = local.get(`${d.date}|${d.pid}`) ?? { accept_default: false, opened_at: null, changed_at: null };
    let state: DayStatus['state'];
    if (!inWindow && d.date > opts.maximum_date) state = 'not_yet_available';
    else if (chosen !== null && chosen === total) state = 'done';
    else if (!editable) state = 'locked';
    else if (loc.accept_default) state = 'accepted_default';
    else if ((chosen ?? 0) > 0) state = 'partial';
    else state = 'todo';
    days.push({
      date: d.date,
      weekday: d.weekday,
      pid: d.pid,
      order_id: d.order_id,
      diet: d.diet,
      delivery_hour: d.delivery_hour,
      flex: d.flex,
      server_flag: d.server_flag || (chosen ?? 0) > 0,
      chosen,
      total,
      deadline: dl,
      in_window: inWindow,
      editable,
      state,
      local: { ...loc, notified: [] }
    });
  }
  const pending = days.filter((d) => (d.state === 'todo' || d.state === 'partial') && d.editable);
  return {
    updated_at: new Date(now - 7 * 60000).toISOString(),
    logged_in: !noCreds,
    has_credentials: !noCreds,
    login: noCreds ? null : 'jan@example.com',
    error: null,
    writes_locked: null,
    options: opts,
    orders: (orders as any).orders,
    days: noCreds ? [] : days,
    pending_count: noCreds ? 0 : pending.length,
    next_deadline: pending.map((d) => d.deadline!).sort()[0] ?? null,
    refreshing: false
  };
}

let settings: Settings = {
  check_interval_hours: 3,
  remind_hours_before: [48, 24, 6, 2],
  daily_digest_hour: 19,
  notify_new_menu: true,
  quiet_from: 22,
  quiet_to: 8,
  autostart: true,
  flag_counts_as_done: false
};

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

export async function mockInvoke(cmd: string, a: any = {}): Promise<unknown> {
  await wait(120);
  switch (cmd) {
    case 'get_overview':
    case 'refresh':
      return overview();
    case 'get_day_menu': {
      const k = `${a.day}|${a.pid}`;
      local.set(k, { ...(local.get(k) ?? { accept_default: false, changed_at: null }), opened_at: new Date().toISOString() });
      return clone(menuFor(a.day, a.pid));
    }
    case 'choose_meal': {
      await wait(350);
      const m = menuFor(a.day, a.pid)!;
      const meal = m.meals.find((x) => x.id === a.mealId)!;
      meal.variants.forEach((v) => (v.active = v.id === a.variantId));
      const k = `${a.day}|${a.pid}`;
      local.set(k, { ...(local.get(k) ?? { accept_default: false, opened_at: null }), changed_at: new Date().toISOString() });
      return clone(m);
    }
    case 'set_accept_default': {
      const k = `${a.day}|${a.pid}`;
      local.set(k, { ...(local.get(k) ?? { opened_at: null, changed_at: null }), accept_default: a.value });
      return overview();
    }
    case 'simulate_move':
      await wait(400);
      return { ok: true, info: null, price_delta: 0, promo: 'Więcej za mniej', crm_without_price_simulation: false };
    case 'confirm_move':
      await wait(600);
      return { verified: true, problems: [] };
    case 'get_settings':
      return clone(settings);
    case 'save_settings':
      settings = clone(a.settings);
      return settings;
    case 'save_credentials':
      await wait(500);
      if (a.password !== 'demo') throw 'logowanie nieudane: nieprawidłowy login lub hasło (w podglądzie hasło to „demo”)';
      return overview();
    case 'clear_credentials':
      return overview();
    case 'take_pending_navigation':
      return null;
  }
  throw `nieznana komenda ${cmd}`;
}
