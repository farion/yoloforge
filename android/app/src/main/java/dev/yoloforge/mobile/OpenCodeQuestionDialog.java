package dev.yoloforge.mobile;

import android.app.Activity;
import android.app.Dialog;
import android.content.res.ColorStateList;
import android.graphics.drawable.InsetDrawable;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.function.Consumer;
import org.json.JSONArray;
import org.json.JSONObject;
import static dev.yoloforge.mobile.FactoryStyle.*;

final class OpenCodeQuestionDialog extends Dialog {
    private final Activity activity;
    private final List<Button> choices=new ArrayList<>();
    private final LinkedHashSet<String> selected;
    private final Button confirm;
    private final int minimum,maximum;
    private final android.view.GestureDetector help=disabledTooltips(getContext(),()->getWindow().getDecorView());
    private String blocked;

    OpenCodeQuestionDialog(Activity activity,OpenCodeQuestion.Reply reply,Consumer<Object> answer,Runnable own,Runnable close){
        super(activity);this.activity=activity;selected=reply.selected;
        requestWindowFeature(Window.FEATURE_NO_TITLE);
        setCanceledOnTouchOutside(false);
        setOnCancelListener(d->close.run());
        JSONObject field=reply.field();boolean multiple=OpenCodeQuestion.multiple(field);
        minimum=field.optInt("minItems",1);maximum=field.optInt("maxItems",Integer.MAX_VALUE);
        LinearLayout panel=new LinearLayout(activity){
            @Override protected void onMeasure(int widthSpec,int heightSpec){
                int height=Math.max(1,dp(getResources().getConfiguration().screenHeightDp-32));
                if(MeasureSpec.getMode(heightSpec)!=MeasureSpec.UNSPECIFIED)height=Math.min(height,MeasureSpec.getSize(heightSpec));
                super.onMeasure(widthSpec,MeasureSpec.makeMeasureSpec(height,MeasureSpec.AT_MOST));
            }
        };
        panel.setOrientation(LinearLayout.VERTICAL);panel.setPadding(dp(20),dp(12),dp(20),dp(12));
        panel.setBackground(fill(activity,SHELL,8));panel.setFocusableInTouchMode(true);
        LinearLayout header=new LinearLayout(activity);header.setGravity(Gravity.CENTER_VERTICAL);panel.addView(header);
        String title=reply.question.fields().size()==1?"Rückfrage":"Rückfrage · "+(reply.index+1)+" / "+reply.question.fields().size();
        TextView heading=label(activity,title,18,TEXT);if(android.os.Build.VERSION.SDK_INT>=28)heading.setAccessibilityHeading(true);
        header.addView(heading,new LinearLayout.LayoutParams(0,-2,1));
        ImageButton x=new ImageButton(activity);x.setImageResource(R.drawable.ic_x);x.setImageTintList(ColorStateList.valueOf(TEXT));
        x.setBackground(interactive(activity,SHELL,4));x.setContentDescription("Rückfrage schließen");x.setTooltipText("Rückfrage schließen");
        header.addView(x,new LinearLayout.LayoutParams(dp(44),dp(44)));x.setOnClickListener(v->close.run());
        ScrollView scroll=new ScrollView(activity);scroll.setId(R.id.question_scroll);
        panel.addView(scroll,new LinearLayout.LayoutParams(-1,-2,1));
        LinearLayout content=new LinearLayout(activity);content.setOrientation(LinearLayout.VERTICAL);scroll.addView(content);
        TextView text=label(activity,OpenCodeQuestion.questionText(field),16,TEXT);
        text.setPadding(0,0,0,dp(8));content.addView(text);
        if(multiple){
            TextView hint=label(activity,"Mehrere Antworten möglich",14,MUTED);content.addView(hint);
        }
        for(JSONObject option:IntentFlow.records(field.optJSONArray("options"))){
            String value=option.optString("value");
            Button choice=button(activity,OpenCodeQuestion.optionText(option),false);
            choice.setGravity(Gravity.START|Gravity.CENTER_VERTICAL);
            styleChoice(choice,selected.contains(value));
            content.addView(choice,new LinearLayout.LayoutParams(-1,-2));choices.add(choice);
            choice.setOnClickListener(v->{
                if(!multiple){answer.accept(value);return;}
                if(!selected.remove(value)){
                    if(selected.size()>=maximum)return;
                    selected.add(value);
                }
                styleChoice(choice,selected.contains(value));
                availability(blocked);
            });
        }
        confirm=multiple?questionButton(reply.last()?"Auswahl senden":"Weiter",true):null;
        if(confirm!=null){
            panel.addView(confirm,new LinearLayout.LayoutParams(-1,-2));
            confirm.setOnClickListener(v->answer.accept(new JSONArray(selected)));
        }
        Button custom=questionButton("Selbst Antworten",false);
        panel.addView(custom,new LinearLayout.LayoutParams(-1,-2));custom.setOnClickListener(v->own.run());
        setContentView(panel);panel.requestFocus();
        Window window=getWindow();window.setBackgroundDrawableResource(android.R.color.transparent);
        window.addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND|WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM);
        window.setDimAmount(.55f);window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN);
    }
    private Button questionButton(String text,boolean primary){
        Button action=button(activity,text,primary);
        styleButton(action,primary?PRIMARY:CONTROL);
        return action;
    }
    private void styleChoice(Button choice,boolean checked){
        choice.setSelected(checked);choice.setBackgroundTintList(null);
        styleButton(choice,checked?SELECTED:CONTROL);
    }
    private void styleButton(Button action,int color){
        int inset=dp(6);
        action.setBackground(new InsetDrawable(interactive(activity,color,4),0,inset,0,inset));
        int verticalPadding=inset+dp(12);
        action.setPaddingRelative(dp(14),verticalPadding,dp(14),verticalPadding);
    }
    @Override public void show(){
        View focus=activity.getCurrentFocus();
        if(focus!=null){
            activity.getSystemService(InputMethodManager.class).hideSoftInputFromWindow(focus.getWindowToken(),0);
            focus.clearFocus();
        }
        int width=activity.getWindow().getDecorView().getWidth();
        if(width==0)width=activity.getResources().getDisplayMetrics().widthPixels;
        getWindow().setLayout(Math.min(dp(488),Math.max(1,width-dp(32))),-2);
        super.show();
    }
    void availability(String reason){
        blocked=reason;
        for(Button choice:choices)actionAvailability(choice,reason!=null?reason:
            selected.size()>=maximum&&!choice.isSelected()?"Die maximale Anzahl an Antworten ist ausgewählt.":null,null);
        if(confirm!=null)actionAvailability(confirm,reason!=null?reason:
            selected.size()<minimum?"Wähle mindestens "+minimum+" Antwort(en).":null,null);
    }
    @Override public boolean dispatchTouchEvent(MotionEvent event){help.onTouchEvent(event);return super.dispatchTouchEvent(event);}
    private int dp(int value){return FactoryStyle.dp(activity,value);}
}
