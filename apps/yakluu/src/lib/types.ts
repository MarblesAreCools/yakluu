export type ConnState = "offline" | "connecting" | "direct" | "relay";
export type Status = "sending" | "waiting" | "delivered" | "received";

export interface Me {
  /** My public key (an older computer doesn't say). */
  key?: string;
  code: string;
  name: string;
  avatar_b64: string | null;
}

export interface ContactView {
  key: string;
  code: string;
  name: string;
  avatar_b64: string | null;
  state: ConnState;
  safety_number: string;
  kept: number;
  unread: number;
}

/** Someone in a group. */
export interface PersonView {
  key: string;
  name: string;
  avatar_b64: string | null;
  state: ConnState;
  me: boolean;
  owner: boolean;
  /** For adding them as a contact, unless they are one. */
  code: string | null;
}

export interface GroupView {
  id: string;
  name: string;
  members: PersonView[];
  /** People who left, for the names on their messages. */
  past: PersonView[];
  /** I made it, so I decide who's in. */
  mine: boolean;
  /** False once I left or was taken out. */
  active: boolean;
  kept: number;
  unread: number;
}

/** A chat in the list: with a contact, or a group. */
export interface ChatItem {
  key: string;
  name: string;
  contact?: ContactView;
  group?: GroupView;
}

export interface Reaction {
  emoji: string;
  mine: boolean;
  /** In a group, whose it is, if not mine. */
  who?: string | null;
}

export type AttKind = "image" | "video" | "file";
/** Where a file's bytes are: sent from here, on the way, here, or given up on. */
export type AttState = "local" | "fetching" | "done" | "failed";

/** A file on a message. Its thumbnail and bytes are fetched separately. */
export interface AttachmentView {
  id: string;
  name: string;
  mime: string;
  size: number;
  kind: AttKind;
  state: AttState;
  has_thumb: boolean;
  width: number | null;
  height: number | null;
  duration_ms: number | null;
}

/** A file in a chat's list of files. */
export interface FileView extends AttachmentView {
  msg: string;
  ts: number;
  from_me: boolean;
  /** In a group, who sent it, if not me. */
  from: string | null;
}

export interface FilePage {
  files: FileView[];
  /** Ask with this for the ones before these. */
  next: string | null;
}

/** A file waiting in the composer. */
export interface Staged {
  id: string;
  name: string;
  mime: string;
  size: number;
  kind: AttKind;
}

export interface MessageView {
  id: string;
  contact: string;
  from_me: boolean;
  ts: number;
  body: string;
  reply_to: string | null;
  edited: boolean;
  pinned: boolean;
  status: Status;
  reactions: Reaction[];
  attachments: AttachmentView[];
  /** The card under a message with a link (made by the sender's computer). */
  preview?: LinkPreviewView | null;
  /** The pictures behind the `:name:`s in the text and the reactions. */
  emojis?: EmojiRef[];
  /** In a group, who wrote it, if not me. */
  from?: string | null;
  /** In a group, who hasn't got this message of mine yet. */
  waiting_for?: string[];
  /** It's a game: how it began (a Start in games/engine.ts, as JSON). */
  game?: string | null;
}

/** A move in a game, by the public key `who`. Number 0 began it. */
export interface MoveView {
  who: string;
  n: number;
  data: string;
}

/** A game in a chat, and how many moves were made in it. */
export interface GameItem {
  id: string;
  start: string;
  moves: number;
}

/** A custom emoji: its name, and its picture's hash. */
export interface EmojiRef {
  name: string;
  hash: string;
}

/** One a chat offers: mine or the other person's. */
export interface CustomEmoji extends EmojiRef {
  mine: boolean;
}

export interface LinkPreviewView {
  url: string;
  title: string;
  description: string;
  site: string;
  /** A data URL: only for a card being written (a sent card's picture is read with previewImage). */
  image: string | null;
  has_image: boolean;
  width: number | null;
  height: number | null;
}

/** Link previews and GIF search: what's on, and whether GIF search exists in this build. */
export interface ExtrasSettings {
  link_previews: boolean;
  gif_search: boolean;
  gif_available: boolean;
}

export interface GifResult {
  id: string;
  title: string;
  /** A data URL of the small animated version. */
  thumb: string;
  width: number;
  height: number;
}

export interface GifPage {
  results: GifResult[];
  next: string | null;
}

export type GifKind = "favorite" | "upload";

export interface SavedGif {
  id: string;
  name: string;
  width: number | null;
  height: number | null;
}

export interface InitialState {
  me: Me | null;
  contacts: ContactView[];
  /** Missing from a computer app older than groups. */
  groups?: GroupView[];
  first_run: boolean;
  warning: string | null;
  startup_error: string | null;
}

