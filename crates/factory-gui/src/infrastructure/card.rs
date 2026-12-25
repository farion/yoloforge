// Measured card content: availability, Git state and problems stay independent.
struct CardRow {
    key:&'static str,
    y:f32,
    galley:std::sync::Arc<egui::Galley>,
    color:Color32,
}
struct CardLayout {
    height:f32,
    rows:Vec<CardRow>,
}

fn problem_summary(node:&Node)->(String,Color32) {
    let text=match node.problems.len() {
        0=>crate::tr!("Probleme: keine").into(),
        1=>crate::tr!("1 Problem").into(),
        count=>crate::tr!("{} Probleme",count),
    };
    let color=if node.problems.is_empty() {MUTED}
        else if node.problems.iter().any(|(_,color)|*color==RED) {RED} else {AMBER};
    (text,color)
}

fn problem_tooltip(ui:&mut egui::Ui,node:&Node) {
    ui.set_max_width((ui.ctx().content_rect().width()-32.0).clamp(64.0,440.0));
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(node.icon).size(20.0).color(node.color));
        crate::design::tooltip_title(ui,&node.title);
    });
    if node.problems.is_empty() {
        ui.label(crate::tr!("Probleme: keine"));
    } else {
        crate::design::tooltip_section(ui,crate::tr!("Probleme"));
        for (problem,color) in &node.problems {
            ui.add(egui::Label::new(egui::RichText::new(problem).color(*color)).wrap());
        }
    }
}

fn card_layout(ui:&egui::Ui,node:&Node,width:f32)->CardLayout {
    let mut rows=Vec::new();
    let mut y=42.0;
    let mut push=|key,text:String,size,color,wrap| {
        if text.is_empty() {return;}
        let mut job=crate::design::elided_text_job(text,FontId::proportional(size),color,width-28.0,
            if wrap {usize::MAX} else {1});
        if wrap {job.wrap.break_anywhere=true;}
        let galley=ui.painter().layout_job(job);
        let height=galley.size().y;
        rows.push(CardRow {key,y,galley,color});
        y+=height+8.0;
    };
    if let Some(address)=&node.address {push("address",address.clone(),12.0,MUTED,false);}
    push("availability",node.status.clone(),14.0,node.color,false);
    push("version",node.version.clone(),12.0,MUTED,true);
    if let Some(role)=&node.role {push("runner-type",role.clone(),12.0,MUTED,false);}
    if let Some((sync,color))=&node.sync {push("sync",sync.clone(),12.0,*color,true);}
    if node.id.starts_with("runner:") {
        let (summary,color)=problem_summary(node);
        push("problems",summary,12.0,color,false);
    }
    if let Some(resources)=&node.resources {
        let text=resources.lines.iter().filter(|line|!line.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
        push("resources",text,12.0,resources.color,true);
    }
    CardLayout {height:y+6.0,rows}
}
