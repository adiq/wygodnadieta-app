<script lang="ts">
  import { api } from '$lib/api';
  import type { Overview, Settings, StorageInfo, UpdateInfo } from '$lib/types';
  import { bytesLabel, relTime } from '$lib/format';
  import Icon from './Icon.svelte';
  import LoginForm from './LoginForm.svelte';

  let { overview, update, installing, onupdate, oninstall, onclose, onoverview, ontoast }: {
    overview: Overview; update: UpdateInfo | null; installing: boolean;
    onupdate: (u: UpdateInfo) => void; oninstall: () => void;
    onclose: () => void; onoverview: (o: Overview) => void; ontoast: (m: string, k?: 'ok' | 'err') => void;
  } = $props();

  let storage = $state<StorageInfo | null>(null);
  let checking = $state(false);
  let token = $state('');
  let tokenOpen = $state(false);

  let s = $state<Settings | null>(null);
  let editLogin = $state(false);
  let saving = $state(false);
  const ALL_THRESHOLDS = [72, 48, 24, 12, 6, 4, 3, 2, 1];

  $effect(() => {
    api.settings().then((x) => (s = x));
    api.storageInfo().then((x) => (storage = x));
  });

  async function checkUpdate() {
    checking = true;
    try {
      const u = await api.checkUpdate();
      onupdate(u);
      if (!u.error && !u.available) ontoast('Masz najnowszą wersję');
    } catch (e) {
      ontoast(String(e), 'err');
    } finally {
      checking = false;
    }
  }

  async function saveToken(value: string | null) {
    checking = true;
    try {
      onupdate(await api.setUpdateToken(value));
      token = '';
      tokenOpen = false;
      ontoast(value ? 'Token zapisany' : 'Token usunięty');
    } catch (e) {
      ontoast(String(e), 'err');
    } finally {
      checking = false;
    }
  }

  async function testNotification() {
    await api.testNotification();
    ontoast('Wysłano - powinno pojawić się w rogu ekranu');
  }

  function toggleThreshold(t: number) {
    if (!s) return;
    s.remind_hours_before = s.remind_hours_before.includes(t)
      ? s.remind_hours_before.filter((x) => x !== t)
      : [...s.remind_hours_before, t].sort((a, b) => b - a);
  }

  async function save() {
    if (!s) return;
    saving = true;
    try {
      s = await api.saveSettings($state.snapshot(s));
      ontoast('Zapisano ustawienia');
      onclose();
    } catch (e) {
      ontoast(String(e), 'err');
    } finally {
      saving = false;
    }
  }

  async function logout() {
    onoverview(await api.clearCredentials());
    editLogin = true;
  }

  const hours = Array.from({ length: 24 }, (_, i) => i);
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={onclose}></div>
<aside class="panel">
  <header>
    <h2>Ustawienia</h2>
    <button class="btn ghost sm" onclick={onclose} aria-label="Zamknij"><Icon name="x" size={16} /></button>
  </header>

  <div class="scroll">
    <section>
      <h3><Icon name="user" size={15} /> Konto wygodnadieta.pl</h3>
      {#if overview.has_credentials && !editLogin}
        <div class="acct">
          <div class="avatar">{(overview.login ?? '?')[0].toUpperCase()}</div>
          <div class="who">
            <b>{overview.login}</b>
            <span class:ok={overview.logged_in}>{overview.logged_in ? 'Zalogowano' : 'Sesja wygasła - zaloguję automatycznie'} · ostatnie sprawdzenie {relTime(overview.updated_at)}</span>
          </div>
        </div>
        <div class="row">
          <button class="btn sm" onclick={() => (editLogin = true)}>Zmień login / hasło</button>
          <button class="btn sm ghost danger-text" onclick={logout}>Usuń zapisane dane</button>
        </div>
      {:else}
        <LoginForm compact initialLogin={overview.login} onsaved={(o) => { onoverview(o); editLogin = false; ontoast('Zalogowano ✓'); }} />
        {#if overview.has_credentials}<button class="btn sm ghost" onclick={() => (editLogin = false)}>Anuluj</button>{/if}
      {/if}
    </section>

    {#if s}
      <section>
        <h3><Icon name="bell" size={15} /> Przypomnienia przed terminem</h3>
        <p class="desc">Powiadomię, gdy do końca wyboru zostanie (godzin):</p>
        <div class="pills">
          {#each ALL_THRESHOLDS as t}
            <button class="pill" class:on={s.remind_hours_before.includes(t)} onclick={() => toggleThreshold(t)}>{t} h</button>
          {/each}
        </div>
        <label class="switch"><input type="checkbox" bind:checked={s.notify_new_menu} /> <span>Powiadom, gdy pojawi się menu na kolejny dzień</span></label>
        <div class="inline">
          <label class="switch"><input type="checkbox" checked={s.daily_digest_hour !== null} onchange={(e) => (s!.daily_digest_hour = e.currentTarget.checked ? 19 : null)} /> <span>Codzienne podsumowanie o</span></label>
          <select class="input sel" disabled={s.daily_digest_hour === null} bind:value={s.daily_digest_hour}>
            {#each hours as h}<option value={h}>{String(h).padStart(2, '0')}:00</option>{/each}
          </select>
        </div>
        <div class="inline">
          <span class="lbl">Cisza nocna od</span>
          <select class="input sel" bind:value={s.quiet_from}>{#each hours as h}<option value={h}>{String(h).padStart(2, '0')}:00</option>{/each}</select>
          <span class="lbl">do</span>
          <select class="input sel" bind:value={s.quiet_to}>{#each hours as h}<option value={h}>{String(h).padStart(2, '0')}:00</option>{/each}</select>
        </div>
        <p class="desc small">Ostatnie przypomnienie przed terminem przychodzi także w ciszy nocnej. Jeśli komputer był wyłączony, gdy mijał próg, zaległe przypomnienie przyjdzie zaraz po uruchomieniu aplikacji - jedno, nie po jednym za każdy przegapiony próg.</p>
        <div class="row">
          <button class="btn sm" onclick={testNotification}><Icon name="bell" size={14} /> Wyślij testowe powiadomienie</button>
        </div>
      </section>

      <section>
        <h3><Icon name="refresh" size={15} /> Działanie w tle</h3>
        <div class="inline">
          <span class="lbl">Sprawdzaj panel co</span>
          <select class="input sel" bind:value={s.check_interval_hours}>
            {#each [1, 2, 3, 4, 6, 8, 12] as h}<option value={h}>{h} h</option>{/each}
          </select>
          <span class="lbl desc small">(blisko terminu - co 30 min)</span>
        </div>
        <label class="switch"><input type="checkbox" bind:checked={s.autostart} /> <span>Uruchamiaj z Windows (w zasobniku, bez okna)</span></label>
        <label class="switch"><input type="checkbox" bind:checked={s.flag_counts_as_done} /> <span>Uznawaj dzień za wybrany, gdy serwer pokazuje zmianę - nawet przy niepełnym wyborze</span></label>
      </section>

      <section>
        <h3><Icon name="cloud" size={15} /> Dane zapisane lokalnie</h3>
        <p class="desc">Menu każdego dnia i zdjęcia dań zapisują się na tym komputerze. Dzięki temu podgląd działa bez sieci i po terminie wyboru, gdy panel menu już nie pokazuje.</p>
        <div class="inline">
          <span class="lbl">Przechowuj historię przez</span>
          <select class="input sel" bind:value={s.history_days}>
            {#each [30, 90, 180, 365] as d}<option value={d}>{d} dni</option>{/each}
            <option value={0}>bez limitu</option>
          </select>
        </div>
        {#if storage}
          <p class="desc small">Teraz: {storage.days} dni menu, {storage.photos} zdjęć, {bytesLabel(storage.bytes)} na dysku.</p>
        {/if}
      </section>

      <section>
        <h3><Icon name="sparkle" size={15} /> Aktualizacje</h3>
        <div class="inline">
          <span class="lbl">Wersja <b>{update?.current ?? '-'}</b></span>
          {#if update?.available}
            <span class="chip green">dostępna {update.latest}</span>
          {:else if update?.latest && !update.error}
            <span class="chip">aktualna</span>
          {/if}
          <button class="btn sm push" onclick={checkUpdate} disabled={checking}>
            {#if checking}<span class="spinner"></span>{:else}<Icon name="refresh" size={14} />{/if} Sprawdź teraz
          </button>
        </div>
        {#if update?.available}
          {#if update.notes}<p class="notes">{update.notes}</p>{/if}
          {#if update.can_install}
            <div class="row">
              <button class="btn sm primary" onclick={oninstall} disabled={installing}>
                {#if installing}<span class="spinner"></span>{/if} Pobierz i zainstaluj {update.latest}
              </button>
            </div>
            <p class="desc small">Aplikacja pobierze instalator z GitHuba, sprawdzi jego sumę kontrolną, zamknie się i uruchomi ponownie w nowej wersji. Ustawienia i zapisane dane zostają.</p>
          {:else}
            <p class="desc small">To wydanie nie zawiera instalatora, który da się zweryfikować - pobierz je ręcznie z GitHuba.</p>
          {/if}
        {/if}
        {#if update?.error}<p class="desc warn">{update.error}</p>{/if}
        {#if update?.checked_at}<p class="desc small">Ostatnie sprawdzenie: {relTime(update.checked_at)}.</p>{/if}
        <label class="switch"><input type="checkbox" bind:checked={s.auto_update_check} /> <span>Sprawdzaj nowe wersje automatycznie (instalacja zawsze po Twoim kliknięciu)</span></label>

        {#if update?.needs_token || tokenOpen}
          <div class="field">
            <label for="gh-token">Token GitHuba (repozytorium z wydaniami jest prywatne)</label>
            <div class="inline">
              <input id="gh-token" class="input grow" type="password" autocomplete="off" placeholder="github_pat_…" bind:value={token} />
              <button class="btn sm primary" onclick={() => saveToken(token)} disabled={checking || !token.trim()}>Zapisz</button>
            </div>
            <p class="desc small">GitHub → Settings → Developer settings → Fine-grained tokens. Dostęp tylko do repozytorium adiq/wygodnadieta-app, uprawnienie „Contents: Read-only”. Token trafia do Menedżera poświadczeń Windows i jest wysyłany wyłącznie do api.github.com.</p>
          </div>
        {/if}
        {#if update?.has_token}
          <div class="row">
            {#if !tokenOpen && !update.needs_token}<button class="btn sm" onclick={() => (tokenOpen = true)}>Zmień token GitHuba</button>{/if}
            <button class="btn sm ghost danger-text" onclick={() => saveToken(null)}>Usuń token</button>
          </div>
        {:else if !update?.needs_token && !tokenOpen}
          <div class="row"><button class="btn sm ghost" onclick={() => (tokenOpen = true)}>Podaj token GitHuba</button></div>
        {/if}
      </section>

      <section class="safety">
        <h3><Icon name="lock" size={15} /> Bezpieczeństwo</h3>
        <p class="desc">Aplikacja może wyłącznie czytać menu, wybierać dania, oceniać dania z dostawy i przenosić dni (po podglądzie i potwierdzeniu). Anulowanie zamówienia, zmiana diety, adresu i koszyk są zablokowane w kodzie - takie żądanie nie wyjdzie do sieci.</p>
      </section>
    {/if}
  </div>

  <footer>
    <button class="btn" onclick={onclose}>Zamknij</button>
    <button class="btn primary" onclick={save} disabled={!s || saving}>{#if saving}<span class="spinner"></span>{/if} Zapisz</button>
  </footer>
</aside>

<style>
  .backdrop { position: fixed; inset: 0; background: rgba(10, 14, 12, .32); z-index: 30; animation: fade-in .15s ease; }
  .panel {
    position: fixed; right: 0; top: 0; bottom: 0; width: 440px; max-width: 100vw; z-index: 31;
    background: var(--surface); box-shadow: var(--shadow-lg); display: flex; flex-direction: column;
    animation: slide .22s cubic-bezier(.2, .8, .2, 1);
  }
  @keyframes slide { from { transform: translateX(30px); opacity: 0; } to { transform: none; opacity: 1; } }
  header, footer { display: flex; align-items: center; justify-content: space-between; padding: 18px 22px; }
  header { border-bottom: 1px solid var(--border); }
  footer { border-top: 1px solid var(--border); justify-content: flex-end; gap: 8px; }
  h2 { font-size: 19px; }
  .scroll { flex: 1; overflow: auto; padding: 6px 22px 22px; }
  section { padding: 18px 0; border-bottom: 1px solid var(--border); display: flex; flex-direction: column; gap: 12px; }
  section:last-child { border-bottom: none; }
  h3 { font-size: 14px; display: flex; align-items: center; gap: 8px; }
  .desc { margin: 0; color: var(--muted); font-size: 12.5px; }
  .desc.small { font-size: 11.5px; color: var(--faint); }
  .desc.warn { color: var(--amber); }
  .notes { margin: 0; padding: 10px 12px; border-radius: 10px; background: var(--surface-2); font-size: 12.5px; white-space: pre-wrap; user-select: text; max-height: 160px; overflow: auto; }
  .push { margin-left: auto; }
  .grow { flex: 1; min-width: 0; height: 32px; }
  .field { display: flex; flex-direction: column; gap: 6px; }
  .field label { font-size: 12.5px; font-weight: 600; }
  .acct { display: flex; gap: 12px; align-items: center; }
  .avatar { width: 40px; height: 40px; border-radius: 50%; background: var(--primary-soft); color: var(--primary-strong); display: grid; place-items: center; font-weight: 700; font-size: 16px; }
  .who { display: flex; flex-direction: column; }
  .who span { font-size: 12px; color: var(--amber); }
  .who span.ok { color: var(--muted); }
  .row { display: flex; gap: 8px; }
  .danger-text { color: var(--red); }
  .pills { display: flex; flex-wrap: wrap; gap: 6px; }
  .pill { height: 30px; padding: 0 12px; border-radius: 999px; border: 1px solid var(--border); background: var(--surface); font-weight: 600; font-size: 12.5px; color: var(--muted); }
  .pill.on { background: var(--primary); border-color: var(--primary); color: #fff; }
  .switch { display: flex; gap: 10px; align-items: flex-start; font-size: 13px; cursor: pointer; }
  .switch input { accent-color: var(--primary); width: 16px; height: 16px; margin: 1px 0 0; flex: none; }
  .inline { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .lbl { font-size: 13px; }
  .sel { height: 32px; padding: 0 8px; }
  .safety { background: var(--primary-soft); margin: 14px -10px 0; padding: 14px 14px; border-radius: 12px; border: none; }
  .safety h3 { color: var(--primary-strong); }
</style>
