//! Opt-in offline Vulkan readback of real widgets. No account or XR session.
use super::*;
use aurora_render::{egui_wgpu, wgpu};
#[test]
fn vr_offscreen_native_and_window_settings() {
    let Some(dir) = std::env::var_os("AURORA_XR_FIXTURE_DIR") else {
        return;
    };
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = futures_lite::future::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = futures_lite::future::block_on(adapter.request_device(&Default::default())).unwrap();
    let theme = crate::theme::Theme::default();
    let palette = theme.palette();
    let ctx = egui::Context::default();
    theme.apply(&ctx, 1.);
    let _ = crate::ui::fonts::apply(&ctx, "Inter");
    let mut arms = ArmSettings {
        enabled: true,
        source: [ArmSource::Joints; 2],
        fingers: true,
        ..Default::default()
    };
    let mut draft = gear::Draft::sample();
    let mut icons = crate::ui::icons::Icons::load(&ctx, None);
    let mut opts = vr_workspace_file::Toolbar::default();
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut painter = egui_wgpu::Renderer::new(&device, format, Default::default());
    let [w, h] = [1280, 1536];
    let size = wgpu::Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: 1,
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    let mut time = 0.;
    for name in [
        "tracking",
        "interface",
        "physical",
        "physical_confirm",
        "desktop",
        "window",
        "toolbar",
        "wrist",
        "desktop-object",
        "xr-object",
        "desktop-avatar",
        "xr-avatar",
        "desktop-pie",
        "xr-pie",
    ] {
        use crate::ui::context as menu;
        let mut prefs = menu::Preferences::default();
        let mut customize_menu = menu::Customization::default();
        let mut facts = menu::Facts::default();
        facts.object.owned = true;
        facts.object.edit = true;
        let id = uuid::Uuid::from_u128(976);
        let target = if name.ends_with("avatar") {
            menu::Target::Avatar {
                id,
                own: false,
                attachment: None,
            }
        } else {
            menu::Target::Object {
                key: crate::world::objects::ObjKey { region: 1, local_id: 976 },
                full_id: id,
                offset: glam::Vec3::ZERO,
            }
        };
        let mut pop = Some(menu::ContextMenu {
            pos: if name.ends_with("pie") {
                egui::pos2(320., 384.)
            } else {
                egui::pos2(4., 54.)
            },
            point: glam::Vec3::ZERO,
            target,
            pie_path: Vec::new(),
            pie_input_frame: None,
        });
        for _ in 0..4 {
            // Settle the native popup fade before comparing equivalent surfaces.
            time += 0.4;
            let mut input = egui::RawInput {
                time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640., 768.))),
                ..Default::default()
            };
            input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(2.);
            let output = ctx.run_ui(input, |ui| {
                crate::ui::spatial_style::configure(ui.ctx(), (!name.starts_with("desktop")).then_some(opts.finish));
                crate::ui::spatial_style::surface(ui, &palette);
                if name.contains('-') {
                    if name.starts_with("xr-") {
                        ui.label(aurora_i18n::tr!("area-search-actions"));
                    }
                    menu::show(
                        ui.ctx(),
                        &palette,
                        &mut pop,
                        &facts,
                        name.ends_with("pie"),
                        &mut prefs,
                        &mut customize_menu,
                    );
                    return;
                }
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(palette.panel).inner_margin(10))
                    .show(ui, |ui| match name {
                        "interface" => {
                            opts.interface.curved = true;
                            opts.interface.ui(ui);
                        }
                        "physical" | "physical_confirm" => {
                            ui.spacing_mut().interact_size.y = 44.;
                            ui.spacing_mut().icon_width = 24.;
                            ui.spacing_mut().item_spacing = egui::vec2(8., 7.);
                            physical::Physical::example(name == "physical_confirm").workspace_ui(ui, &palette, true);
                        }
                        "desktop" => {
                            use crate::ui::widgets::*;
                            ui.heading("Aurora");
                            dialog_text(ui, "Desktop dialog");
                            dialog_buttons(
                                ui,
                                &palette,
                                &[
                                    DialogButton {
                                        icon: "x",
                                        label: "Cancel",
                                        enabled: true,
                                        kind: ActionKind::Flat,
                                    },
                                    DialogButton {
                                        icon: "check",
                                        label: "Apply",
                                        enabled: true,
                                        kind: ActionKind::Primary,
                                    },
                                ],
                                32.,
                            );
                            ui.separator();
                            ui.ctx().data_mut(|d| d.insert_temp(toolbar_preferences_id(), opts.clone()));
                            toolbar_preferences(ui, &palette);
                        }
                        "tracking" => {
                            let id = toolbar_preferences_id();
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(id, opts.clone());
                                d.insert_temp(id.with("section"), 16usize);
                                d.insert_temp(id.with("arms"), arms);
                            });
                            toolbar_preferences(ui, &palette);
                        }
                        "wrist" => {
                            opts.wrist_preset();
                            let mut status = Status::default();
                            status.strip.time = "12:00 SLT".into();
                            status.strip.fps = 72.;
                            status.strip.money = "L$ 100".into();
                            let mut controls = Controls::default();
                            chrome(ui, "Aurora", &palette, 1., true, &mut controls);
                            strip::bands(ui, &opts, &mut status, false);
                            toolbar_row(
                                ui,
                                &palette,
                                &mut icons,
                                &opts,
                                &[(VrWindowId(7), "Chat".into(), Visibility::Visible, true, true)],
                                &status,
                            );
                            strip::bands(ui, &opts, &mut status, true);
                            wrist_controls(ui, &opts, &mut arms);
                            let frame = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640., ui.min_rect().bottom() + 12.));
                            crate::ui::spatial_style::bezel(ui, &palette, frame, true, 1.);
                        }
                        "window" => {
                            chrome(
                                ui,
                                "Application",
                                &palette,
                                1.,
                                true,
                                &mut Controls {
                                    allow_keys: true,
                                    pinned: true,
                                    ..Default::default()
                                },
                            );
                            draft.draw(ui, &palette, &mut None);
                        }
                        _ => {
                            chrome(ui, "Toolbar", &palette, 1., true, &mut Controls::default());
                            opts.sections = [true; 3];
                            let mut status = Status {
                                header: "12:00 SLT    72 FPS".into(),
                                ..Default::default()
                            };
                            strip::bands(ui, &opts, &mut status, false);
                            toolbar_row(ui, &palette, &mut icons, &opts, &[], &status);
                            wrist_controls(ui, &opts, &mut arms);
                            customize(ui, &mut opts);
                        }
                    });
            });
            for (id, delta) in &output.textures_delta.set {
                for patch in delta {
                    painter.update_texture(&device, &queue, *id, patch);
                }
            }
            let screen = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [w, h],
                pixels_per_point: output.pixels_per_point,
            };
            let shapes = ctx.tessellate(output.shapes, output.pixels_per_point);
            let mut encoder = device.create_command_encoder(&Default::default());
            let mut c = painter.update_buffers(&device, &queue, &mut encoder, &shapes, &screen);
            {
                let mut pass = encoder
                    .begin_render_pass(&wgpu::RenderPassDescriptor {
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        ..Default::default()
                    })
                    .forget_lifetime();
                painter.render(&mut pass, &shapes, &screen);
            }
            c.push(encoder.finish());
            queue.submit(c);
            for id in &output.textures_delta.free {
                painter.free_texture(id);
            }
        }
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(w * h * 4),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &read,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: None,
                },
            },
            size,
        );
        queue.submit([encoder.finish()]);
        read.map_async(wgpu::MapMode::Read, .., |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = read.get_mapped_range(..).unwrap();
        image::save_buffer(
            std::path::PathBuf::from(&dir).join(format!("{name}.png")),
            &bytes,
            w,
            h,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
}
