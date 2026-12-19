//! Settings for the features that reach out to the web: link previews and GIF search.

use serde::Serialize;
use yakluu_core::Store;

pub const LINK_PREVIEWS: &str = "link_previews";
pub const GIF_SEARCH: &str = "gif_search";

/// The GIF service's app key, built in from `YAKLUU_GIF_KEY` (none in local builds).
pub fn built_in_gif_key() -> Option<String> {
    option_env!("YAKLUU_GIF_KEY")
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(str::to_string)
}

/// On unless turned off.
pub fn is_on(store: &Store, name: &str) -> bool {
    store.setting(name).ok().flatten().as_deref() != Some("off")
}

pub fn set(store: &Store, name: &str, on: bool) -> Result<(), String> {
    if ![LINK_PREVIEWS, GIF_SEARCH].contains(&name) {
        return Err("Unknown setting.".into());
    }
    store
        .set_setting(name, if on { "on" } else { "off" })
        .map_err(|e| e.to_string())
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ExtrasSettings {
    pub link_previews: bool,
    pub gif_search: bool,
    /// False when this version has no GIF key (search can't work at all).
    pub gif_available: bool,
}
