// Typed wrappers around the Rust commands. Errors arrive as plain strings.
import { Channel } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isWeb, transport, type InvokeArgs } from "./transport";
import type { DiskView, CallLineView, CallView, ContactView, CustomEmoji, DeviceView, EmojiRef, ExtrasSettings, FilePage, GameItem, GifKind, GifPage, GroupView, InitialState, LinkPreviewView, LiveFolder, Me, MessageView, MoveView, PairOffer, SavedGif, Staged, UiEvent, VaultItem, VaultLine, VideoKind, VoiceSettings } from "./types";

/** What became of a video frame: on its way, dropped (the link is behind), paused (reconnecting), or not wanted (no call or that kind is off). */
export type VideoSent = "sent" | "dropped" | "paused" | "off";

const invoke = <T>(cmd: string, args?: InvokeArgs) => transport.invoke<T>(cmd, args);

export const api = {
  getState: () => invoke<InitialState>("get_state"),
  addContact: (code: string, nickname: string | null) =>
    invoke<{ safety_number: string; contact: ContactView }>("add_contact", { code, nickname }),
  // Groups (made and changed on the computer only).
  groupCreate: (name: string, members: string[]) => invoke<GroupView>("group_create", { name, members }),
  groupRename: (id: string, name: string) => invoke<GroupView>("group_rename", { id, name }),
  groupAdd: (id: string, members: string[]) => invoke<GroupView>("group_add", { id, members }),
  groupRemove: (id: string, member: string) => invoke<GroupView>("group_remove", { id, member }),
  groupLeave: (id: string) => invoke<GroupView>("group_leave", { id }),
  /** Deletes a group I'm no longer in, with its messages, from this computer. */
  groupHide: (id: string) => invoke<null>("group_hide", { id }),
  messages: (contact: string, before: string | null = null) =>
    invoke<MessageView[]>("messages", { contact, before }),
  /** Photos, videos and files, newest first; "media" is only photos and videos, "file" the rest. */
  files: (contact: string, query: string, kind: "media" | "file" | null, before: string | null) =>
    invoke<FilePage>("files", { contact, query, kind, before }),
  /** `preview`: the address of a link preview fetched for this text, to send with it. */
  send: (contact: string, body: string, replyTo: string | null, attachments: string[] = [], preview: string | null = null) =>
    invoke<MessageView>("send", preview ? { contact, body, replyTo, attachments, preview } : { contact, body, replyTo, attachments }),
  previewImage: (msg: string) => invoke<string>("preview_image", { msg }),
  linkPreview: (text: string) => invoke<LinkPreviewView | null>("link_preview", { text }),
  extrasSettings: () => invoke<ExtrasSettings>("extras_settings"),
  setExtrasSetting: (name: "link_previews" | "gif_search", on: boolean) => invoke<null>("set_extras_setting", { name, on }),
  gifSearch: (query: string, pos: string | null = null) => invoke<GifPage>("gif_search", { query, pos }),
  gifPick: (id: string) => invoke<Staged>("gif_pick", { id }),
  gifFavoriteHit: (id: string) => invoke<SavedGif>("gif_favorite_hit", { id }),
  gifFavoriteAtt: (msg: string, att: string) => invoke<SavedGif>("gif_favorite_att", { msg, att }),
  gifUpload: (paths: string[]) => invoke<SavedGif[]>("gif_upload", { paths }),
  gifSaved: (kind: GifKind) => invoke<SavedGif[]>("gif_saved", { kind }),
  gifRemove: (id: string) => invoke<null>("gif_remove", { id }),
  gifSendSaved: (id: string) => invoke<Staged>("gif_send_saved", { id }),
  // Custom emoji.
  customEmojis: (contact: string) => invoke<CustomEmoji[]>("custom_emojis", { contact }),
  /** The picture as a data URL, or null while it isn't on this computer. */
  emojiImage: (hash: string) => invoke<string | null>("emoji_image", { hash }),
  myEmojis: () => invoke<EmojiRef[]>("my_emojis"),
  emojiAdd: (paths: string[]) => invoke<EmojiRef[]>("emoji_add", { paths }),
  emojiRename: (name: string, to: string) => invoke<null>("emoji_rename", { name, to }),
  emojiRemove: (name: string) => invoke<null>("emoji_remove", { name }),
  // The vault (desktop only, except the lines).
  vaultList: () => invoke<VaultItem[]>("vault_list"),
  vaultLines: (contact: string) => invoke<VaultLine[]>("vault_lines", { contact }),
  /** Everything added up to `ts` has been looked at. */
  vaultSeen: (ts: number) => invoke<null>("vault_seen", { ts }),
  vaultAdd: (contact: string, paths: string[], folder: string, note: string) =>
    invoke<{ added: number; skipped: number }>("vault_add", { contact, paths, folder, note }),
  vaultRemove: (ids: string[]) => invoke<null>("vault_remove", { ids }),
  diskStatus: () => invoke<DiskView>("disk_status"),
  /** Looks again whether there's room for what waits. */
  diskRetry: () => invoke<null>("disk_retry"),
  vaultDownload: (id: string) => invoke<null>("vault_download", { id }),
  /** Saves to Downloads (or, with `pick`, asks where). `base`: the folder these make up. False if cancelled. */
  vaultSave: (ids: string[], base: string | null, pick: boolean) => invoke<boolean>("vault_save", { ids, base, pick }),
  // Live folders (desktop only).
  liveList: () => invoke<LiveFolder[]>("live_list"),
  /** `people`: each contact, and whether they may change it. */
  liveShare: (path: string, people: [string, boolean][]) => invoke<null>("live_share", { path, people }),
  liveEdit: (id: string, canEdit: boolean) => invoke<null>("live_edit", { id, canEdit }),
  /** Makes a folder in `parent` that follows theirs. */
  liveKeep: (id: string, parent: string) => invoke<null>("live_keep", { id, parent }),
  liveStop: (id: string) => invoke<null>("live_stop", { id }),
  /** What I changed while I could only view goes to them after all. */
  liveRelease: (id: string) => invoke<null>("live_release", { id }),
  liveOpen: (id: string) => invoke<null>("live_open", { id }),
  // Games. `text`: what an app that doesn't know them shows.
  gameStart: (contact: string, text: string, start: string) => invoke<MessageView>("game_start", { contact, text, start }),
  /** `n` must be my next one, or it's refused. */
  gameMove: (id: string, n: number, data: string) => invoke<null>("game_move", { id, n, data }),
  gameMoves: (id: string) => invoke<MoveView[]>("game_moves", { id }),
  gameList: (contact: string) => invoke<GameItem[]>("game_list", { contact }),
  /** A note to whoever is here now. It isn't kept. */
  gamePlay: (id: string, data: string) => invoke<null>("game_play", { id, data }),
  // Attachments.
  attachPaths: (paths: string[]) => invoke<Staged[]>("attach_paths", { paths }),
  uploadBegin: (name: string, size: number) => invoke<string>("upload_begin", { name, size }),
  uploadChunk: (id: string, offset: number, dataB64: string) =>
    invoke<null>("upload_chunk", { id, offset, dataB64 }),
  uploadFinish: (id: string) => invoke<Staged>("upload_finish", { id }),
  setPoster: (id: string, thumbB64: string, width: number, height: number, durationMs: number | null) =>
    invoke<null>("set_poster", { id, thumbB64, width, height, durationMs }),
  discardStaged: (id: string) => invoke<null>("discard_staged", { id }),
  /** Desktop: asks where, then saves a copy. False if cancelled. */
  saveAttachment: (msg: string, att: string) => invoke<boolean>("save_attachment", { msg, att }),
  retryAttachment: (msg: string, att: string) => invoke<null>("retry_attachment", { msg, att }),
  /** Phone: up to 512 KiB of an attachment (or its thumbnail), as base64. */
  mediaRead: (msg: string, att: string, offset: number, len: number, thumb: boolean) =>
    invoke<string>("media_read", { msg, att, offset, len, thumb }),
  edit: (id: string, body: string) => invoke<MessageView>("edit", { id, body }),
  delete: (id: string) => invoke<null>("delete", { id }),
  react: (id: string, emoji: string, on: boolean) =>
    invoke<MessageView>("react", { id, emoji, on }),
  pin: (id: string, pinned: boolean) => invoke<MessageView>("pin", { id, pinned }),
  setProfile: (name: string, avatarB64: string | null) =>
    invoke<Me>("set_profile", { name, avatarB64 }),
  dismissFirstRun: () => (isWeb ? Promise.resolve(null) : invoke<null>("dismiss_first_run")),
  pinned: (contact: string) => invoke<MessageView[]>("pinned", { contact }),
  markRead: (contact: string) => invoke<null>("mark_read", { contact }),
  setViewing: (contact: string | null) => invoke<null>("set_viewing", { contact }),
  setBadge: (count: number) => (isWeb ? webBadge(count) : invoke<null>("set_badge", { count })),
  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (on: boolean) => invoke<boolean>("set_autostart", { on }),
  onUiEvent: (cb: (ev: UiEvent) => void) => transport.listen(cb),
  // Updates (desktop only): checked and installed only when asked.
  appVersion: () => invoke<string>("app_version"),
  /** The newer version, or null when this is the latest. */
  checkUpdate: () => invoke<string | null>("check_update"),
  /** Downloads and installs the update found by the last check, then restarts. */
  installUpdate: () => invoke<null>("install_update"),
  /** Whether an update is being installed right now. */
  updateInstalling: () => invoke<boolean>("update_installing"),
  onUpdateProgress: (cb: (p: { done: number; total: number | null }) => void) =>
    listen<{ done: number; total: number | null }>("update-progress", (e) => cb(e.payload)),
  // Voice (desktop only).
  getVoiceSettings: () => invoke<VoiceSettings>("get_voice_settings"),
  setVoiceSettings: (settings: VoiceSettings) => invoke<VoiceSettings>("set_voice_settings", { settings }),
  /** Sends a clip through Opus and back: how the other person would hear it. */
  voiceLoopback: async (pcm: Int16Array) => {
    const out = await invoke<ArrayBuffer>("voice_loopback", new Uint8Array(pcm.buffer, pcm.byteOffset, pcm.byteLength));
    return new Int16Array(out);
  },
  /** "macos", "windows" or "linux". */
  osName: () => invoke<string>("os_name"),
  openPrivacy: (kind: "microphone" | "input_monitoring") => invoke<null>("open_privacy", { kind }),
  /** Starts listening for the push-to-talk key everywhere (replacing any earlier listener). */
  pttStart: (key: string) => invoke<"listening" | "needs_permission" | "unsupported">("ptt_start", { key }),
  pttStop: () => invoke<null>("ptt_stop"),
  onPttState: (cb: (down: boolean) => void) => listen<{ down: boolean }>("ptt-state", (e) => cb(e.payload.down)),
  // Calls (desktop only, except the lines).
  callStart: (contact: string) => invoke<null>("call_start", { contact }),
  callAccept: () => invoke<null>("call_accept"),
  callDecline: () => invoke<null>("call_decline"),
  callLeave: () => invoke<null>("call_leave"),
  callMute: (on: boolean) => invoke<null>("call_mute", { on }),
  callDeafen: (on: boolean) => invoke<null>("call_deafen", { on }),
  callState: () => invoke<CallView>("call_state"),
  /** Whole 20 ms frames of the mic, as 16-bit little-endian samples. */
  callAudio: (bytes: Uint8Array) => invoke<null>("call_audio", bytes),
  /** What the other person says, one 20 ms frame at a time, until the next callListen. */
  callListen: async (cb: (pcm: Int16Array) => void) => {
    const channel = new Channel<ArrayBuffer>();
    channel.onmessage = (buf) => cb(new Int16Array(buf));
    await invoke<null>("call_listen", { channel });
    return channel;
  },
  callLines: (contact: string) => invoke<CallLineView[]>("call_lines", { contact }),
  /** Starts (codec) or stops (null) sending screen or camera video in the call. */
  videoSet: (kind: VideoKind, codec: string | null) => invoke<null>("video_set", { kind, codec }),
  /** Mac: whether YaKluu may record the screen (null elsewhere). */
  screenCaptureAllowed: () => invoke<boolean | null>("screen_capture_allowed"),
  /** One encoded frame: [1 kind][1 key][8 ts_us LE][payload]. */
  videoSend: (bytes: Uint8Array) => invoke<VideoSent>("video_send", bytes),
  /** The other person's frames, in order, in videoSend's layout, until the next videoListen. */
  videoListen: async (cb: (frame: ArrayBuffer) => void) => {
    const channel = new Channel<ArrayBuffer>();
    channel.onmessage = cb;
    await invoke<null>("video_listen", { channel });
    return channel;
  },
  /** The push-to-talk key couldn't be watched during a call, so the mic stays off. */
  onCallPttProblem: (cb: () => void) => listen("call-ptt-problem", () => cb()),
  // Phones (desktop only).
  pairStart: () => invoke<PairOffer>("pair_start"),
  pairCancel: () => invoke<null>("pair_cancel"),
  devices: () => invoke<DeviceView[]>("devices"),
  removeDevice: (key: string) => invoke<null>("remove_device", { key }),
  getKeepAwake: () => invoke<boolean>("get_keep_awake"),
  setKeepAwake: (on: boolean) => invoke<boolean>("set_keep_awake", { on }),
  // Phone only: where this computer sends notifications (null stops them).
  pushSubscribe: (subscription: unknown) => invoke<null>("push_subscribe", { subscription }),
};

/** The home-screen icon's badge (Badging API), where the browser has it. */
async function webBadge(count: number): Promise<null> {
  const nav = navigator as Navigator & { setAppBadge?: (n: number) => Promise<void>; clearAppBadge?: () => Promise<void> };
  if (count > 0) await nav.setAppBadge?.(count);
  else await nav.clearAppBadge?.();
  return null;
}

export const PAGE = 50;
export const RETAIN = 1000;

/** Turns whatever a command threw into text for the user. */
export function errText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return "Something went wrong.";
}
