// A fake Tauri backend for UI tests. Injected with page.addInitScript before the
// app loads; configure it by setting window.__MOCK_CONFIG__ first.
(() => {
  const cfg = window.__MOCK_CONFIG__ || {};
  const me = { code: "yakluu:mycode-0000-0000", name: "Marco", avatar_b64: null, ...(cfg.me || {}) };
  const state = {
    me,
    contacts: cfg.contacts || [],
    groups: cfg.groups || [],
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
  for (const g of state.groups) unread[g.id] = g.unread ?? 0;
  const group = (id) => state.groups.find((g) => g.id === id);
  const asPerson = (key) => {
    const c = state.contacts.find((x) => x.key === key);
    return { key, name: c.name, avatar_b64: c.avatar_b64, state: c.state, me: false, owner: false, code: null };
  };
  const groupChanged = (g) => {
    emit("ui-event", { type: "group", group: structuredClone(g) });
    return structuredClone(g);
  };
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
  let voiceSettings = cfg.voice ?? { mode: "open", ptt_key: null, mic: null, speaker: null, screen_quality: "1080p60" };
  const media = {};
  // Calls: the one call, its playback channel, and each chat's call lines.
  const IDLE_CALL = {
    phase: "idle", peer: null, started_at: null, muted: false, deafened: false,
    peer_muted: false, peer_deafened: false, peer_talking: false, path: (cfg.call && cfg.call.path) || "direct",
    screen: false, camera: false, peer_screen: null, peer_camera: null,
  };
  let call = { ...IDLE_CALL, ...(cfg.call || {}) };
  let mutedBeforeDeafen = false;
  let listenChannel = null;
  // Video: where the peer's frames go, and whether the link is dropping ours.
  let videoChannel = null;
  let videoIndex = 0;
  /** What video_send answers while a call is on and the kind is on. */
  let videoAnswer = "sent";
  const KINDS = ["screen", "camera"];
  let pcmIndex = 0;
  const callLines = structuredClone(cfg.call_lines || {});
  const emitCall = () => emit("ui-event", { type: "call", call: structuredClone(call) });
  const addLine = (contact, kind, secs = 0) => {
    const line = { id: hexId(), contact, ts: Date.now(), kind, secs };
    (callLines[contact] ||= []).push(line);
    emit("ui-event", { type: "call_line", line });
  };
  /** The call is over: idle, its line, and how it ended. */
  const endCall = (outcome, kind, secs = 0) => {
    const peer = call.peer;
    call = { ...IDLE_CALL };
    emitCall();
    emit("ui-event", { type: "call_ended", contact: peer, outcome });
    if (kind) addLine(peer, kind, secs);
  };
  for (const [k, b64] of Object.entries(cfg.media || {})) media[k] = atob(b64);
  const kindOf = (mime) =>
    ["image/png", "image/jpeg", "image/gif", "image/webp"].includes(mime) ? "image"
      : ["video/mp4", "video/webm", "video/quicktime"].includes(mime) ? "video" : "file";
  const stage = (name, size, mime) => {
    const id = hexId();
    staged[id] = { id, name, mime, size, kind: kindOf(mime) };
    return structuredClone(staged[id]);
  };
  const sniff = (b) => (b.startsWith("\x1aE\xdf\xa3") ? "video/webm" : b.startsWith("\x89PNG") ? "image/png" : b.startsWith("\xff\xd8") ? "image/jpeg" : "application/octet-stream");

  // Link previews and GIFs.
  const extras = { link_previews: cfg.link_previews ?? true, gif_search: cfg.gif_search ?? true, gif_available: cfg.gif_available ?? true };
  const previews = structuredClone(cfg.previews || {});
  const gifHits = structuredClone(cfg.gifs || []);
  const savedGifs = { favorite: structuredClone(cfg.saved_favorites || []), upload: structuredClone(cfg.saved_uploads || []) };
  /** Sent cards' pictures, by message (messages carry only has_image). */
  const previewImages = { ...(cfg.preview_images || {}) };
  const keepCard = (id, card) => {
    if (!card) return null;
    if (card.image) previewImages[id] = card.image;
    return { ...card, image: null, has_image: !!card.image };
  };
  // Custom emoji: mine, each contact's, and the pictures here (by hash).
  let myEmojis = structuredClone(cfg.my_emojis || []);
  const theirEmojis = structuredClone(cfg.their_emojis || {});
  const emojiImages = { ...(cfg.emoji_images || {}) };
  const customFor = (contact) => [
    ...myEmojis.map((e) => ({ ...e, mine: true })),
    ...(theirEmojis[contact] || []).map((e) => ({ ...e, name: myEmojis.some((m) => m.name === e.name) ? `${e.name}~2` : e.name, mine: false })),
  ];
  /** Like the core: a message carries the pictures behind its `:name:`s. */
  const setEmojis = (m) => {
    const text = [m.body, ...m.reactions.map((r) => r.emoji)].join(" ");
    const known = [...(m.emojis || []), ...customFor(m.contact)];
    m.emojis = known
      .filter((e, i) => text.includes(`:${e.name}:`) && known.findIndex((x) => x.name === e.name) === i)
      .map(({ name, hash }) => ({ name, hash }));
    return m;
  };
  // The vault: everyone's items, newest first, and the lines in each chat.
  let vault = structuredClone(cfg.vault || []);
  const vaultLines = structuredClone(cfg.vault_lines || {});
  let vaultSeen = 0;
  // Live folders, mine and theirs.
  let live = structuredClone(cfg.live || []);
  let disk = cfg.disk ?? { waiting: [], bytes: 0, full: [] };
  const liveRow = (id) => live.find((l) => l.id === id);
  const vaultChanged = () => {
    emit("ui-event", { type: "vault" });
    return null;
  };
  const TINY_GIF = "data:image/gif;base64,R0lGODlhAQABAIAAAP///wAAACH5BAEAAAAALAAAAAABAAEAAAICRAEAOw==";

  // Games: the moves by message. Everyone goes by their key; mine is me.key.
  me.key ??= "11".repeat(32);
  const gameMoves = structuredClone(cfg.game_moves || {});
  const addMove = (game, move) => {
    const list = (gameMoves[game] ||= []);
    if (list.some((m) => m.who === move.who && m.n === move.n)) return;
    list.push(move);
    emit("ui-event", { type: "move", game, move: structuredClone(move) });
  };
  const message = (id, contact, from_me, body, more = {}) => ({
    id, contact, from_me, ts: Date.now(), body, reply_to: null, edited: false, pinned: false,
    status: from_me ? "delivered" : "received", reactions: [], attachments: [], preview: null, emojis: [], from: null, waiting_for: [], game: null, ...more,
  });

  const handlers = {
    game_start: ({ contact, text, start }) => {
      const m = message(hexId(), contact, true, text, { game: start });
      (messages[contact] ||= []).push(m);
      gameMoves[m.id] = [{ who: me.key, n: 0, data: start }];
      emit("ui-event", { type: "message", message: structuredClone(m) });
      window.__mock.outside?.({ type: "start", id: m.id, text, start });
      return structuredClone(m);
    },
    game_move: ({ id, n, data }) => {
      if ((gameMoves[id] || []).some((m) => m.who === me.key && m.n === n)) throw "That isn't valid.";
      const move = { who: me.key, n, data };
      addMove(id, move);
      window.__mock.outside?.({ type: "move", id, move });
      return null;
    },
    game_moves: ({ id }) => structuredClone(gameMoves[id] || []),
    game_list: ({ contact }) =>
      (messages[contact] || []).filter((m) => m.game).reverse().map((m) => ({ id: m.id, start: m.game, moves: (gameMoves[m.id] || []).filter((x) => x.n).length })),
    game_play: ({ id, data }) => {
      window.__mock.outside?.({ type: "play", id, data });
      return null;
    },
    "plugin:dialog|open": () => structuredClone(pick),
    "plugin:opener|open_url": ({ url }) => {
      window.__mock.opened.push(url);
      return null;
    },
    vault_list: () => structuredClone(vault).map((i) => ({ ...i, fresh: !i.mine && i.ts > vaultSeen })),
    vault_lines: ({ contact }) => {
      if (cfg.no_vault) throw "YaKluu on your phone can't do that. Use your computer.";
      return structuredClone(vaultLines[contact] || []);
    },
    vault_seen: ({ ts }) => {
      vaultSeen = Math.max(vaultSeen, ts);
      return null;
    },
    vault_add: async ({ contact, paths, folder, note }) => {
      if (cfg.vault_add_ms) await new Promise((r) => setTimeout(r, cfg.vault_add_ms));
      const bad = paths.find((p) => p.endsWith(".huge"));
      if (bad) throw `“${bad.split("/").pop()}” is bigger than 2 GB.`;
      const ts = Date.now();
      for (const p of paths)
        vault.unshift({ id: hexId(), contact, folder, name: p.split("/").pop(), size: 2048, ts, note, mine: true, state: "local", delivered: false, gone: false });
      (vaultLines[contact] ||= []).push({ id: vault[0].id, contact, ts, mine: true, count: paths.length });
      emit("ui-event", { type: "vault" });
      return { added: paths.length, skipped: 0 };
    },
    vault_remove: ({ ids }) => {
      vault = vault.filter((i) => !ids.includes(i.id));
      emit("ui-event", { type: "vault" });
      return null;
    },
    vault_download: () => null,
    disk_status: () => structuredClone(disk),
    disk_retry: () => null,
    live_list: () => structuredClone(live).map((l) => ({ ...l, fresh: !l.mine && l.ts > vaultSeen })),
    live_share: ({ path, people }) => {
      if (path.endsWith("/huge")) throw "There are more than 1000 files in it, so it isn't kept up to date. Share a smaller folder.";
      const name = path.split("/").pop();
      for (const [contact, can_edit] of people)
        live.push({ id: hexId(), contact, mine: true, name, can_edit, root: path, ts: Date.now(), problem: null, left_out: [], waiting: 0, stuck: [], held: false, ended: false });
      return vaultChanged();
    },
    live_edit: ({ id, canEdit }) => {
      liveRow(id).can_edit = canEdit;
      return vaultChanged();
    },
    live_keep: ({ id, parent }) => {
      if (parent.endsWith("/full")) throw "Couldn't make a folder there. Try another place.";
      liveRow(id).root = `${parent}/${liveRow(id).name}`;
      return vaultChanged();
    },
    live_stop: ({ id }) => {
      if (liveRow(id).mine || liveRow(id).ended) live = live.filter((l) => l.id !== id);
      else liveRow(id).root = null;
      return vaultChanged();
    },
    live_release: ({ id }) => {
      liveRow(id).held = false;
      return vaultChanged();
    },
    live_open: () => null,
    vault_save: () => cfg.vault_save ?? true,
    my_emojis: () => structuredClone(myEmojis),
    custom_emojis: ({ contact }) => {
      if (cfg.no_custom_emoji) throw "YaKluu on your phone can't do that. Use your computer.";
      return structuredClone(customFor(contact));
    },
    emoji_image: async ({ hash }) => {
      const m = window.__mock;
      const had = emojiImages[hash] ?? null;
      m.emojiLoads++;
      m.emojiLoadsMost = Math.max(m.emojiLoadsMost, m.emojiLoads);
      await new Promise((r) => setTimeout(r, cfg.emoji_ms ?? 0));
      m.emojiLoads--;
      return had;
    },
    emoji_add: ({ paths }) => {
      for (const p of paths) {
        const file = p.split("/").pop();
        if (!/\.(png|gif)$/.test(file)) throw `“${file}”: Emoji can be PNG, JPEG, GIF or WebP pictures.`;
        const hash = hexId() + hexId();
        emojiImages[hash] = TINY_GIF;
        myEmojis.push({ name: file.replace(/\..*$/, ""), hash });
      }
      emit("ui-event", { type: "emojis" });
      return structuredClone(myEmojis);
    },
    emoji_rename: ({ name, to }) => {
      if (!/^[a-z0-9_]{2,28}$/.test(to)) throw "Use 2 to 28 letters (a–z), numbers or _ for the name, with at least one letter.";
      myEmojis.find((e) => e.name === name).name = to;
      emit("ui-event", { type: "emojis" });
      return null;
    },
    emoji_remove: ({ name }) => {
      myEmojis = myEmojis.filter((e) => e.name !== name);
      emit("ui-event", { type: "emojis" });
      return null;
    },
    preview_image: ({ msg }) => {
      if (!previewImages[msg]) throw "That picture isn't here.";
      return previewImages[msg];
    },
    link_preview: ({ text }) => {
      window.__mock.previewAsked.push(text);
      return extras.link_previews ? structuredClone(previews[text] ?? null) : null;
    },
    extras_settings: () => structuredClone(extras),
    set_extras_setting: ({ name, on }) => {
      if (!["link_previews", "gif_search"].includes(name)) throw "Unknown setting.";
      extras[name] = on;
      return null;
    },
    gif_search: ({ query }) => {
      if (!extras.gif_available) throw "GIF search isn't set up in this version.";
      if (!extras.gif_search) throw "GIF search is off.";
      window.__mock.gifQueries.push(query);
      const q = query.trim().toLowerCase();
      const results = gifHits
        .filter((g) => !q || g.title.toLowerCase().includes(q))
        .map((g) => ({ id: g.id, title: g.title, thumb: TINY_GIF, width: g.width ?? 100, height: g.height ?? 80 }));
      return { results, next: null };
    },
    gif_pick: ({ id }) => {
      const g = gifHits.find((x) => x.id === id);
      if (!g) throw "That GIF is no longer available. Search again.";
      return stage(`${g.title}.gif`, 4321, "image/gif");
    },
    gif_favorite_hit: ({ id }) => {
      const g = gifHits.find((x) => x.id === id);
      if (!g) throw "That GIF is no longer available. Search again.";
      let s = savedGifs.favorite.find((x) => x.from === id);
      if (!s) savedGifs.favorite.unshift((s = { id: hexId(), name: `${g.title}.gif`, width: 100, height: 80, from: id }));
      return structuredClone(s);
    },
    gif_favorite_att: ({ msg, att }) => {
      const a = (find(msg).attachments || []).find((x) => x.id === att);
      if (!a || a.mime !== "image/gif") throw "Only GIFs can be added to favorites.";
      const s = { id: hexId(), name: a.name, width: a.width, height: a.height };
      savedGifs.favorite.unshift(s);
      return structuredClone(s);
    },
    gif_upload: ({ paths }) => {
      if (paths.some((p) => !p.toLowerCase().endsWith(".gif"))) throw "Only GIF files can be added here.";
      const added = paths.map((p) => ({ id: hexId(), name: p.split("/").pop(), width: 50, height: 50 }));
      savedGifs.upload.unshift(...added);
      return structuredClone(added);
    },
    gif_saved: ({ kind }) => structuredClone(savedGifs[kind]),
    gif_remove: ({ id }) => {
      for (const k of ["favorite", "upload"]) savedGifs[k] = savedGifs[k].filter((x) => x.id !== id);
      return null;
    },
    gif_send_saved: ({ id }) => {
      const s = [...savedGifs.favorite, ...savedGifs.upload].find((x) => x.id === id);
      if (!s) throw "That GIF is no longer saved.";
      return stage(s.name, 4321, "image/gif");
    },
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
      if (update === "preparing") throw "An update is being prepared. Try again in a few minutes.";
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
    call_start: ({ contact }) => {
      if (cfg.call_error) throw cfg.call_error;
      if (call.phase !== "idle") throw "You're already in a call.";
      call = { ...IDLE_CALL, phase: "outgoing", peer: contact };
      emitCall();
      return null;
    },
    call_accept: () => {
      call.phase = "active";
      call.started_at = Date.now();
      emitCall();
      return null;
    },
    call_decline: () => {
      if (call.phase === "incoming") endCall("refused", "refused");
      return null;
    },
    call_leave: () => {
      if (call.phase === "outgoing") endCall("cancelled", "cancelled");
      else if (call.phase === "incoming") endCall("refused", "refused");
      else if (call.phase !== "idle") endCall("completed", "call", Math.max(1, Math.round((Date.now() - call.started_at) / 1000)));
      return null;
    },
    call_mute: ({ on }) => {
      call.muted = on;
      emitCall();
      return null;
    },
    call_deafen: ({ on }) => {
      if (on) {
        mutedBeforeDeafen = call.muted;
        call.muted = true;
      } else call.muted = mutedBeforeDeafen;
      call.deafened = on;
      emitCall();
      return null;
    },
    call_state: () => structuredClone(call),
    call_audio: (bytes) => {
      window.__mock.callAudioBytes.push(bytes.byteLength);
      return null;
    },
    call_listen: ({ channel }) => {
      listenChannel = channel.id;
      return null;
    },
    call_lines: ({ contact }) => structuredClone(callLines[contact] || []),
    video_set: ({ kind, codec }) => {
      if (call.phase !== "active" && call.phase !== "reconnecting") throw "There's no call.";
      call[kind] = codec !== null;
      // Loopback: what we send comes back as the peer's.
      if (cfg.video_loopback) call["peer_" + kind] = codec;
      emitCall();
      return null;
    },
    video_send: (bytes) => {
      const kind = KINDS[bytes[0]];
      const ts = Number(new DataView(bytes.buffer, bytes.byteOffset).getBigUint64(2, true));
      window.__mock.videoSent.push({ kind, key: bytes[1] === 1, size: bytes.byteLength - 10, ts, at: Date.now() });
      if (call.phase !== "active" || !call[kind]) return "off";
      if (videoAnswer !== "sent") return videoAnswer;
      if (cfg.video_loopback && videoChannel !== null)
        callbacks[videoChannel]?.({ message: bytes.slice().buffer, index: videoIndex++ });
      return "sent";
    },
    screen_capture_allowed: () => cfg.screen_allowed ?? false,
    video_listen: ({ channel }) => {
      videoChannel = channel.id;
      videoIndex = 0;
      return null;
    },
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
    group_create: ({ name, members }) => {
      if (!name.trim()) throw "Give the group a name of up to 50 characters.";
      const mine = { key: "11".repeat(32), name: me.name, avatar_b64: null, state: "offline", me: true, owner: true, code: null };
      const g = { id: "ee".repeat(32), name: name.trim(), members: [mine, ...members.map(asPerson)], past: [], mine: true, active: true, kept: 0, unread: 0 };
      state.groups.push(g);
      return groupChanged(g);
    },
    group_rename: ({ id, name }) => groupChanged(Object.assign(group(id), { name })),
    group_add: ({ id, members }) => {
      group(id).members.push(...members.map(asPerson));
      return groupChanged(group(id));
    },
    group_remove: ({ id, member }) => {
      const g = group(id);
      g.past.push(g.members.find((m) => m.key === member));
      g.members = g.members.filter((m) => m.key !== member);
      return groupChanged(g);
    },
    group_leave: ({ id }) => groupChanged(Object.assign(group(id), { active: false })),
    group_hide: ({ id }) => {
      state.groups = state.groups.filter((g) => g.id !== id);
      emit("ui-event", { type: "group_gone", id });
      return null;
    },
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
    send: ({ contact, body, replyTo, attachments, preview }) => {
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
      m.preview = keepCard(m.id, preview && body.includes(preview) ? structuredClone(previews[preview] ?? null) : null);
      setEmojis(m);
      (messages[contact] ||= []).push(m);
      return structuredClone(m);
    },
    edit: ({ id, body }) => structuredClone(setEmojis(Object.assign(find(id), { body, edited: true }))),
    delete: ({ id }) => {
      for (const k of Object.keys(messages)) messages[k] = messages[k].filter((m) => m.id !== id);
      return null;
    },
    react: ({ id, emoji, on }) => {
      const m = find(id);
      m.reactions = m.reactions.filter((r) => !(r.emoji === emoji && r.mine));
      if (on) m.reactions.push({ emoji, mine: true });
      return structuredClone(setEmojis(m));
    },
    pin: ({ id, pinned }) => structuredClone(Object.assign(find(id), { pinned, pin_ts: Date.now() })),
    pinned: ({ contact }) =>
      structuredClone((messages[contact] || []).filter((m) => m.pinned).sort((a, b) => (b.pin_ts ?? 0) - (a.pin_ts ?? 0))),
    files: ({ contact, query, kind, before }) => {
      const q = query.trim().toLowerCase();
      let list = (messages[contact] || []).toReversed();
      if (before) list = list.slice(list.findIndex((m) => m.id === before) + 1);
      const files = [];
      for (const [i, m] of list.entries()) {
        for (const a of m.attachments || [])
          if (a.mime !== "image/gif" && (!kind || (kind === "file") === (a.kind === "file")) && (m.body + " " + a.name).toLowerCase().includes(q))
            files.push({ ...a, msg: m.id, ts: m.ts, from_me: m.from_me, from: m.from ?? null });
        if (files.length >= 60) return structuredClone({ files, next: i < list.length - 1 ? m.id : null });
      }
      return structuredClone({ files, next: null });
    },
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
      if (window.__mock.broken[cmd]) throw window.__mock.broken[cmd];
      return h(args);
    },
    convertFileSrc: (p) => p,
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };

  window.__mock = {
    calls,
    /** Set by tests/table.ts: gets what goes out in a game. */
    outside: null,
    /** Every message is cleared away. */
    forget: () => Object.keys(messages).forEach((k) => (messages[k] = [])),
    lastGame: () => Object.keys(gameMoves).at(-1),
    /** What `who` did in a game, at their computer. */
    fromOutside(who, contact, x) {
      if (x.type === "start") {
        const m = message(x.id, contact, false, x.text, { game: x.start });
        (messages[contact] ||= []).push(m);
        gameMoves[x.id] = [{ who, n: 0, data: x.start }];
        emit("ui-event", { type: "message", message: structuredClone(m) });
        emit("ui-event", { type: "arrived", contact });
      } else if (x.type === "move") addMove(x.id, x.move);
      else if (x.type === "say") {
        const m = message(hexId(), contact, false, x.text);
        (messages[contact] ||= []).push(m);
        emit("ui-event", { type: "message", message: structuredClone(m) });
        emit("ui-event", { type: "arrived", contact });
      }
      else emit("ui-event", { type: "play", game: x.id, from: who, data: x.data });
    },
    /** Emoji pictures being read now, and the most at once. */
    emojiLoads: 0,
    emojiLoadsMost: 0,
    /** A picture arrives from the other computer. */
    emojiArrives(hash, url) {
      emojiImages[hash] = url;
      emit("ui-event", { type: "emojis", picture: hash });
    },
    /** Vault items arrive from `contact` (with their line), or change. */
    vaultArrives(contact, items) {
      vault = [...items, ...vault];
      (vaultLines[contact] ||= []).push({ id: items[0].id, contact, ts: items[0].ts, mine: false, count: items.length });
      emit("ui-event", { type: "vault" });
    },
    /** A live folder of theirs shows up (with its line). */
    liveArrives(row) {
      live.push(row);
      (vaultLines[row.contact] ||= []).push({ id: row.id, contact: row.contact, ts: row.ts, mine: false, count: 0, folder: row.name });
      vaultChanged();
    },
    /** A disk filled up or has room again: mine or a contact's. */
    diskIs(now) {
      disk = { waiting: [], bytes: 0, full: [], ...now };
      emit("ui-event", { type: "disk", disk });
    },
    vaultUpdate(id, patch) {
      Object.assign(vault.find((i) => i.id === id), patch);
      emit("ui-event", { type: "vault" });
    },
    /** Links opened in the browser. */
    opened: [],
    /** Text each link preview was asked for. */
    previewAsked: [],
    /** Each GIF search's words. */
    gifQueries: [],
    /** Saved GIFs, by kind. */
    savedGifs,
    /** Byte length of each clip sent through voice_loopback. */
    loopbackBytes: [],
    /** What ptt_start answers next: "listening", "needs_permission" or "unsupported". */
    setPtt(status) {
      ptt = status;
    },
    /** Byte length of each batch of mic audio sent to the call. */
    callAudioBytes: [],
    /** Each video frame sent: { kind, key, size, at }. */
    videoSent: [],
    /** The link drops (or stops dropping) our video frames. */
    setVideoDrop(on) {
      videoAnswer = on ? "dropped" : "sent";
    },
    /** What video_send answers: "sent", "dropped" or "paused" (reconnecting). */
    setVideoAnswer(a) {
      videoAnswer = a;
    },
    /** Changes the call as the core would, and tells the page. */
    callEvent(patch) {
      Object.assign(call, patch);
      emitCall();
    },
    /** `from` calls this computer. */
    ring(from) {
      call = { ...IDLE_CALL, phase: "incoming", peer: from };
      emitCall();
    },
    /** The call ends without anyone here pressing anything. */
    endCall(outcome, kind, secs) {
      endCall(outcome, kind, secs);
    },
    /** A missed call from `from`: its line and an unread. */
    missed(from) {
      call = { ...IDLE_CALL, phase: "incoming", peer: from };
      endCall("missed", "missed");
      if (viewing !== from) setUnread(from, (unread[from] ?? 0) + 1);
    },
    /** Sends `n` frames of what the other person said to the page. */
    pushCallPcm(n) {
      for (let i = 0; i < n; i++)
        callbacks[listenChannel]?.({ message: new Int16Array(960).fill(1000).buffer, index: pcmIndex++ });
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
    /** What each command says instead of working. */
    broken: cfg.broken || {},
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
    receive(contact, body, attachments = [], preview = null) {
      const m = {
        id: hexId(), contact, from_me: false, ts: Date.now(), body, reply_to: null,
        edited: false, pinned: false, status: "received", reactions: [], attachments,
      };
      m.preview = keepCard(m.id, preview);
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
