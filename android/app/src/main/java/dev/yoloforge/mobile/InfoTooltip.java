package dev.yoloforge.mobile;

import java.util.ArrayList;
import java.util.List;

/** Structured information without markup parsing or Android dependencies. */
record InfoTooltip(String title,String description,List<InfoTooltip.Section> sections) {
    record Section(String title,String body){}
    InfoTooltip(String title,String description){this(title,description,List.of());}
    InfoTooltip { sections=List.copyOf(sections); }

    InfoTooltip section(String title,String body){
        if(body==null||body.isBlank())return this;
        var copy=new ArrayList<>(sections);
        copy.add(new Section(title,body));
        return new InfoTooltip(this.title,description,copy);
    }

    String plainText(){
        var text=new StringBuilder(title);
        if(!description.isEmpty())text.append("\n").append(description);
        for(var section:sections)text.append("\n\n").append(section.title()).append("\n").append(section.body());
        return text.toString();
    }
}
