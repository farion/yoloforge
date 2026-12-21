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
mod tests {
    #[test]
    fn stateless_server_console_messages_reach_the_shared_process_buffer() {
        let marker = format!("Server diagnostic {}", factory_core::RequestId::new());
        eprintln!("{marker}");
        println!("{marker}");
        let page = factory_protocol::process_logs::page(&Default::default());
        let factory_protocol::runner_diagnostics::Page::Ok { lines, .. } = page else { panic!() };
        assert_eq!(lines.iter().filter(|line| line.text == marker).count(), 2);
    }
}
