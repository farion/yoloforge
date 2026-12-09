package dev.yoloforge.mobile;

/** Transport actions; permissions always come from the generated state catalogue. */
enum IntentAction {
    Requeue("requeue","Neu einreihen","Der Intent wird erneut dem Orchestrator vorgelegt. Bisherige Sessions und Arbeitsstände bleiben erhalten."),
    Implement("implement","Jetzt implementieren","Der Implementer erhält einen neuen Auftrag mit Vorrang, ohne erneute Orchestrierung. Bisherige Arbeitsstände bleiben erhalten."),
    Validate("validate","Jetzt validieren","Der Reviewer prüft den gespeicherten Arbeitsstand erneut. Ein früheres Review wird dafür nicht übernommen."),
    Merge("merge","Jetzt mergen","Deine Bestätigung ersetzt die Reviewer-Freigabe für diesen Git-Snapshot. Der Integrator übernimmt ihn erst nach erfolgreichen Git-Prüfungen."),
    Accept("accept","Intent abnehmen","");

    final String code,label,help;
    IntentAction(String code,String label,String help){this.code=code;this.label=label;this.help=help;}
    boolean permittedBy(IntentState state){
        return switch(this){
            case Requeue -> state.permits("enqueue")||state.permits("reopen")||state.permits("retry");
            case Implement -> state.permits("implement")||state.permits("retry")||state.permits("reopen");
            case Validate -> state.permits("validate");
            case Merge -> state.permits("approve");
            case Accept -> state.permits("accept");
        };
    }
}
