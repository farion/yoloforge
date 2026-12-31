#[cfg(test)]
pub(super) fn blocker(row: Option<(String, String, bool, Option<String>)>) -> String {
    match row {
        None=>"Ziel-main ist nicht eindeutig festgelegt. Den Ziel-Runner und seine registrierte Arbeitskopie über die Projekt-main-target-Einstellung festlegen; der Factory-Merge bleibt erhalten.".into(),
        Some((_,_,false,_))=>"Der konfigurierte Zielbranch passt nicht mehr zum Projekt. Die main-target-Einstellung für den aktuellen Basisbranch erneut speichern.".into(),
        Some((runner,path,_,Some(reason)))=>format!("Zielbranch-Abgleich ({path}, Runner {runner}) wird automatisch fortgesetzt. Letzter Versuch: {reason}"),
        Some((runner,path,_,None))=>format!("Factory-Merge gespeichert; die Übernahme und Prüfung von Ziel-main ({path}) durch Runner {runner} folgt automatisch."),
    }
}
