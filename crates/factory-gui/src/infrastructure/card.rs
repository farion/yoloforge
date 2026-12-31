// Measured card content: availability, Git state and problems stay independent.
struct CardRow {
    #[cfg(test)]
    key: &'static str,
    y: f32,
    galley: std::sync::Arc<egui::Galley>,
    color: Color32,
}
struct CardLayout {
    height: f32,
    rows: Vec<CardRow>,
}

fn problem_summary(node: &Node) -> (String, Color32) {
    let text = match node.problems.len() {
        0 => crate::tr!("Probleme: keine").into(),
        1 => crate::tr!("1 Problem").into(),
        count => crate::tr!("{} Probleme", count),
    };
    let color = if node.problems.is_empty() {
        MUTED
    } else if node.problems.iter().any(|(_, color)| *color == RED) {
        RED
    } else {
        AMBER
    };
    (text, color)
}

fn problem_tooltip(ui: &mut egui::Ui, node: &Node) {
    crate::design::tooltip_heading(ui, node.icon, &node.title, node.color);
    if node.problems.is_empty() {
        ui.label(crate::tr!("Probleme: keine"));
    } else {
        crate::design::tooltip_section(ui, crate::tr!("Probleme"));
        for (problem, color) in &node.problems {
            ui.add(egui::Label::new(egui::RichText::new(problem).color(*color)).wrap());
        }
    }
}

fn card_layout(ui: &egui::Ui, node: &Node, width: f32) -> CardLayout {
    let mut rows = Vec::new();
    let mut y = 42.0;
    let mut push = |_key, text: String, size, color, wrap| {
        if text.is_empty() {
            return;
        }
        let mut job = crate::design::elided_text_job(
            text,
            FontId::proportional(size),
            color,
            width - 28.0,
            if wrap { usize::MAX } else { 1 },
        );
        if wrap {
            job.wrap.break_anywhere = true;
        }
        let galley = ui.painter().layout_job(job);
        let height = galley.size().y;
        rows.push(CardRow {
            #[cfg(test)]
            key: _key,
            y,
            galley,
            color,
        });
        y += height + 8.0;
    };
    if let Some(address) = &node.address {
        push("address", address.clone(), 12.0, MUTED, false);
    }
    push(
        "availability",
        node.status.clone(),
        14.0,
        node.color,
        node.color == RED,
    );
    if let Some((error, _)) = node
        .problems
        .first()
        .filter(|(text, _)| text.starts_with("Runner-Start: "))
    {
        push(
            "startup-error",
            error.lines().take(2).collect::<Vec<_>>().join("\n"),
            12.0,
            RED,
            true,
        );
    }
    push("version", node.version.clone(), 12.0, MUTED, true);
    if let Some(role) = &node.role {
        push("runner-type", role.clone(), 12.0, MUTED, false);
    }
    if let Some((sync, color)) = &node.sync {
        push("sync", sync.clone(), 12.0, *color, true);
    }
    if node.id.starts_with("runner:") {
        let (summary, color) = problem_summary(node);
        push("problems", summary, 12.0, color, false);
        let mut shown = std::collections::BTreeSet::new();
        for (problem, color) in &node.problems {
            if problem.starts_with("Intent-Bereinigung: ")
                || problem.starts_with("Weitere Runner-Meldungen: ")
            {
                let action = problem.lines().next().unwrap_or_default();
                if shown.insert(action) {
                    push("cleanup", action.to_owned(), 12.0, *color, true);
                }
            }
        }
    }
    if let Some(resources) = &node.resources {
        for (index, line) in resources.lines.iter().enumerate() {
            push(
                if index == 0 {
                    "resources"
                } else {
                    "host-resources"
                },
                line.clone(),
                12.0,
                resources.color,
                true,
            );
        }
    }
    CardLayout {
        height: y + 6.0,
        rows,
    }
}
