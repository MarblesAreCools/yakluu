<script lang="ts">
  let { since, plain = false }: { since: number; plain?: boolean } = $props();
  const time = $derived(new Date(since).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }));
</script>

<div class="offline" class:plain role="status">
  Your computer is offline since {time}. You can read what's loaded; sending is paused.
</div>

<style>
  .offline { background: rgba(242, 184, 75, 0.14); color: #f6cf7f; border-bottom: 1px solid rgba(242, 184, 75, 0.3);
    padding: calc(8px + env(safe-area-inset-top)) 16px 8px; font-size: 13px; flex: none; }
  .plain { background: none; border: 0; padding: 0; font-size: 15px; }
</style>
