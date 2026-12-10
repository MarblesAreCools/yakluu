<script lang="ts">
  let { message }: { message: string } = $props();
</script>

<div class="wrap">
  <div class="card" role="alert">
    <div class="icon">🔒</div>
    <h1>YaKluu couldn't start</h1>
    <p class="msg">{message}</p>
    <p class="hint">Nothing was deleted. Fix the problem above, then quit YaKluu from the tray and open it again.</p>
  </div>
</div>

<style>
  .wrap { height: 100%; display: grid; place-items: center; padding: 24px; }
  .card { max-width: 520px; text-align: center; background: var(--panel); border: 1px solid var(--line);
    border-top: 3px solid var(--bad); border-radius: 14px; padding: 28px; }
  .icon { font-size: 34px; }
  h1 { font-size: 20px; margin: 8px 0; }
  .msg { color: var(--text); }
  .hint { color: var(--muted); font-size: 13px; margin-bottom: 0; }
</style>
