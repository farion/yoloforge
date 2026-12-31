use factory_core::{Project, RequestId};
use factory_protocol::CreateProject;
use factoryd::store::Store;

pub fn create_project(store: &Store, name: &str, repository: &str) -> Project {
    store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            key: None,
            logo: None,
            name: name.into(),
            repository: repository.into(),
            base_branch: "main".into(),
        })
        .unwrap()
}
