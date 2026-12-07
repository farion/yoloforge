package dev.yoloforge.mobile;

import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;
import org.json.*;

/** Durable Inbox contract shared with the desktop: open cases and unseen events are distinct. */
final class FactoryInbox {
    static final String CAPABILITY="inbox-v1";
    static final String PATH="/v1/inbox";

    record Query(String project,boolean archive,String search,long before){
        boolean sameFilters(Query other){
            return other!=null&&Objects.equals(project,other.project)&&search.equals(other.search);
        }
        String path(){
            return PATH+"?archive="+archive+"&q="+encode(search)
                +(project==null?"":"&project="+encode(project))+(before==0?"":"&before="+before);
        }
        private static String encode(String text){
            try{return URLEncoder.encode(text,StandardCharsets.UTF_8.name());}
            catch(java.io.UnsupportedEncodingException impossible){throw new AssertionError(impossible);}
        }
    }
    enum Kind {
        QUESTION("Frage"), ANSWER_DELIVERY("Antwortzustellung"), BLOCKER("Blockiert"),
        DISCUSSION("Diskussion"), SYNC("Synchronisierung"), ERROR("Fehler");
        final String label;
        Kind(String label){this.label=label;}
    }
    record Entry(long id,String project,String projectName,String ticket,String question,String root,String release,
                 Kind kind,String summary,long created,boolean seen,boolean open){
        boolean archived(){return seen&&!open;}
        static Entry decode(JSONObject row)throws JSONException{
            long id=row.getLong("id");
            if(id<=0)throw new JSONException("Invalid inbox ID");
            return new Entry(id,row.getString("project_id"),row.getString("project_name"),value(row,"ticket_id"),
                value(row,"question_id"),value(row,"root_id"),value(row,"release_id"),
                Kind.valueOf(row.getString("kind").toUpperCase(java.util.Locale.ROOT)),row.getString("summary"),
                row.getLong("created_unix_ms"),row.getBoolean("seen"),row.getBoolean("open"));
        }
        private static String value(JSONObject row,String field){return row.isNull(field)?null:row.optString(field);}
    }
    record TabCounts(long open,long archive){
        static TabCounts decode(JSONObject response)throws JSONException{
            if(response.isNull("counts"))return null;
            JSONObject counts=response.getJSONObject("counts");
            long open=counts.getLong("open"),archive=counts.getLong("archive");
            if(open<0||archive<0)throw new JSONException("Invalid inbox tab counts");
            return new TabCounts(open,archive);
        }
    }
    record Page(List<Entry> entries,long next,TabCounts counts){
        static Page decode(Query query,JSONObject response)throws JSONException{
            JSONArray rows=response.getJSONArray("entries");
            if(rows.length()>24)throw new JSONException("Invalid inbox page size");
            List<Entry> result=new ArrayList<>();
            long previous=query.before();
            for(int i=0;i<rows.length();i++){
                Entry row=Entry.decode(rows.getJSONObject(i));
                if(previous!=0&&row.id()>=previous||query.project()!=null&&!query.project().equals(row.project())
                    ||row.archived()!=query.archive())throw new JSONException("Invalid inbox page boundary");
                result.add(row);previous=row.id();
            }
            long next=response.isNull("next_before")?0:response.getLong("next_before");
            if(next!=0&&(result.isEmpty()||next!=previous))throw new JSONException("Invalid inbox cursor");
            return new Page(List.copyOf(result),next,TabCounts.decode(response));
        }
    }
}
