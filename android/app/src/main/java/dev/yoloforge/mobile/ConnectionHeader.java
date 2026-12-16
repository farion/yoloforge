package dev.yoloforge.mobile;

import org.json.JSONObject;
import java.util.ArrayList;
import java.util.List;
import static dev.yoloforge.mobile.FactoryStyle.*;
import static dev.yoloforge.mobile.IntentFlow.*;

/** Snapshot/status projection shared by menu rendering and database-free tests. */
final class ConnectionHeader {
    record Item(String key,String name,String detail,int icon,int color,ProjectSync.Status sync,String hint){}

    static List<Item> items(JSONObject snapshot,JSONObject presence,ProjectSync sync,String project,
                            boolean online,String connection,int color,long now){
        var items=new ArrayList<Item>();
        ProjectSync.Status factorySync=project==null?null:sync.factoryStatus(online);
        String version=online?field(snapshot,"server_version"):connection;
        items.add(new Item("factory","Factory",version,R.drawable.ic_factory,color,
            factorySync,"Factory · "+connection+" · "+version+(factorySync==null?"":" · "+factorySync.label)));
        for(Infrastructure.Node node:Infrastructure.nodes(presence,List.of(),"",connection,color,online,false,now)){
            if(node.kind()!=Infrastructure.Kind.RUNNER)continue;
            JSONObject runner=records(presence==null?null:presence.optJSONArray("runners")).stream()
                .filter(r->node.runnerId().equals(field(r,"id"))).findFirst().orElse(null);
            ProjectSync.Status status=sync.rows.stream().filter(r->r.id().equals(node.runnerId()))
                .map(ProjectSync.Row::status).findFirst().orElse(ProjectSync.Status.UNKNOWN);
            if(!online||!"online".equals(field(runner,"connection")))status=ProjectSync.Status.OFFLINE;
            String runnerVersion=field(runner,"version");
            items.add(new Item("runner:"+node.runnerId(),node.title(),runnerVersion,
                node.working()?R.drawable.ic_gear_six:node.icon(),node.working()?BLUE:node.color(),
                project==null?null:status,node.title()+" · "+node.status()+" · "+runnerVersion+" · "+status.label
                    +" · "+node.facts().get(node.facts().size()-1)));
        }
        if(project!=null&&new IntentFlow(snapshot).supports(ProjectSync.TARGETS_CAPABILITY)){
            for(JSONObject copy:records(sync.copies==null?null:sync.copies.optJSONArray("entries"))){
                ProjectSync.Status status=sync.copyStatus(copy,online);
                String name=copy.optString("name","Lokale Kopie"),path=field(copy,"path");
                items.add(new Item("copy:"+field(copy,"desktop"),name,path,R.drawable.ic_hard_drives,
                    MUTED,status,name+" · "+path+" · "+status.label));
            }
            if(sync.copies==null||records(sync.copies.optJSONArray("entries")).isEmpty()){
                String detail=!online?"Keine Verbindung zur Factory.":sync.copiesReadFailed
                    ?"Lokale Kopien konnten nicht geladen werden. Der Abruf wird wiederholt."
                    :sync.copies==null?"Lokale Kopien werden geladen.":"Keine lokale Kopie registriert.";
                items.add(new Item("copies","Lokale Kopien",detail,R.drawable.ic_hard_drives,MUTED,
                    online?ProjectSync.Status.UNKNOWN:ProjectSync.Status.OFFLINE,detail));
            }
        }
        return List.copyOf(items);
    }
}
