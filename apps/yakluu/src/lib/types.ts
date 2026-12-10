export type ConnState = "offline" | "connecting" | "direct" | "relay";
export type Status = "sending" | "waiting" | "delivered" | "received";

export interface Me {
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

export interface Reaction {
  emoji: string;
  mine: boolean;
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
}

export interface InitialState {
  me: Me | null;
  contacts: ContactView[];
  first_run: boolean;
  warning: string | null;
  startup_error: string | null;
}

export type UiEvent =
  | { type: "message"; message: MessageView }
  | { type: "arrived"; contact: string; id: string }
  | { type: "message_removed"; contact: string; id: string }
  | { type: "contact"; contact: ContactView }
  | { type: "connection"; contact: string; state: ConnState }
  | { type: "unread"; contact: string; count: number }
  | { type: "devices" };
