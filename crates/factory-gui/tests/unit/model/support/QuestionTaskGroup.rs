#[cfg(test)]
pub struct QuestionTaskGroup<'a> {
    pub command: &'a RunnerCommand,
    pub questions: Vec<Question>,
}
