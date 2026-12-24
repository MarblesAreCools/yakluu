<script lang="ts">
  import { app } from "../app.svelte";
  import Modal from "./Modal.svelte";

  const GOOD = [
    ["🔐", "End-to-end encrypted", "Messages are locked so only you and the person you're talking to can read them."],
    ["🚫", "No server storing your chats", "Your messages live only on your two computers. There's no central database for a hacker to break into."],
    ["🪪", "Verified contacts", "You add people by code and compare safety numbers. Nobody else can connect to you or pretend to be them."],
    ["💾", "Locked on your computer", "Saved messages are encrypted on your disk, with the key kept in your system keychain."],
    ["🧹", "Auto-cleanup", "Each chat keeps the latest 1000 messages. Older ones are deleted on both computers. Pinned messages, photos, videos and files are always kept."],
    ["📎", "Photos, videos and files", "They travel encrypted straight between your computers and stay encrypted there. Saved copies are ordinary files outside the app, kept until you delete them."],
    ["🛡", "Nothing in a message can run", "Messages are shown as plain text, and pictures and videos are only shown, so a message can't run code on your computer. YaKluu never opens other files."],
  ];
  const PHONE = [
    ["📱", "Your phone uses your computer", "Your phone doesn't keep your chats. It connects, encrypted, to YaKluu on your computer and shows what's there, so leave your computer on with YaKluu running."],
    ["🔔", "Notifications say only who", "Your computer tells your phone “New message from …”, never what it says."],
    ["🔑", "Only phones you paired", "A phone gets in only after scanning a code from Settings → Phones, and you can remove it there any time."],
  ];
</script>

<Modal title="🔒 How YaKluu works" width={820} onclose={() => app.closeModal()}>
  <div class="flow">
    <div class="node">💻 You</div>
    <div class="arrow">🔒 encrypted, straight to their computer<div class="line"></div>no company server in between</div>
    <div class="node">💻 Them</div>
  </div>
  <h3>What's protected</h3>
  <div class="cards">
    {#each GOOD as [icon, title, text]}
      <div class="card good"><h4>{icon} {title}</h4><p>{text}</p></div>
    {/each}
  </div>
  <h3>Your phone</h3>
  <div class="cards">
    {#each PHONE as [icon, title, text]}
      <div class="card good"><h4>{icon} {title}</h4><p>{text}</p></div>
    {/each}
  </div>
  <div class="actions"><button class="btn go" onclick={() => app.closeModal()}>Got it</button></div>
</Modal>

<style>
  .flow { display: flex; align-items: center; gap: 10px; background: var(--panel2); border: 1px solid var(--line); border-radius: 10px; padding: 12px; font-size: 13px; margin-top: 12px; }
  .node { background: #2b303b; border-radius: 8px; padding: 8px 10px; white-space: nowrap; }
  .arrow { flex: 1; text-align: center; color: var(--muted); font-size: 12px; }
  .line { border-top: 2px dashed #3a4150; margin: 4px 0; animation: flow 1.6s linear infinite; background-size: 12px 2px; }
  @keyframes flow { from { opacity: 0.5; } 50% { opacity: 1; } to { opacity: 0.5; } }
  h3 { margin: 18px 0 8px; font-size: 12px; text-transform: uppercase; letter-spacing: 0.8px; color: var(--dim); }
  .cards { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
  @media (max-width: 600px) { .cards { grid-template-columns: 1fr; } .flow { flex-direction: column; } }
  .card { background: var(--panel2); border: 1px solid var(--line); border-radius: 10px; padding: 12px 14px; }
  .card.good { border-left: 3px solid var(--ok); }
  h4 { margin: 0 0 6px; font-size: 14px; }
  p { margin: 0; color: var(--muted); font-size: 13px; }
  .actions { display: flex; justify-content: flex-end; margin-top: 16px; }
</style>
