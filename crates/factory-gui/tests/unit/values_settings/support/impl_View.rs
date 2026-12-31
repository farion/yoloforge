impl View {
    #[cfg(test)]
    pub(crate) fn test_catalog(project: ProjectId) -> Self {
        Self {
            catalog: Some(Catalog {
                entries: vec![Entry {
                    metadata: factory_protocol::settings_values::Metadata {
                        input: factory_protocol::settings_values::Input {
                            key: "EXISTING".into(),
                            kind: Kind::Value,
                        },
                        description: "Fixture value".into(),
                    },
                    grants: Grants::default(),
                    shadows_factory: false,
                    value: Some("fixture".into()),
                }],
                projects: vec![factory_protocol::settings_values::ProjectChoice {
                    id: project,
                    name: "Fixture Project".into(),
                }],
                agents: [
                    "implementer",
                    "reviewer",
                    "merger",
                    "integrator",
                    "direct",
                    "memorizer",
                ]
                .map(str::to_owned)
                .to_vec(),
                workflows: ["implementation", "release"].map(str::to_owned).to_vec(),
            }),
            ..Self::default()
        }
    }
}
