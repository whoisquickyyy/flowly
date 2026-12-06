<script lang="ts">
  import type { Snippet } from 'svelte';

  export type MicroBadgeTone =
    | 'neutral'
    | 'emerald'
    | 'coral'
    | 'amber'
    | 'sky'
    | 'accent';

  interface Props {
    tone?: MicroBadgeTone;
    size?: 'sm' | 'md';
    dot?: boolean;
    muted?: boolean;
    tabular?: boolean;
    iconOnly?: boolean;
    accentColor?: string;
    title?: string;
    children?: Snippet;
  }

  let {
    tone = 'neutral',
    size = 'md',
    dot = false,
    muted = false,
    tabular = false,
    iconOnly = false,
    accentColor,
    title,
    children,
  }: Props = $props();

  const toneColors: Record<MicroBadgeTone, string> = {
    neutral: '#e4e4ec',
    emerald: '#34d399',
    coral: '#f87171',
    amber: '#fbbf24',
    sky: '#38bdf8',
    accent: 'var(--accent)',
  };

  const resolvedTint = $derived(accentColor ?? toneColors[tone]);
</script>

<span
  class="micro-badge"
  class:sm={size === 'sm'}
  class:muted
  class:tabular
  class:icon-only={iconOnly}
  class:tinted={!muted && (tone !== 'neutral' || Boolean(accentColor))}
  style="--mb-tint: {resolvedTint}"
  {title}
>
  {#if dot}
    <span class="mb-dot" aria-hidden="true"></span>
  {/if}
  {@render children?.()}
</span>

<style>
  .micro-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 20px;
    padding: 0 8px;
    border-radius: 999px;
    background: var(--glass-pill-bg, rgba(255, 255, 255, 0.06));
    -webkit-backdrop-filter: var(--glass-blur, blur(12px) saturate(140%));
    backdrop-filter: var(--glass-blur, blur(12px) saturate(140%));
    border: 1px solid var(--glass-border, rgba(255, 255, 255, 0.11));
    box-shadow: var(--glass-highlight, inset 0 1px 0 rgba(255, 255, 255, 0.09));
    color: var(--text-primary, #f5f5f7);
    font-size: 10.5px;
    font-weight: 600;
    line-height: 1;
    letter-spacing: 0.015em;
    white-space: nowrap;
    vertical-align: middle;
    flex: 0 0 auto;
    cursor: default;
    user-select: none;
    transition:
      background 0.18s ease,
      border-color 0.18s ease,
      color 0.18s ease;
  }

  .micro-badge.sm {
    height: 18px;
    padding: 0 6px;
    gap: 4px;
    font-size: 9.5px;
  }

  .micro-badge.icon-only {
    padding: 0 5px;
  }

  .micro-badge.tabular {
    font-variant-numeric: tabular-nums;
  }

  .micro-badge.tinted {
    background: color-mix(in srgb, var(--mb-tint) 11%, rgba(255, 255, 255, 0.04));
    border-color: color-mix(in srgb, var(--mb-tint) 28%, rgba(255, 255, 255, 0.08));
    color: color-mix(in srgb, var(--mb-tint) 82%, #ffffff);
  }

  .micro-badge.muted {
    background: var(--glass-pill-bg, rgba(255, 255, 255, 0.05));
    border-color: rgba(255, 255, 255, 0.09);
    color: var(--text-muted, #9090a2);
  }

  .mb-dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    flex-shrink: 0;
    background: var(--mb-tint);
    box-shadow: 0 0 6px color-mix(in srgb, var(--mb-tint) 75%, transparent);
  }

  .micro-badge.sm .mb-dot {
    width: 4px;
    height: 4px;
  }

  .micro-badge.muted .mb-dot {
    background: var(--text-muted, #9090a2);
    box-shadow: none;
  }
</style>
