use super::*;

#[test]
fn stateless_report_compression_preserves_json_and_legacy_servers() {
    let base="http://127.0.0.1:7432";
    let client=FactoryClient::new(base,&"t".repeat(32)).unwrap();
    let build=|value:&str|client.session_report(client.http.put(base),&value).unwrap().build().unwrap();
    let text="λ\n\0Tool output and native messages".repeat(800);
    let legacy=build(&text);
    assert!(!legacy.headers().contains_key(header::CONTENT_ENCODING));
    client.gzip_reports.store(true,std::sync::atomic::Ordering::Relaxed);
    assert!(!build("short").headers().contains_key(header::CONTENT_ENCODING));
    let compressed=build(&text);
    assert_eq!(compressed.headers()[header::CONTENT_ENCODING],"gzip");
    let bytes=compressed.body().unwrap().as_bytes().unwrap();
    let mut decoded=Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(bytes),&mut decoded).unwrap();
    assert_eq!(decoded,legacy.body().unwrap().as_bytes().unwrap());
    assert!(bytes.len()*5<decoded.len());
}