export type UiEvent =
  | { type: "message"; message: MessageView }
  | { type: "arrived"; contact: string; id: string }
  | { type: "message_removed"; contact: string; id: string }
  | { type: "contact"; contact: ContactView }
  | { type: "group"; group: GroupView }
  | { type: "group_gone"; id: string }
  | { type: "connection"; contact: string; state: ConnState }
  | { type: "unread"; contact: string; count: number }
  | { type: "devices" }
  /** `picture`: only that one arrived; without it, a list changed. */
  | { type: "emojis"; picture?: string | null }
  | { type: "vault" }
  | { type: "move"; game: string; move: MoveView }
  | { type: "play"; game: string; from: string; data: string }
  | { type: "disk"; disk: DiskView }
  | { type: "vault_progress"; id: string; done: number; total: number }
  | { type: "progress"; contact: string; msg: string; att: string; done: number; total: number }
  | { type: "call"; call: CallView }
  | { type: "call_line"; line: CallLineView }
  | { type: "call_ended"; contact: string; outcome: CallOutcome }
  | { type: "video_keyframe"; kind: VideoKind };

/** Full disks. `waiting`: files there's no room for here; `full`: contacts who have no room for mine. */
export interface DiskView {
  waiting: string[];
  bytes: number;
  full: string[];
}

/** A file in the vault. `mine`: I added it for `contact`; else they added it for me. */
export interface VaultItem {
  id: string;
  contact: string;
  folder: string;
  name: string;
  size: number;
  /** When it was added here. */
  ts: number;
  note: string;
  mine: boolean;
  /** `waiting`: too big to come by itself, so it waits for a Download press. */
  state: "local" | "waiting" | "fetching" | "done" | "failed";
  delivered: boolean;
  /** They took it off their list; my copy stays. */
  gone: boolean;
  /** Theirs, and new since the page was last looked at. */
  fresh: boolean;
  /** The live folder it's in. */
  live?: string | null;
}

/** A folder that stays the same on two computers. `mine`: I share it with `contact`; else they do with me. */
export interface LiveFolder {
  id: string;
  contact: string;
  mine: boolean;
  name: string;
  /** The one it's shared with may change it. */
  can_edit: boolean;
  /** Where it is on this computer. Theirs is nowhere until I keep it. */
  root: string | null;
  ts: number;
  fresh: boolean;
  problem: string | null;
  /** Files in it that can't be shared. */
  left_out: string[];
  /** Changes of theirs that aren't on this disk yet. */
  waiting: number;
  /** Vault items for it that only come if they're asked for. */
  stuck: string[];
  /** I may edit now, but what I did before that is still only mine. */
  held: boolean;
  /** They stopped sharing it, and I still have the folder. */
  ended: boolean;
}

/** "Sofía added 3 files", for the chat. */
export interface VaultLine {
  id: string;
  contact: string;
  ts: number;
  mine: boolean;
  count: number;
  /** Not files: a live folder with this name was shared. */
  folder?: string | null;
}

export type VideoKind = "screen" | "camera";
export type ScreenQuality = "1080p60" | "720p30";

export type CallPhase = "idle" | "outgoing" | "incoming" | "active" | "reconnecting";

/** The one call (or none), as the core sees it. */
export interface CallView {
  phase: CallPhase;
  peer: string | null;
  /** When it was answered (ms since 1970). */
  started_at: number | null;
  muted: boolean;
  deafened: boolean;
  peer_muted: boolean;
  peer_deafened: boolean;
  peer_talking: boolean;
  /** "unknown" until the call's connection is known; "mixed" while it moves between paths. */
  path: "direct" | "relay" | "mixed" | "unknown";
  /** We're sending this kind of video. */
  screen: boolean;
  camera: boolean;
  /** The other person is sending this kind of video, in this codec. */
  peer_screen: string | null;
  peer_camera: string | null;
}

export type CallOutcome = "completed" | "lost" | "missed" | "refused" | "no_answer" | "declined" | "cancelled" | "busy";

export type CallLineKind = "call" | "missed" | "refused" | "no_answer" | "declined" | "cancelled";

/** A call's line in a chat (kept on this computer only). */
export interface CallLineView {
  id: string;
  contact: string;
  ts: number;
  kind: CallLineKind;
  secs: number;
}

/** A pairing offer for a phone: the code in the QR, valid until `expires_at` (Unix ms). */
export interface PairOffer {
  code: string;
  qr_svg: string;
  expires_at: number;
  /** This computer's short ID, as the phone shows it before pairing. */
  computer_id: string;
}

/** A paired phone. */
export interface DeviceView {
  key: string;
  name: string;
  added_at: number;
  online: boolean;
}

/** The phone's link to its computer. */
export type RemoteState =
  | { state: "connecting" }
  | { state: "online" }
  | { state: "offline"; since_ms: number }
  | { state: "waiting"; reason: string }
  | { state: "refused"; reason: string };

/** Settings → Voice, as the computer stores them. */
export type VoiceSettings = {
  mode: "open" | "ptt";
  /** A page key code (`KeyV`) or `MouseMiddle` / `MouseBack` / `MouseForward`. */
  ptt_key: string | null;
  /** Device ids; null is the system default. */
  mic: string | null;
  speaker: string | null;
  screen_quality: ScreenQuality;
};
