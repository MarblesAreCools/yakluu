//! Systems without push-to-talk.

use super::keys::Want;
use super::ListenError;

pub struct Listener;

pub fn listen(_want: Want, _on_change: Box<dyn Fn(bool) + Send>) -> Result<Listener, ListenError> {
    Err(ListenError::Unsupported)
}
