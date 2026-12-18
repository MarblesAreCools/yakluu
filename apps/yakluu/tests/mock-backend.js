// A fake Tauri backend for UI tests. Injected with page.addInitScript before the
// app loads; configure it by setting window.__MOCK_CONFIG__ first.
(() => {
  const cfg = window.__MOCK_CONFIG__ || {};
  const me = { code: "yakluu:mycode-0000-0000", name: "Marco", avatar_b64: null, ...(cfg.me || {}) };
  const state = {
    me,
    contacts: cfg.contacts || [],
    first_run: cfg.first_run ?? true,
    warning: cfg.warning ?? null,
    startup_error: cfg.startup_error ?? null,
  };
  const messages = {}; // contact key -> MessageView[]
  for (const [k, list] of Object.entries(cfg.messages || {})) messages[k] = list;
  const callbacks = {};
  const listeners = {}; // event -> [callback id]
  let nextCb = 1;
  let nextId = 1;
  const calls = [];
  let autostart = cfg.autostart ?? true;
  // Unread counts as the real core keeps them: an arrival counts unless that chat is being viewed.
  let viewing = null;
  const unread = {};
  for (const c of state.contacts) unread[c.key] = c.unread ?? 0;
  const setUnread = (contact, count) => {
    unread[contact] = count;
    emit("ui-event", { type: "unread", contact, count });
  };

  const hexId = () => (nextId++).toString(16).padStart(32, "0");
  const emit = (event, payload) => {
    for (const id of listeners[event] || []) callbacks[id]?.({ event, id, payload });
  };
  const find = (id) => {
    for (const list of Object.values(messages)) {
      const m = list.find((x) => x.id === id);
      if (m) return m;
    }
    throw "That message no longer exists.";
  };

  // Paired phones (desktop Settings → Phones).
  let devices = structuredClone(cfg.devices || []);
  let keepAwake = cfg.keep_awake ?? true;
  let offers = 0;
  const QR = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="240" height="240"><rect width="10" height="10" fill="#fff"/><rect x="1" y="1" width="3" height="3"/></svg>';

  // Attachments: files waiting in the composer, and uploads in progress.
  const MAX_FILE = 100 * 1024 * 1024;
  let pick = cfg.pick ?? null;
  const files = { ...(cfg.files || {}) };
  const staged = {};
  const uploads = {};
  // Attachment bytes (binary strings) by attachment id, for phone reads.
  /** What check_update finds: { version }, null (up to date) or "error". */
  let update = cfg.update === undefined ? null : cfg.update;
  let installing = false;
  let ptt = cfg.ptt ?? "listening";
  let voiceSettings = cfg.voice ?? { mode: "open", ptt_key: null, mic: null, speaker: null };
  const media = {};
  for (const [k, b64] of Object.entries(cfg.media || {})) media[k] = atob(b64);
  const kindOf = (mime) =>
    ["image/png", "image/jpeg", "image/gif", "image/webp"].includes(mime) ? "image"
      : ["video/mp4", "video/webm", "video/quicktime"].includes(mime) ? "video" : "file";
  const stage = (name, size, mime) => {
    const id = hexId();
    staged[id] = { id, name, mime, size, kind: kindOf(mime) };
    return structuredClone(staged[id]);
  };
  const sniff = (b) => (b.startsWith("\x89PNG") ? "image/png" : b.startsWith("\xff\xd8") ? "image/jpeg" : "application/octet-stream");

  const handlers = {
    "plugin:dialog|open": () => structuredClone(pick),
    attach_paths: ({ paths }) => {
      const out = [];
      for (const p of paths) {
        const name = p.split("/").pop();
        const f = files[p] ?? { size: 1000, mime: "application/octet-stream" };
        if (f.size > MAX_FILE) {
          for (const s of out) delete staged[s.id];
          throw `“${name}” is bigger than 100 MB.`;
        }
        out.push(stage(name, f.size, f.mime));
      }
      return out;
    },
    upload_begin: ({ name, size }) => {
      if (size > MAX_FILE) throw `“${name}” is bigger than 100 MB.`;
      const id = hexId();
      uploads[id] = { name, size, got: 0, head: "", data: "" };
      return id;
    },
    upload_chunk: ({ id, offset, dataB64 }) => {
      const u = uploads[id];
      if (!u || offset !== u.got) throw "The file didn't arrive in one piece. Try adding it again.";
      const bytes = atob(dataB64);
      if (!u.head) u.head = bytes.slice(0, 8);
      u.got += bytes.length;
      u.data += bytes;
      return null;
    },
    upload_finish: ({ id }) => {
      const u = uploads[id];
      delete uploads[id];
      if (!u || u.got !== u.size) throw "The file didn't arrive completely. Try adding it again.";
      const mime = sniff(u.head);
      media[id] = u.data;
      staged[id] = { id, name: u.name, mime, size: u.size, kind: kindOf(mime) };
      return structuredClone(staged[id]);
    },
    set_poster: () => null,
    discard_staged: ({ id }) => {
      delete staged[id];
      return null;
    },
    save_attachment: () => true,
    media_read: ({ att, offset, len, thumb }) => {
      const src = media[thumb ? `${att}:thumb` : att] ?? (thumb ? media[att] : undefined);
      if (src === undefined) throw "That file isn't on this computer (yet).";
      return btoa(src.slice(offset, offset + len));
    },
    retry_attachment: ({ msg, att }) => {
      const m = find(msg);
      for (const a of m.attachments ?? []) if (a.id === att) a.state = "fetching";
      emit("ui-event", { type: "message", message: structuredClone(m) });
      return null;
    },
    pair_start: () => {
      offers++;
      return {
        code: `yakluu-pair:OFFER${offers}AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA`,
        qr_svg: QR,
        expires_at: Date.now() + (cfg.pair_ttl_ms ?? 600_000),
        computer_id: "ABCD 1234",
      };
    },
    pair_cancel: () => null,
    devices: () => structuredClone(devices),
    remove_device: ({ key }) => {
      devices = devices.filter((d) => d.key !== key);
      emit("ui-event", { type: "devices" });
      return null;
    },
    app_version: () => "0.1.0",
    update_installing: () => installing,
    check_update: () => {
      if (installing) throw "An update is already being installed.";
      if (update === "error") throw "error sending request";
      return update ? update.version : null;
    },
    install_update: async () => {
      if (installing) throw "An update is already being installed.";
      if (cfg.installError) throw "the download was cut off";
      installing = true; // The real app restarts at the end, so it stays set.
      emit("update-progress", { done: 50, total: 100 });
      await new Promise((r) => setTimeout(r, cfg.installMs ?? 0));
      return null;
    },
    // Settings → Voice.
    get_voice_settings: () => structuredClone(voiceSettings),
    set_voice_settings: ({ settings }) => {
      voiceSettings = structuredClone(settings);
      return structuredClone(voiceSettings);
    },
    voice_loopback: (bytes) => {
      window.__mock.loopbackBytes.push(bytes.byteLength);
      return bytes.slice().buffer;
    },
    os_name: () => cfg.os ?? "macos",
    open_privacy: () => null,
    ptt_start: () => ptt,
    ptt_stop: () => null,
    get_keep_awake: () => keepAwake,
    set_keep_awake: ({ on }) => {
      keepAwake = on;
      return on;
    },
    "plugin:event|listen": ({ event, handler }) => {
      (listeners[event] ||= []).push(handler);
      return handler;
    },
    "plugin:event|unlisten": () => null,
    get_state: () => structuredClone({ ...state, contacts: state.contacts.map((c) => ({ ...c, unread: unread[c.key] ?? 0 })) }),
    get_autostart: () => autostart,
    set_autostart: ({ on }) => {
      autostart = on;
      return on;
    },
    set_viewing: ({ contact }) => {
      viewing = contact;
      if (contact && unread[contact]) setUnread(contact, 0);
      return null;
    },
    mark_read: ({ contact }) => {
      if (unread[contact]) setUnread(contact, 0);
      return null;
    },
    set_badge: () => null,
    dismiss_first_run: () => {
      state.first_run = false;
      return null;
    },
    add_contact: ({ code, nickname }) => {
      if (code.trim() === me.code) throw "That's your own code. Paste your partner's code.";
      if (!code.trim().startsWith("yakluu:")) throw "This isn't a YaKluu code";
      const contact = {
        key: "bb".repeat(32),
        code: code.trim(),
        name: nickname || "yakluu:ab12cd",
        avatar_b64: null,
        state: "connecting",
        safety_number: "48213 90127 55309 11846",
        kept: 0,
      };
      state.contacts.push(contact);
      return { safety_number: contact.safety_number, contact };
    },
    messages: ({ contact, before }) => {
      const list = messages[contact] || [];
      const end = before ? list.findIndex((m) => m.id === before) : list.length;
      return structuredClone(list.slice(Math.max(0, end - 50), end));
    },
    send: ({ contact, body, replyTo, attachments }) => {
      const ids = attachments ?? [];
      if (ids.some((id) => !staged[id])) throw "That file is no longer waiting to be sent. Add it again.";
      if (!body.trim() && !ids.length) throw "Message is empty.";
      const atts = ids.map((id) => {
        const s = staged[id];
        delete staged[id];
        return { ...s, state: "local", has_thumb: s.kind === "image", width: null, height: null, duration_ms: null };
      });
      const m = {
        id: hexId(), contact, from_me: true, ts: Date.now(), body: body.trim(),
        reply_to: replyTo ?? null, edited: false, pinned: false, status: "waiting", reactions: [], attachments: atts,
      };
      (messages[contact] ||= []).push(m);
      return structuredClone(m);
    },
    edit: ({ id, body }) => Object.assign(find(id), { body, edited: true }),
    delete: ({ id }) => {
      for (const k of Object.keys(messages)) messages[k] = messages[k].filter((m) => m.id !== id);
      return null;
    },
    react: ({ id, emoji, on }) => {
      const m = find(id);
      m.reactions = m.reactions.filter((r) => !(r.emoji === emoji && r.mine));
      if (on) m.reactions.push({ emoji, mine: true });
      return structuredClone(m);
    },
    pin: ({ id, pinned }) => structuredClone(Object.assign(find(id), { pinned, pin_ts: Date.now() })),
    pinned: ({ contact }) =>
      structuredClone((messages[contact] || []).filter((m) => m.pinned).sort((a, b) => (b.pin_ts ?? 0) - (a.pin_ts ?? 0))),
    set_profile: ({ name, avatarB64 }) => {
      me.name = name.trim();
      me.avatar_b64 = avatarB64 ?? null;
      return structuredClone(me);
    },
  };

  window.__TAURI_INTERNALS__ = {
    transformCallback(cb, once) {
      const id = nextCb++;
      callbacks[id] = (p) => {
        if (once) delete callbacks[id];
        cb(p);
      };
      return id;
    },
    unregisterCallback(id) {
      delete callbacks[id];
    },
    async invoke(cmd, args = {}) {
      calls.push({ cmd, args });
      const h = handlers[cmd];
      if (!h) throw `mock: unknown command ${cmd}`;
      const wait = window.__mock.delay[cmd];
      if (wait) await new Promise((r) => setTimeout(r, wait));
      return h(args);
    },
    convertFileSrc: (p) => p,
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };

  window.__mock = {
    calls,
    /** Byte length of each clip sent through voice_loopback. */
    loopbackBytes: [],
    /** What ptt_start answers next: "listening", "needs_permission" or "unsupported". */
    setPtt(status) {
      ptt = status;
    },
    /** The push-to-talk key went down or up. */
    pttState(down) {
      emit("ptt-state", { down });
    },
    setUpdate(u) {
      update = u;
    },
    /** Puts an attachment's bytes (base64) on the computer. */
    setMedia(key, b64) {
      media[key] = atob(b64);
    },
    emit,
    /** Milliseconds to stall each command, to expose races: { send: 300 }. */
    delay: cfg.delay || {},
    /** Changes a stored message and emits the update, as a peer's edit or reaction would. */
    update(id, patch) {
      const m = Object.assign(find(id), patch);
      emit("ui-event", { type: "message", message: structuredClone(m) });
    },
    /** Marks every sent message delivered, as the real backend does on ack. */
    deliverAll() {
      for (const list of Object.values(messages))
        for (const m of list)
          if (m.from_me && m.status !== "delivered") {
            m.status = "delivered";
            emit("ui-event", { type: "message", message: structuredClone(m) });
          }
    },
    setPick(p) {
      pick = p;
    },
    setFile(path, f) {
      files[path] = f;
    },
    /** Bytes of an attachment on their way. */
    progress(contact, msg, att, done, total) {
      emit("ui-event", { type: "progress", contact, msg, att, done, total });
    },
    receiveMedia(contact, attachments, body = "") {
      return this.receive(contact, body, attachments);
    },
    receive(contact, body, attachments = []) {
      const m = {
        id: hexId(), contact, from_me: false, ts: Date.now(), body, reply_to: null,
        edited: false, pinned: false, status: "received", reactions: [], attachments,
      };
      (messages[contact] ||= []).push(m);
      emit("ui-event", { type: "message", message: structuredClone(m) });
      emit("ui-event", { type: "arrived", contact, id: m.id });
      if (viewing !== contact) setUnread(contact, (unread[contact] ?? 0) + 1);
      return m.id;
    },
    /** A phone finished pairing (or came online). */
    addDevice(d) {
      devices.push({ key: "dd".repeat(32), name: "iPhone", added_at: Date.now(), online: true, ...d });
      emit("ui-event", { type: "devices" });
    },
    connection(contact, state) {
      emit("ui-event", { type: "connection", contact, state });
    },
  };
})();
