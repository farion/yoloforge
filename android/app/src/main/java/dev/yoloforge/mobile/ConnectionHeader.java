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
        items.add(new Item("factory","Factory",version,R.drawable.ic_factory,color,
            factorySync,new InfoTooltip("Factory",version).section("Status",connection)
                .section("Sync",factorySync==null?"":factorySync.label)));
        for(Infrastructure.Node node:Infrastructure.nodes(presence,List.of(),"",connection,color,online,false,now)){
            if(node.kind()!=Infrastructure.Kind.RUNNER)continue;
            JSONObject runner=records(presence==null?null:presence.optJSONArray("runners")).stream()
                .filter(r->node.runnerId().equals(field(r,"id"))).findFirst().orElse(null);
            ProjectSync.Status status=sync.rows.stream().filter(r->r.id().equals(node.runnerId()))
                .map(ProjectSync.Row::status).findFirst().orElse(ProjectSync.Status.UNKNOWN);
            if(!online||!"online".equals(field(runner,"connection")))status=ProjectSync.Status.OFFLINE;
            String runnerVersion=field(runner,"version");
            items.add(new Item("runner:"+node.runnerId(),node.title(),runnerVersion,
                "server".equals(field(runner,"location"))?R.drawable.ic_cloud:R.drawable.ic_desktop,
                node.working()?BLUE:node.color(),
                project==null?null:status,new InfoTooltip(node.title(),runnerVersion).section("Status",node.status())
                    .section("Sync",status.label).section("Aktivität",node.facts().get(node.facts().size()-1))));
        }
        return List.copyOf(items);
    }
}
