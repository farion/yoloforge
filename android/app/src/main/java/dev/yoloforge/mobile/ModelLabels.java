package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;

/** Display names come from the catalog; selections always retain stable IDs. */
final class ModelLabels {
    static String label(JSONObject selection,String providerKey,JSONArray accesses){
        if(selection==null)return "";
        String model=selection.optString("model_id",""),provider=selection.optString(providerKey,"");
        String providerId=provider;
        boolean named=false;
        if(accesses!=null&&!provider.isEmpty())for(int i=0;i<accesses.length();i++){
            JSONObject access=accesses.optJSONObject(i);
            if(access!=null&&provider.equals(access.optString("id"))){
                String name=access.optString("name","");
                if(!name.isBlank()){provider=name;named=true;}
                break;
            }
        }
        if(!named&&providerId.startsWith("factory-"))provider="";
        return model.isEmpty()?provider:provider.isEmpty()?model:model+" / "+provider;
    }

    static boolean sameSelection(JSONObject first,JSONObject second){
        return first!=null&&second!=null
            &&first.optString("access_id").equals(second.optString("access_id"))
            &&first.optString("model_id").equals(second.optString("model_id"));
    }
}
