impl Picker {
    #[cfg(test)]
    pub(crate) fn complete(&mut self, result: Result<Option<ProjectLogo>, String>) {
        let (send, receive) = mpsc::channel();
        send.send(result).unwrap();
        self.receiver = Some(receive);
    }
}
