const WEEKDAYS = ['niedziela', 'poniedziałek', 'wtorek', 'środa', 'czwartek', 'piątek', 'sobota'];
const WD_SHORT = ['nd', 'pn', 'wt', 'śr', 'czw', 'pt', 'sob'];
const MONTHS_GEN = ['stycznia', 'lutego', 'marca', 'kwietnia', 'maja', 'czerwca', 'lipca', 'sierpnia', 'września', 'października', 'listopada', 'grudnia'];
const MONTHS_SHORT = ['sty', 'lut', 'mar', 'kwi', 'maj', 'cze', 'lip', 'sie', 'wrz', 'paź', 'lis', 'gru'];

/** "2026-12-04" → Date (lokalna północ) */
export function ymd(s: string): Date {
  const [y, m, d] = s.split('-').map(Number);
  return new Date(y, m - 1, d);
}

export function toYmd(d: Date): string {
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

export const weekdayLong = (s: string) => WEEKDAYS[ymd(s).getDay()];
export const weekdayShort = (s: string) => WD_SHORT[ymd(s).getDay()];
export const dayNum = (s: string) => ymd(s).getDate();
export const monthShort = (s: string) => MONTHS_SHORT[ymd(s).getMonth()];

export function longDate(s: string): string {
  const d = ymd(s);
  const w = WEEKDAYS[d.getDay()];
  return `${w[0].toUpperCase()}${w.slice(1)}, ${d.getDate()} ${MONTHS_GEN[d.getMonth()]}`;
}

export function shortDate(s: string): string {
  const d = ymd(s);
  return `${WD_SHORT[d.getDay()]} ${String(d.getDate()).padStart(2, '0')}.${String(d.getMonth() + 1).padStart(2, '0')}`;
}

/** Termin (ISO) → "śr 16:00" */
export function deadlineLabel(iso: string): string {
  const d = new Date(iso);
  const today = new Date();
  const tomorrow = new Date(today.getFullYear(), today.getMonth(), today.getDate() + 1);
  const time = d.toLocaleTimeString('pl-PL', { hour: '2-digit', minute: '2-digit' });
  if (d.toDateString() === today.toDateString()) return `dziś ${time}`;
  if (d.toDateString() === tomorrow.toDateString()) return `jutro ${time}`;
  return `${WD_SHORT[d.getDay()]} ${time}`;
}

/** Ile zostało do terminu: "1 d 4 h", "5 h 12 min", "18 min" */
export function timeLeft(iso: string, now = Date.now()): string {
  let mins = Math.max(0, Math.floor((new Date(iso).getTime() - now) / 60000));
  const d = Math.floor(mins / 1440);
  mins -= d * 1440;
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  if (d > 0) return `${d} d ${h} h`;
  if (h > 0) return `${h} h ${m} min`;
  return `${m} min`;
}

export function hoursLeft(iso: string, now = Date.now()): number {
  return (new Date(iso).getTime() - now) / 3600000;
}

export function relTime(iso: string | null): string {
  if (!iso) return 'nigdy';
  const mins = Math.round((Date.now() - new Date(iso).getTime()) / 60000);
  if (mins < 1) return 'przed chwilą';
  if (mins < 60) return `${mins} min temu`;
  const h = Math.round(mins / 60);
  if (h < 24) return `${h} h temu`;
  return new Date(iso).toLocaleString('pl-PL', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' });
}

export function plural(n: number, one: string, few: string, many: string): string {
  if (n === 1) return one;
  const r10 = n % 10, r100 = n % 100;
  if (r10 >= 2 && r10 <= 4 && (r100 < 12 || r100 > 14)) return few;
  return many;
}

// W aplikacji obrazki idą przez protokół `wdimg`: backend podaje je z dysku (działa offline),
// a brakujące dociąga z wygodnadieta.pl i zapisuje. W podglądzie w przeglądarce - prosto z sieci.
const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
const IMG_BASE = typeof navigator !== 'undefined' && /Windows|Android/i.test(navigator.userAgent) ? 'http://wdimg.localhost' : 'wdimg://localhost';

/** Adres zdjęcia dania; `null`, gdy danie nie ma identyfikatora (znamy tylko nazwę z dostawy). */
export function photoUrl(v: { id: string; photo_version: string | null; image?: string | null }): string | null {
  if (!v.id) return null;
  // W aplikacji zdjęcia idą przez protokół wdimg (z dysku albo przez allowlistę); w podglądzie - prosto z CDN.
  if (inTauri) return `${IMG_BASE}/p/${v.id}/${v.photo_version ?? 0}`;
  return v.image ?? null;
}

export const attrIcon = (a: { id: number; icon?: string | null }): string | null => (inTauri ? `${IMG_BASE}/a/${a.id}` : (a.icon ?? null));

export function bytesLabel(n: number): string {
  if (n < 1024 * 1024) return `${Math.max(1, Math.round(n / 1024))} KB`;
  return `${(n / 1024 / 1024).toLocaleString('pl-PL', { maximumFractionDigits: 1 })} MB`;
}

export const MEAL_SHORT: Record<string, string> = {
  'Śniadanie': 'Śniadanie',
  'Drugie śniadanie': 'II śniadanie',
  'Obiad': 'Obiad',
  'Podwieczorek': 'Podwieczorek',
  'Kolacja': 'Kolacja',
  'Przekąska': 'Przekąska'
};
