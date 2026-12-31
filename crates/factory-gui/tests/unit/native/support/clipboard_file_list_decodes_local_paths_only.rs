#[cfg(test)]
#[test]
fn clipboard_file_list_decodes_local_paths_only() {
    #[cfg(windows)]
    let (uri, path) = (
        "file:///C:/Temp/zwei%20Worte.txt",
        r"C:\Temp\zwei Worte.txt",
    );
    #[cfg(not(windows))]
    let (uri, path) = ("file:///tmp/zwei%20Worte.txt", "/tmp/zwei Worte.txt");

    let clipboard = format!("copy\r\n# comment\r\n{uri}\r\nhttps://example.org/file\r\n");
    assert_eq!(clipboard_file_paths(&clipboard), [PathBuf::from(path)]);
}
