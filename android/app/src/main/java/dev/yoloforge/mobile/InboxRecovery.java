package dev.yoloforge.mobile;

import java.util.function.Predicate;
import org.json.JSONObject;

/** Recovery actions for the selected Inbox problem, recalculated on each snapshot. */
record InboxRecovery(JSONObject problem, JSONObject command, long revision, boolean active,
                     boolean retry, boolean done, boolean cancel, boolean draft) {
    static InboxRecovery resolve(IntentFlow flow, JSONObject ticket, String problemCommand,
                                 boolean online, Predicate<JSONObject> isOpen) {
        if(ticket==null||problemCommand==null)return null;
        JSONObject problem=flow.list("intent_problems").stream()
            .filter(item->ticket.optString("id").equals(item.optString("ticket_id"))
                &&problemCommand.equals(item.optString("command_id"))).findFirst().orElse(null);
        if(problem==null)return null;
        JSONObject command=flow.command(ticket);
        boolean active=online&&isOpen.test(problem);
        boolean done=active&&IntentFlow.permits(ticket,"approve")&&"merger".equals(IntentFlow.role(command))&&"failed".equals(IntentFlow.field(command,"state"))
            &&flow.list("commands").stream().noneMatch(c->IntentFlow.field(command,"stream_id").equals(c.optString("stream_id"))
                &&IntentFlow.live(c));
        return new InboxRecovery(problem,command,ticket.optLong("revision"),active,active&&IntentFlow.retryable(ticket,command),
            done,active&&IntentFlow.permits(ticket,"cancel")&&flow.supports("cancel-intent-v1"),active&&flow.canReturnToDraft(ticket,problem,command));
    }

    String renderKey() {
        return problem+"\n"+IntentFlow.field(command,"id")+"\n"+revision+"/"+active+"/"+retry+"/"+done+"/"+cancel+"/"+draft;
    }
}
