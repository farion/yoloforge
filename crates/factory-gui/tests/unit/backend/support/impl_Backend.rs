impl Backend {
    pub(crate) fn preview_server_for_test(&mut self, url: &str) {
        self.shared.borrow().reads.online.send_replace(true);
        self.client = Some(
            FactoryClient::new_desktop(
                url,
                "desktop-preview-test-token-at-least-32-bytes",
                RequestId::new(),
            )
            .unwrap(),
        );
    }

    #[cfg(test)]
    pub(crate) fn use_manual_snapshots_for_test(&mut self) {
        self.manual_snapshots = true;
    }

    #[cfg(test)]
    pub(crate) fn emit_for_test(&self, event: Event) {
        self.sender().send(event);
    }
}
