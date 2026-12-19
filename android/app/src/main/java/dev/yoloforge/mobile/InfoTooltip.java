package dev.yoloforge.mobile;

import java.util.ArrayList;
import java.util.List;

/** Structured information without markup parsing or Android dependencies. */
record InfoTooltip(String title,String description,List<InfoTooltip.Section> sections,Component component) {
    record Component(String status,int color,String sync,List<String> resources,String activity,String notes){
        Component { resources=List.copyOf(resources); }
    }
    record Section(String title,String body){}
    InfoTooltip(String title,String description){this(title,description,List.of(),null);}
    InfoTooltip(String title,String description,List<Section> sections){this(title,description,sections,null);}
    InfoTooltip { sections=List.copyOf(sections); }

    InfoTooltip section(String title,String body){
        if(body==null||body.isBlank())return this;
        var copy=new ArrayList<>(sections);
        copy.add(new Section(title,body));
        return new InfoTooltip(this.title,description,copy,component);
    }

    String plainText(){
        var text=new StringBuilder(title);
        if(component!=null)text.append("\n").append(component.status());
        if(!description.isEmpty())text.append("\n").append(description);
        if(component!=null){
            for(String line:componentLines())if(!line.isEmpty())text.append("\n").append(line);
        }
        for(var section:sections)text.append("\n\n").append(section.title()).append("\n").append(section.body());
        return text.toString();
    }

    List<String> componentLines(){
        if(component==null)return List.of();
        var lines=new ArrayList<String>();
        lines.add(component.sync());lines.addAll(component.resources());
        lines.add(component.activity());lines.add(component.notes());
        return lines;
    }
}
