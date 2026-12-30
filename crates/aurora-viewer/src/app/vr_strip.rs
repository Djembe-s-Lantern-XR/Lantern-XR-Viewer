//! A compact projection of the desktop bars. Actions return through UiActions.
use super::{State, Status, vr_workspace_file::Toolbar};
use crate::ui::{
    audio::AudioAction,
    bars::{BarAction, StatusInfo, favorites},
};
use aurora_i18n::tr;

#[derive(Default)]
pub(super) struct Strip {
    pub(super) time: String,
    pub(super) money: String,
    pub(super) fps: f32,
    pub(super) performance: bool,
    location: String,
    draft: String,
    editing: bool,
    history: Vec<(usize, String)>,
    favorites: Vec<(uuid::Uuid, String)>,
    buttons: [bool; 3],
    ping: u32,
    voice: String,
    mic: bool,
    hold: bool,
    media: crate::ui::audio::MediaState,
    pub volume: [f32; 7],
    bar: BarAction,
    audio: Option<AudioAction>,
    toggle: bool,
}
impl Strip {
    pub(super) fn audio_preferences(&mut self) {
        self.audio = Some(AudioAction::OpenPreferences);
    }
}
impl State {
    pub(in crate::app) fn wrist_info(
        &mut self,
        st: &StatusInfo,
        fav: &favorites::View,
        mic: bool,
        hold: bool,
        media: crate::ui::audio::MediaState,
    ) {
        let s = &mut self.status.strip;
        let sections = self.workspace.as_ref().map(|w| w.toolbar.sections).unwrap_or_default();
        if !sections.iter().any(|v| *v) {
            return;
        }
        s.mic = mic;
        s.hold = hold;
        s.media = media;
        s.ping = st.ping_ms;
        s.voice.clone_from(&st.voice.1);
        if !sections[0] {
            return;
        }
        s.buttons = [st.tp_back.is_some(), st.tp_forward.is_some(), st.can_go_home];
        s.history.clear();
        s.favorites.clear();
        if st.location_hidden {
            s.location.clear();
            s.draft.clear();
            s.editing = false;
        } else {
            s.location.clone_from(&st.slurl);
            s.history.extend(
                st.tp_session
                    .items
                    .iter()
                    .enumerate()
                    .rev()
                    .filter(|(_, e)| !e.is_hidden())
                    .take(30)
                    .map(|(i, e)| (i, e.title())),
            );
            s.favorites.extend(fav.list.iter().map(|f| (f.asset, f.name.clone())));
        }
    }
    pub(in crate::app) fn take_strip(&mut self) -> (BarAction, Option<AudioAction>, bool) {
        let s = &mut self.status.strip;
        (std::mem::take(&mut s.bar), s.audio.take(), std::mem::take(&mut s.toggle))
    }
}
pub(super) fn bands(ui: &mut egui::Ui, toolbar: &Toolbar, status: &mut Status, below: bool) {
    let show = |i: usize| toolbar.sections[i] && toolbar.below[i] == below;
    let s = &mut status.strip;
    if show(0) && show(1) && toolbar.reference_order {
        egui::Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .inner_margin(4)
            .corner_radius(14)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    ui.spacing_mut().interact_size.y = 34.;
                    for (i, icon, cmd) in [
                        (0, "arrow-left", BarAction::TeleportBack),
                        (1, "arrow-right", BarAction::TeleportForward),
                    ] {
                        if let Some(tex) = super::icon_texture(ui.ctx(), icon)
                            && ui
                                .add_enabled(
                                    s.buttons[i],
                                    egui::Button::image(egui::Image::new((tex.id(), egui::Vec2::splat(21.)))),
                                )
                                .clicked()
                        {
                            s.bar = cmd;
                        }
                    }
                    if !s.editing {
                        s.draft.clone_from(&s.location);
                    }
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut s.draft)
                            .desired_width((ui.available_width() - 323.).max(85.))
                            .hint_text("SLURL"),
                    );
                    s.editing = field.has_focus();
                    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !s.draft.trim().is_empty() {
                        s.bar = BarAction::TeleportTo(s.draft.trim().to_owned());
                    }
                    ui.menu_button("...", |ui| {
                        if ui.add_enabled(s.buttons[2], egui::Button::new(tr!("ui-xr-home-nav"))).clicked() {
                            s.bar = BarAction::TeleportHome;
                            ui.close();
                        }
                        egui::ScrollArea::vertical().max_height(155.).show(ui, |ui| {
                            for (i, label) in &s.history {
                                if ui.button(label).clicked() {
                                    s.bar = BarAction::TeleportHistoryItem(*i);
                                    ui.close();
                                }
                            }
                            for (id, label) in &s.favorites {
                                if ui.button(label).clicked() {
                                    s.bar = BarAction::TeleportLandmark(*id);
                                    ui.close();
                                }
                            }
                        });
                    });
                    ui.menu_button(s.time.clone(), |ui| {
                        ui.label(format!("{} ms", s.ping));
                        if ui.button(tr!("common-voice")).on_hover_text(&s.voice).clicked() {
                            s.bar = BarAction::VoicePrefs;
                            ui.close();
                        }
                        if !toolbar.sections[2] {
                            streams(ui, s, 36., false);
                        }
                    });
                    if !s.money.is_empty() && ui.button(&s.money).clicked() {
                        s.bar = BarAction::BuyCurrency;
                    }
                    if ui.button(format!("{:.0} FPS", s.fps)).clicked() {
                        s.performance = true;
                    }
                });
            });
    } else if show(0) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            for (i, (label, cmd)) in [
                ("<", BarAction::TeleportBack),
                (">", BarAction::TeleportForward),
                (tr!("ui-xr-home-nav"), BarAction::TeleportHome),
            ]
            .into_iter()
            .enumerate()
            {
                if ui
                    .add_enabled(s.buttons[i], egui::Button::new(label).min_size(egui::vec2(32., 30.)))
                    .clicked()
                {
                    s.bar = cmd;
                }
            }
            if !s.editing {
                s.draft.clone_from(&s.location);
            }
            let field = ui.add(
                egui::TextEdit::singleline(&mut s.draft)
                    .desired_width((ui.available_width() - 235.).max(120.))
                    .hint_text("SLURL"),
            );
            s.editing = field.has_focus();
            if (field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) || ui.button(tr!("ui-xr-go")).clicked())
                && !s.draft.trim().is_empty()
            {
                s.bar = BarAction::TeleportTo(s.draft.trim().to_owned());
                s.editing = false;
            }
            ui.menu_button(tr!("ui-xr-history-nav"), |ui| {
                egui::ScrollArea::vertical().max_height(135.).show(ui, |ui| {
                    for (i, label) in &s.history {
                        if ui.button(label).clicked() {
                            s.bar = BarAction::TeleportHistoryItem(*i);
                            ui.close();
                        }
                    }
                });
            });
            ui.menu_button(tr!("ui-xr-favorites-nav"), |ui| {
                egui::ScrollArea::vertical().max_height(135.).show(ui, |ui| {
                    for (id, label) in &s.favorites {
                        if ui.button(label).clicked() {
                            s.bar = BarAction::TeleportLandmark(*id);
                            ui.close();
                        }
                    }
                });
            });
        });
    }
    if show(1) && !(show(0) && toolbar.reference_order) {
        ui.horizontal(|ui| {
            ui.strong(&status.header);
            ui.label(format!("{} ms", s.ping));
            if ui.button(tr!("common-voice")).on_hover_text(&s.voice).clicked() {
                s.bar = BarAction::VoicePrefs;
            }
        });
    }
    if show(2) {
        ui.horizontal(|ui| {
            let side = toolbar.row.clamp(34., 42.);
            ui.spacing_mut().slider_width = ((ui.available_width() - side * 5. - 32.) / 3.).clamp(38., 110.);
            ui.spacing_mut().item_spacing.x = 4.;
            let speaker = crate::ui::audio::speaker_icon(status.volume, status.muted);
            if audio_key(ui, speaker, side, !status.muted, true, tr!("common-mute")) {
                status.muted = !status.muted;
            }
            fader(ui, &mut status.volume, 0);
            streams(ui, s, side, true);
            let icon = if s.mic { "microphone-filled" } else { "microphone-off" };
            let tip = if s.hold {
                tr!("ui-options-push-to-talk")
            } else if s.mic {
                tr!("ui-call-mute")
            } else {
                tr!("ui-call-unmute")
            };
            if audio_key(ui, icon, side, s.mic, !s.hold, tip) {
                s.toggle = true;
            }
            if audio_key(ui, "settings-filled", side, false, true, tr!("ui-xr-audio")) {
                s.audio_preferences();
            }
        });
    }
}
fn fader(ui: &mut egui::Ui, level: &mut f32, index: usize) {
    ui.add(egui::Slider::new(level, 0.0..=1.).show_value(false))
        .on_hover_text(crate::settings::audio_channels()[index]);
}
fn audio_key(ui: &mut egui::Ui, asset: &'static str, side: f32, on: bool, available: bool, tip: &str) -> bool {
    let button = if let Some(icon) = super::icon_texture(ui.ctx(), asset) {
        egui::Button::image(egui::Image::new((icon.id(), egui::Vec2::splat(side * 0.64))).tint(ui.visuals().strong_text_color()))
    } else {
        egui::Button::new(tip)
    };
    ui.add_enabled(available, button.min_size(egui::Vec2::splat(side)).selected(on))
        .on_disabled_hover_text(tip)
        .on_hover_text(tip)
        .clicked()
}
fn streams(ui: &mut egui::Ui, s: &mut Strip, side: f32, sliders: bool) {
    let m = s.media;
    let music_tip = if !m.music_available {
        tr!("ui-audio-no-music-on-this-parcel")
    } else if m.music_playing {
        tr!("ui-audio-stop-parcel-music")
    } else {
        tr!("ui-audio-listen-to-parcel-music")
    };
    if audio_key(ui, "radio", side, m.music_playing, m.music_available, music_tip) {
        s.audio = Some(AudioAction::ToggleMusic);
    }
    if sliders {
        fader(ui, &mut s.volume[4], 4);
    }
    if audio_key(
        ui,
        "brand-youtube-filled",
        side,
        m.media_playing,
        m.media_available,
        crate::settings::audio_channels()[5],
    ) {
        s.audio = Some(AudioAction::ToggleMedia);
    }
    if sliders {
        fader(ui, &mut s.volume[5], 5);
    }
}
pub(super) fn commands() -> [(&'static str, &'static str, &'static str); 24] {
    [
        ("xr_layouts", "layout-grid-filled", tr!("lx-layouts")),
        ("xr_audio", "volume", tr!("lx-audio")),
        ("xr_quick", "settings-filled", tr!("lx-vr-quick")),
        ("xr_logout", "logout", tr!("exit-logout")),
        ("xr_physical", "lx-physical-workspace", tr!("lx-physical")),
        ("xr_draw", "lx-draw-portal", tr!("lx-draw-now")),
        ("xr_align", "lx-realign", tr!("desk-align")),
        ("xr_points", "lx-edit-points", tr!("lx-edit")),
        ("xr_teleport", "lx-teleport", tr!("lx-teleport")),
        ("xr_lock", "lx-body-lock", tr!("lx-lock")),
        ("xr_inputs", "lx-controller", tr!("lx-recover")),
        ("xr_mask", "lx-passthrough", tr!("lx-show")),
        ("xr_workspace", "lx-toolbar", tr!("lx-menus")),
        ("xr_prompts", "lx-notifications", tr!("ui-vr-prompts")),
        ("xr_keyboard", "lx-keyboard", tr!("ui-vr-keyboard")),
        ("xr_hide", "eye-off", tr!("ui-vr-hide-all")),
        ("xr_apps", "lx-desktop-apps", tr!("ui-xr-apps-desktops")),
        ("xr_hud", "eye-filled", tr!("ui-vr-dashboard")),
        ("xr_selector", "list-filled", tr!("ui-vr-hud-choose")),
        ("xr_performance", "lx-settings", tr!("ui-xr-performance")),
        ("conversation:nearby", "message-filled", tr!("common-nearby-chat")),
        ("xr_appearance", "shirt-filled", tr!("common-appearance")),
        ("xr_build", "settings-filled", tr!("common-build")),
        ("xr_recover", "lx-recover", tr!("ui-xr-recover")),
    ]
}
pub(super) fn columns(t: &Toolbar, n: usize) -> usize {
    n.div_ceil(t.rows.clamp(1, 4)).min(t.columns.clamp(3, 12)).max(n.div_ceil(4)).max(1)
}
pub(super) fn pixels(t: &Toolbar) -> [u32; 2] {
    let count = t.primary.len()
        + t.extras.len()
        + if t.reference_order { 1 } else { 2 }
        + usize::from(t.controller.camera_button)
        + usize::from(t.notices.button);
    let rows = count.div_ceil(columns(t, count)).clamp(1, 4);
    let bands = t.sections.iter().filter(|v| **v).count();
    let height = 228 + (rows - 1) * if t.compact { 86 } else { 132 } + bands * 48;
    [1920, 3 * height as u32]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vr_wrist_expansion_preserves_default_and_fits_more() {
        let mut t = Toolbar::default();
        assert_eq!(pixels(&t), [1920, 684]);
        t.sections = [true; 3];
        t.rows = 2;
        assert!(pixels(&t)[1] > 1000);
        assert_eq!(columns(&t, 10), 5);
        for icon in [
            "microphone-filled",
            "microphone-off",
            "radio",
            "brand-youtube-filled",
            "settings-filled",
        ] {
            assert!(crate::ui::icons::raster(icon, 96).is_some(), "{icon}");
        }
        for (_, icon, _) in commands() {
            assert!(crate::ui::icons::raster(icon, 32).is_some(), "{icon}");
        }
    }
}
