package dev.yoloforge.mobile;

import org.json.JSONObject;
import java.util.ArrayList;
import java.util.List;
import static dev.yoloforge.mobile.FactoryStyle.*;
import static dev.yoloforge.mobile.IntentFlow.*;

/** Snapshot/status projection shared by menu rendering and database-free tests. */
final class ConnectionHeader {
    record Item(String key,String name,String detail,int icon,int color,ProjectSync.Status sync,InfoTooltip info){
        Item(String key,String name,String detail,int icon,int color,ProjectSync.Status sync,String hint){
            this(key,name,detail,icon,color,sync,new InfoTooltip(name,hint));
        }
        String hint(){return info.plainText();}
    }

    static List<Item> items(JSONObject snapshot,JSONObject presence,ProjectSync sync,String project,
                            boolean online,String connection,int color,long now){
        var items=new ArrayList<Item>();
        ProjectSync.Status factorySync=project==null?null:sync.factoryStatus(online);
        String version=online?field(snapshot,"server_version"):connection;
        var nodes=Infrastructure.nodes(presence,List.of(),"",connection,color,online,false,now);
        var factoryInfo=new InfoTooltip("Factory",field(snapshot,"server_version"),List.of(),
            new InfoTooltip.Component(connection,online?GREEN:color==BLUE?BLUE:MUTED,
                factorySync==null?"":factorySync.label,
                resources(presence==null?null:presence.optJSONObject("server_resources"),online),
                nodes.get(0).activity(),""));
        items.add(new Item("factory","Factory",version,R.drawable.ic_factory,color,
            factorySync,factoryInfo));
        for(Infrastructure.Node node:nodes){
            if(node.kind()!=Infrastructure.Kind.RUNNER)continue;
            JSONObject runner=records(presence==null?null:presence.optJSONArray("runners")).stream()
                .filter(r->node.runnerId().equals(field(r,"id"))).findFirst().orElse(null);
            ProjectSync.Status status=sync.rows.stream().filter(r->r.id().equals(node.runnerId()))
                .map(ProjectSync.Row::status).findFirst().orElse(ProjectSync.Status.UNKNOWN);
            if(!online||!"online".equals(field(runner,"connection")))status=ProjectSync.Status.OFFLINE;
            String runnerVersion=field(runner,"version");
            boolean fresh=online&&"online".equals(field(runner,"connection"))&&"Online".equals(node.status());
            String pillStatus=!online||"unreachable".equals(field(runner,"connection"))||"offline".equals(field(runner,"connection"))
                ?"Offline":node.status();
            int pillColor="Offline".equals(pillStatus)?MUTED:fresh?GREEN:node.color();
            String notes=runnerNotes(runner);
            var info=new InfoTooltip(node.title(),runnerVersion,List.of(),
                new InfoTooltip.Component(pillStatus,pillColor,project==null?"":status.label,
                    resources(runner==null?null:runner.optJSONObject("resources"),online&&"online".equals(field(runner,"connection"))),
                    node.activity(),notes));
            items.add(new Item("runner:"+node.runnerId(),node.title(),runnerVersion,
                "server".equals(field(runner,"location"))?R.drawable.ic_cloud:R.drawable.ic_desktop,
                node.working()?BLUE:node.color(),
                project==null?null:status,info));
        }
        return List.copyOf(items);
    }

    private static List<String> resources(JSONObject usage,boolean online){
        if(usage==null)return List.of();
        return Infrastructure.resourceFacts(List.of(),usage,online);
    }

    private static String runnerNotes(JSONObject runner){
        if(runner==null)return "";
        var notes=new ArrayList<String>();
        String workspaceError=field(runner.optJSONObject("resources"),"workspace_error");
        if(!workspaceError.isEmpty())notes.add(workspaceError);
        String runtime=switch(field(runner.optJSONObject("opencode"),"status")){
            case "unavailable" -> "OpenCode: nicht erreichbar";
            case "unsupported" -> "OpenCode: Version nicht unterstützt";
            case "not_configured" -> "OpenCode: nicht eingerichtet";
            default -> "";
        };
        if(!runtime.isEmpty())notes.add(runtime);
        for(JSONObject issue:records(runner.optJSONArray("issues")))
            notes.add(field(issue,"operation")+": "+field(issue,"message"));
        return String.join("\n",notes);
    }
}
