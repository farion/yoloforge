#[cfg(test)]
pub(crate) fn clipboard_text_events(
    target: factory_core::RequestId,
    text: String,
) -> Vec<egui::Event> {
    let mut input = NativeInput::default();
    assert!(input
        .paste(Some(target), || Ok(None), || Some(text))
        .is_none());
    input.raw.take().events
}
