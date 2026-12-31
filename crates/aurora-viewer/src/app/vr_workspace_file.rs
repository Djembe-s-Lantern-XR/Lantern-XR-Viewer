use std::{collections::BTreeMap, path::Path};

use aurora_render::{PanelPlacement, VrPanelGeometry, VrWindowId};
use serde::{Deserialize, Serialize};

use super::{Layout, Visibility};
use crate::scene::vr_arms::ArmSettings;

const VERSION: u32 = 1;
pub(super) type Layouts = BTreeMap<u64, WindowLayout>;

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Workspace {
    #[serde(default)]
    pub current: String,
    #[serde(default)]
    pub startup: String,
    #[serde(default)]
    pub resume: bool,
    #[serde(default)]
    pub(super) previous: Option<Saved>,
    pub last_used: Layouts,
    pub presets: BTreeMap<String, Layouts>,
    #[serde(default)]
    pub toolbar: Toolbar,
    // Personal eye height stays with the user when switching layouts.
    #[serde(default)]
    pub floor: crate::camera::vr::FloorHeight,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_camera: Option<crate::camera::vr_avatar::Position>,
    // Arm tracking follows the user, not a saved window arrangement.
    #[serde(default)]
    pub arms: ArmSettings,
    #[serde(default)]
    pub preset_toolbars: BTreeMap<String, Toolbar>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Toolbar {
    pub interface: super::curve::Interface,
    pub curved_hosts: BTreeMap<u64, bool>,
    pub spatial_size: Option<WindowLayout>,
    pub physical: Option<super::physical::Binding>,
    #[cfg(windows)]
    pub sources: BTreeMap<u64, super::apps::Source>,
    #[cfg(windows)]
    pub apps: BTreeMap<u64, super::apps::Settings>,
    pub huds: super::dashboard::Options,
    pub finish: crate::ui::spatial_style::Finish,
    pub reference_order: bool,
    pub primary: Vec<String>,
    pub sections: [bool; 3],
    pub below: [bool; 3],
    pub rows: usize,
    pub columns: usize,
    pub compact: bool,
    pub extras: Vec<String>,
    pub opacity: f32,
    pub button_opacity: f32,
    pub button_size: f32,
    pub row: f32,
    pub spacing: f32,
    pub labels: bool,
    pub wrist: super::wrist::Wrist,
    pub auto_keyboard: bool,
    pub key_opacity: f32,
    pub keyboard_background: f32,
    pub keyboard_scale: f32,
    pub tilt: f32,
    pub gap: f32,
    pub closer: f32,
    pub room: bool,
    pub step: f32,
    pub opacity_new: f32,
    pub hud_text: f32,
    pub flight_pose: f32,
    #[cfg(windows)]
    pub capture: super::apps::Settings,
    pub fixed: std::collections::BTreeSet<u64>,
    pub notices: super::notices::Options,
    pub controller: super::spatial::Config,
}

impl Toolbar {
    pub(super) fn wrist_preset(&mut self) {
        self.primary = super::PRIMARY_COMMANDS.iter().map(|s| (*s).to_owned()).collect();
        self.extras = ["xr_selector", "xr_apps", "xr_audio", "xr_mask", "xr_layouts", "xr_teleport"]
            .map(String::from)
            .to_vec();
        self.controller.camera_button = true;
        self.rows = 2;
        self.columns = 6;
        self.spacing = 8.;
        self.button_size = 96.;
        self.opacity = 0.70;
        self.button_opacity = 0.95;
        self.labels = true;
        self.compact = false;
        self.sections = [true, true, false];
        self.below = [false; 3];
        self.reference_order = true;
    }
}
impl Default for Toolbar {
    fn default() -> Self {
        Self {
            interface: Default::default(),
            curved_hosts: Default::default(),
            spatial_size: None,
            #[cfg(windows)]
            apps: Default::default(),
            physical: None,
            #[cfg(windows)]
            sources: Default::default(),
            huds: Default::default(),
            finish: Default::default(),
            reference_order: false,
            rows: 1,
            columns: 12,
            compact: false,
            sections: [false; 3],
            below: [false; 3],
            extras: ["xr_prompts", "xr_keyboard", "xr_hide"].map(String::from).to_vec(),
            primary: super::PRIMARY_COMMANDS.iter().map(|id| (*id).to_owned()).collect(),
            opacity: 0.88,
            row: 48.,
            button_opacity: 1.,
            button_size: 98.0,
            spacing: 10.0,
            labels: true,
            wrist: Default::default(),
            auto_keyboard: false,
            key_opacity: 1.,
            keyboard_background: 0.96,
            keyboard_scale: 1.,
            tilt: 60.,
            gap: 0.055,
            closer: 0.08,
            room: true,
            step: 5.,
            opacity_new: 1.,
            hud_text: 1.,
            flight_pose: 1.,
            #[cfg(windows)]
            capture: super::apps::Settings::new(0),
            fixed: Default::default(),
            notices: Default::default(),
            controller: Default::default(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    workspace: Workspace,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Anchor {
    View,
    Room,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct WindowLayout {
    #[serde(default)]
    world: Option<super::spatial::WorldPin>,
    #[serde(default)]
    behind: bool,
    #[serde(default = "opaque")]
    opacity: f32,
    #[serde(default = "opaque")]
    title_alpha: f32,
    #[serde(default)]
    logical: Option<[f32; 2]>,
    position: [f32; 2],
    metres: [f32; 2],
    pixels: [u32; 2],
    distance: f32,
    drop: f32,
    yaw: f32,
    #[serde(default)]
    pitch: f32,
    #[serde(default)]
    roll: f32,
    depth: f32,
    text_scale: f32,
    anchor: Anchor,
    visibility: Visibility,
    #[serde(default)]
    detached: bool,
}

fn opaque() -> f32 {
    1.
}
impl Workspace {
    pub fn restore_defaults(&mut self) {
        self.last_used.clear();
        self.toolbar = Toolbar::default();
    }

    pub fn read(path: &Path) -> std::io::Result<Self> {
        let bytes = std::fs::read(path)?;
        let file: File = serde_json::from_slice(&bytes)?;
        if file.version != VERSION {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "Unknown VR workspace layout version",
            ));
        }
        let mut ws = file.workspace;
        for value in [&mut ws.floor.standing_cm, &mut ws.floor.sitting_cm] {
            let (min, max) = crate::camera::vr::FloorHeight::CM.into_inner();
            *value = (*value).clamp(min, max);
        }
        if !ws.toolbar.notices.restart {
            ws.toolbar.notices.active = false;
        }
        Ok(ws)
    }

    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(&File {
            version: VERSION,
            workspace: self.clone(),
        })?;
        crate::atomic_file::write(path, &bytes)
    }
}

pub(super) fn snapshot<'a>(layouts: impl Iterator<Item = (VrWindowId, &'a Layout)>) -> Layouts {
    layouts
        .filter(|(id, _)| !matches!(*id, super::POPUP | super::GEAR | super::SIGNOUT | super::LAYOUTS | super::RESCUE))
        .map(|(id, layout)| (id.0, WindowLayout::from(layout)))
        .collect()
}

impl From<&Layout> for WindowLayout {
    fn from(layout: &Layout) -> Self {
        Self {
            world: layout.world,
            behind: layout.behind,
            opacity: layout.opacity,
            title_alpha: layout.title_alpha,
            logical: layout.logical,
            position: if layout.world.is_some() { [0.; 2] } else { layout.position },
            metres: layout.geometry.metres,
            pixels: layout.geometry.pixels,
            distance: layout.geometry.distance,
            drop: layout.geometry.drop,
            yaw: if layout.world.is_some() { 0. } else { layout.placement.yaw },
            pitch: if layout.world.is_some() { 0. } else { layout.placement.pitch },
            roll: if layout.world.is_some() { 0. } else { layout.placement.roll },
            depth: if layout.world.is_some() { 0. } else { layout.placement.depth },
            text_scale: layout.geometry.text_scale,
            anchor: if layout.placement.pinned { Anchor::Room } else { Anchor::View },
            visibility: layout.visibility,
            detached: layout.detached,
        }
    }
}

impl WindowLayout {
    pub(super) fn restore(&self) -> Layout {
        let distance = self.distance.clamp(0.7, 6.0);
        Layout {
            world: self.world,
            behind: self.behind,
            opacity: self.opacity.clamp(0., 1.),
            title_alpha: self.title_alpha.clamp(0., 1.),
            logical: self.logical.map(|[x, y]| [x.clamp(256., 4096.), y.clamp(128., 3072.)]),
            position: [self.position[0].clamp(-12.0, 12.0), self.position[1].clamp(-12.0, 12.0)],
            geometry: VrPanelGeometry {
                metres: [self.metres[0].clamp(0.3, 4.), self.metres[1].clamp(0.16, 3.)],
                pixels: [self.pixels[0].clamp(512, 2048), self.pixels[1].clamp(256, 1536)],
                distance,
                drop: self.drop.clamp(0.0, 0.8),
                text_scale: self.text_scale.clamp(0.75, 2.0),
            },
            placement: PanelPlacement {
                depth: if self.anchor == Anchor::Room {
                    self.depth.clamp(-12., 12.)
                } else {
                    self.depth.clamp(0.25 - distance, 6. - distance)
                },
                yaw: self.yaw.clamp(-std::f32::consts::PI, std::f32::consts::PI),
                pitch: self.pitch.clamp(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2),
                roll: self.roll.clamp(-std::f32::consts::PI, std::f32::consts::PI),
                pinned: self.anchor == Anchor::Room,
            },
            // The compositor captures a fresh origin when this room pin is
            // first shown in the current XR session.
            origin: None,
            visibility: self.visibility,
            detached: self.detached,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vr_lifecycle_restore_defaults_keeps_named_layouts() {
        let id = super::super::MANAGER;
        let mut old = super::super::default_layout(id, [0.1, -0.3]);
        old.detached = true;
        old.visibility = Visibility::Closed;
        let saved = snapshot(std::iter::once((id, &old)));
        let mut workspace = Workspace {
            last_used: saved.clone(),
            presets: BTreeMap::from([("Old".into(), saved.clone())]),
            preset_toolbars: Default::default(),
            toolbar: Toolbar {
                primary: vec![],
                opacity: 0.2,
                ..Default::default()
            },
            ..Default::default()
        };
        workspace.restore_defaults();
        assert!(workspace.last_used.is_empty());
        assert_eq!(workspace.toolbar.primary, super::super::PRIMARY_COMMANDS);
        assert_eq!(workspace.presets["Old"], saved);
    }

    #[test]
    fn vr_1061_performance_restart_is_explicit_and_independent_of_presets() {
        let path = std::env::temp_dir().join(format!("lantern-{}.json", uuid::Uuid::new_v4()));
        let mut ws = Workspace::default();
        ws.toolbar.notices.active = true;
        ws.toolbar.notices.button = true;
        ws.toolbar.fixed.insert(super::super::PROMPTS.0);
        ws.write(&path).unwrap();
        let restored = Workspace::read(&path).unwrap();
        assert!(restored.toolbar.notices.button && !restored.toolbar.notices.active);
        assert!(restored.toolbar.fixed.contains(&super::super::PROMPTS.0));
        ws.toolbar.notices.restart = true;
        ws.write(&path).unwrap();
        assert!(Workspace::read(&path).unwrap().toolbar.notices.active);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn vr_arms_old_layout_defaults_off_and_choice_survives_preset_and_restart() {
        use super::super::PresetAction;
        let path = std::env::temp_dir().join(format!("vr-arms-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(&path, r#"{"version":1,"workspace":{"last_used":{},"presets":{}}}"#).unwrap();
        let mut ws = Workspace::read(&path).unwrap();
        assert!(!ws.arms.enabled);
        assert_eq!(ws.arms.strength, 100);
        assert_eq!(ws.arms.wrist_pitch_deg, -90);
        ws.edit(PresetAction::SaveNew, "", "Desk");
        ws.arms.enabled = true;
        ws.arms.strength = 68;
        ws.arms.wrist_pitch_deg = -65;
        ws.arms.source = [crate::scene::vr_arms::Source::Auto, crate::scene::vr_arms::Source::Joints];
        ws.arms.fingers = true;
        assert!(!ws.arms.hand_interactions);
        ws.arms.hand_interactions = true;
        ws.arms.swivel = 75;
        ws.arms.hand_trim_deg = [[11, -13, 23], [-5, 33, 0]];
        ws.arms.finger_spread = 65;
        assert_eq!(ws.edit(PresetAction::Load, "Desk", ""), Some(true));
        ws.write(&path).unwrap();
        let saved = Workspace::read(&path).unwrap();
        assert!(saved.arms.enabled);
        assert_eq!(saved.arms.strength, 68);
        assert_eq!(saved.arms.wrist_pitch_deg, -65);
        assert_eq!(saved.arms.swivel, 75);
        assert_eq!(saved.arms.hand_trim_deg, [[11, -13, 23], [-5, 33, 0]]);
        assert_eq!(saved.arms.finger_spread, 65);
        assert_eq!(
            saved.arms.source,
            [crate::scene::vr_arms::Source::Auto, crate::scene::vr_arms::Source::Joints]
        );
        assert!(saved.arms.fingers && saved.arms.hand_interactions);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn vr_avatar_camera_migrates_old_profiles_and_keeps_framing_out_of_desk_layouts() {
        use super::super::PresetAction;
        use crate::camera::vr_avatar::Position;
        let path = std::env::temp_dir().join(format!("vr-avatar-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(
            &path,
            r#"{"version":1,"workspace":{"last_used":{},"presets":{},"toolbar":{"controller":{}}}}"#,
        )
        .unwrap();
        let mut ws = Workspace::read(&path).unwrap();
        assert!(ws.avatar_camera.is_none());
        let config = &mut ws.toolbar.controller;
        assert!(!config.remember_camera);
        config.remember_camera = true;
        config.camera_ms = 90.;
        config.orbit_speed = 120.;
        config.elevation_speed = 1.25;
        ws.edit(PresetAction::SaveNew, "", "Chair");
        ws.avatar_camera = Some(Position {
            yaw: 1.2,
            height: 0.3,
            distance: 1.5,
            side: -0.1,
        });
        ws.write(&path).unwrap();
        let mut loaded = Workspace::read(&path).unwrap();
        assert_eq!(loaded.edit(PresetAction::Load, "Chair", ""), Some(true));
        assert_eq!(loaded.avatar_camera, ws.avatar_camera);
        assert!(loaded.toolbar.controller == ws.toolbar.controller);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn vr_floor_persists_independently_of_layouts_and_defaults_to_neutral() {
        use super::super::PresetAction;
        use crate::camera::vr::{FloorHeight, FloorMode};
        let path = std::env::temp_dir().join(format!("vr-floor-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(&path, r#"{"version":1,"workspace":{"last_used":{},"presets":{}}}"#).unwrap();
        let mut ws = Workspace::read(&path).unwrap();
        assert_eq!(ws.floor, FloorHeight::default());
        ws.edit(PresetAction::SaveNew, "", "Desk");
        let floor = FloorHeight {
            standing_cm: 3,
            sitting_cm: -5,
            use_height: FloorMode::Sitting,
        };
        ws.floor = floor;
        assert_eq!(ws.edit(PresetAction::Load, "Desk", ""), Some(true));
        ws.write(&path).unwrap();
        let loaded = Workspace::read(&path).unwrap();
        assert_eq!(loaded.floor, floor);
        assert_eq!(loaded.current, "Desk");
        ws.floor.standing_cm = 800;
        ws.floor.sitting_cm = -400;
        ws.write(&path).unwrap();
        let safe = Workspace::read(&path).unwrap();
        assert_eq!((safe.floor.standing_cm, safe.floor.sitting_cm), (10, -15));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn vr_desktop_preferences_and_presets_round_trip_without_xr() {
        let path = std::env::temp_dir().join(format!("lantern-pref-{}.json", uuid::Uuid::new_v4()));
        let mut ws = Workspace::default();
        ws.toolbar.hud_text = 1.6;
        ws.toolbar.sections = [true, false, true];
        ws.toolbar.below = [false, true, true];
        ws.toolbar.rows = 3;
        ws.toolbar.columns = 5;
        ws.toolbar.extras.push("xr_apps".into());
        ws.toolbar.tilt = 47.;
        ws.toolbar.flight_pose = 0.35;
        ws.toolbar.controller.beam_scale = 1.25;
        ws.toolbar.room = false;
        ws.preset_toolbars.insert("Music".into(), ws.toolbar.clone());
        ws.toolbar.gap = 0.09;
        ws.write(&path).unwrap();
        let loaded = Workspace::read(&path).unwrap();
        assert!(loaded.toolbar == ws.toolbar);
        assert!(loaded.preset_toolbars == ws.preset_toolbars);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn vr_workspace_restores_room_pins_without_stale_tracking_coordinates() {
        let id = super::super::NEARBY;
        let mut layout = super::super::default_layout(id, [0.0, 0.0]);
        layout.origin = Some((glam::Vec3::splat(40.0), glam::Quat::IDENTITY));
        layout.placement.pinned = true;
        layout.position = [0.25, -0.1];
        layout.placement.pitch = 0.72;
        layout.placement.yaw = -0.91;
        layout.placement.roll = 0.43;
        layout.visibility = Visibility::Minimized;
        let last_used = snapshot(std::iter::once((id, &layout)));
        let profile = std::env::temp_dir().join(format!("aurora-vr-workspace-{}", std::process::id()));
        std::fs::create_dir_all(&profile).unwrap();
        let path = profile.join("vr-workspace.json");
        Workspace {
            presets: BTreeMap::from([("Reading".into(), last_used.clone())]),
            last_used,
            ..Default::default()
        }
        .write(&path)
        .unwrap();
        let loaded = Workspace::read(&path).unwrap();
        assert_eq!(loaded.last_used, loaded.presets["Reading"]);
        let restored = loaded.last_used[&id.0].restore();
        assert!(restored.placement.pinned);
        assert!(restored.origin.is_none());
        assert_eq!(restored.position, layout.position);
        assert_eq!(restored.placement.pitch, layout.placement.pitch);
        assert_eq!(restored.placement.yaw, layout.placement.yaw);
        assert_eq!(restored.placement.roll, layout.placement.roll);
        assert_eq!(restored.visibility, Visibility::Minimized);
        std::fs::remove_file(path).unwrap();
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Saved {
    name: String,
    windows: Layouts,
    options: Toolbar,
}
impl Workspace {
    fn save_point(&self) -> Saved {
        Saved {
            name: self.current.clone(),
            windows: self.last_used.clone(),
            options: self.toolbar.clone(),
        }
    }
    pub(super) fn edit(&mut self, op: super::PresetAction, selected: &str, name: &str) -> Option<bool> {
        use super::PresetAction::*;
        let fresh = !name.is_empty() && name.chars().count() <= 64 && !self.presets.contains_key(name);
        let exists = self.presets.contains_key(selected);
        match op {
            SaveNew if fresh => {
                self.current = name.into();
                self.save_current();
            }
            Update if self.presets.contains_key(&self.current) => self.save_current(),
            Load if exists => {
                self.previous = Some(self.save_point());
                self.last_used = self.presets[selected].clone();
                let notices = self.toolbar.notices.clone();
                self.toolbar = self.preset_toolbars.get(selected).cloned().unwrap_or_default();
                self.toolbar.notices = notices;
                self.current = selected.into();
                return Some(true);
            }
            Previous => {
                let prev = self.previous.take()?;
                self.previous = Some(self.save_point());
                self.last_used = prev.windows;
                let notices = self.toolbar.notices.clone();
                self.toolbar = prev.options;
                self.toolbar.notices = notices;
                self.current = prev.name;
                return Some(true);
            }
            Duplicate | Rename if fresh && exists => {
                self.presets.insert(name.into(), self.presets[selected].clone());
                if let Some(opts) = self.preset_toolbars.get(selected).cloned() {
                    self.preset_toolbars.insert(name.into(), opts);
                }
                if matches!(op, Rename) {
                    self.forget(selected, name);
                }
            }
            Delete if exists => self.forget(selected, ""),
            Startup if exists => {
                self.startup = selected.into();
                self.resume = false;
            }
            Resume => {
                self.resume = !self.resume;
            }
            Defaults => {
                self.previous = Some(self.save_point());
                self.current.clear();
                self.startup.clear();
                self.restore_defaults();
                return Some(true);
            }
            _ => return None,
        }
        Some(false)
    }
    fn save_current(&mut self) {
        self.presets.insert(self.current.clone(), self.last_used.clone());
        self.preset_toolbars.insert(self.current.clone(), self.toolbar.clone());
    }
    fn forget(&mut self, key: &str, new: &str) {
        self.presets.remove(key);
        self.preset_toolbars.remove(key);
        for v in [&mut self.current, &mut self.startup]
            .into_iter()
            .chain(self.previous.as_mut().map(|s| &mut s.name))
        {
            if v == key {
                *v = new.into();
            }
        }
    }
}
