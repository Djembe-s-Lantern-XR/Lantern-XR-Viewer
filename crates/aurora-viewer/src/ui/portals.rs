//! Portal creator and depth-occluded destination labels. Portals are this
//! viewer's own: nobody else sees them (`world/portals.rs`).
use super::{
    hud::Projector,
    widgets::{self, Floater},
};
use crate::{
    slurl,
    theme::Palette,
    world::{World, portals},
};
use glam::Vec3;

#[derive(Default)]
pub struct PortalUi {
    pub open: bool,
    pub destination: String,
    pub demo_seeded: bool,
    pub notice: Option<String>,
    #[cfg(test)]
    create_rect: Option<egui::Rect>,
}

#[derive(Default)]
pub struct Actions {
    pub favorite: Option<uuid::Uuid>,
    pub create: bool,
    pub paste: bool,
    pub keyboard: bool,
    pub close: bool,
}

impl PortalUi {
    pub fn show(&mut self, ctx: &egui::Context, p: &Palette, world: &World, favorites: Option<&super::bars::favorites::View>) -> Actions {
        let mut actions = Actions::default();
        if !self.open {
            return actions;
        }
        Floater::new(
            "portals",
            aurora_i18n::tr!("portal-title"),
            egui::pos2(70.0, 150.0),
            egui::vec2(400.0, 260.0),
        )
        .show(ctx, p, &mut self.open, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            if let Some(fav) = favorites {
                ui.spacing_mut().interact_size.y = 44.;
                ui.strong(aurora_i18n::tr!("lx-favorites"));
                super::scroll_area::ScrollArea::vertical().max_height(138.).show(ui, |ui| {
                    if fav.list.is_empty() {
                        ui.label(aurora_i18n::tr!("lx-empty"));
                    }
                    for f in &fav.list {
                        let favorite = ui.add_enabled(
                            !world.teleporting,
                            egui::Button::new(&f.name).selected(f.slurl.as_ref() == Some(&self.destination)),
                        );
                        #[cfg(test)]
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(egui::Id::unique(f.item), favorite.rect.center()));
                        if favorite.clicked() {
                            self.destination = f.slurl.clone().unwrap_or_default();
                            actions.favorite = Some(f.item);
                            crate::app::vr_chat::click::trace(|| "action=portal_favorite".into());
                            self.notice = None;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    actions.paste = ui.button(aurora_i18n::tr!("lx-paste")).clicked();
                    if let Some(icon) = crate::app::vr_chat::icon_texture(ui.ctx(), "lx-keyboard") {
                        let label = aurora_i18n::tr!("ui-vr-keyboard");
                        let key = ui
                            .add(egui::Button::image(
                                egui::Image::new((icon.id(), egui::Vec2::splat(32.))).tint(p.ink),
                            ))
                            .on_hover_text(label);
                        key.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
                        actions.keyboard = key.clicked();
                    }
                });
            }
            ui.label(aurora_i18n::tr!("portal-destination"));
            let entry = ui.add(
                egui::TextEdit::singleline(&mut self.destination)
                    .desired_width(f32::INFINITY)
                    .hint_text(aurora_i18n::tr!("portal-destination-hint")),
            );
            if actions.keyboard || actions.paste {
                entry.request_focus();
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new(aurora_i18n::tr!("portal-help")).color(p.muted));
            if let Some(notice) = &self.notice {
                ui.label(egui::RichText::new(notice).color(p.warn));
            }
            let valid = slurl::parse(&self.destination).is_some_and(|location| location.grid.is_none());
            ui.add_space(8.0);
            if favorites.is_some() && !valid && !self.destination.is_empty() {
                ui.colored_label(p.warn, aurora_i18n::tr!("portal-invalid"));
            }
            ui.add_enabled_ui(valid && !world.teleporting, |ui| {
                let create =
                    widgets::primary_button_sized(ui, p, aurora_i18n::tr!("portal-create"), egui::vec2(ui.available_width(), 30.0));
                actions.create = create.clicked();
                #[cfg(test)]
                {
                    self.create_rect = Some(create.rect);
                }
            });
            if let Some(own) = world.portals.own() {
                let seconds = own.portal.expires.saturating_sub(portals::unix_time());
                ui.label(aurora_i18n::tr!("portal-expires", seconds = seconds.to_string()));
                actions.close = ui.button(aurora_i18n::tr!("portal-close")).clicked();
            }
        });
        actions
    }
}

fn label_text(world: &World, entry: &portals::Entry, unix: u64) -> String {
    let timer = aurora_i18n::tr!("portal-expires", seconds = entry.portal.expires.saturating_sub(unix).to_string());
    let destination = if world.rlva.has("showloc") {
        aurora_i18n::tr!("portal-destination-hidden").to_string()
    } else {
        let at = entry.portal.position;
        format!("{} ({:.0}, {:.0}, {:.0})", entry.portal.destination, at[0], at[1], at[2])
    };
    let status = if entry.waiting_for_clearance() {
        aurora_i18n::tr!("portal-step-away")
    } else {
        aurora_i18n::tr!("portal-walk-through")
    };
    format!("{destination}\n{timer}\n{status}")
}

pub fn labels(ctx: &egui::Context, p: &Palette, world: &World, projector: &Projector) {
    let painter = super::hud::world_painter(ctx);
    let unix = portals::unix_time();
    for entry in world.portals.visible(world) {
        let center = Vec3::from(entry.portal.center);
        if center.distance(world.agent.position) > 40.0 {
            continue;
        }
        let anchor = center + Vec3::Z * (portals::HEIGHT + 0.25);
        let Some((position, _)) = projector.project(anchor) else { continue };
        let text = label_text(world, entry, unix);
        let galley = painter.layout_no_wrap(text, egui::FontId::proportional(13.0), p.ink);
        let rect = egui::Rect::from_center_size(position, galley.size() + egui::vec2(18.0, 10.0));
        aurora_render::world_label_at(ctx, Some(anchor));
        widgets::paint_world_label(&painter, p, rect);
        painter.galley(rect.min + egui::vec2(9.0, 5.0), galley, p.ink);
    }
    aurora_render::world_label_at(ctx, None);
}

#[cfg(test)]
mod tests;

#[test]
fn vr_106_favorite_click_dispatches_unresolved_landmark_once() {
    let world = World::new(std::sync::Arc::new(crate::scene::avatar::AvatarLibrary::load()));
    let id = uuid::Uuid::new_v4();
    let fav = super::bars::favorites::View {
        list: vec![super::bars::favorites::Favorite {
            item: id,
            asset: uuid::Uuid::new_v4(),
            name: "Demo".into(),
            region: String::new(),
            rating: "",
            global: None,
            slurl: None,
            thumbnail: None,
        }],
        ..Default::default()
    };
    let mut frames = crate::ui::widgets::elide_tests::Frames::new();
    let mut panel = PortalUi {
        open: true,
        ..Default::default()
    };
    let palette = crate::theme::Theme::default().palette();
    let mut requests = vec![];
    let mut draw = |ui: &mut egui::Ui| {
        let result = panel.show(ui.ctx(), &palette, &world, Some(&fav));
        if let Some(item) = result.favorite {
            requests.push(item);
        }
    };
    for _ in 0..4 {
        frames.run(vec![], &mut draw);
    }
    let at = frames.ctx.data(|d| d.get_temp::<egui::Pos2>(egui::Id::unique(id))).unwrap();
    frames.click(at, &mut draw);
    assert_eq!(requests, vec![id]);
}
