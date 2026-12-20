// Dane testowe do podglądu UI w przeglądarce (bez Tauri), w formacie modeli aplikacji (niezależnym od API panelu).
import menuSelected from './mock/menu-selected.json';
import menuEmpty from './mock/menu-empty.json';
import orders from './mock/orders.json';
import type { DayMenu, DayStatus, Notice, Overview, RatingSlot, Settings, UpdateInfo } from './types';
import { toYmd, ymd } from './format';

const params = new URLSearchParams(typeof location !== 'undefined' ? location.search : '');
/** ?now=2026-12-02T10:00 - pozwala „przestawić zegar” podglądu */
const NOW = params.get('now') ? new Date(params.get('now')!) : new Date('2026-12-02T10:40:00');
const noCreds = params.has('nocreds');
/** ?offline - baner „brak połączenia”; ?update - dostępna nowa wersja */
const offline = params.has('offline');
const today = toYmd(NOW);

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

/** Dni, które panel pozwala jeszcze ocenić: dziś i trzy dni wstecz. */
function rateable(day: string): boolean {
  const diff = Math.round((ymd(today).getTime() - ymd(day).getTime()) / 86400000);
  return diff >= 0 && diff <= 3;
}

const menus = new Map<string, DayMenu>();
function menuFor(day: string, pid: string): DayMenu | null {
  const editableDay = new Date(deadline(day)).getTime() > NOW.getTime();
  if (day > opts.maximum_date || (editableDay && day < opts.minimum_date)) return null;
  const key = `${day}|${pid}`;
  if (!menus.has(key)) {
    const base = clone((day === '2026-12-04' ? menuSelected : menuEmpty) as DayMenu);
    base.date = day;
    base.source = 'live';
    if (day === '2026-12-05') {
      base.meals[0].variants[2].active = true;
      base.meals[2].variants[1].active = true;
    }
    if (!editableDay) {
      // Po terminie: kopia z archiwum, zaznaczone to, co jest w dostawie; dni dostarczone mają oceny.
      base.source = 'archive';
      base.fetched_at = new Date(new Date(deadline(day)).getTime() - 3 * 3600000).toISOString();
      base.meals.forEach((m, i) => {
        const v = m.variants.find((x) => x.active) ?? m.variants.find((x) => x.preferred) ?? m.variants[0];
        m.variants.forEach((x) => (x.active = x === v));
        if (day <= today) {
          const old = !rateable(day);
          v.my_rating = {
            menu_name_id: v.id, product_id: '327', designation_id: '1', modified: '0',
            rating: old ? [5, 4, 0, 5, 3, 4][i % 6] : day < today && i < 2 ? 5 - i : 0,
            comment: old && i === 4 ? 'Trochę za słone' : '',
            editable: !old
          } satisfies RatingSlot;
        }
      });
    }
    menus.set(key, base);
  }
  return menus.get(key)!;
}

function rates(m: DayMenu | null): [number, number] {
  const slots = (m?.meals ?? []).flatMap((x) => x.variants).map((v) => v.my_rating).filter((r) => r && r.editable);
  return [slots.length, slots.filter((r) => r!.rating > 0).length];
}

const local = new Map<string, { accept_default: boolean; opened_at: string | null; changed_at: string | null }>();

