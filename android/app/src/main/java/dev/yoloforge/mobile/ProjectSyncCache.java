package dev.yoloforge.mobile;

import java.util.Objects;
import org.json.JSONObject;

/** UI-thread state scoped to a project and a running Factory, not to a screen. */
final class ProjectSyncCache {
    record Scope(String project, String bootId) {}
    record Read(Scope scope) {}

    private Scope scope;
    private Read pending;
    private JSONObject status;
    private boolean failed;
    private String targetCursor="";

    void select(String project, String bootId) {
        Scope next=project==null||project.isEmpty()||bootId.isEmpty()?null:new Scope(project,bootId);
        if(Objects.equals(scope,next))return;
        scope=next;
        pending=null;
        status=null;
        failed=false;
        targetCursor="";
    }

    JSONObject status(String project) {
        return scope!=null&&scope.project().equals(project)?status:null;
    }

    boolean failed(String project){return scope!=null&&scope.project().equals(project)&&failed;}

    Read begin() {
        if(scope==null||pending!=null)return null;
        return pending=new Read(scope);
    }

    String targetCursor(){return targetCursor;}

    void showTargetsAfter(String cursor){
        targetCursor=cursor;
        pending=null;
        if(status!=null){
            status.remove("copies");
            status.remove("copies_read_failed");
        }
    }

    boolean complete(Read read, JSONObject response) {
        if(read==null||read!=pending)return false;
        pending=null;
        if(response==null||!scope.bootId().equals(IntentFlow.field(response,"boot_id"))){
            boolean changed=!failed&&status==null;failed=true;return changed;
        }
        failed=false;
        if(status!=null&&status.toString().equals(response.toString()))return false;
        status=response;
        return true;
    }
}
