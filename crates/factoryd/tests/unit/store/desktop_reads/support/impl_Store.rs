impl Store {
#[cfg(test)]
    fn desktop_view(&self, query: &ViewQuery) -> Result<DesktopRead> {
        self.desktop_view_with_online(query, &[])
    }
}
