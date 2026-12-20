export type DayState =
  | 'done'
  | 'partial'
  | 'todo'
  | 'accepted_default'
  | 'locked'
  | 'not_yet_available'
  | 'no_choice'
  | 'delivered';

export interface DayLocal {
  opened_at: string | null;
  changed_at: string | null;
  accept_default: boolean;
  notified: string[];
}

export interface DayStatus {
  date: string;
  weekday: string;
  pid: string;
  order_id: string;
  diet: string;
  delivery_hour: string;
  flex: boolean;
  server_flag: boolean;
  chosen: number | null;
  total: number | null;
  deadline: string | null;
  in_window: boolean;
  editable: boolean;
  state: DayState;
  local: DayLocal;
  /** Aplikacja ma menu tego dnia (z panelu albo zapisane lokalnie). */
  has_menu: boolean;
  /** Dania z dostawy, które można teraz ocenić / które mają już ocenę. */
  rate_total: number;
  rate_done: number;
}

export interface FlexOptions {
  back: number;
  hour: number;
  minute: number;
  minimum_date: string;
  maximum_date: string;
}

export interface Order {
  order_id: string;
  designation_id: string;
  starts: string;
  ends: string;
  diet_name: string;
  value: string;
  status: string;
}

export interface Overview {
  updated_at: string | null;
  logged_in: boolean;
  has_credentials: boolean;
  login: string | null;
  error: string | null;
  /** Brak sieci przy ostatnim odświeżeniu - widać dane zapisane lokalnie. */
  offline: boolean;
  writes_locked: string | null;
  options: FlexOptions | null;
  orders: Order[];
  days: DayStatus[];
  /** Minione dni z lokalnego archiwum, od najnowszego. */
  past: DayStatus[];
  pending_count: number;
  next_deadline: string | null;
  rate_pending: number;
  notices_unread: number;
  refreshing: boolean;
}

/** Komunikat z panelu wygodnadieta.pl (`panel`) albo od autorów aplikacji (`app`). */
export interface Notice {
  id: string;
  title: string;
  text: string;
  published_at: string | null;
  dismissed: boolean;
  unread: boolean;
  source: 'panel' | 'app';
}

export interface Attribute {
  id: number;
  name: string;
  /** Adres ikony na CDN. */
  icon?: string | null;
}

export interface Variant {
  id: string;
  name: string;
  name_en: string | null;
  composition: string | null;
  kcal: number | null;
  proteins: number | null;
  fat: number | null;
  fat_saturated: number | null;
  carbo: number | null;
  sugar: number | null;
  salt: number | null;
  allergens: string[];
  attributes: Attribute[];
  active: boolean;
  preferred: boolean;
  reheat: boolean;
  photo_version: string | null;
  /** Adres zdjęcia na CDN. */
  image?: string | null;
  rating: number | null;
  full_name: string | null;
  /** Ocena użytkownika - tylko dania, które były w dostawie. */
  my_rating?: RatingSlot | null;
}

export interface RatingSlot {
  menu_name_id: string;
  product_id: string;
  designation_id: string;
  modified: string;
  /** 0 = brak oceny */
  rating: number;
  comment: string;
  /** Panel nadal przyjmuje ocenę tego dania. */
  editable: boolean;
}

export interface Meal {
  id: number;
  name: string;
  variants: Variant[];
}

export type MenuSource = 'live' | 'archive' | 'delivered';

export interface DayMenu {
  date: string;
  pid: string;
  meals: Meal[];
  /** live = z panelu, archive = kopia lokalna, delivered = tylko dania z dostawy */
  source?: MenuSource;
  fetched_at?: string | null;
}

export interface MoveSimulation {
  ok: boolean;
  info: string | null;
  price_delta: number;
  promo: string;
  crm_without_price_simulation: boolean;
}

export interface MoveResult {
  verified: boolean;
  problems: string[];
}

export interface Settings {
  check_interval_hours: number;
  remind_hours_before: number[];
  daily_digest_hour: number | null;
  notify_new_menu: boolean;
  quiet_from: number;
  quiet_to: number;
  autostart: boolean;
  flag_counts_as_done: boolean;
  /** Ile dni wstecz trzymać zapisane menu i zdjęcia (0 = bez limitu). */
  history_days: number;
  auto_update_check: boolean;
}

export interface StorageInfo {
  days: number;
  photos: number;
  bytes: number;
}

export interface UpdateInfo {
  current: string;
  latest: string | null;
  available: boolean;
  notes: string | null;
  published_at: string | null;
  checked_at: string | null;
  error: string | null;
  can_install: boolean;
}
