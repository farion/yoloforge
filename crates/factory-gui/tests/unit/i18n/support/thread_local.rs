#[cfg(test)]
thread_local! {
    // Legacy geometry tests explicitly use German; bilingual tests select their locale.
    static GERMAN: Cell<bool> = const { Cell::new(true) };
}
