package dev.yoloforge.mobile;

import java.util.function.Predicate;
import org.json.JSONObject;

/** Recovery actions for the selected intent, recalculated on each snapshot. */
record IntentRecovery(JSONObject problem, JSONObject command, long revision, boolean active,
                     boolean retry, boolean done, boolean cancel, boolean draft) {
    static IntentRecovery resolve(IntentFlow flow, JSONObject ticket, boolean online, Predicate<JSONObject> isOpen) {
        if(ticket==null)return null;
        JSONObject problem=flow.list("intent_problems").stream()
            .filter(item->ticket.optString("id").equals(item.optString("ticket_id")) && isOpen.test(item)).findFirst().orElse(null);
        if(problem==null)return null;
        JSONObject command=flow.command(ticket);
        boolean active=online;
        boolean done=active&&IntentFlow.permits(ticket,"approve")&&"merger".equals(IntentFlow.role(command))&&"failed".equals(IntentFlow.field(command,"state"))
            &&flow.list("commands").stream().noneMatch(c->IntentFlow.field(command,"stream_id").equals(c.optString("stream_id"))
                &&IntentFlow.live(c));
        return new IntentRecovery(problem,command,ticket.optLong("revision"),active,active&&IntentFlow.retryable(ticket,command),
            done,active&&IntentFlow.permits(ticket,"cancel")&&flow.supports("cancel-intent-v1"),active&&flow.canReturnToDraft(ticket,problem,command));
    }

    String renderKey() {
        return problem+"\n"+IntentFlow.field(command,"id")+"\n"+revision+"/"+active+"/"+retry+"/"+done+"/"+cancel+"/"+draft;
    }
}
