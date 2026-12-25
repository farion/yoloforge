// Keep native console output unchanged; diagnostic copies are masked at capture.
macro_rules! eprintln {
    ($($arg:tt)*) => {{
        let text = format!($($arg)*);
        factory_protocol::process_logs::record(text.clone());
        std::eprintln!("{}", text);
    }};
}
// The library currently only emits stderr; the binary uses both macros.
#[allow(unused_macros)]
macro_rules! println {
    ($($arg:tt)*) => {{
        let text = format!($($arg)*);
        factory_protocol::process_logs::record(text.clone());
        std::println!("{}", text);
    }};
}

#[cfg(test)]
#[path = "../tests/unit/process_logging/tests.rs"]
mod tests;
