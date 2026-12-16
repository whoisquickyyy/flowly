<script lang="ts">
  import { CheckCircle2 } from 'lucide-svelte';
  import type { ChangelogLang, InlineSpan, ParsedChangelog } from '../changelogParser';
  import * as api from '../api';

  interface Props {
    parsed: ParsedChangelog;
    lang: ChangelogLang;
    bulletStyle?: 'dot' | 'check';
  }

  let { parsed, lang, bulletStyle = 'dot' }: Props = $props();

  function openLink(href: string) {
    void api.openExternalUrl(href);
  }
</script>

{#snippet renderSpans(spans: InlineSpan[])}
  {#each spans as span}
    {#if span.kind === 'bold'}
      <strong>{span.text}</strong>
    {:else if span.kind === 'italic'}
      <em>{span.text}</em>
    {:else if span.kind === 'code'}
      <code>{span.text}</code>
    {:else if span.kind === 'link'}
      <button type="button" class="cl-link" onclick={() => openLink(span.href)}>
        {span.text}
      </button>
    {:else}
      {span.text}
    {/if}
  {/each}
{/snippet}

{#if parsed.missingRequestedLang}
  <div class="cl-fallback-note">
    {lang === 'en'
      ? 'English translation is unavailable for this release — showing original notes.'
      : 'Русский перевод для этого релиза отсутствует — показан оригинал.'}
  </div>
{/if}

<div class="cl-blocks">
  {#each parsed.blocks as block}
    {#if block.kind === 'heading'}
      <div class="cl-heading" class:cl-h1={block.level === 1}>
        {@render renderSpans(block.spans)}
      </div>
    {:else if block.kind === 'category'}
      <div class="cl-category">{block.title}</div>
    {:else if block.kind === 'paragraph'}
      <p class="cl-paragraph">{@render renderSpans(block.spans)}</p>
    {:else}
      <div class="cl-item">
        {#if bulletStyle === 'check'}
          <CheckCircle2 size={15} class="cl-check-icon" />
        {:else}
          <span class="cl-dot"></span>
        {/if}
        <span class="cl-item-text">{@render renderSpans(block.spans)}</span>
      </div>
    {/if}
  {/each}
</div>

<style>
  .cl-fallback-note {
    font-size: 11px;
    line-height: 1.4;
    padding: 6px 10px;
    border-radius: 8px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
    margin-bottom: 4px;
  }

  .cl-blocks {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .cl-heading {
    font-size: 13px;
    font-weight: 700;
    color: var(--text-primary);
    margin-top: 4px;
  }

  .cl-heading.cl-h1 {
    font-size: 14px;
  }

  .cl-category {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--accent-text, var(--accent));
    margin-top: 8px;
    padding-bottom: 3px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.07);
  }

  .cl-category:first-child {
    margin-top: 2px;
  }

  .cl-paragraph {
    margin: 4px 0 0;
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-muted);
  }

  .cl-item {
    display: flex;
    align-items: flex-start;
    gap: 9px;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .cl-dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent, #818cf8);
    margin-top: 7px;
    flex-shrink: 0;
  }

  .cl-item :global(.cl-check-icon) {
    color: var(--accent-text, var(--accent));
    margin-top: 2px;
    flex-shrink: 0;
  }

  .cl-item-text {
    min-width: 0;
    word-break: break-word;
  }

  .cl-item-text :global(strong),
  .cl-heading :global(strong),
  .cl-paragraph :global(strong) {
    color: var(--text-primary);
    font-weight: 600;
  }

  .cl-item-text :global(code),
  .cl-heading :global(code) {
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: 11.5px;
    padding: 1px 5px;
    border-radius: 5px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
  }

  .cl-link {
    display: inline;
    padding: 0;
    border: none;
    background: transparent;
    color: var(--accent-text, var(--accent));
    font: inherit;
    text-decoration: underline;
    text-underline-offset: 2px;
    cursor: pointer;
  }

  .cl-link:hover {
    opacity: 0.85;
  }

  .cl-link:focus-visible {
    outline: 2px solid var(--accent, #818cf8);
    outline-offset: 2px;
    border-radius: 3px;
  }
</style>
