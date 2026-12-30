//! Register transient Aurora floaters one pass before the first viewport pass.
//! The owner of the original widget tree remains the only writer of its state.
use super::*;
use egui::{Context, Id, Vec2};
use std::collections::HashMap;
pub(super) const HIGH: u64 = 1 << 63;
pub(super) fn dynamic(id: VrWindowId) -> bool {
    id.0 >= HIGH && id != TELEPORT
}
pub(super) fn appearance_id() -> VrWindowId {
    surface(Id::unique("appearance"))
}
pub(super) fn build_id() -> VrWindowId {
    surface(Id::unique(crate::build::ui::INSPECTOR_ID))
}
fn surface(key: Id) -> VrWindowId {
    VrWindowId(HIGH | (key.value() & (HIGH - 1)))
}
#[derive(Default, Clone)]
struct Frame {
    requests: HashMap<Id, Vec2>,
}
fn key() -> Id {
    Id::unique("XR native discovery")
}
pub(crate) fn prepare(ctx: &Context, name: &str, open: &mut bool, size: Vec2) -> bool {
    let id = Id::unique(name);
    ctx.data_mut(|d| {
        if !d.get_temp::<bool>(key().with("active")).unwrap_or(false) {
            return false;
        }
        if d.remove_temp::<bool>(id.with("xr-close")) == Some(true) {
            *open = false;
            return true;
        }
        if !*open || NATIVE_WINDOWS.iter().any(|(_, k)| *k == name) {
            return false;
        }
        let request = d.get_temp_mut_or_default::<Frame>(key());
        request.requests.insert(id, size);
        !d.get_temp::<bool>(id.with("xr-live")).unwrap_or(false) || d.get_temp::<bool>(id.with("xr-hidden")).unwrap_or(false)
    })
}
pub(crate) fn raise(ctx: &Context, id: Id) {
    if ctx.data(|d| d.get_temp::<bool>(id.with("xr-live")).unwrap_or(false)) {
        ctx.data_mut(|d| d.insert_temp(id.with("xr-raise"), true));
    }
}
impl State {
    pub(super) fn hosts(&self) -> Vec<(VrWindowId, Id, Option<&'static str>)> {
        NATIVE_WINDOWS
            .into_iter()
            .map(|(id, name)| (id, Id::unique(name), Some(name)))
            .chain(self.floaters.iter().map(|(&id, &key)| (id, key, None)))
            .collect()
    }
    pub(super) fn discover(&mut self, ctx: &Context, w: &Window, engaged: bool) {
        let frame = ctx.data_mut(|d| {
            d.insert_temp(key().with("active"), engaged);
            d.remove_temp::<Frame>(key()).unwrap_or_default()
        });
        let gone = self
            .floaters
            .iter()
            .filter_map(|(&id, &k)| (!engaged || !frame.requests.contains_key(&k)).then_some((id, k)))
            .collect::<Vec<_>>();
        for (id, k) in gone {
            crate::outside::set_xr(ctx, k, false);
            crate::outside::xr_managed(ctx, k, false);
            ctx.data_mut(|d| {
                for slot in ["xr-live", "xr-hidden", "xr-raise", "xr-close"] {
                    d.remove::<bool>(k.with(slot));
                }
            });
            self.floaters.remove(&id);
            if self.active == id || self.keyboard.owner == Some(id) {
                self.release(w);
                self.active = MANAGER;
            }
            if let Some(s) = self.surfaces.remove(&id) {
                let mut layout = s.temporary.unwrap_or(s.layout);
                layout.visibility = Visibility::Closed;
                self.layouts.insert(id, layout);
            }
            self.stack.retain(|n| *n != id);
            self.native_changes.remove(&id);
            self.recover.retain(|n| *n != id);
        }
        if !engaged {
            return;
        }
        for (k, size) in frame.requests {
            let id = surface(k);
            if self.floaters.insert(id, k).is_none() {
                let fresh = !self.layouts.contains_key(&id);
                self.ensure_surface(w, id);
                if let Some(s) = self.surfaces.get_mut(&id) {
                    if fresh {
                        let w = (size.x + 48.).clamp(530., 1200.);
                        let h = (size.y + 120.).clamp(370., 940.);
                        s.layout.geometry.metres = [w / 770., h / 770.];
                        s.layout.logical = Some([w * 2., h * 2.]);
                        s.layout.detached = true;
                    }
                    s.layout.visibility = Visibility::Visible;
                    s.arriving = fresh || !s.layout.placement.pinned;
                    s.next = None;
                    spatial::apply(s);
                }
                self.host_presentation(id);
                ctx.data_mut(|d| d.insert_temp(k.with("xr-live"), true));
                self.raise(id);
                if self.status.pending_recall == Some(id) {
                    self.status.pending_recall = None;
                    self.summon_one(id);
                }
            }
            if ctx.data_mut(|d| d.remove_temp::<bool>(k.with("xr-raise"))) == Some(true) {
                self.show_native(id);
                self.raise(id);
            }
        }
    }
}

#[test]
fn vr_discovery_is_only_active_in_xr_and_routes_each_preview_once() {
    let ctx = Context::default();
    let mut open = true;
    let size = egui::vec2(400., 480.);
    let one = "inventory_preview_one";
    let two = "inventory_preview_two";
    assert!(!prepare(&ctx, one, &mut open, size));
    ctx.data_mut(|d| d.insert_temp(key().with("active"), true));
    for name in [one, one, two] {
        assert!(prepare(&ctx, name, &mut open, size));
    }
    let frame = ctx.data_mut(|d| d.remove_temp::<Frame>(key()).unwrap());
    assert_eq!(frame.requests.len(), 2);
    let id = Id::unique(one);
    assert!(dynamic(surface(id)) && surface(id) != surface(Id::unique(two)));
    ctx.data_mut(|d| d.insert_temp(id.with("xr-live"), true));
    assert!(!prepare(&ctx, one, &mut open, size));
    ctx.data_mut(|d| d.insert_temp(id.with("xr-close"), true));
    assert!(prepare(&ctx, one, &mut open, size) && !open);
}
