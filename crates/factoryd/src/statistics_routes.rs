use super::*;

pub(super) async fn intent(State(app): State<App>, Path(id): Path<TicketId>) -> Response {
    db_call(RequestId::new(), move || {
        app.store.statistics("intent", &id.to_string())
    })
    .await
}
pub(super) async fn chat(State(app): State<App>, Path(id): Path<CommandId>) -> Response {
    db_call(RequestId::new(), move || {
        app.store.statistics("chat", &id.to_string())
    })
    .await
}
