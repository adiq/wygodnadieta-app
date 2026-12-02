export type DayState =
  | 'done'
  | 'partial'
  | 'todo'
  | 'accepted_default'
  | 'locked'
  | 'not_yet_available'
  | 'no_choice';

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
  writes_locked: string | null;
  options: FlexOptions | null;
  orders: Order[];
  days: DayStatus[];
  pending_count: number;
  next_deadline: string | null;
  refreshing: boolean;
}

export interface Attribute {
  id: number;
  name: string;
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
  rating: number | null;
  full_name: string | null;
}

export interface Meal {
  id: number;
  name: string;
  variants: Variant[];
}

export interface DayMenu {
  date: string;
  pid: string;
  meals: Meal[];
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
}
