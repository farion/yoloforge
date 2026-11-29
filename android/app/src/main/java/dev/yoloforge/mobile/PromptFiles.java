package dev.yoloforge.mobile;

import android.content.ContentResolver;
import android.net.Uri;
import android.provider.OpenableColumns;
import android.util.Base64;
import java.nio.charset.StandardCharsets;
import java.util.*;
import org.json.JSONObject;

final class PromptFiles {
    private static final int MAX_BYTES=4*1024*1024;
    private PromptFiles(){}
    static JSONObject read(ContentResolver resolver,Uri uri,List<JSONObject> files)throws Exception{
        if(files.size()>=16)throw new IllegalArgumentException("Maximal 16 Dateien");
        String name="";
        try(var cursor=resolver.query(uri,new String[]{OpenableColumns.DISPLAY_NAME},null,null,null)){
            if(cursor!=null&&cursor.moveToFirst())name=cursor.getString(0);
        }
        if(name==null||name.isEmpty()||name.getBytes(StandardCharsets.UTF_8).length>255||name.contains("/")||name.contains("\\")
            ||name.codePoints().anyMatch(Character::isISOControl))throw new IllegalArgumentException("Ungültiger Dateiname");
        int remaining=MAX_BYTES;
        for(JSONObject file:files)remaining-=Base64.decode(file.getString("data"),Base64.NO_WRAP).length;
        byte[] bytes;
        try(var in=resolver.openInputStream(uri)){
            if(in==null||remaining<0)throw new IllegalArgumentException("Datei nicht lesbar");
            bytes=Api.read(in,remaining);
        }
        return new JSONObject().put("name",name).put("mime",mime(name)).put("data",Base64.encodeToString(bytes,Base64.NO_WRAP));
    }
    static String mime(String name){
        return switch(name.substring(name.lastIndexOf('.')+1).toLowerCase(Locale.ROOT)){
            case "pdf" -> "application/pdf";
            case "json" -> "application/json";
            case "csv" -> "text/csv";
            case "md" -> "text/markdown";
            case "txt","rs","py","js","ts","toml","yaml","yml","log" -> "text/plain";
            default -> "application/octet-stream";
        };
    }
}
