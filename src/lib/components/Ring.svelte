<script lang="ts">
  let { value = 0, total = 6, size = 34, color = 'var(--primary)', children }: { value?: number; total?: number; size?: number; color?: string; children?: any } = $props();
  const r = $derived(size / 2 - 3);
  const c = $derived(2 * Math.PI * r);
  const frac = $derived(total > 0 ? Math.min(1, value / total) : 0);
</script>

<div class="ring" style="width:{size}px;height:{size}px">
  <svg width={size} height={size}>
    <circle cx={size / 2} cy={size / 2} {r} fill="none" stroke="var(--gray-soft)" stroke-width="3.5" />
    <circle
      cx={size / 2} cy={size / 2} {r} fill="none" stroke={color} stroke-width="3.5" stroke-linecap="round"
      stroke-dasharray={c} stroke-dashoffset={c * (1 - frac)}
      transform="rotate(-90 {size / 2} {size / 2})"
      style="transition: stroke-dashoffset .4s ease"
    />
  </svg>
  <div class="inner">{@render children?.()}</div>
</div>

<style>
  .ring { position: relative; flex: none; }
  .inner { position: absolute; inset: 0; display: grid; place-items: center; font-size: 11px; font-weight: 700; }
</style>
