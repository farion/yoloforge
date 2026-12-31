//! Native GLB view. Parsing and rendering belong to three-d, never to the file transport.
use std::sync::{Arc, Mutex};
use three_d::*;

pub(crate) fn is_glb(target: &str) -> bool {
    let path = target.split(['#', '?']).next().unwrap_or_default();
    path.rsplit('.')
        .next()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("glb"))
}

pub(crate) fn decode(bytes: Vec<u8>) -> anyhow::Result<CpuModel> {
    // RawAssets only sees these bytes: missing/external resources cannot read disk or network.
    std::panic::catch_unwind(|| {
        anyhow::ensure!(bytes.starts_with(b"glTF"), "Invalid GLB header");
        let mut assets = three_d_asset::io::RawAssets::new();
        assets.insert("model.glb", bytes);
        let mut model: CpuModel = assets.deserialize("model.glb")?;
        anyhow::ensure!(!model.geometries.is_empty(), "GLB contains no geometry");
        for geometry in &mut model.geometries {
            if let CpuGeometry::Triangles(mesh) = &mut geometry.geometry {
                mesh.validate()?;
                if mesh.normals.is_none() {
                    mesh.compute_normals();
                }
            }
        }
        Ok(model)
    })
    .unwrap_or_else(|_| Err(anyhow::anyhow!("Invalid or unsupported GLB")))
}

#[derive(Clone)]
pub(crate) struct Handle(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    pending: Option<tokio::sync::oneshot::Receiver<anyhow::Result<CpuModel>>>,
    cpu: Option<CpuModel>,
    renderer: Option<Renderer>,
    error: Option<String>,
    input: Input,
}

#[derive(Default)]
struct Input {
    orbit: egui::Vec2,
    pan: egui::Vec2,
    zoom: f32,
    reset: bool,
}

struct Renderer {
    context: Context,
    model: Model<PhysicalMaterial>,
    camera: Camera,
    center: Vec3,
    radius: f32,
    lights: [AmbientLight; 1],
    sun: DirectionalLight,
}

pub(crate) fn id() -> egui::Id {
    egui::Id::new("glb-preview")
}
pub(crate) fn context_id() -> egui::Id {
    id().with("context")
}

impl Handle {
    pub(crate) fn loading(
        receive: tokio::sync::oneshot::Receiver<anyhow::Result<CpuModel>>,
    ) -> Self {
        Self(Arc::new(Mutex::new(State {
            pending: Some(receive),
            ..Default::default()
        })))
    }

    pub(crate) fn show(&self, ui: &mut egui::Ui, size: egui::Vec2) {
        let mut state = self.0.lock().unwrap();
        if let Some(pending) = &mut state.pending {
            use tokio::sync::oneshot::error::TryRecvError;
            match pending.try_recv() {
                Err(TryRecvError::Empty) => {
                    crate::skeleton::show(ui, crate::skeleton::Kind::History);
                    return;
                }
                Err(TryRecvError::Closed) => {
                    state.error =
                        Some(crate::tr!("Das 3D-Modell konnte nicht geladen werden.").into())
                }
                Ok(Err(error)) => {
                    state.error = Some(format!(
                        "{} {error}",
                        crate::tr!("Das 3D-Modell konnte nicht geladen werden.")
                    ))
                }
                Ok(Ok(cpu)) => state.cpu = Some(cpu),
            }
            state.pending = None;
        }
        if let Some(error) = &state.error {
            ui.colored_label(crate::app::RED, error);
            return;
        }
        let Some(gl) = ui
            .ctx()
            .data(|d| d.get_temp::<Arc<three_d::context::Context>>(context_id()))
        else {
            ui.colored_label(
                crate::app::RED,
                crate::tr!("Die 3D-Vorschau benötigt einen verfügbaren Grafiktreiber."),
            );
            return;
        };
        let reset = ui.button(crate::tr!("Ansicht zurücksetzen"));
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(id().with("reset"), reset.rect));
        if reset.clicked() {
            state.input.reset = true;
        }
        ui.label(crate::tr!(
            "Ziehen: drehen · Rechts ziehen: verschieben · Mausrad: Zoom"
        ));
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::drag());
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(id().with("surface"), rect));
        // A press may share a frame with motion that happened before the press.
        let delta = if response.drag_started() {
            response.total_drag_delta().unwrap_or_default()
        } else {
            response.drag_delta()
        };
        if response.dragged_by(egui::PointerButton::Primary) {
            state.input.orbit += delta;
        }
        if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
        {
            state.input.pan += delta;
        }
        if response.hovered() {
            state.input.zoom += ui.input_mut(|i| {
                let delta = i.smooth_scroll_delta.y;
                i.smooth_scroll_delta = egui::Vec2::ZERO;
                delta
            });
        }
        drop(state);
        let handle = self.clone();
        let ctx = ui.ctx().clone();
        ui.painter().add(egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                let viewport = info.viewport_in_pixels();
                if viewport.width_px <= 0 || viewport.height_px <= 0 {
                    return;
                }
                let mut state = handle.0.lock().unwrap();
                if state.renderer.is_none() && state.error.is_none() {
                    if let Some(cpu) = state.cpu.take() {
                        match Renderer::new(gl.clone(), &cpu) {
                            Ok(renderer) => {
                                state.renderer = Some(renderer);
                                state.input.reset = true;
                            }
                            Err(error) => {
                                state.error = Some(format!(
                                    "{} {error}",
                                    crate::tr!("Das 3D-Modell konnte nicht geladen werden.")
                                ));
                                ctx.request_repaint();
                            }
                        }
                    }
                }
                let input = std::mem::take(&mut state.input);
                if let Some(renderer) = &mut state.renderer {
                    renderer.paint(&info, painter, input);
                }
            })),
        });
    }
}

