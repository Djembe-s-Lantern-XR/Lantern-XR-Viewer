//! Spatial presentation policy. Never consumes, answers or reschedules a grid request.
use super::{MANAGER, PROMPTS, State, Status, Visibility, World, spatial};
use crate::world::notifications::{Data, Kind, Notification};
use aurora_i18n::tr;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Serialize, Deserialize, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Category {
    Direct,
    Group,
    Notice,
    Chat,
    Offer,
    Request,
    Inventory,
    Friend,
    Invite,
    Script,
    Text,
    Hud,
    Permission,
    Presence,
    Payment,
    Info,
    Critical,
    Other,
}
use Category::*;
fn categories() -> [(Category, &'static str); 18] {
    [
        (Direct, tr!("lx-stage-im")),
        (Group, tr!("lx-stage-group")),
        (Notice, tr!("lx-stage-notice")),
        (Chat, tr!("common-nearby-chat")),
        (Offer, tr!("lx-stage-tp")),
        (Request, tr!("lx-stage-request")),
        (Inventory, tr!("lx-stage-items")),
        (Friend, tr!("lx-stage-friend")),
        (Invite, tr!("lx-stage-invite")),
        (Script, tr!("ui-options-script-dialogs")),
        (Text, tr!("lx-stage-text")),
        (Hud, tr!("lx-stage-hud")),
        (Permission, tr!("common-rights")),
        (Presence, tr!("lx-stage-presence")),
        (Payment, tr!("lx-stage-pay")),
        (Info, tr!("lx-stage-info")),
        (Critical, tr!("lx-stage-alert")),
        (Other, tr!("inventory-kind-other")),
    ]
}
#[derive(Serialize, Deserialize, Copy, Clone, PartialEq, Eq, Debug)]
enum Policy {
    Allow,
    Badge,
    Silent,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub(super) struct Options {
    pub button: bool,
    pub active: bool,
    pub restart: bool,
    pub resume: bool,
    summary: bool,
    quiet: bool,
    no_buzz: bool,
    rules: BTreeMap<Category, Policy>,
    priority: bool,
    friends: bool,
    crew: bool,
    ids: String,
    team: String,
    info: bool,
    badge_only: bool,
    sound: bool,
    haptics: bool,
    preview: bool,
    seconds: f32,
    keep: bool,
    scale: f32,
    opacity: f32,
    #[serde(skip)]
    pub place: Option<bool>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            button: false,
            active: false,
            restart: false,
            resume: true,
            summary: true,
            quiet: true,
            no_buzz: true,
            rules: BTreeMap::new(),
            priority: true,
            friends: false,
            crew: false,
            ids: String::new(),
            team: String::new(),
            info: false,
            badge_only: false,
            sound: true,
            haptics: false,
            preview: false,
            seconds: 4.,
            keep: true,
            scale: 1.,
            opacity: 1.,
            place: None,
        }
    }
}
fn includes(list: &str, key: Uuid) -> bool {
    !key.is_nil()
        && list
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .any(|x| Uuid::parse_str(x) == Ok(key))
}
#[derive(Default)]
struct Source {
    resident: Uuid,
    group: Uuid,
    object: Uuid,
    item: Uuid,
    friend: bool,
}
fn classify(n: &Notification, w: &World, huds: &super::dashboard::Runtime) -> (Category, Source) {
    let mut s = Source::default();
    let mut object = Uuid::nil();
    let mut cat = match &n.data {
        Data::Lure { from, .. } => {
            s.resident = *from;
            Offer
        }
        Data::TeleportRequest { from, .. } => {
            s.resident = *from;
            Request
        }
        Data::Friend { from, .. } => {
            s.resident = *from;
            Friend
        }
        Data::CallingCard { from, .. } | Data::Inventory { from, .. } => {
            s.resident = *from;
            Inventory
        }
        Data::Delivery { .. } => Inventory,
        Data::Group { group, .. } => {
            s.group = *group;
            Invite
        }
        Data::GroupNotice { group, .. } => {
            s.group = *group;
            Notice
        }
        Data::Message { session, from, .. } => {
            s.resident = *from;
            if w.groups.group(session).is_some() {
                s.group = *session;
                Group
            } else {
                Direct
            }
        }
        Data::Presence { who, .. } => {
            s.resident = *who;
            Presence
        }
        Data::Dialog {
            object: id, own_object, ..
        } => {
            object = *id;
            if *own_object {
                s.object = *id
            }
            Script
        }
        Data::TextBox { object: id, .. } => {
            object = *id;
            Text
        }
        Data::Permissions { task, .. } => {
            object = *task;
            Permission
        }
        Data::RegionRestart | Data::Update { blocked: true, .. } => Critical,
        _ => match n.kind {
            Kind::Info if w.notifications.is_payment(n.id) => Payment,
            Kind::Info => Info,
            Kind::Alert => Critical,
            Kind::Inventory => Inventory,
            Kind::Group => Notice,
            Kind::Message => Direct,
            Kind::Script => Script,
            Kind::Teleport => Offer,
            Kind::Friendship => Friend,
            Kind::Permissions => Permission,
            Kind::Presence => Presence,
            _ => Other,
        },
    };
    if !object.is_nil()
        && let Some(key) = huds.owned_item(object, w)
    {
        s.item = key;
        s.object = object;
        if cat == Script {
            cat = Hud
        }
    }
    s.friend = !s.resident.is_nil() && w.social.is_friend(&s.resident);
    (cat, s)
}
impl Options {
    pub(super) fn priority_id(&self, id: Uuid) -> bool {
        includes(&self.ids, id)
    }
    pub(super) fn toggle_equipment(&mut self, id: Uuid) {
        if id.is_nil() {
            return;
        }
        if self.priority_id(id) {
            self.ids = self
                .ids
                .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
                .filter(|part| !part.is_empty() && Uuid::parse_str(part) != Ok(id))
                .collect::<Vec<_>>()
                .join("\n");
        } else {
            if !self.ids.is_empty() {
                self.ids.push('\n');
            }
            self.ids.push_str(&id.to_string());
            self.priority = true;
        }
    }
    fn policy(&self, cat: Category, s: &Source) -> Policy {
        if !self.active
            || self.friends && s.friend
            || self.crew && includes(&self.team, s.resident)
            || self.priority
                && [s.resident, s.group, s.object, s.item]
                    .into_iter()
                    .any(|id| includes(&self.ids, id))
        {
            return Policy::Allow;
        }
        self.policy_default(cat)
    }
    fn display(&self, category: Category, source: &Source, request: bool, auto: bool) -> bool {
        self.policy(category, source) == Policy::Allow && !self.badge_only && if request { auto } else { self.info || category == Critical }
    }
    pub fn preferences(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.active, tr!("lx-stage"));
        ui.checkbox(&mut self.button, tr!("lx-stage-button"));
        for (cat, label) in categories() {
            let mut policy = self.policy_default(cat);
            ui.push_id(cat as u8, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(label);
                    ui.selectable_value(&mut policy, Policy::Allow, tr!("ui-notifications-allow"));
                    ui.selectable_value(&mut policy, Policy::Badge, tr!("lx-stage-badge"));
                    ui.selectable_value(&mut policy, Policy::Silent, tr!("lx-stage-silent"));
                })
            });
            if policy != self.policy_default(cat) {
                self.rules.insert(cat, policy);
            }
        }
        ui.separator();
        ui.checkbox(&mut self.priority, tr!("lx-stage-priority"));
        ui.label(tr!("lx-stage-ids"));
        ui.text_edit_multiline(&mut self.ids);
        ui.checkbox(&mut self.friends, tr!("lx-stage-friends"));
        ui.checkbox(&mut self.crew, tr!("lx-stage-crew"));
        ui.label(tr!("lx-stage-crew-ids"));
        ui.text_edit_multiline(&mut self.team);
        ui.checkbox(&mut self.quiet, tr!("lx-stage-hush"));
        ui.checkbox(&mut self.no_buzz, tr!("lx-stage-buzz"));
        ui.checkbox(&mut self.summary, tr!("lx-stage-summary"));
        ui.checkbox(&mut self.resume, tr!("lx-stage-resume"));
        ui.checkbox(&mut self.restart, tr!("lx-stage-start"));
        if ui.button(tr!("lx-stage-reset")).clicked() {
            let d = Self::default();
            self.active = false;
            self.button = d.button;
            self.restart = false;
            self.resume = true;
            self.quiet = true;
            self.no_buzz = true;
            self.summary = true;
            self.priority = true;
            self.friends = false;
            self.crew = false;
            self.ids.clear();
            self.team.clear();
            self.rules.clear();
        }
    }
    fn policy_default(&self, cat: Category) -> Policy {
        self.rules
            .get(&cat)
            .copied()
            .unwrap_or(if cat == Critical { Policy::Allow } else { Policy::Badge })
    }
    pub fn notices(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.info, tr!("lx-notice-info"));
        ui.checkbox(&mut self.badge_only, tr!("lx-stage-badge"));
        ui.checkbox(&mut self.preview, tr!("lx-notice-preview"));
        ui.add(egui::Slider::new(&mut self.seconds, 1.0..=15.).text(tr!("lx-notice-duration")));
        ui.checkbox(&mut self.sound, tr!("lx-notice-sound"));
        ui.checkbox(&mut self.haptics, tr!("lx-notice-buzz"));
        ui.checkbox(&mut self.keep, tr!("lx-notice-place"));
        ui.add(egui::Slider::new(&mut self.scale, 0.7..=2.).text(tr!("lx-notice-scale")));
        ui.add(egui::Slider::new(&mut self.opacity, 0.2..=1.).text(tr!("lx-notice-opacity")));
        if ui.button(tr!("lx-notice-left")).clicked() {
            self.place = Some(true)
        }
        if ui.button(tr!("lx-notice-default")).clicked() {
            self.place = Some(false)
        }
    }
}
#[derive(Default)]
pub(super) struct Delivery {
    pub last: u64,
    last_chat: Option<std::time::SystemTime>,
    hidden: std::collections::BTreeSet<u64>,
    pub preview: Option<(&'static str, Instant)>,
    was_active: bool,
}
/// Use the same dismissal and history policy as the desktop notification
/// centre. Rebuild the frame's cards immediately so a removed item cannot
/// receive the same click or reappear when the editor state is copied back.
pub(super) fn clear_button(
    ui: &mut egui::Ui,
    list: &mut crate::world::notifications::Notifications,
    cards: &mut Vec<Notification>,
    feedback: &mut Option<(Instant, usize, usize)>,
) -> egui::Response {
    let button = ui
        .add_sized([100.0, 38.0], egui::Button::new(tr!("ui-notifications-clear-all")))
        .on_hover_text(tr!("ui-notifications-clear-all-tip"));
    if button.clicked() {
        let before = cards.len();
        list.clear_all();
        cards.clear();
        cards.extend(list.list.iter().filter(|n| !n.transient || n.interactive()).cloned());
        *feedback = Some((Instant::now(), before.saturating_sub(cards.len()), cards.len()));
    }
    button
}

impl Status {
    pub(super) fn inbox(&mut self, w: &World, t: &super::vr_workspace_file::Toolbar) -> bool {
        let o = &t.notices;
        let stream = &mut self.delivery;
        let list = &w.notifications.list;
        self.sitting = w.agent.is_sitting();
        self.unread = 0;
        self.pending = 0;
        let mut open = false;
        let mut signal = false;
        let end = w.notifications.last_id();
        if end < stream.last {
            stream.last = 0;
            stream.hidden.clear();
        }
        if end != stream.last && !stream.hidden.is_empty() {
            stream.hidden.retain(|id| list.iter().any(|n| n.id == *id));
        }
        for n in list {
            let pending = n.interactive();
            self.pending += usize::from(pending);
            if n.id > stream.last && !n.read {
                let (cat, src) = classify(n, w, &self.hud);
                let policy = o.policy(cat, &src);
                if policy == Policy::Silent && cat != Critical {
                    stream.hidden.insert(n.id);
                }
                if !n.quiet && !o.badge_only {
                    signal |= policy == Policy::Allow;
                    open |= (!n.transient || pending) && o.display(cat, &src, pending, t.controller.prompts);
                }
            }
            self.unread += usize::from(
                !n.read && (!n.transient || pending) && !matches!(n.data, Data::Message { .. }) && !stream.hidden.contains(&n.id),
            );
        }
        // Use the same unread counters as Conversations. Its transient cards
        // can expire or be coalesced independently of the actual IM.
        for im in w.social.ims.iter().filter(|im| im.unread > 0) {
            let group = w.groups.group(&im.other).is_some();
            let resident = if group {
                im.lines.back().map_or(Uuid::nil(), |l| l.source)
            } else {
                im.other
            };
            let src = Source {
                resident,
                group: if group { im.other } else { Uuid::nil() },
                friend: w.social.is_friend(&resident),
                ..Default::default()
            };
            if o.policy(if group { Group } else { Direct }, &src) != Policy::Silent {
                self.unread += im.unread;
            }
        }
        stream.last = end;
        if let Some(line) = w
            .chat
            .back()
            .filter(|l| !l.blocked && matches!(l.kind, crate::world::ChatKind::Local(_) | crate::world::ChatKind::Object(_)))
        {
            if stream.last_chat.is_some_and(|time| time < line.time) && matches!(line.origin, crate::world::Origin::Live) {
                let src = Source {
                    resident: line.source,
                    friend: w.social.is_friend(&line.source),
                    ..Default::default()
                };
                signal |= o.policy(Chat, &src) == Policy::Allow && !o.badge_only;
            }
            stream.last_chat = Some(line.time);
        }
        if o.policy(Chat, &Source::default()) != Policy::Silent {
            self.unread += w.chat_unread;
        }
        if signal && o.haptics && !(o.active && o.no_buzz) {
            let _ = aurora_render::vr_portal::HAPTIC.compare_exchange(
                0,
                1,
                std::sync::atomic::Ordering::Relaxed,
                std::sync::atomic::Ordering::Relaxed,
            );
        }
        if signal && o.preview {
            stream.preview = Some((
                tr!("lx-notice-previewed"),
                Instant::now() + Duration::from_secs_f32(o.seconds.clamp(1., 15.)),
            ));
        }
        if stream.was_active && !o.active && o.summary {
            stream.preview = Some((tr!("lx-stage-end"), Instant::now() + Duration::from_secs(8)));
        }
        stream.was_active = o.active;
        if stream.preview.is_some_and(|(_, until)| until <= Instant::now()) {
            stream.preview = None
        }
        open
    }
}
impl State {
    pub(super) fn notice_edit(&mut self, mut new: Options, old: &Options) {
        let place = new.place.take().or_else(|| (old.keep && !new.keep).then_some(false));
        let adjust = (new.scale != old.scale, new.opacity != old.opacity);
        let apply = |l: &mut super::Layout| {
            if let Some(left) = place {
                l.position = [if left { -0.52 } else { 0.52 }, l.geometry.drop - 0.07];
                l.world = None;
                l.origin = None;
                l.placement = Default::default();
            }
            if adjust.0 {
                l.geometry.text_scale = new.scale.clamp(0.7, 2.);
            }
            if adjust.1 {
                l.opacity = new.opacity.clamp(0.2, 1.);
            }
        };
        if place.is_none() && !adjust.0 && !adjust.1 {
            return;
        }
        if let Some(s) = self.surfaces.get_mut(&PROMPTS) {
            if place.is_some() {
                s.temporary = None;
                s.mailbox.set_pin_origin(None);
            }
            apply(&mut s.layout);
            s.arriving = false;
            spatial::apply(s);
            s.next = None;
            s.mailbox.enable_alpha();
        } else {
            apply(
                self.layouts
                    .entry(PROMPTS)
                    .or_insert_with(|| super::default_layout(PROMPTS, [0., 0.])),
            );
        }
    }
    pub(in crate::app) fn mute_notice(&self, sound: crate::ui_sound::UiSound) -> bool {
        use crate::ui_sound::UiSound as S;
        let Some(ws) = &self.workspace else { return false };
        let o = &ws.toolbar.notices;
        let category = match sound {
            S::FriendOnline | S::FriendOffline => Presence,
            S::FriendshipOffer => Friend,
            S::GroupInvitation => Invite,
            S::GroupNotice => Notice,
            S::InventoryOffer => Inventory,
            S::MoneyChangeDown | S::MoneyChangeUp => Payment,
            S::ChatMention | S::NearbyChat => Chat,
            S::NewIncomingImSession | S::NewIncomingConfImSession => Direct,
            S::NewIncomingGroupImSession => Group,
            S::TeleportOffer => Offer,
            S::QuestionExperience => Permission,
            S::ScriptFloaterOpen => Script,
            S::Restart | S::RestartOpenSim | S::Alert => Critical,
            _ => return false,
        };
        !o.sound || o.badge_only || o.active && (o.quiet || o.policy_default(category) != Policy::Allow)
    }
    pub(super) fn toggle_stage(&mut self) {
        if let Some(ws) = &mut self.workspace {
            let o = &mut ws.toolbar.notices;
            o.active = !o.active;
            if let Some(s) = self.surfaces.get_mut(&MANAGER) {
                s.next = None
            }
            if ws.write(&Self::workspace_path()).is_err() {
                log::warn!("XR performance preference save failed");
            }
        }
    }
}
pub(super) fn auto_present(layout: &mut super::Layout, requested: bool) -> bool {
    if !requested || layout.visibility != Visibility::Closed {
        return false;
    }
    layout.visibility = Visibility::Visible;
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vr_clear_all_click_uses_native_history_and_keeps_unanswered_teleports() {
        let ctx = egui::Context::default();
        let mut list = crate::world::notifications::Notifications::default();
        super::super::demo_requests(&mut list);
        list.push(Kind::Info, "Test", "", Data::None);
        list.push(
            Kind::Group,
            "Invitation",
            "",
            Data::Group {
                group: Uuid::from_u128(1),
                tx: Uuid::from_u128(2),
                offline: false,
                fee: 0,
                confirming: false,
            },
        );
        let mut cards = list.list.clone();
        let mut feedback = None;
        let mut pass = |events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 650.))),
                events,
                ..Default::default()
            };
            let mut pos = egui::Pos2::ZERO;
            crate::ui::login::test_output(ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    pos = clear_button(ui, &mut list, &mut cards, &mut feedback).rect.center();
                });
            }));
            pos
        };
        pass(vec![]);
        let pos = pass(vec![]);
        for pressed in [true, false] {
            pass(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
        assert!(matches!(feedback, Some((_, 2, 3))));
        assert_eq!(cards.len(), 3);
        assert_eq!(list.list.len(), 3);
        assert!(cards.iter().all(Notification::kept_by_clear_all));
        assert!(!list.clearable());
        assert_eq!(list.take_departures().len(), 2);
    }

    #[test]
    fn vr_1061_notification_delivery_never_changes_pin_or_minimized_state() {
        let mut l = super::super::default_layout(PROMPTS, [0.; 2]);
        l.position = [-0.72, 0.14];
        l.placement.pinned = true;
        l.placement.yaw = 0.42;
        assert!(auto_present(&mut l, true));
        assert_eq!(l.position, [-0.72, 0.14]);
        assert!(l.placement.pinned);
        assert_eq!(l.placement.yaw, 0.42);
        l.visibility = Visibility::Minimized;
        assert!(!auto_present(&mut l, true));
        assert!(l.visibility == Visibility::Minimized);
    }
    #[test]
    fn vr_1061_performance_priority_persistence_and_no_replay() {
        let mut o = Options {
            active: true,
            ..Default::default()
        };
        let key = Uuid::new_v4();
        let mut s = Source {
            resident: key,
            ..Default::default()
        };
        assert!(!o.display(Offer, &s, true, true));
        o.ids = key.to_string();
        assert!(o.display(Offer, &s, true, true));
        o.rules.insert(Direct, Policy::Silent);
        o.priority = false;
        assert_eq!(o.policy(Direct, &s), Policy::Silent);
        o.friends = true;
        s.friend = true;
        assert_eq!(o.policy(Direct, &s), Policy::Allow);
        s.friend = false;
        o.crew = true;
        o.team = key.to_string();
        assert_eq!(o.policy(Direct, &s), Policy::Allow);
        o.crew = false;
        o.priority = true;
        s.resident = Uuid::nil();
        s.item = key;
        assert!(o.display(Hud, &s, true, true));
        let rig = Uuid::new_v4();
        o.toggle_equipment(rig);
        assert!(o.priority_id(rig) && o.priority_id(key));
        o.toggle_equipment(rig);
        assert!(!o.priority_id(rig) && o.priority_id(key));
        let round: Options = serde_json::from_str(&serde_json::to_string(&o).unwrap()).unwrap();
        assert!(o == round);
    }
}
