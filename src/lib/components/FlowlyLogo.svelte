<script lang="ts">
  interface Props {
    size?: number;
  }

  let { size = 20 }: Props = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  xmlns="http://www.w3.org/2000/svg"
  class="flowly-logo"
  aria-hidden="true"
>
  <rect
    x="1.5"
    y="1.5"
    width="21"
    height="21"
    rx="7"
    fill="color-mix(in srgb, var(--accent) 16%, rgba(22, 18, 20, 0.85))"
    stroke="color-mix(in srgb, var(--accent) 42%, rgba(255, 240, 236, 0.14))"
    stroke-width="1.15"
  />
  <path
    d="M5.5 14.2C7.4 9.2 9.7 9.2 12 12C14.3 14.8 16.6 14.8 18.5 9.8"
    stroke="var(--accent)"
    stroke-width="1.85"
    stroke-linecap="round"
    stroke-linejoin="round"
  />
  <path
    d="M6.5 10.2C8.4 13.6 10.4 13.6 12 11.8C13.6 10 15.6 10 17.5 13.4"
    stroke="color-mix(in srgb, var(--text-primary) 55%, var(--accent))"
    stroke-width="1.15"
    stroke-linecap="round"
    stroke-linejoin="round"
    opacity="0.72"
  />
  <circle cx="18.5" cy="9.8" r="1.3" fill="var(--text-primary)" />
</svg>

<style>
  .flowly-logo {
    flex-shrink: 0;
    display: block;
    filter: drop-shadow(0 0 10px color-mix(in srgb, var(--accent) 28%, transparent));
  }
</style>