impl Renderer {
    fn new(gl: Arc<three_d::context::Context>, cpu: &CpuModel) -> anyhow::Result<Self> {
        let context = Context::from_gl_context(gl)?;
        let model = Model::<PhysicalMaterial>::new(&context, cpu)?;
        anyhow::ensure!(!model.is_empty(), "GLB contains no triangle meshes");
        let mut bounds = AxisAlignedBoundingBox::EMPTY;
        for part in model.iter() {
            bounds.expand_with_aabb(part.aabb());
        }
        let center = bounds.center();
        let radius = bounds.size().magnitude() * 0.5;
        anyhow::ensure!(
            center.x.is_finite()
                && center.y.is_finite()
                && center.z.is_finite()
                && radius.is_finite()
                && radius > 0.0,
            "GLB has invalid bounds"
        );
        let camera = Self::camera(center, radius, Viewport::new_at_origo(1, 1));
        let lights = [AmbientLight::new(&context, 0.7, Srgba::WHITE)];
        let sun = DirectionalLight::new(&context, 3.0, Srgba::WHITE, vec3(-1.0, -1.0, -1.0));
        Ok(Self {
            context,
            model,
            camera,
            center,
            radius,
            lights,
            sun,
        })
    }

    fn camera(center: Vec3, radius: f32, viewport: Viewport) -> Camera {
        // Fit a bounding sphere even in portrait aspect ratios.
        let aspect = viewport.width as f32 / viewport.height.max(1) as f32;
        let distance = radius * 3.0 / aspect.min(1.0);
        Camera::new_perspective(
            viewport,
            center + vec3(0.0, 0.0, distance),
            center,
            vec3(0.0, 1.0, 0.0),
            degrees(45.0),
            radius * 0.001,
            radius * 1000.0,
        )
    }

    fn paint(
        &mut self,
        info: &egui::PaintCallbackInfo,
        painter: &egui_glow::Painter,
        input: Input,
    ) {
        let pixels = info.viewport_in_pixels();
        let viewport = Viewport {
            x: pixels.left_px,
            y: pixels.from_bottom_px,
            width: pixels.width_px as u32,
            height: pixels.height_px as u32,
        };
        if input.reset {
            self.camera = Self::camera(self.center, self.radius, viewport);
        }
        self.camera.set_viewport(viewport);
        let target = self.camera.target();
        if input.orbit != egui::Vec2::ZERO {
            self.camera.rotate_around_with_fixed_up(
                target,
                input.orbit.x * 0.01,
                input.orbit.y * 0.01,
            );
        }
        let distance = self.camera.position().distance(self.camera.target());
        let right = self.camera.right_direction();
        let up = self.camera.up();
        if input.pan != egui::Vec2::ZERO {
            self.camera.translate(
                (right * -input.pan.x + up * input.pan.y) * distance * 0.8
                    / viewport.height.max(1) as f32
                    * info.pixels_per_point,
            );
        }
        if input.zoom != 0.0 {
            let target = self.camera.target();
            self.camera.zoom_towards(
                target,
                distance * (1.0 - (-input.zoom * 0.002).exp()),
                self.radius * 0.01,
                self.radius * 100.0,
            );
        }
        // Retain egui's framebuffer (including its optional intermediate framebuffer).
        let framebuffer = painter
            .intermediate_fbo()
            .map(|f| three_d::context::NativeFramebuffer(f.0));
        let target = match framebuffer {
            Some(f) => RenderTarget::from_framebuffer(
                &self.context,
                info.screen_size_px[0],
                info.screen_size_px[1],
                f,
            ),
            None => RenderTarget::screen(
                &self.context,
                info.screen_size_px[0],
                info.screen_size_px[1],
            ),
        };
        // The UI clip can include the dialog controls; only clear the model's own rectangle.
        let clip = egui::PaintCallbackInfo {
            viewport: info.viewport,
            clip_rect: info.clip_rect.intersect(info.viewport),
            pixels_per_point: info.pixels_per_point,
            screen_size_px: info.screen_size_px,
        }
        .clip_rect_in_pixels();
        let scissor = ScissorBox {
            x: clip.left_px,
            y: clip.from_bottom_px,
            width: clip.width_px as u32,
            height: clip.height_px as u32,
        };
        target
            .clear_partially(
                scissor,
                ClearState::color_and_depth(0.08, 0.09, 0.11, 1.0, 1.0),
            )
            .render_partially(
                scissor,
                &self.camera,
                &self.model,
                &[&self.lights[0], &self.sun],
            );
        // The framebuffer is owned by egui, not three-d.
        let _ = target.into_framebuffer();
    }
}

#[cfg(test)]
#[path = "../tests/unit/glb_preview.rs"]
pub(crate) mod tests;