function overview(): Overview {
  const days: DayStatus[] = [];
  const past: DayStatus[] = [];
  const now = NOW.getTime();
  for (const d of (orders as any).days as any[]) {
    const m = menuFor(d.date, d.pid);
    const [rate_total, rate_done] = rates(m);
    if (d.date < today) {
      past.unshift({
        date: d.date, weekday: d.weekday, pid: d.pid, order_id: d.order_id, diet: d.diet, delivery_hour: d.delivery_hour,
        flex: d.flex, server_flag: d.server_flag, chosen: null, total: null, deadline: null, in_window: false, editable: false,
        state: 'delivered', local: { accept_default: false, opened_at: null, changed_at: null, notified: [] },
        has_menu: true, rate_total, rate_done
      });
      continue;
    }
    const chosen = m ? m.meals.filter((x) => x.variants.some((v) => v.active)).length : null;
    const total = m ? m.meals.length : null;
    const dl = deadline(d.date);
    const inWindow = d.date >= opts.minimum_date && d.date <= opts.maximum_date;
    const editable = inWindow && new Date(dl).getTime() > now;
    const loc = local.get(`${d.date}|${d.pid}`) ?? { accept_default: false, opened_at: null, changed_at: null };
    let state: DayStatus['state'];
    if (!inWindow && d.date > opts.maximum_date) state = 'not_yet_available';
    else if (!editable) state = 'locked';
    else if (chosen !== null && chosen === total) state = 'done';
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
      local: { ...loc, notified: [] },
      has_menu: !!m,
      rate_total,
      rate_done
    });
  }
  const pending = days.filter((d) => (d.state === 'todo' || d.state === 'partial') && d.editable);
  return {
    updated_at: new Date(now - 7 * 60000).toISOString(),
    logged_in: !noCreds,
    has_credentials: !noCreds,
    login: noCreds ? null : 'jan@example.com',
    error: null,
    offline,
    writes_locked: null,
    options: opts,
    orders: (orders as any).orders,
    days: noCreds ? [] : days,
    past: noCreds ? [] : past,
    notices_unread: noCreds ? 0 : notices.filter((n) => n.unread).length,
    rate_pending: noCreds ? 0 : [...days, ...past].reduce((n, d) => n + d.rate_total - d.rate_done, 0),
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
  flag_counts_as_done: false,
  history_days: 90,
  auto_update_check: true
};

let update: UpdateInfo = {
  current: '0.1.0',
  latest: params.has('update') ? '0.2.0' : '0.1.0',
  available: params.has('update'),
  notes: params.has('update') ? 'Zapis menu na dysku i podgląd offline, zaległe przypomnienia po uruchomieniu, oceny dań, aktualizacje z GitHuba.' : null,
  published_at: null,
  checked_at: new Date(NOW.getTime() - 40 * 60000).toISOString(),
  error: null,
  can_install: params.has('update')
};

/** ?nonotices - brak nowych komunikatów */
const notices: Notice[] = [
  {
    id: 'app:przyklad', source: 'app', unread: !params.has('nonotices'), dismissed: false, published_at: '2026-12-02T08:00:00Z',
    title: 'Zaktualizuj aplikację',
    text: 'Serwis wygodnadieta.pl zmienił panel klienta. Wersje do 0.2.0 przestały działać - zainstaluj najnowszą wersję.'
  },
  {
    id: '15', source: 'panel', unread: !params.has('nonotices'), dismissed: false, published_at: '2026-12-01T16:33:00Z',
    title: 'Dostawy w okresie świątecznym',
    text: 'Dostawa zestawów na 24, 25 i 26 grudnia odbędzie się w środę 23.12.\n\nUwaga: termin wyboru menu na te dni mija w poniedziałek o 16:00.'
  },
  {
    id: '14', source: 'panel', unread: false, dismissed: true, published_at: '2026-11-10T09:00:00Z',
    title: '11 listopada',
    text: 'W dniu 11.11 nie realizujemy dostaw. Zestaw na ten dzień dostarczymy dzień wcześniej.'
  }
];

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
    case 'rate_meal': {
      await wait(450);
      const m = menuFor(a.day, a.pid)!;
      const slot = m.meals.flatMap((x) => x.variants).map((v) => v.my_rating).find((r) => r?.menu_name_id === a.menuNameId);
      if (!slot || !slot.editable) throw 'Tego dania nie można już ocenić - panel przyjmuje oceny tylko przez kilka dni po dostawie.';
      slot.rating = a.rating;
      slot.comment = a.comment;
      return clone(m);
    }
    case 'get_notices':
      return clone(notices);
    case 'mark_notices_seen':
      notices.forEach((n) => (n.unread = false));
      return overview();
    case 'dismiss_notice': {
      await wait(300);
      const n = notices.find((x) => x.id === a.id);
      if (n) n.dismissed = true;
      return clone(notices);
    }
    case 'test_notification':
      return null;
    case 'storage_info':
      return { days: 23, photos: 612, bytes: 61_400_000 };
    case 'update_status':
      return clone(update);
    case 'check_update':
      await wait(600);
      update = { ...update, checked_at: new Date().toISOString() };
      return clone(update);
    case 'install_update':
      await wait(1500);
      throw 'W podglądzie w przeglądarce nie ma czego instalować.';
  }
  throw `nieznana komenda ${cmd}`;
}
