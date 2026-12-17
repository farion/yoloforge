package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class ProviderUsageTest {
    @Test public void remainingTimeDecreasesUsingBindingWindow()throws Exception{
        long duration=604800,reset=duration*1000+100;
        JSONObject binding=window(40.0,reset,null).put("duration_seconds",duration);
        JSONObject row=new JSONObject().put("windows",new JSONArray()
            .put(window(0.0,reset,"model")).put(window(90.0,reset,null)).put(binding));
        assertEquals(1.0,ProviderUsage.remainingTimeFraction(row,0,true),0.000001);
        assertEquals(1.0,ProviderUsage.remainingTimeFraction(row,100,true),0.000001);
        assertEquals(0.75,ProviderUsage.remainingTimeFraction(row,100+duration*250,true),0.000001);
        assertEquals(0.5,ProviderUsage.remainingTimeFraction(row,100+duration*500,true),0.000001);
        assertEquals(0.25,ProviderUsage.remainingTimeFraction(row,100+duration*750,true),0.000001);
        assertTrue(ProviderUsage.remainingTimeFraction(row,reset-1,true)<0.001);
        assertNull(ProviderUsage.remainingTimeFraction(row,reset,true));
        assertNull(ProviderUsage.remainingTimeFraction(row,100,false));
        binding.put("duration_seconds",0);
        assertNull(ProviderUsage.remainingTimeFraction(row,100,true));
        binding.put("duration_seconds",duration).put("resets_unix_ms",JSONObject.NULL);
        assertNull(ProviderUsage.remainingTimeFraction(row,100,true));
        binding.put("resets_unix_ms",reset);
        row.put("issue","request_failed");
        assertNull(ProviderUsage.remainingTimeFraction(row,100,true));
    }
    @Test public void connectedOpenaiSurvivesMissingOrEmptyQuotaEndpoint()throws Exception{
        for(boolean missing:new boolean[]{false,true}){
            ProviderUsage.Read result=ProviderUsage.read(path->{
                if(path.equals("/v1/models/usage")){
                    if(missing)throw new Api.HttpFailure(404);
                    return new JSONArray();
                }
                if(path.equals("/v1/model-settings"))return new JSONObject().put("accesses",new JSONArray()
                    .put(new JSONObject().put("id","factory-openai-legacy").put("name","OpenAI"))
                    .put(new JSONObject().put("id","disconnected").put("name","Disconnected")));
                return new JSONObject().put("state",path.contains("disconnected")?"not_connected":"ready");
            });
            assertNotNull(result.rows());
            assertEquals(1,result.rows().length());
            JSONObject row=result.rows().getJSONObject(0);
            assertEquals("OpenAI",row.getString("name"));
            assertNull(ProviderUsage.remaining(row,100,true));
            if(missing)assertTrue(result.error().contains("noch nicht"));
        }
    }
    @Test public void failedProviderDiscoveryIsNotAnEmptyActiveList()throws Exception{
        ProviderUsage.Read result=ProviderUsage.read(path->{throw new java.io.IOException("offline");});
        assertNull(result.rows());
        assertNotNull(result.error());
        ProviderUsage.Read empty=ProviderUsage.read(path->path.equals("/v1/models/usage")
            ?new JSONArray():new JSONObject().put("accesses",new JSONArray()));
        assertNotNull(empty.rows());
        assertEquals(0,empty.rows().length());
        assertNull(empty.error());
    }

    private JSONObject window(Double percent,Long reset,String scope)throws Exception{
        return new JSONObject().put("remaining_percent",percent==null?JSONObject.NULL:percent)
            .put("duration_seconds",18000).put("scope",scope==null?JSONObject.NULL:scope)
            .put("resets_unix_ms",reset==null?JSONObject.NULL:reset);
    }
    @Test public void limitsMatchDesktopAndDoNotConfuseMissingWithZero()throws Exception{
        JSONObject row=new JSONObject().put("name","ChatGPT").put("provider_id","openai")
            .put("plan","pro").put("issue",JSONObject.NULL).put("checked_unix_ms",100)
            .put("windows",new JSONArray().put(window(65.0,200L,null))
                .put(window(32.0,300L,null)).put(window(0.0,400L,"Special model")));
        assertEquals(32.0,ProviderUsage.remaining(row,100,true),0.001);
        assertNull(ProviderUsage.remaining(row,100,false));
        assertNull(ProviderUsage.remaining(row,200,true));
        row.put("windows",new JSONArray().put(window(0.0,300L,null)));
        assertEquals(0.0,ProviderUsage.remaining(row,100,true),0.001);
        row.put("issue","request_failed");
        assertNull(ProviderUsage.remaining(row,100,true));
        assertTrue(ProviderUsage.details(row,true,100).contains("automatisch"));
        row.put("issue","not_reported");
        assertTrue(ProviderUsage.details(row,true,100).contains("kein Restkontingent"));
        row.put("issue",JSONObject.NULL).put("windows",new JSONArray().put(window(null,null,null)));
        assertNull(ProviderUsage.remaining(row,100,true));
    }
    @Test public void resetCountdownMatchesDesktopAndBindingPercentage()throws Exception{
        long now=100;
        JSONObject binding=window(32.0,null,null);
        JSONObject row=new JSONObject().put("windows",new JSONArray().put(window(65.0,200L,null))
            .put(binding).put(window(0.0,300L,"model")));
        assertNull(ProviderUsage.resetCountdown(row,now,true));
        long[] minutes={7740,1440,1439,60,59,0};
        String[] labels={"5d 9h","1d 0h","23h 59m","1h 0m","59m","<1m"};
        for(int i=0;i<minutes.length;i++){
            binding.put("resets_unix_ms",now+minutes[i]*60000+1);
            assertEquals(labels[i],ProviderUsage.resetCountdown(row,now,true));
            assertNull(ProviderUsage.resetCountdown(row,now,false));
        }
        binding.put("resets_unix_ms",now);
        assertNull(ProviderUsage.resetCountdown(row,now,true));
        binding.put("resets_unix_ms",1000).put("remaining_percent",0);
        row.put("issue","request_failed");
        assertNull(ProviderUsage.resetCountdown(row,now,true));
    }
}
