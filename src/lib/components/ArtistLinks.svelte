<script lang="ts">
  import { parseArtistTokens } from '../artistParse';

  interface Props {
    artist: string;
    artists?: { id?: string; name: string }[] | null;
    onOpenArtist?: (name: string) => void;
    class?: string;
    className?: string;
  }

  let { artist, artists = null, onOpenArtist, class: cls = '', className = '' }: Props = $props();
  const mergedClass = $derived([cls, className].filter(Boolean).join(' '));

  const tokens = $derived(parseArtistTokens(artist, artists));
</script>

<span class={`artist-links-wrap ${mergedClass}`}>
  {#each tokens as tok, i (`${tok.name}-${i}`)}
    {#if tok.sep}
      <span class="artist-sep" aria-hidden="true">{tok.sep}</span>
    {/if}
    <button
      type="button"
      class="artist-token-btn"
      onclick={(e) => {
        e.stopPropagation();
        onOpenArtist?.(tok.name);
      }}
      title={`Открыть профиль ${tok.name}`}
    >
      {tok.name}
    </button>
  {/each}
</span>

<style>
  .artist-links-wrap {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: inherit;
    min-width: 0;
  }

  .artist-sep {
    color: inherit;
    opacity: 0.72;
    white-space: pre;
  }

  .artist-token-btn {
    border: none;
    background: transparent;
    padding: 0;
    margin: 0;
    font: inherit;
    color: inherit;
    cursor: pointer;
    text-decoration: none;
    transition: color 0.14s ease;
  }

  .artist-token-btn:hover {
    color: var(--accent-text, var(--accent));
    text-decoration: underline;
    text-underline-offset: 3px;
  }
</style>
