package dev.yoloforge.mobile;

import android.content.Context;
import android.graphics.Color;
import android.graphics.Typeface;
import android.view.View;
import android.view.ViewGroup;
import android.widget.AdapterView;
import android.widget.ArrayAdapter;
import android.widget.BaseAdapter;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.Spinner;
import android.widget.TextView;

import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.time.ZoneId;

import static dev.yoloforge.mobile.FactoryStyle.*;

final class ComponentLogView {
    final LinearLayout root;
    private final Spinner filter;
    private final Button older;
    private final ListView list;
    private final Rows adapter=new Rows();
    private final ContentSkeleton skeleton;
    private final TextView empty;
    private List<ComponentLog.Source> sources=List.of();
    private List<ComponentLog.Entry> rows=List.of();
    private final Map<String,String> names=new HashMap<>();

    ComponentLogView(Context context,ComponentLog log,Runnable loadOlder,Runnable exportLog){
        root=new LinearLayout(context);root.setOrientation(LinearLayout.VERTICAL);
        int inset=dp(context,10);root.setPadding(inset,inset,inset,inset);
        filter=new Spinner(context,Spinner.MODE_DROPDOWN);
        filter.setContentDescription("Log-Komponente");filter.setMinimumHeight(dp(context,48));
        root.addView(filter,new LinearLayout.LayoutParams(-1,-2));
        filter.setOnItemSelectedListener(new AdapterView.OnItemSelectedListener(){
            @Override public void onItemSelected(AdapterView<?> parent,View view,int position,long id){
                ComponentLog.Source source=(ComponentLog.Source)parent.getItemAtPosition(position);
                if(source!=null&&!source.key().equals(log.selected)){
                    log.selected=source.key();renderRows(log,false);
                }
            }
            @Override public void onNothingSelected(AdapterView<?> parent){}
        });
        older=button(context,"Ältere Einträge laden",false);
        older.setOnClickListener(v->loadOlder.run());root.addView(older,new LinearLayout.LayoutParams(-1,-2));
        Button export=button(context,context.getString(R.string.component_log_export),false);
        export.setOnClickListener(v->exportLog.run());root.addView(export,new LinearLayout.LayoutParams(-1,-2));
        FrameLayout console=new FrameLayout(context);console.setBackgroundColor(Color.BLACK);
        root.addView(console,new LinearLayout.LayoutParams(-1,0,1));
        list=new ListView(context);list.setDivider(null);
        list.setPadding(inset,inset,inset,inset);list.setClipToPadding(false);list.setAdapter(adapter);
        console.addView(list,new FrameLayout.LayoutParams(-1,-1));
        empty=label(context,"Keine Logeinträge für diese Auswahl.",14,MUTED);
        empty.setTypeface(Typeface.MONOSPACE);empty.setPadding(inset,inset,inset,inset);
        console.addView(empty,new FrameLayout.LayoutParams(-1,-2));list.setEmptyView(empty);
        skeleton=new ContentSkeleton(context,ContentSkeleton.Kind.HISTORY);
        skeleton.setVisibility(View.GONE);
        console.addView(skeleton,new FrameLayout.LayoutParams(-1,dp(context,144)));
    }

    void show(ComponentLog log,boolean online,boolean loading){
        List<ComponentLog.Source> next=log.sources();
        boolean namesChanged=!next.equals(sources);
        if(namesChanged){
            sources=next;names.clear();int selection=0;
            for(int i=0;i<sources.size();i++){
                ComponentLog.Source source=sources.get(i);names.put(source.key(),source.label());
                if(source.key().equals(log.selected))selection=i;
            }
            ArrayAdapter<ComponentLog.Source> options=new ArrayAdapter<>(root.getContext(),android.R.layout.simple_spinner_item,sources);
            options.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
            filter.setAdapter(options);filter.setSelection(selection);
        }
        if(!renderRows(log,true)&&namesChanged)adapter.notifyDataSetChanged();
        availability(log,online,loading);
    }

    void availability(ComponentLog log,boolean online,boolean loading){
        boolean initial=online&&loading&&rows.isEmpty();
        skeleton.setVisibility(initial?View.VISIBLE:View.GONE);
        if(initial)empty.setVisibility(View.GONE);
        else if(rows.isEmpty())empty.setVisibility(View.VISIBLE);
        older.setVisibility(log.before()!=0&&!ComponentLog.GUI.equals(log.selected)?View.VISIBLE:View.GONE);
        actionAvailability(older,!online?"Keine Verbindung zur Factory.":loading?"Logeinträge werden gerade geladen.":null,null);
    }

    private boolean renderRows(ComponentLog log,boolean keepPosition){
        if(!keepPosition)older.setVisibility(log.before()!=0&&!ComponentLog.GUI.equals(log.selected)?View.VISIBLE:View.GONE);
        List<ComponentLog.Entry> next=log.entries();
        if(keepPosition&&next==rows)return false;
        int first=list.getFirstVisiblePosition();View top=list.getChildAt(0);
        int offset=top==null?0:top.getTop()-list.getPaddingTop();
        int anchor=keepPosition&&(first>0||offset<0)&&first<rows.size()?ComponentLog.indexOf(next,rows.get(first)):-1;
        rows=next;adapter.notifyDataSetChanged();
        list.setSelectionFromTop(Math.max(0,anchor),anchor>=0?offset:0);
        return true;
    }

    private final class Rows extends BaseAdapter {
        @Override public int getCount(){return rows.size();}
        @Override public ComponentLog.Entry getItem(int position){return rows.get(position);}
        @Override public boolean hasStableIds(){return true;}
        @Override public long getItemId(int position){
            ComponentLog.Entry entry=getItem(position);
            return ComponentLog.GUI.equals(entry.source())?-entry.sequence():entry.sequence();
        }
        @Override public View getView(int position,View recycled,ViewGroup parent){
            TextView line=(TextView)recycled;
            if(line==null){
                line=label(root.getContext(),"",14,TEXT);line.setTypeface(Typeface.MONOSPACE);
                line.setTextIsSelectable(true);
            }
            ComponentLog.Entry item=getItem(position);
            line.setText(ComponentLog.rawLine(item,names.get(item.source()),ZoneId.systemDefault()));
            return line;
        }
    }
}
