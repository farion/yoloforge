//! Shared database-free fixtures exercise the production Git HTTP adapter.
use axum::{
    body::Body,
    extract::{OriginalUri, Path},
    http::{HeaderMap, Method},
    Router,
};
use std::path::PathBuf;

pub(crate) fn routes(app: Router, repository: PathBuf) -> Router {
    app.route(
        "/v1/runners/{runner}/git/{project}/{*path}",
        axum::routing::any(
            move |Path((_runner, _project, path)): Path<(String, String, String)>,
                  OriginalUri(uri): OriginalUri,
                  method: Method,
                  headers: HeaderMap,
                  body: Body| {
                let repository = repository.clone();
                async move {
                    assert!(headers.get("authorization").is_some());
                    assert!(headers.get(factory_protocol::RUNNER_HEADER).is_some());
                    assert_eq!(
                        headers[factory_protocol::VERSION_HEADER].to_str().unwrap(),
                        factory_protocol::PROTOCOL_VERSION.to_string()
                    );
                    factoryd::git_http::backend(repository, path, uri, method, headers, body)
                        .await
                        .unwrap()
                }
            },
        ),
    )
}
