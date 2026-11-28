<script lang="ts">
  // Метка ИИ-музыки (данные Slopless) — красная мини-табличка рядом с треком/артистом
  let { show = false, muted = false }: { show?: boolean; muted?: boolean } = $props();
</script>

{#if show}
  <span class="ai-tag" class:muted title="Помечено как ИИ-музыка (данные Slopless)">AI</span>
{/if}

<style>
  .ai-tag {
    display: inline-flex;
    align-items: center;
    padding: 0 5px;
    border: 1px solid rgb(239, 68, 68);
    border-radius: 4px;
    background: rgba(239, 68, 68, 0.12);
    color: rgb(239, 68, 68);
    font-size: 10px;
    font-weight: 600;
    line-height: 1.5;
    letter-spacing: 0.02em;
    vertical-align: middle;
    flex: 0 0 auto;
    cursor: default;
  }

  .ai-tag.muted {
    border-color: var(--border-subtle, rgba(255, 255, 255, 0.14));
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-secondary, rgba(255, 255, 255, 0.6));
  }
</style>
