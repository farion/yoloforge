use super::*;

impl NativeInput {
    pub(super) fn paste<T>(
        &mut self,
        target: Option<T>,
        image: impl FnOnce() -> Result<Option<ClipboardImage>, String>,
        text: impl FnOnce() -> Option<String>,
    ) -> Option<(T, Result<ClipboardImage, String>)> {
        if let Some(target) = target {
            match image() {
                Ok(Some(image)) => return Some((target, Ok(image))),
                Err(e) => return Some((target, Err(e))),
                Ok(None) => {}
            }
        }
        if let Some(text) = text().filter(|text| !text.is_empty()) {
            self.raw
                .events
                .push(egui::Event::Paste(text.replace("\r\n", "\n")));
        }
        None
    }

    pub(super) fn event(&mut self, event: &Event, window: u32, factor: f32) {
        if event.get_window_id().is_some_and(|id| id != window) {
            return;
        }
        match event {
            Event::DropBegin { .. } => {
                self.dragging = true;
                self.raw.hovered_files = vec![egui::HoveredFile::default()];
            }
            Event::DropFile { filename, .. } => {
                self.raw.hovered_files.clear();
                self.raw.dropped_files.push(egui::DroppedFile {
                    path: Some(PathBuf::from(filename)),
                    ..Default::default()
                });
            }
            Event::DropComplete { .. } => {
                self.dragging = false;
                self.raw.hovered_files.clear();
            }
            Event::MouseMotion { x, y, .. } => self.raw.events.push(egui::Event::PointerMoved(
                egui::pos2(x * factor, y * factor),
            )),
            Event::MouseButtonDown {
                mouse_btn, x, y, ..
            }
            | Event::MouseButtonUp {
                mouse_btn, x, y, ..
            } => {
                let button = match mouse_btn {
                    MouseButton::Left => egui::PointerButton::Primary,
                    MouseButton::Right => egui::PointerButton::Secondary,
                    MouseButton::Middle => egui::PointerButton::Middle,
                    MouseButton::X1 => egui::PointerButton::Extra1,
                    MouseButton::X2 => egui::PointerButton::Extra2,
                    _ => return,
                };
                self.raw.events.push(egui::Event::PointerButton {
                    pos: egui::pos2(x * factor, y * factor),
                    button,
                    pressed: matches!(event, Event::MouseButtonDown { .. }),
                    modifiers: self.raw.modifiers,
                });
            }
            Event::MouseWheel {
                x, y, direction, ..
            } => {
                let sign = if *direction == sdl3::mouse::MouseWheelDirection::Flipped {
                    -1.0
                } else {
                    1.0
                };
                self.raw.events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    // SDL x is positive when scrolling right; egui deltas describe
                    // content motion, so scrolling right must move content left.
                    // The vertical conventions already agree.
                    delta: egui::vec2(-x * sign, y * sign),
                    modifiers: self.raw.modifiers,
                });
            }
            Event::KeyDown {
                keycode,
                keymod,
                repeat,
                ..
            }
            | Event::KeyUp {
                keycode,
                keymod,
                repeat,
                ..
            } => {
                self.raw.modifiers = modifiers(*keymod);
                let pressed = matches!(event, Event::KeyDown { .. });
                if let Some(key) = keycode.and_then(key) {
                    // Enter confirms an IME composition, not the form. Drop
                    // native unshifted repeats before egui recomputes `repeat`
                    // (e.g. when the first keydown occurred outside our window).
                    if key == egui::Key::Enter
                        && pressed
                        && (self.composing || (*repeat && !self.raw.modifiers.shift))
                    {
                        return;
                    }
                    // egui recomputes `repeat` from its own key state. A native
                    // repeat after focus changes must never become a second ESC.
                    if key == egui::Key::Escape && pressed && *repeat {
                        return;
                    }
                    self.raw.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: *repeat,
                        modifiers: self.raw.modifiers,
                    });
                    if pressed && self.raw.modifiers.command {
                        match key {
                            egui::Key::C => self.raw.events.push(egui::Event::Copy),
                            egui::Key::X => self.raw.events.push(egui::Event::Cut),
                            _ => {}
                        }
                    }
                }
            }
            Event::TextEditing { text, .. } => {
                if text.is_empty() {
                    if self.composing {
                        self.raw
                            .events
                            .push(egui::Event::Ime(egui::ImeEvent::Preedit(String::new())));
                        self.raw
                            .events
                            .push(egui::Event::Ime(egui::ImeEvent::Disabled));
                        self.composing = false;
                    }
                    return;
                }
                if !self.composing {
                    self.raw
                        .events
                        .push(egui::Event::Ime(egui::ImeEvent::Enabled));
                    self.composing = true;
                }
                self.raw
                    .events
                    .push(egui::Event::Ime(egui::ImeEvent::Preedit(text.clone())));
            }
            Event::TextInput { text, .. } => {
                if self.composing {
                    self.raw
                        .events
                        .push(egui::Event::Ime(egui::ImeEvent::Commit(text.clone())));
                    self.raw
                        .events
                        .push(egui::Event::Ime(egui::ImeEvent::Disabled));
                    self.composing = false;
                } else if (!self.raw.modifiers.ctrl || self.raw.modifiers.alt)
                    && !self.raw.modifiers.mac_cmd
                {
                    self.raw.events.push(egui::Event::Text(text.clone()));
                }
            }
            Event::Window {
                win_event: WindowEvent::MouseLeave,
                ..
            } => self.raw.events.push(egui::Event::PointerGone),
            Event::Window {
                win_event: WindowEvent::FocusGained,
                ..
            } => {
                self.raw.focused = true;
                self.raw.events.push(egui::Event::WindowFocused(true));
            }
            Event::Window {
                win_event: WindowEvent::FocusLost,
                ..
            } => {
                self.raw.focused = false;
                self.raw.modifiers = egui::Modifiers::NONE;
                if self.composing {
                    self.raw
                        .events
                        .push(egui::Event::Ime(egui::ImeEvent::Disabled));
                    self.composing = false;
                }
                self.raw.events.push(egui::Event::WindowFocused(false));
            }
            _ => {}
        }
    }
}

