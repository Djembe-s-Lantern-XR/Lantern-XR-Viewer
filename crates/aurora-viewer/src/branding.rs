//! Product artwork only. Keep the channel, profile, authentication and VR independent.
use egui::{Color32, TextureHandle, Ui, Vec2};
use std::sync::OnceLock;
use winit::window::Icon;

pub(crate) const EDITION: &str = "10.8 Public Beta 5";

pub(crate) static MARK: &[u8] = include_bytes!("../../../assets/lantern-xr/identity/Lantern-XR-Mark.png");

fn decode_icon(bytes: &[u8]) -> Option<Icon> {
    let rgba = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = rgba.dimensions();
    Icon::from_rgba(rgba.into_raw(), w, h).ok()
}

// The kit supplies a larger relative glyph at caption sizes. Preserve it independently
// of the large taskbar image. Reuse the decoded icons on recovery and detached windows.
pub(crate) fn window_icon() -> Option<Icon> {
    static ICON: OnceLock<Option<Icon>> = OnceLock::new();
    ICON.get_or_init(|| decode_icon(include_bytes!("../../../assets/lantern-xr/identity/Lantern-XR-32.png")))
        .clone()
}

#[cfg(windows)]
pub(crate) fn taskbar_icon() -> Option<Icon> {
    static ICON: OnceLock<Option<Icon>> = OnceLock::new();
    ICON.get_or_init(|| decode_icon(include_bytes!("../../../assets/lantern-xr/identity/Lantern-XR-128.png")))
        .clone()
}

const DARK: &[u8] = include_bytes!("../../../assets/lantern-xr/identity/Lantern-XR-Logo.png");
const LIGHT: &[u8] = include_bytes!("../../../assets/lantern-xr/identity/Lantern-XR-Logo-LightBG.png");

fn wordmark(ctx: &egui::Context, light: bool) -> Option<TextureHandle> {
    let key = egui::Id::unique(("login-brand", light));
    if let Some(handle) = ctx.data(|data| data.get_temp::<TextureHandle>(key)) {
        return Some(handle);
    }
    let rgba = image::load_from_memory(if light { LIGHT } else { DARK }).ok()?.into_rgba8();
    let image = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
    let handle = ctx.load_texture("login-brand", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|data| data.insert_temp(key, handle.clone()));
    Some(handle)
}

/// Stay inside the original height budget in both login layouts. Match the
/// active palette's foreground contrast, including user-selected light skins.
pub(crate) fn login_logo(ui: &mut Ui, ink: Color32, mark: &TextureHandle, height: f32) -> egui::Rect {
    let light = ink.intensity() < 0.5;
    let wide = wordmark(ui.ctx(), light);
    let width = (ui.available_width() * 0.88).max(1.);
    let image = wide
        .as_ref()
        .filter(|t| width * t.size_vec2().y / t.size_vec2().x >= 26.)
        .unwrap_or(mark);
    let size = image.size_vec2();
    let fit = (width / size.x).min(height / size.y);
    let (_, rect) = ui.allocate_space(Vec2::new(size.x * fit, height));
    let dest = egui::Rect::from_center_size(rect.center(), size * fit);
    ui.painter().image(
        image.id(),
        dest,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        Color32::WHITE,
    );
    rect
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn product_art_has_transparent_corners_and_correct_aspect() {
        for (bytes, square) in [(MARK, true), (LIGHT, false), (DARK, false)] {
            let img = image::load_from_memory(bytes).unwrap().into_rgba8();
            assert_eq!(img.get_pixel(0, 0)[3], 0);
            assert_eq!(img.width() == img.height(), square);
            assert!(img.pixels().any(|p| p[3] > 200));
        }
        assert!(window_icon().is_some());
        #[cfg(windows)]
        assert!(taskbar_icon().is_some());
    }
}
