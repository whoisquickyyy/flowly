<script lang="ts">
  interface Props {
    gradient: [string, string];
    shape: 'disc' | 'wave' | 'bolt' | 'moon' | 'crown' | 'star' | 'sun' | 'flame' | 'compass' | 'layers' | 'radio' | 'headphones';
    size?: number;
    locked?: boolean;
    title?: string;
  }

  let { gradient, shape, size = 34, locked = false, title = '' }: Props = $props();
  const uid = `b-${Math.random().toString(36).slice(2, 8)}`;
</script>

<svg
  class="badge-emblem"
  class:locked
  width={size}
  height={size}
  viewBox="0 0 40 40"
  fill="none"
  xmlns="http://www.w3.org/2000/svg"
  aria-label={title}
>
  <defs>
    <linearGradient id={uid} x1="4" y1="4" x2="36" y2="36" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color={locked ? '#3f3f46' : gradient[0]} />
      <stop offset="100%" stop-color={locked ? '#52525b' : gradient[1]} />
    </linearGradient>
  </defs>

  <!-- Шестигранный медальон -->
  <path
    d="M20 2.5L34.5 10.8V29.2L20 37.5L5.5 29.2V10.8L20 2.5Z"
    fill={`url(#${uid})`}
    fill-opacity={locked ? '0.25' : '0.24'}
    stroke={`url(#${uid})`}
    stroke-width="2"
  />

  {#if shape === 'disc'}
    <circle cx="20" cy="20" r="8" stroke={`url(#${uid})`} stroke-width="2.2" />
    <circle cx="20" cy="20" r="2.2" fill={`url(#${uid})`} />
  {:else if shape === 'wave'}
    <path
      d="M10 20C12 14 14 14 16 20C18 26 20 26 22 20C24 14 26 14 28 20C29 23 30 23 31 20"
      stroke={`url(#${uid})`}
      stroke-width="2.4"
      stroke-linecap="round"
    />
  {:else if shape === 'bolt'}
    <path d="M22 10L13 21H20L18 30L27 19H20L22 10Z" fill={`url(#${uid})`} />
  {:else if shape === 'moon'}
    <path
      d="M24.5 26.2A7.5 7.5 0 0 1 16 14a7.5 7.5 0 1 0 10.5 10.5c-.6.8-1.3 1.3-2 1.7Z"
      fill={`url(#${uid})`}
    />
  {:else if shape === 'crown'}
    <path
      d="M11 26L12.5 15L17 19.5L20 13L23 19.5L27.5 15L29 26H11Z"
      fill={`url(#${uid})`}
      stroke={`url(#${uid})`}
      stroke-width="1.2"
      stroke-linejoin="round"
    />
  {:else if shape === 'star'}
    <path
      d="M20 10.5L22.7 16.5L29.2 17.3L24.4 21.8L25.7 28.2L20 25L14.3 28.2L15.6 21.8L10.8 17.3L17.3 16.5L20 10.5Z"
      fill={`url(#${uid})`}
    />
  {:else if shape === 'sun'}
    <circle cx="20" cy="20" r="4.8" fill={`url(#${uid})`} />
    <path
      d="M20 10.5V12.5M20 27.5V29.5M10.5 20H12.5M27.5 20H29.5M13.3 13.3L14.7 14.7M25.3 25.3L26.7 26.7M26.7 13.3L25.3 14.7M14.7 25.3L13.3 26.7"
      stroke={`url(#${uid})`}
      stroke-width="2"
      stroke-linecap="round"
    />
  {:else if shape === 'flame'}
    <path
      d="M20.5 10.5C20.5 10.5 26 14.8 26 20.5A6 6 0 0 1 14 20.5C14 17.5 15.8 15 17.5 13.5C17.5 15.5 18.8 16.5 19.8 16.5C19.8 14.2 20.5 10.5 20.5 10.5Z"
      fill={`url(#${uid})`}
    />
  {:else if shape === 'compass'}
    <circle cx="20" cy="20" r="8.5" stroke={`url(#${uid})`} stroke-width="2" />
    <path d="M23.5 16.5L21.2 21.2L16.5 23.5L18.8 18.8L23.5 16.5Z" fill={`url(#${uid})`} />
  {:else if shape === 'layers'}
    <path
      d="M20 11L29 16L20 21L11 16L20 11ZM11 21L20 26L29 21M11 25L20 30L29 25"
      stroke={`url(#${uid})`}
      stroke-width="2"
      stroke-linecap="round"
      stroke-linejoin="round"
    />
  {:else if shape === 'radio'}
    <circle cx="20" cy="21" r="2.3" fill={`url(#${uid})`} />
    <path
      d="M15.5 16.5A6.5 6.5 0 0 0 15.5 25.5M24.5 16.5A6.5 6.5 0 0 1 24.5 25.5M12.5 13.5A10.5 10.5 0 0 0 12.5 28.5M27.5 13.5A10.5 10.5 0 0 1 27.5 28.5"
      stroke={`url(#${uid})`}
      stroke-width="1.9"
      stroke-linecap="round"
    />
  {:else if shape === 'headphones'}
    <path
      d="M12.5 21V19.5A7.5 7.5 0 0 1 27.5 19.5V21"
      stroke={`url(#${uid})`}
      stroke-width="2.2"
      stroke-linecap="round"
    />
    <rect x="11" y="20" width="3.5" height="6.5" rx="1.6" fill={`url(#${uid})`} />
    <rect x="25.5" y="20" width="3.5" height="6.5" rx="1.6" fill={`url(#${uid})`} />
  {/if}
</svg>

<style>
  .badge-emblem {
    display: inline-block;
    flex-shrink: 0;
    transition: transform 0.16s ease, filter 0.16s ease;
  }

  .badge-emblem.locked {
    opacity: 0.45;
    filter: grayscale(0.8);
  }
</style>
