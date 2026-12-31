#[cfg(test)]
impl FromIterator<FactoryEvent> for Events {
    fn from_iter<T: IntoIterator<Item = FactoryEvent>>(events: T) -> Self {
        let mut result = Self::default();
        for event in events {
            result.push(event);
        }
        result
    }
}
