<script lang="ts">
  import { api } from '$lib/api';
  import type { Overview } from '$lib/types';
  import Icon from './Icon.svelte';

  let { initialLogin = '', onsaved, compact = false }: { initialLogin?: string | null; onsaved: (o: Overview) => void; compact?: boolean } = $props();

  // svelte-ignore state_referenced_locally
  let login = $state(initialLogin ?? '');
  let password = $state('');
  let show = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function submit(e: Event) {
    e.preventDefault();
    busy = true;
    error = null;
    try {
      const o = await api.saveCredentials(login, password);
      password = '';
      onsaved(o);
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }
</script>

<form class="form" class:compact onsubmit={submit}>
  <div class="field">
    <label for="lf-login">E-mail do panelu wygodnadieta.pl</label>
    <input id="lf-login" class="input" type="email" autocomplete="username" bind:value={login} placeholder="jan@example.com" required />
  </div>
  <div class="field">
    <label for="lf-pass">Hasło</label>
    <div class="pw">
      <input id="lf-pass" class="input" type={show ? 'text' : 'password'} autocomplete="current-password" bind:value={password} placeholder="••••••••" required />
      <button type="button" class="eye" onclick={() => (show = !show)} title={show ? 'Ukryj' : 'Pokaż'}><Icon name="eye" size={16} /></button>
    </div>
  </div>
  {#if error}<div class="err"><Icon name="alert" size={14} /> {error}</div>{/if}
  <button class="btn primary" type="submit" disabled={busy || !login || !password}>
    {#if busy}<span class="spinner"></span> Loguję…{:else}Zaloguj i zapamiętaj{/if}
  </button>
  <p class="note"><Icon name="lock" size={12} /> Hasło trafia do Menedżera poświadczeń Windows i służy tylko do ponownego logowania, gdy sesja wygaśnie.</p>
</form>

<style>
  .form { display: flex; flex-direction: column; gap: 14px; }
  .pw { position: relative; }
  .pw .input { width: 100%; padding-right: 40px; }
  .eye { position: absolute; right: 4px; top: 4px; width: 30px; height: 30px; border: none; background: none; color: var(--muted); border-radius: 8px; display: grid; place-items: center; }
  .eye:hover { background: var(--gray-soft); }
  .err { display: flex; gap: 6px; align-items: flex-start; color: var(--red); font-size: 12.5px; background: var(--red-soft); padding: 8px 10px; border-radius: 10px; user-select: text; }
  .note { margin: 0; font-size: 11.5px; color: var(--faint); display: flex; gap: 6px; align-items: flex-start; }
  .note :global(svg) { flex: none; margin-top: 2px; }
  .btn { height: 40px; }
</style>
