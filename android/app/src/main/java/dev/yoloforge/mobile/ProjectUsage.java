package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import java.math.BigInteger;
import java.time.Instant;
import java.time.LocalDate;
import java.time.ZoneId;
import java.time.format.DateTimeFormatter;
import java.time.temporal.ChronoUnit;

/** Project archive totals, not provider quota or billing estimates. */
final class ProjectUsage {
    private static final BigInteger MAX=new BigInteger("18446744073709551615");
    interface Reader { JSONObject read(String path) throws Exception; }
    record Read(Summary summary,String error) {}
    record Summary(boolean recorded,BigInteger total,LocalDate since,boolean projectCreation,BigInteger average) {
        String text(){
            if(!recorded)return "Noch kein Tokenverbrauch erfasst.";
            return "Tokens insgesamt\n"+count(total)+"\n\n"
                +(projectCreation?"Berechnet seit Projektanlage":"Erfasst seit")+"\n"
                +(since==null?"Unbekannt":since.format(DateTimeFormatter.ofPattern("dd.MM.yyyy")))+"\n\n"
                +"Durchschnitt pro Tag\n"+(average==null?"Nicht verfügbar":count(average)+" Tokens");
        }
    }
    static Read read(Reader reader,String id,long created,LocalDate today){
        final JSONObject report;
        try{report=reader.read("/v1/projects/"+id+"/usage");}
        catch(Exception failure){return new Read(null,"Verbrauch konnte nicht geladen werden: "+cause(failure));}
        try{
            if(!id.equals(report.getString("project_id")))throw new IllegalArgumentException("project_id stimmt nicht überein");
            return new Read(summarize(report,created,today),null);
        }catch(Exception failure){return new Read(null,"Verbrauch konnte nicht ausgewertet werden: "+cause(failure));}
    }
    static Summary summarize(JSONObject report,long created,LocalDate today) throws Exception {
        JSONArray groups=report.getJSONArray("groups");
        BigInteger total=BigInteger.ZERO;
        boolean recorded=false;
        for(int i=0;i<groups.length();i++){
            JSONObject group=groups.getJSONObject(i);
            BigInteger messages=counter(group,"assistant_messages"),missing=counter(group,"messages_missing_tokens");
            if(missing.compareTo(messages)>0)throw new IllegalArgumentException("messages_missing_tokens > assistant_messages");
            recorded|=messages.compareTo(missing)>0;
            JSONObject tokens=group.getJSONObject("tokens");
            total=total.add(counter(tokens,"input")).add(counter(tokens,"output"));
        }
        LocalDate observed=report.isNull("first_observed_unix_ms")?null:
            date(counter(report,"first_observed_unix_ms"),today);
        LocalDate creation=created>0?date(BigInteger.valueOf(created),today):null;
        LocalDate start=observed!=null?observed:creation;
        BigInteger days=start==null?null:BigInteger.valueOf(ChronoUnit.DAYS.between(start,today)+1);
        BigInteger average=days==null?null:total.add(days.divide(BigInteger.valueOf(2))).divide(days);
        return new Summary(recorded,total,start,observed==null&&creation!=null,average);
    }
    private static BigInteger counter(JSONObject object,String key) throws Exception {
        String raw=object.get(key).toString();
        if(!raw.matches("[0-9]+"))throw new IllegalArgumentException("Ungültiger Zähler: "+key);
        BigInteger value=new BigInteger(raw);
        if(value.compareTo(MAX)>0)throw new IllegalArgumentException("Zählerüberlauf: "+key);
        return value;
    }
    private static LocalDate date(BigInteger ms,LocalDate today){
        try{
            LocalDate date=Instant.ofEpochMilli(ms.longValueExact()).atZone(ZoneId.systemDefault()).toLocalDate();
            return date.isAfter(today)?null:date;
        }catch(ArithmeticException|java.time.DateTimeException invalid){return null;}
    }
    static String count(BigInteger value){return value.toString().replaceAll("\\B(?=(\\d{3})+(?!\\d))",".");}
    private static String cause(Exception failure){
        return failure.getMessage()==null?failure.getClass().getSimpleName():failure.getMessage();
    }
}
