package dev.yoloforge.mobile;

import android.content.Context;
import android.graphics.drawable.Drawable;
import android.view.Gravity;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.util.List;
import static dev.yoloforge.mobile.FactoryStyle.*;

/** Two independently constrained halves: phase selection and current status. */
@android.annotation.SuppressLint("ViewConstructor") // Programmatic control requires the shared status view.
final class PhaseSelectorView extends LinearLayout {
    record Entry(String title,int icon,int color,boolean selected,Runnable open,List<Entry> attempts){}
    final TextView selector;
    final TextView status;

    PhaseSelectorView(Context context,TextView status){
        super(context);this.status=status;
        setGravity(Gravity.CENTER_VERTICAL);setBackgroundColor(SHELL);
        setPadding(dp(context,8),dp(context,8),dp(context,8),dp(context,8));
        selector=new TextView(context);selector.setTextColor(TEXT);selector.setTextSize(14);
        selector.setGravity(Gravity.CENTER_VERTICAL);selector.setMinHeight(dp(context,64));
        selector.setSingleLine(true);selector.setEllipsize(android.text.TextUtils.TruncateAt.END);
        selector.setPadding(dp(context,8),0,dp(context,8),0);
        selector.setBackground(interactive(context,CELL,4));selector.setCompoundDrawablePadding(dp(context,6));
        addView(selector,new LayoutParams(0,-2,1));
        LinearLayout right=new LinearLayout(context);right.setGravity(Gravity.END|Gravity.CENTER_VERTICAL);
        right.setPadding(dp(context,8),0,0,0);
        right.addView(status,new LayoutParams(-1,-2));
        addView(right,new LayoutParams(0,-2,1));
    }

    void render(List<Entry> entries){
        selector.setVisibility(entries.isEmpty()?INVISIBLE:VISIBLE);
        if(entries.isEmpty())return;
        Entry selected=entries.stream().filter(Entry::selected).findFirst().orElse(entries.get(0));
        selector.setText(selected.title());
        selector.setContentDescription("Ansicht auswählen: "+selected.title());
        selector.setCompoundDrawablesRelative(glyph(selected.icon(),selected.color()),null,glyph(R.drawable.ic_caret_down,MUTED),null);
        selector.setOnClickListener(v->OverflowMenu.open(selector,menu->populate(menu,entries)));
    }

    private void populate(OverflowMenu menu,List<Entry> entries){
        for(Entry entry:entries){
            menu.choice(entry.title(),entry.selected(),entry.icon(),entry.color(),entry.open());
            if(entry.open()!=null&&!entry.attempts().isEmpty())menu.submenu(entry.title()+" · Versuche",
                parent->populate(parent,entries),children->populate(children,entry.attempts()));
        }
    }

    private Drawable glyph(int resource,int color){
        if(resource==0)return null;
        Drawable drawable=getContext().getDrawable(resource).mutate();drawable.setTint(color);
        drawable.setBounds(0,0,dp(getContext(),18),dp(getContext(),18));return drawable;
    }
}
