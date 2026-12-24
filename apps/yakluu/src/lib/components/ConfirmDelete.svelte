<script lang="ts">
  import Modal from "./Modal.svelte";

  let { body, group = false, onconfirm, oncancel }: { body: string; group?: boolean; onconfirm: () => void; oncancel: () => void } = $props();
</script>

<Modal title="Delete this message?" onclose={oncancel} width={420}>
  <p class="hint">It's removed for {group ? "everyone in the group" : "both of you"}. This can't be undone.</p>
  <blockquote>{body}</blockquote>
  <div class="actions">
    <button class="btn ghost" onclick={oncancel}>Cancel</button>
    <button class="btn danger" onclick={onconfirm}>Delete</button>
  </div>
</Modal>

<style>
  .hint { color: var(--muted); margin: 6px 0 12px; font-size: 13px; }
  blockquote { margin: 0 0 16px; padding: 8px 12px; border-left: 3px solid var(--line); background: var(--panel2); border-radius: 6px;
    color: var(--text); max-height: 120px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; font-size: 13px; }
  .actions { display: flex; justify-content: flex-end; gap: 10px; }
  .danger { background: var(--bad); color: #fff; border-color: transparent; }
  .danger:hover { filter: brightness(1.1); }
</style>
