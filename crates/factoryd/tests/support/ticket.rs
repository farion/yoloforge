use factory_core::{ProjectId, RequestId, Ticket};
use factory_protocol::CreateTicket;
use factoryd::store::Store;

pub fn create_ticket(store: &Store, project_id: ProjectId) -> Ticket {
    store
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id,
            title: "task".into(),
            description: String::new(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap()
}