pub(super) fn modifiers(value: Mod) -> egui::Modifiers {
    let ctrl = value.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD);
    let mac_cmd = cfg!(target_os = "macos") && value.intersects(Mod::LGUIMOD | Mod::RGUIMOD);
    egui::Modifiers {
        alt: value.intersects(Mod::LALTMOD | Mod::RALTMOD),
        shift: value.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD),
        ctrl,
        mac_cmd,
        command: if cfg!(target_os = "macos") {
            mac_cmd
        } else {
            ctrl
        },
    }
}

pub(super) fn key(code: Keycode) -> Option<egui::Key> {
    use egui::Key;
    Some(match code {
        Keycode::Left => Key::ArrowLeft,
        Keycode::Right => Key::ArrowRight,
        Keycode::Up => Key::ArrowUp,
        Keycode::Down => Key::ArrowDown,
        Keycode::Return | Keycode::KpEnter => Key::Enter,
        Keycode::Kp0 => Key::Num0,
        Keycode::Kp1 => Key::Num1,
        Keycode::Kp2 => Key::Num2,
        Keycode::Kp3 => Key::Num3,
        Keycode::Kp4 => Key::Num4,
        Keycode::Kp5 => Key::Num5,
        Keycode::Kp6 => Key::Num6,
        Keycode::Kp7 => Key::Num7,
        Keycode::Kp8 => Key::Num8,
        Keycode::Kp9 => Key::Num9,
        _ => Key::from_name(&code.name())?,
    })
}

pub(super) fn system_cursor(icon: egui::CursorIcon) -> SystemCursor {
    use egui::CursorIcon as C;
    match icon {
        C::PointingHand | C::Grab => SystemCursor::Hand,
        C::Text | C::VerticalText => SystemCursor::IBeam,
        C::Crosshair => SystemCursor::Crosshair,
        C::Grabbing | C::Move | C::AllScroll => SystemCursor::SizeAll,
        C::ResizeHorizontal | C::ResizeEast | C::ResizeWest => SystemCursor::SizeWE,
        C::ResizeVertical | C::ResizeNorth | C::ResizeSouth => SystemCursor::SizeNS,
        C::ResizeNeSw | C::ResizeNorthEast | C::ResizeSouthWest => SystemCursor::SizeNESW,
        C::ResizeNwSe | C::ResizeNorthWest | C::ResizeSouthEast => SystemCursor::SizeNWSE,
        C::NoDrop | C::NotAllowed => SystemCursor::No,
        C::Wait => SystemCursor::Wait,
        C::Progress => SystemCursor::WaitArrow,
        _ => SystemCursor::Arrow,
    }
}
