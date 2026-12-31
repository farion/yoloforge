impl FormDialog {
    #[cfg(test)]
    pub(crate) fn complete_project_import_picker(&mut self, path: Option<String>) {
        let (send, receive) = std::sync::mpsc::channel();
        send.send(path).unwrap();
        self.folder_picker = Some(receive);
    }
}
