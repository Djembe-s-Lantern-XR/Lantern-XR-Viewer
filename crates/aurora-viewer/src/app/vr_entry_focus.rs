//! A compositor focus transition is not a Windows keyboard grant.
//! Run this only at a ready, focused world handoff, never on every frame.
#[derive(Default)]
pub(super) struct EntryFocus {
    attempted: Option<u64>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(super) enum Action {
    Keep,
    Request,
    Shortcut,
}

impl EntryFocus {
    pub(super) fn handoff(&mut self, epoch: u64, external_owner: bool, keyboard_here: bool, can_activate: bool) -> Action {
        let first = self.attempted.replace(epoch) != Some(epoch);
        if external_owner || keyboard_here {
            Action::Keep
        } else if first && can_activate {
            Action::Request
        } else {
            // Returning from the system UI, dismissing a modal or looking
            // away from the headset must not repeatedly claim the desktop.
            Action::Shortcut
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Action::*, EntryFocus};

    #[test]
    fn vr_focus_requests_once_per_session_and_only_arms_on_refocus() {
        let mut focus = EntryFocus::default();
        assert_eq!(focus.handoff(1, false, false, true), Request);
        assert_eq!(focus.handoff(1, false, false, true), Shortcut);
        assert_eq!(focus.handoff(1, false, true, true), Keep);
        assert_eq!(focus.handoff(1, false, false, true), Shortcut);
        assert_eq!(focus.handoff(2, false, false, true), Request);
    }

    #[test]
    fn vr_focus_respects_the_initial_owner_even_after_focus_changes() {
        for (app, here, visible, expected) in [
            (true, false, true, Keep),
            (false, true, true, Keep),
            (false, false, false, Shortcut),
        ] {
            let mut focus = EntryFocus::default();
            assert_eq!(focus.handoff(8, app, here, visible), expected);
            assert_eq!(focus.handoff(8, false, false, true), Shortcut);
        }
    }
}
