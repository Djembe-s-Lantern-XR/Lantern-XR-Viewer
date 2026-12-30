//! Capture diagnostics never grant access. Only an explicitly selected target
//! passing the original preflight can start a worker or accept input.
use super::{Action, Manager, Slot, VrWindowId};
use aurora_i18n::tr;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Status {
    User,
    Hidden,
    Minimized,
    Desktop,
    Missing,
    Restricted,
    Failed,
    Stale,
    Input,
    #[default]
    Waiting,
    Live,
}

impl Status {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::User => tr!("xr-cap-user"),
            Self::Hidden => tr!("xr-cap-hidden"),
            Self::Minimized => tr!("xr-cap-mini"),
            Self::Desktop => tr!("xr-cap-desktop"),
            Self::Missing => tr!("xr-cap-missing"),
            Self::Restricted => tr!("xr-cap-private"),
            Self::Failed => tr!("xr-cap-failed"),
            Self::Stale => tr!("xr-cap-stale"),
            Self::Waiting => tr!("xr-cap-wait"),
            Self::Input => tr!("xr-cap-input"),
            Self::Live => "",
        }
    }
}

impl Slot {
    pub(super) fn status(&self, paused: bool) -> Status {
        if paused {
            return Status::User;
        }
        if self.hidden {
            return Status::Hidden;
        }
        if self.worker.is_none() {
            return self.reason;
        }
        if let Some(t) = self.meter.last {
            if t.elapsed() > Duration::from_secs(5) {
                Status::Stale
            } else {
                Status::Live
            }
        } else if self.meter.first.is_some_and(|t| t.elapsed() > Duration::from_secs(8)) {
            Status::Stale
        } else {
            Status::Waiting
        }
    }
    pub(super) fn check_source(&mut self, now: Instant) {
        if self.target.monitor.is_some() || self.checked.is_some_and(|t| now.duration_since(t) < Duration::from_millis(800)) {
            return;
        }
        self.checked = Some(now);
        if let Some(reason) = self.target.blocked() {
            if self.worker.is_some() || self.down {
                self.pause()
            }
            self.reason = reason;
            self.retry = Some(now + Duration::from_millis(800));
        } else if self.worker.is_none() && !matches!(self.reason, Status::Waiting | Status::Failed) {
            self.retry = None;
            self.reason = Status::Waiting;
        }
    }
}

pub(super) fn actions(ui: &mut egui::Ui, id: VrWindowId, action: &mut Option<Action>, can_change: bool) {
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr!("xr-cap-resume")).clicked() {
            *action = Some(Action::Resume(id))
        }
        if ui.button(tr!("ui-xr-restart")).clicked() {
            *action = Some(Action::Restart(id))
        }
        if can_change {
            if ui.button(tr!("lx-reconnect")).clicked() {
                *action = Some(Action::Pick(id, false))
            }
            if ui.button(tr!("xr-cap-change")).clicked() {
                *action = Some(Action::Pick(id, true))
            }
        }
    });
}

impl Manager {
    pub(super) fn picker(&mut self, id: VrWindowId, ui: &mut egui::Ui, action: &mut Option<Action>) -> bool {
        let Some((target, change)) = self.picking else { return false };
        if id != target {
            return false;
        }
        let Some(slot) = self.slots.get(&id) else {
            self.picking = None;
            return false;
        };
        ui.heading(if change { tr!("xr-cap-change") } else { tr!("lx-reconnect") });
        if ui.button(tr!("common-cancel")).clicked() {
            self.picking = None;
            return true;
        }
        if ui.button(tr!("ui-xr-refresh")).clicked() {
            *action = Some(Action::Pick(id, change))
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for w in &self.choices {
                if !change && (w.class != slot.target.class || !w.exe.eq_ignore_ascii_case(&slot.target.exe)) {
                    continue;
                }
                if self.slots.iter().any(|(other, s)| *other != id && s.target.hwnd == w.hwnd) {
                    continue;
                }
                if ui.button(format!("{} · {}", w.name, w.title)).clicked() {
                    *action = Some(Action::Replace(id, w.clone()))
                }
            }
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vr108_status_preserves_pause_and_distinguishes_desktop() {
        let w = super::super::win::fixture("Example", 42, "Fixture");
        let mut s = Slot::new(w, super::super::Settings::new(42));
        assert_eq!(s.status(false), Status::Waiting);
        s.reason = Status::Desktop;
        assert_eq!(s.status(false), Status::Desktop);
        assert_eq!(s.status(true), Status::User);
        s.hidden = true;
        assert_eq!(s.status(false), Status::Hidden);
        assert_ne!(Status::Desktop.label(), Status::Failed.label());
    }
}
