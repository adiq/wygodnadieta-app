import type { DayMenu, MoveResult, MoveSimulation, Notice, Overview, Settings, StorageInfo, UpdateInfo } from './types';

/** W aplikacji Tauri - prawdziwy backend; w zwykłej przeglądarce - dane testowe (podgląd UI). */
export const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (isTauri) {
    const { invoke } = await import('@tauri-apps/api/core');
    return invoke<T>(cmd, args);
  }
  const { mockInvoke } = await import('./mock');
  return mockInvoke(cmd, args) as Promise<T>;
}

export const api = {
  overview: () => call<Overview>('get_overview'),
  refresh: () => call<Overview>('refresh'),
  dayMenu: (day: string, pid: string, fresh = false) => call<DayMenu | null>('get_day_menu', { day, pid, fresh }),
  chooseMeal: (day: string, pid: string, mealId: number, variantId: string) =>
    call<DayMenu>('choose_meal', { day, pid, mealId, variantId }),
  setAcceptDefault: (day: string, pid: string, value: boolean) =>
    call<Overview>('set_accept_default', { day, pid, value }),
  simulateMove: (pid: string, from: string, to: string) => call<MoveSimulation>('simulate_move', { pid, from, to }),
  confirmMove: (pid: string, from: string, to: string) => call<MoveResult>('confirm_move', { pid, from, to }),
  settings: () => call<Settings>('get_settings'),
  saveSettings: (settings: Settings) => call<Settings>('save_settings', { settings }),
  saveCredentials: (login: string, password: string) => call<Overview>('save_credentials', { login, password }),
  clearCredentials: () => call<Overview>('clear_credentials'),
  takePendingNavigation: () => call<[string, string] | null>('take_pending_navigation'),
  rateMeal: (day: string, pid: string, menuNameId: string, rating: number, comment: string) =>
    call<DayMenu>('rate_meal', { day, pid, menuNameId, rating, comment }),
  testNotification: () => call<void>('test_notification'),
  storageInfo: () => call<StorageInfo>('storage_info'),
  updateStatus: () => call<UpdateInfo>('update_status'),
  checkUpdate: () => call<UpdateInfo>('check_update'),
  installUpdate: () => call<void>('install_update'),
  notices: () => call<Notice[]>('get_notices'),
  markNoticesSeen: () => call<Overview>('mark_notices_seen'),
  dismissNotice: (id: string) => call<Notice[]>('dismiss_notice', { id })
};

export async function on<T>(event: string, cb: (payload: T) => void): Promise<() => void> {
  if (!isTauri) return () => {};
  const { listen } = await import('@tauri-apps/api/event');
  return listen<T>(event, (e) => cb(e.payload));
}

export async function openPanel(page = 'moje-diety') {
  const url = `https://www.wygodnadieta.pl/pl/panel/${page}`;
  if (isTauri) {
    const { openUrl } = await import('@tauri-apps/plugin-opener');
    await openUrl(url);
  } else {
    window.open(url, '_blank');
  }
}
