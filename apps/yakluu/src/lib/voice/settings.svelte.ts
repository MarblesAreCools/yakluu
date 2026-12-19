// Settings → Voice choices, kept on the computer.
import { api } from "../api";
import type { VoiceSettings } from "../types";

export const voice = $state({
  loaded: false,
  settings: { mode: "open", ptt_key: null, mic: null, speaker: null, screen_quality: "1080p60" } as VoiceSettings,
  os: "",
});

export async function loadVoice(): Promise<void> {
  const [settings, os] = await Promise.all([api.getVoiceSettings(), api.osName()]);
  voice.settings = settings;
  voice.os = os;
  voice.loaded = true;
}

export async function saveVoice(patch: Partial<VoiceSettings>): Promise<void> {
  voice.settings = await api.setVoiceSettings({ ...voice.settings, ...patch });
}
