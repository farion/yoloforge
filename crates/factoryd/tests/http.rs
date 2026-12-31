use factory_core::*;
use factory_protocol::*;
use reqwest::{Client, StatusCode};

const TOKEN: &str = "test-only-credential-0123456789abcdef";

struct Server {
    url: String,
    task: tokio::task::JoinHandle<()>,
    store: factoryd::store::Store,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}
async fn server() -> Server {
    server_with_proxy(None).await
}
async fn server_with_proxy(proxy: Option<factoryd::TrustedClientProxy>) -> Server {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    // Schema/pool initialization is synchronous; finish it before starting
    // client request deadlines on the current-thread test runtime.
    let store = factoryd::store::Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let fixture_store = store.clone();
    let task = tokio::spawn(async move {
        let router = factoryd::router(TOKEN, store);
        let router = match proxy {
            Some(proxy) => router.layer(axum::Extension(proxy)),
            None => router,
        };
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    Server {
        url,
        task,
        store: fixture_store,
    }
}
fn runner() -> RegisterRunner {
    RegisterRunner {
        capabilities: vec![],
        id: RunnerId::new(),
        instance_id: InstanceId::new(),
        name: "laptop".into(),
        location: RunnerLocation::Local,
        version: "0.1.0".into(),
        opencode: OpenCodeStatus::NotConfigured,
    }
}
fn request(
    client: &Client,
    server: &Server,
    method: reqwest::Method,
    path: &str,
) -> reqwest::RequestBuilder {
    client
        .request(method, format!("{}{path}", server.url))
        .bearer_auth(TOKEN)
        .header(
            VERSION_HEADER,
            factory_protocol::PROTOCOL_VERSION.to_string(),
        )
}

#[path = "http/authentication.rs"]
mod authentication;
#[path = "http/management.rs"]
mod management;
#[path = "http/presence.rs"]
mod presence;
#[path = "http/resources.rs"]
mod resources;
