// Keep native console output unchanged; diagnostic copies are masked at capture.
macro_rules! eprintln {
    ($($arg:tt)*) => {{
        let text = format!($($arg)*);
        factory_protocol::process_logs::record(text.clone());
        std::eprintln!("{}", text);
    }};
}
macro_rules! println {
    ($($arg:tt)*) => {{
        let text = format!($($arg)*);
        factory_protocol::process_logs::record(text.clone());
        std::println!("{}", text);
    }};
}
