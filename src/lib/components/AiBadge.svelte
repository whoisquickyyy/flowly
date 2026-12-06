<script lang="ts">
  import MicroBadge from './MicroBadge.svelte';

  // Метка ИИ-музыки (данные Slopless) — единый стеклянный микро-бейдж
  let {
    show = false,
    muted = false,
    size = 'sm',
  }: { show?: boolean; muted?: boolean; size?: 'sm' | 'md' } = $props();
</script>

{#if show}
  <MicroBadge
    tone="coral"
    {size}
    {muted}
    dot={!muted}
    title="Помечено как ИИ-музыка (данные Slopless)"
  >
    AI
  </MicroBadge>
{/if}
