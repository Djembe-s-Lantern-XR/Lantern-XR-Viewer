//! One physical anchor, one copy of each portal. Presets contain routing
//! information only. The original multi-profile file remains a rollback point.
use super::*;
use uuid::Uuid;

#[derive(Default, Clone)]
pub(super) struct Library {
    pub(super) deleted: Option<(usize, Portal)>,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct PortalPreset {
    pub(super) uid: Uuid,
    pub(super) name: String,
    openings: BTreeMap<Uuid, Opening>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct File {
    version: u32,
    space: Profile,
    pub(super) presets: Vec<PortalPreset>,
    pub(super) active_preset: Option<Uuid>,
    // Old saved viewer layouts used profile-specific IDs for linked portals.
    old_profiles: Vec<Uuid>,
    aliases: BTreeMap<Uuid, Uuid>,
    pub(super) rgb: [u8; 3],
    pub(super) tip: [f32; 3],
    pub(super) hand: usize,
    pub(super) enabled: bool,
}
impl Default for File {
    fn default() -> Self {
        Self {
            version: 3,
            space: Profile {
                uid: Uuid::new_v4(),
                ..Default::default()
            },
            presets: vec![],
            active_preset: None,
            old_profiles: vec![],
            aliases: BTreeMap::new(),
            rgb: [0, 0, 180],
            tip: [0., -0.035, -0.07],
            hand: 1,
            enabled: false,
        }
    }
}
#[derive(Deserialize, Serialize)]
struct Legacy {
    version: u32,
    selected: usize,
    profiles: Vec<Profile>,
    rgb: [u8; 3],
    tip: [f32; 3],
    hand: usize,
    enabled: bool,
}
impl From<&Portal> for Opening {
    fn from(p: &Portal) -> Self {
        Self {
            visible: p.visible,
            gaze: p.gaze,
            nearby: p.nearby,
            range: p.range,
            fade: p.fade,
        }
    }
}

impl File {
    pub(super) fn current(&self) -> &Profile {
        &self.space
    }
    pub(super) fn active(&mut self) -> &mut Profile {
        &mut self.space
    }
    pub(super) fn path() -> std::path::PathBuf {
        crate::settings::Settings::path().with_file_name("108-xr-desk.json")
    }
    pub(super) fn read() -> Option<Self> {
        let result = match std::fs::read(Self::path()) {
            Ok(bytes) => Self::decode(&bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => match std::fs::read(State::version_path("xr-physical.json")) {
                Ok(bytes) => Self::migrate(serde_json::from_slice(&bytes).ok()?),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Self::default()),
                Err(_) => None,
            },
            Err(_) => None,
        };
        if result.is_none() {
            log::warn!("XR desk file unreadable. Automatic save disabled");
        }
        result
    }
    fn decode(bytes: &[u8]) -> Option<Self> {
        let f: Self = serde_json::from_slice(bytes).ok()?;
        (f.version == 3 && f.hand < 2 && !f.space.uid.is_nil()).then_some(f)
    }
    fn migrate(mut old: Legacy) -> Option<Self> {
        if !(1..=2).contains(&old.version) || old.selected >= old.profiles.len() || old.hand >= 2 {
            return None;
        }
        let mut result = Self {
            rgb: old.rgb,
            tip: old.tip,
            hand: old.hand,
            enabled: old.enabled,
            ..Self::default()
        };
        let mut linked = BTreeMap::new();
        let mut presets = vec![];
        let selected = old.selected;
        // Resolve explicit links in favour of the active copy. Unlinked copies
        // stay separate, even when two portals have the same label.
        let anchor = if old.profiles[selected].desk.as_ref().is_some_and(|d| !d.room_only) {
            selected
        } else {
            old.profiles
                .iter()
                .position(|p| p.desk.as_ref().is_some_and(|d| !d.room_only && !d.uncertain))
                .unwrap_or(selected)
        };
        let desk = old.profiles[anchor].desk.clone();
        let previous = old.profiles[anchor].previous.clone();
        for i in std::iter::once(selected).chain((0..old.profiles.len()).filter(|i| *i != selected)) {
            let profile = &mut old.profiles[i];
            if profile.uid.is_nil() {
                profile.uid = Uuid::new_v4();
            }
            result.old_profiles.push(profile.uid);
            let mut openings = BTreeMap::new();
            for mut p in std::mem::take(&mut profile.portals) {
                let family = p.family.unwrap_or(p.uid);
                // Older copies sometimes retained the exact ID even after
                // unlinking. A second row with the same ID would alias every
                // checkbox and would overwrite the selected preset on save.
                let identity = result.aliases.get(&p.uid).copied().unwrap_or(p.uid);
                if result.space.portals.iter().any(|old| old.uid == identity) {
                    if p.shared {
                        linked.entry(family).or_insert(identity);
                    }
                    openings.insert(identity, Opening::from(&p));
                    continue;
                }
                if p.shared {
                    let canonical = *linked.entry(family).or_insert(p.uid);
                    if canonical != p.uid {
                        result.aliases.insert(p.uid, canonical);
                        openings.insert(canonical, Opening::from(&p));
                        continue;
                    }
                }
                if old.version == 1 {
                    let pts = p.points.iter().copied().map(Vec2::from).collect::<Vec<_>>();
                    if pts.len() >= 4 {
                        let min = pts.iter().copied().reduce(Vec2::min)?;
                        let max = pts.iter().copied().reduce(Vec2::max)?;
                        p.primitive = (0..3).find(|i| {
                            let candidate = outline(*i, &[min.extend(0.), max.extend(0.)]);
                            candidate.len() == pts.len() && candidate.iter().zip(&pts).all(|(a, b)| a.distance(*b) < 0.0001)
                        });
                    }
                }
                if let (Some(room), Some(base)) = (&profile.desk, &desk)
                    && room.room_only
                    && !base.room_only
                    && room.stage == base.stage
                {
                    p.plane = base.base.pose().inverse().compose(room.base.pose()).compose(p.plane.pose()).into();
                }
                p.family = None;
                p.shared = false;
                openings.insert(p.uid, Opening::from(&p));
                p.visible &= i == selected;
                result.space.portals.push(p);
            }
            if i == selected {
                result.active_preset = Some(profile.uid);
                result.space.uid = profile.uid;
                result.space.windows = std::mem::take(&mut profile.windows);
                result.space.prefs = std::mem::take(&mut profile.prefs);
            }
            presets.push((
                i,
                PortalPreset {
                    uid: profile.uid,
                    name: profile.name.clone(),
                    openings,
                },
            ));
        }
        result.space.desk = desk;
        result.space.previous = previous;
        presets.sort_by_key(|(i, _)| *i);
        result.presets = presets.into_iter().map(|(_, p)| p).collect();
        Some(result)
    }
    pub(super) fn knows(&self, profile: Uuid) -> bool {
        self.space.uid == profile || self.old_profiles.contains(&profile)
    }
    pub(super) fn openings(&self) -> BTreeMap<Uuid, Opening> {
        self.space.portals.iter().map(|p| (p.uid, Opening::from(p))).collect()
    }
    pub(super) fn apply(&mut self, settings: &BTreeMap<Uuid, Opening>) {
        let by_id = settings
            .iter()
            .map(|(id, s)| (*self.aliases.get(id).unwrap_or(id), s))
            .collect::<BTreeMap<_, _>>();
        for p in &mut self.space.portals {
            p.visible = false;
            if let Some(o) = by_id.get(&p.uid) {
                p.visible = o.visible;
                p.gaze = o.gaze;
                p.nearby = o.nearby;
                p.range = o.range;
                p.fade = o.fade;
            }
        }
    }
    fn available(&self, name: &str) -> bool {
        !name.trim().is_empty()
            && !self
                .presets
                .iter()
                .any(|p| p.name.trim().to_lowercase() == name.trim().to_lowercase())
    }
    pub(super) fn save_as(&mut self, name: &str) -> Option<Uuid> {
        if !self.available(name) {
            return None;
        }
        let uid = Uuid::new_v4();
        self.presets.push(PortalPreset {
            uid,
            name: name.trim().into(),
            openings: self.openings(),
        });
        self.active_preset = Some(uid);
        Some(uid)
    }
    fn update(&mut self) {
        let openings = self.openings();
        if let Some(p) = self.presets.iter_mut().find(|p| Some(p.uid) == self.active_preset) {
            p.openings = openings;
        }
    }
    fn load_preset(&mut self, id: Uuid) {
        if let Some(preset) = self.presets.iter().find(|p| p.uid == id) {
            self.apply(&preset.openings.clone());
            self.active_preset = Some(id);
            self.enabled = self.space.portals.iter().any(|p| p.visible);
        }
    }
}
impl Physical {
    pub(super) fn preset_ui(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            ui.strong(tr!("desk-presets"));
            ui.horizontal_wrapped(|ui| {
                let current = self.file.presets.iter().find(|p| Some(p.uid) == self.file.active_preset);
                let selected = current.map_or_else(|| tr!("desk-choose"), |p| p.name.as_str());
                let mut load = None;
                egui::ComboBox::from_id_salt("desk_preset")
                    .selected_text(selected)
                    .width(ui.available_width().clamp(110., 235.))
                    .show_ui(ui, |ui| {
                        for p in &self.file.presets {
                            if ui.selectable_label(Some(p.uid) == self.file.active_preset, &p.name).clicked() {
                                load = Some(p.uid);
                            }
                        }
                    });
                let active = current.is_some();
                if ui.add_enabled(active, egui::Button::new(tr!("desk-reload"))).clicked() {
                    load = self.file.active_preset;
                }
                if ui.add_enabled(active, egui::Button::new(tr!("desk-update"))).clicked() {
                    self.file.update();
                }
                if let Some(id) = load {
                    self.file.load_preset(id);
                    self.inside.clear();
                    self.gaze.clear();
                    self.refresh = true;
                    self.delete_profile = false;
                    self.delete = false;
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.preset_name)
                        .desired_width(190.)
                        .char_limit(64)
                        .hint_text(tr!("desk-name")),
                );
                let unique = self.file.available(&self.preset_name);
                if ui.add_enabled(unique, egui::Button::new(tr!("desk-new"))).clicked() {
                    self.file.save_as(&self.preset_name);
                    self.preset_name.clear();
                    self.delete_profile = false;
                }
                if let Some(i) = self.file.presets.iter().position(|p| Some(p.uid) == self.file.active_preset) {
                    if ui.add_enabled(unique, egui::Button::new(tr!("desk-rename"))).clicked() {
                        self.file.presets[i].name = self.preset_name.trim().into();
                        self.preset_name.clear();
                    }
                    if ui.button(tr!("desk-delete")).clicked() {
                        self.delete_profile = true;
                    }
                    if self.delete_profile {
                        if ui.button(tr!("lx-confirm")).clicked() {
                            self.file.presets.remove(i);
                            self.file.active_preset = None;
                            self.delete_profile = false;
                        }
                        if ui.button(tr!("common-cancel")).clicked() {
                            self.delete_profile = false;
                        }
                    }
                }
            });
            ui.small(tr!("desk-save-help"));
        });
    }
    pub(super) fn library_ui(&mut self, ui: &mut egui::Ui, palette: &crate::theme::Palette) {
        if self.library.deleted.is_some()
            && ui.button(tr!("lx-undo-remove")).clicked()
            && let Some((i, p)) = self.library.deleted.take()
        {
            let list = &mut self.file.active().portals;
            self.selected = i.min(list.len());
            list.insert(self.selected, p);
        }
        if self.file.current().portals.is_empty() {
            ui.label(tr!("desk-empty"));
            return;
        }
        let valid = self.base().is_some() && self.tracked[self.file.hand];
        let mut moving = false;
        let mut show = false;
        egui::ScrollArea::vertical()
            .id_salt("portal-checkboxes")
            .max_height(ui.spacing().interact_size.y * 5.6)
            .show(ui, |ui| {
                for (i, p) in self.file.active().portals.iter_mut().enumerate() {
                    ui.push_id(p.uid, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let width = (ui.available_width() * 0.36).clamp(110., 220.);
                            let size = egui::vec2(width, ui.spacing().interact_size.y);
                            if ui
                                .allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.set_min_width(width);
                                    crate::ui::widgets::checkbox(ui, palette, &mut p.visible, p.name.as_str())
                                })
                                .inner
                                .changed()
                            {
                                show |= p.visible;
                                self.selected = i;
                                self.delete = false;
                            }
                            crate::ui::widgets::checkbox(ui, palette, &mut p.gaze, tr!("lx-gaze"));
                            if ui.add_enabled(valid && !p.locked, egui::Button::new(tr!("desk-move"))).clicked() {
                                self.selected = i;
                                moving = true;
                                self.delete = false;
                            }
                            if ui
                                .selectable_label(self.manage_open && self.selected == i, tr!("desk-options"))
                                .clicked()
                            {
                                self.manage_open = !self.manage_open || self.selected != i;
                                self.selected = i;
                                self.delete = false;
                                self.convert = false;
                            }
                        });
                    });
                }
            });
        self.file.enabled |= show;
        if moving {
            self.file.enabled = true;
            self.begin(Tool::Adjust);
        } else if self.manage_open {
            ui.group(|ui| self.portals(ui));
        }
    }
}
pub(super) fn diagram(ui: &mut egui::Ui, p: &Portal) {
    if p.points.len() < 3 {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().clamp(60., 260.), 68.), egui::Sense::hover());
    let b = egui::Rect::from_points(&p.points.iter().copied().map(egui::Pos2::from).collect::<Vec<_>>());
    let s = (rect.shrink(6.).size() / b.size().max(egui::Vec2::splat(0.001))).min_elem();
    let pts = p
        .points
        .iter()
        .map(|v| rect.center() + (egui::Pos2::from(*v) - b.center()) * egui::vec2(s, -s))
        .collect();
    ui.painter().rect_filled(rect, 6., ui.visuals().extreme_bg_color);
    ui.painter()
        .add(egui::Shape::closed_line(pts, egui::Stroke::new(2., ui.visuals().text_color())));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn old_file() -> Legacy {
        let mut main = Profile {
            uid: Uuid::new_v4(),
            name: "Concert".to_owned(),
            desk: calibrate([Vec3::ZERO, Vec3::X, Vec3::NEG_Z], true),
            ..Profile::default()
        };
        let portal: Portal = serde_json::from_value(serde_json::json!({
            "name":"Keys","plane":[[0,0,0],[0,0,0,1]],"points":[[0,0],[1,0],[1,1],[0,1]],
            "visible":true,"locked":false,"gaze":false,"border":true,"feather":0.0,"shared":true,"furniture":true
        }))
        .unwrap();
        main.portals.push(portal);
        let mut alt = main.clone();
        alt.name = "Rehearsal".into();
        alt.uid = Uuid::new_v4();
        alt.desk.as_mut().unwrap().uncertain = true;
        let linked = &mut alt.portals[0];
        linked.family = Some(linked.uid);
        linked.uid = Uuid::new_v4();
        linked.gaze = true;
        linked.plane.0[0] = 3.;
        let mut independent = linked.clone();
        independent.shared = false;
        independent.uid = Uuid::new_v4();
        alt.portals.push(independent);
        Legacy {
            version: 2,
            selected: 1,
            profiles: vec![alt, main],
            rgb: [0, 0, 180],
            tip: [0.; 3],
            hand: 1,
            enabled: true,
        }
    }
    #[test]
    fn vr_shared_desk_migrates_links_without_guessing_by_name() {
        let old = old_file();
        let original = old.profiles[1].desk.clone();
        let alias = old.profiles[0].portals[0].uid;
        let mut f = File::migrate(old).unwrap();
        assert_eq!(f.space.portals.len(), 2);
        assert!(f.space.desk == original);
        assert_eq!(f.space.portals[0].plane.0[0], 0.);
        assert!(!f.space.portals[1].visible);
        f.load_preset(f.presets[0].uid);
        assert!(f.space.portals[0].gaze && f.space.portals[1].visible);
        f.space.portals[0].plane.0[1] = 1.2;
        f.load_preset(f.presets[1].uid);
        assert!(!f.space.portals[0].gaze && !f.space.portals[1].visible);
        assert!(f.space.desk == original);
        let mut old_setting = Opening::from(&f.space.portals[0]);
        old_setting.gaze = true;
        f.apply(&BTreeMap::from([(alias, old_setting)]));
        assert!(f.space.portals[0].gaze);
        assert_eq!(f.space.portals[0].plane.0[1], 1.2);
        assert!(File::decode(&serde_json::to_vec(&f).unwrap()).unwrap() == f);
    }
    #[test]
    fn vr_shared_desk_identical_legacy_ids_reuse_the_selected_geometry() {
        let mut old = old_file();
        let mut copy = old.profiles[1].portals[0].clone();
        copy.visible = false;
        copy.shared = false;
        copy.plane.0[0] = 0.35;
        old.profiles[0].portals[0] = copy;
        let mut f = File::migrate(old).unwrap();
        assert_eq!(f.space.portals.len(), 2);
        assert!(f.space.portals[0].visible);
        f.load_preset(f.presets[0].uid);
        assert!(!f.space.portals[0].visible);
        assert_eq!(f.space.portals[0].plane.0[0], 0.);
    }
    #[test]
    fn vr_shared_desk_presets_are_explicit_and_never_store_placement() {
        let mut f = File::migrate(old_file()).unwrap();
        let first = f.save_as(" First ").unwrap();
        assert!(f.save_as("FIRST").is_none() && f.save_as("   ").is_none());
        f.space.portals[0].visible = false;
        f.space.portals[1].visible = true;
        f.space.portals[1].nearby = true;
        f.space.portals[1].fade = true;
        let second = f.save_as("Second").unwrap();
        f.space.portals[1].range = 3.4;
        f.update();
        let desk = f.space.desk.clone();
        let mut added = f.space.portals[1].clone();
        added.uid = Uuid::new_v4();
        f.space.portals.push(added);
        f.load_preset(first);
        assert!(f.space.portals[0].visible && !f.space.portals[1].visible && !f.space.portals[2].visible);
        f.load_preset(second);
        assert!(!f.space.portals[0].visible && f.space.portals[1].visible && !f.space.portals[2].visible);
        assert!(f.space.portals[1].nearby && f.space.portals[1].fade);
        assert_eq!(f.space.portals[1].range, 3.4);
        assert!(f.space.desk == desk);
        let s = serde_json::to_string(&f.presets).unwrap();
        assert!(!s.contains("desk") && !s.contains("windows") && !s.contains("plane"));
        assert!(File::decode(b"{}").is_none());
        let mut old = old_file();
        old.selected = usize::MAX;
        assert!(File::migrate(old).is_none());
    }
}
