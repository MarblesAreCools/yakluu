/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** "web" for the phone app; unset for the desktop app. */
  readonly VITE_TARGET?: string;
}
