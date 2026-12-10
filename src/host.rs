//! Side effects produced by menu actions.
//!
//! The engine never owns an inventory, a command dispatcher or a sound registry. It resolves
//! placeholders and parses amounts, then hands fully-resolved effects to this host interface.

use crate::PlayerRef;
use crate::action::ActionSpec;

/// Adapter implemented by the server: inventory display, command dispatch, chat and sound.
///
/// [`Self::open_menu`] is the recursion seam: the host should call back into
/// [`crate::engine::MenuEngine::open`] and display the returned menu. The engine only validates
/// that the target menu exists before asking.
pub trait MenuHost {
    fn message(&mut self, viewer: &PlayerRef, text: &str);
    fn player_command(&mut self, viewer: &PlayerRef, command: &str);
    fn console_command(&mut self, command: &str);
    fn open_menu(&mut self, viewer: &PlayerRef, menu: &str) -> Result<(), String>;
    fn close_menu(&mut self, viewer: &PlayerRef);
    fn play_sound(&mut self, viewer: &PlayerRef, sound: &str, volume: f32, pitch: f32);
    fn refresh_menu(&mut self, viewer: &PlayerRef);

    /// Run `action` after `delay_ticks`. The host scheduler owns the clock and should call
    /// [`crate::engine::MenuEngine::execute_action`] when the delay elapses.
    fn schedule_delayed(&mut self, viewer: &PlayerRef, delay_ticks: u64, action: &ActionSpec);
}
