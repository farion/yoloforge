#[cfg(test)]
pub(crate) fn enter_key_events(keycode: Keycode, keymod: Mod, repeat: bool) -> Vec<egui::Event> {
    let mut input = NativeInput::default();
    let down = Event::KeyDown {
        timestamp: 0,
        window_id: 1,
        keycode: Some(keycode),
        scancode: None,
        keymod,
        repeat,
        which: 0,
        raw: 0,
    };
    input.event(&down, 1, 1.0);
    if !repeat {
        let up = Event::KeyUp {
            timestamp: 0,
            window_id: 1,
            keycode: Some(keycode),
            scancode: None,
            keymod,
            repeat: false,
            which: 0,
            raw: 0,
        };
        input.event(&up, 1, 1.0);
    }
    input.raw.take().events
}
