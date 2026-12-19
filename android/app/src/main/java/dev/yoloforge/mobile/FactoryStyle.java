package dev.yoloforge.mobile;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Bitmap;
import android.graphics.Typeface;
import android.graphics.Rect;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.InsetDrawable;
import android.graphics.drawable.LayerDrawable;
import android.graphics.drawable.RippleDrawable;
import android.graphics.drawable.StateListDrawable;
import android.text.SpannableString;
import android.text.Spanned;
import android.text.style.StyleSpan;
import android.view.Gravity;
import android.view.GestureDetector;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.EditText;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Android counterparts of the desktop palette and component treatments. */
final class FactoryStyle {
    static final int PANEL=0xff16191f, SHELL=0xff13161c, INPUT=0xff12151b, CELL=0xff1b1f27;
    static final int CONTROL=0xff2a303b, SELECTED=0xff1e3045, HOVER=0xff364151, LINE=0xff2c323e;
    static final int IDLE_AGENT_BORDER=0xff8490a5;
    private static final int NESTED_ACTION_HOVER=0xff465161;
    private static final int PILL_ACTION_FILL=0xff434851;
    static final int TEXT=0xffe7eaf0, MUTED=0xffadb4c0, HINT=0xff747c8a;
    static final int BLUE=0xff368be7, PRIMARY=0xff2d70b4, GREEN=0xff5dcb89, RED=0xfff8746b, AMBER=0xfff4be54, PURPLE=0xffb48feb;
    private static final int PRIMARY_HOVER=0xff3077bf;
    static final int PETROL=0xff41adb5, FACTORY_BACKGROUND=0xff142a2e;

    static void markFactoryOrder(View view){
        markFactory(view,false);
    }
    static void markFactoryHandoff(View view){
        markFactory(view,true);
    }
    private static void markFactory(View view,boolean right){
        int width=dp(view.getContext(),6);
        view.setBackground(new android.graphics.drawable.ColorDrawable(FACTORY_BACKGROUND){
            private final android.graphics.Paint marker=new android.graphics.Paint();
            @Override public void draw(android.graphics.Canvas canvas){
                super.draw(canvas);
                var bounds=getBounds();
                marker.setColor(PETROL);
                canvas.drawRect(right?Math.max(bounds.left,bounds.right-width):bounds.left,bounds.top,
                    right?bounds.right:Math.min(bounds.right,bounds.left+width),bounds.bottom,marker);
            }
        });
    }
    static final int FLOW_HEADER=0xff1d222b, FLOW_CARD=0xff20334b;
    static final int FLOW_ACTION_TEXT=0xffadd8ff;
    static final int FLOW_TITLE_SIZE=14, FLOW_META_SIZE=12;
    static final int LIST_CARD_TITLE_SIZE=16, LIST_CARD_DETAIL_SIZE=14;

    private FactoryStyle() {}

    static void projectIdentity(LinearLayout slot,Bitmap bitmap,String name,String key,String tooltip){
        slot.removeAllViews();
        if(tooltip==null)return;
        Context context=slot.getContext();
        View identity;
        LinearLayout.LayoutParams params;
        if(bitmap!=null){
            ImageView logo=new ImageView(context);
            logo.setImageBitmap(bitmap);
            logo.setContentDescription("Projektlogo: "+name);
            identity=logo;
            params=new LinearLayout.LayoutParams(dp(context,28),dp(context,28));
        }else{
            TextView abbreviation=label(context,key.isEmpty()?name:key,14,TEXT);
            abbreviation.setSingleLine(true);
            abbreviation.setEllipsize(android.text.TextUtils.TruncateAt.END);
            abbreviation.setMaxWidth(dp(context,100));
            identity=abbreviation;
            params=new LinearLayout.LayoutParams(-2,-2);
        }
        identity.setTooltipText(tooltip);
        params.setMarginEnd(dp(context,10));
        slot.addView(identity,params);
    }

    /** Keep the action genuinely disabled and expose its reason to hover and accessibility. */
    static void actionAvailability(View view, String reason, CharSequence actionTooltip) {
        view.setEnabled(reason==null);
        view.setTooltipText(reason==null?actionTooltip:reason);
        if(android.os.Build.VERSION.SDK_INT>=30)view.setStateDescription(reason);
    }

    static CharSequence infoText(InfoTooltip info){
        var text=new android.text.SpannableStringBuilder();
        appendInfoHeading(text,info.title());
        if(!info.description().isEmpty())text.append("\n").append(info.description());
        for(var section:info.sections()){
            text.append("\n\n");
            appendInfoHeading(text,section.title());
            text.append("\n").append(section.body());
        }
        return text;
    }

    private static void appendInfoHeading(android.text.SpannableStringBuilder text,String heading){
        int start=text.length();
        text.append(heading);
        text.setSpan(new android.text.style.StyleSpan(android.graphics.Typeface.BOLD),
            start,text.length(),android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
    }

    static void infoTooltip(View view,InfoTooltip info){
        if(info.component()!=null){
            view.setContentDescription(info.plainText());
            passiveTooltip(view,()->componentTooltipContent(view.getContext(),info));
            return;
        }
        view.setTooltipText(infoText(info));
        view.setContentDescription(info.plainText());
    }

    static LinearLayout componentTooltipContent(Context context,InfoTooltip info){
        var component=info.component();
        LinearLayout content=new LinearLayout(context);content.setOrientation(LinearLayout.VERTICAL);
        content.setPadding(dp(context,12),dp(context,8),dp(context,12),dp(context,8));
        content.setBackground(fill(context,INPUT,4));
        LinearLayout heading=new LinearLayout(context);heading.setGravity(Gravity.CENTER_VERTICAL);
        TextView title=label(context,info.title(),14,TEXT);title.setTypeface(null,android.graphics.Typeface.BOLD);
        heading.addView(title,new LinearLayout.LayoutParams(0,-2,1));
        TextView status=statusPill(context,component.status(),component.color());
        LinearLayout.LayoutParams pillParams=new LinearLayout.LayoutParams(-2,-2);pillParams.leftMargin=dp(context,8);
        heading.addView(status,pillParams);content.addView(heading);
        if(!info.description().isEmpty())content.addView(label(context,info.description(),11,MUTED));
        if(!component.sync().isEmpty())content.addView(label(context,component.sync(),13,TEXT));
        for(String line:component.resources())content.addView(label(context,line,11,TEXT));
        if(!component.activity().isEmpty()){
            TextView activity=label(context,"Aktivität",13,TEXT);activity.setTypeface(null,android.graphics.Typeface.BOLD);
            activity.setPadding(0,dp(context,8),0,0);content.addView(activity);
            content.addView(label(context,component.activity(),13,TEXT));
        }
        if(!component.notes().isEmpty()){
            TextView notes=label(context,component.notes(),11,MUTED);
            notes.setPadding(0,dp(context,6),0,0);content.addView(notes);
        }
        return content;
    }

    /** Native tooltips cannot color their text; use an accessible status popup. */
    static void statusTooltip(View view,String detail,int color){
        if(android.os.Build.VERSION.SDK_INT>=30)view.setStateDescription(detail);
        passiveTooltip(view,()->{
            TextView label=label(view.getContext(),detail,14,color);
            label.setPadding(dp(view.getContext(),12),dp(view.getContext(),8),dp(view.getContext(),12),dp(view.getContext(),8));
            label.setBackground(fill(view.getContext(),INPUT,4));
            return label;
        });
    }

    private static void passiveTooltip(View view,java.util.function.Supplier<View> content){
        view.setTooltipText(null);
        final android.widget.PopupWindow[] current={null};
        Runnable dismiss=()->{if(current[0]!=null){current[0].dismiss();current[0]=null;}};
        Runnable show=()->{
            dismiss.run();
            View label=content.get();
            int maxWidth=Math.min(dp(view.getContext(),360),view.getResources().getDisplayMetrics().widthPixels-dp(view.getContext(),32));
            label.measure(View.MeasureSpec.makeMeasureSpec(maxWidth,View.MeasureSpec.AT_MOST),
                View.MeasureSpec.makeMeasureSpec(0,View.MeasureSpec.UNSPECIFIED));
            android.widget.PopupWindow popup=new android.widget.PopupWindow(label,-2,-2,false);
            popup.setWidth(label.getMeasuredWidth());
            popup.setTouchable(false);popup.setElevation(dp(view.getContext(),4));
            popup.showAsDropDown(view,0,dp(view.getContext(),4),Gravity.CENTER_HORIZONTAL);
            current[0]=popup;
            label.postDelayed(dismiss,5000);
        };
        view.setOnLongClickListener(v->{show.run();return true;});
        view.setOnHoverListener((v,event)->{
            if(event.getAction()==MotionEvent.ACTION_HOVER_ENTER)show.run();
            else if(event.getAction()==MotionEvent.ACTION_HOVER_EXIT)dismiss.run();
            return false;
        });
        view.addOnAttachStateChangeListener(new View.OnAttachStateChangeListener(){
            public void onViewAttachedToWindow(View v){}
            public void onViewDetachedFromWindow(View v){dismiss.run();}
        });
    }

    /** Disabled Android views handle hover, but Android suppresses their native touch tooltips. */
    static GestureDetector disabledTooltips(Context context, java.util.function.Supplier<View> root) {
        return new GestureDetector(context,new GestureDetector.SimpleOnGestureListener(){
            private View target;
            private android.widget.PopupWindow tooltip;
            @Override public boolean onDown(MotionEvent event){
                if(tooltip!=null){tooltip.dismiss();tooltip=null;}
                target=findTooltipTarget(root.get(),event.getRawX(),event.getRawY());
                if(target!=null&&(target.isEnabled()||target.getTooltipText()==null))target=null;
                return target!=null;
            }
            @Override public void onLongPress(MotionEvent event){
                float x=event.getRawX(),y=event.getRawY();
                if(target==null||target.isEnabled()||target.getTooltipText()==null
                        ||target!=findTooltipTarget(root.get(),x,y))return;
                android.widget.TextView label=new android.widget.TextView(context);
                label.setText(target.getTooltipText());label.setTextColor(TEXT);label.setTextSize(14);
                label.setPadding(dp(context,12),dp(context,8),dp(context,12),dp(context,8));
                label.setMaxWidth(Math.min(dp(context,300),root.get().getWidth()));
                label.setBackground(fill(context,INPUT,4));
                android.widget.PopupWindow popup=new android.widget.PopupWindow(label,-2,-2,false);
                popup.setTouchable(false);popup.setElevation(dp(context,4));
                popup.showAsDropDown(target,0,dp(context,4),Gravity.CENTER_HORIZONTAL);
                tooltip=popup;
                label.postDelayed(()->{
                    popup.dismiss();
                    if(tooltip==popup)tooltip=null;
                },2500);
            }
        });
    }

    private static View findTooltipTarget(View view,float x,float y){
        if(view==null||!view.isShown())return null;
        int[] position=new int[2];view.getLocationOnScreen(position);
        Rect visible=new Rect();
        if(!view.getLocalVisibleRect(visible)||!visible.contains((int)(x-position[0]),(int)(y-position[1])))return null;
        if(view instanceof ViewGroup group){
            for(int i=group.getChildCount()-1;i>=0;i--){
                View target=findTooltipTarget(group.getChildAt(i),x,y);
                if(target!=null)return target;
            }
        }
        return view.isClickable()||view.getTooltipText()!=null?view:null;
    }

    static int dp(Context context,int n) { return Math.round(n*context.getResources().getDisplayMetrics().density); }

    static GradientDrawable fill(Context context,int color,int radius) {
        GradientDrawable shape=new GradientDrawable();shape.setColor(color);shape.setCornerRadius(dp(context,radius));
        return shape;
    }

    static Drawable interactive(Context context,int color,int radius) {
        return ripple(context,fill(context,color,radius),radius);
    }

    static Drawable navigationActionBackground(Context context) {
        StateListDrawable background=new StateListDrawable();
        background.addState(new int[]{-android.R.attr.state_enabled},fill(context,0x00000000,4));
        background.addState(new int[]{},hoverBackground(context,PRIMARY,PRIMARY_HOVER,4));
        return background;
    }

    static Drawable agentNavigationBackground(Context context) {
        return hoverBackground(context,CONTROL,NESTED_ACTION_HOVER,4);
    }

    static void updateAgentNavigationIcon(ImageView icon,boolean working) {
        if(!(icon.getTag() instanceof Boolean)){
            icon.addOnAttachStateChangeListener(new View.OnAttachStateChangeListener(){
                @Override public void onViewAttachedToWindow(View view){
                    // Legacy View animations can remain assigned after cancellation.
                    // Start a fresh fade when the icon returns to a window.
                    icon.clearAnimation();
                    updateAgentNavigationIcon(icon,Boolean.TRUE.equals(icon.getTag()));
                }
                @Override public void onViewDetachedFromWindow(View view){
                    icon.clearAnimation();
                }
            });
        }
        if(!Boolean.valueOf(working).equals(icon.getTag())){
            icon.clearAnimation();
            icon.setColorFilter(working?BLUE:TEXT);
            icon.setTag(working);
        }
        var animation=icon.getAnimation();
        if(working&&(animation==null||animation.hasEnded()))pulseWorkIcon(icon);
    }

    private static Drawable hoverBackground(Context context,int color,int hoverColor,int radius) {
        StateListDrawable background=new StateListDrawable();
        background.addState(new int[]{android.R.attr.state_enabled,android.R.attr.state_hovered,-android.R.attr.state_pressed},
            fill(context,hoverColor,radius));
        background.addState(new int[]{},interactive(context,color,radius));
        return background;
    }

    static GradientDrawable outlined(Context context,int color,int radius,int border) {
        GradientDrawable shape=fill(context,color,radius);
        shape.setStroke(dp(context,1),border);
        return shape;
    }

    static int tileFill(int opaqueColor) {
        return (opaqueColor&0x00ffffff)|0xcc000000;
    }

    static Drawable intentCardBackground(Context context,int border) {
        return listCardBackground(context,border,tileFill(FLOW_CARD));
    }

    static Drawable syncCardBackground(Context context,int border,boolean syncing) {
        return listCardBackground(context,border,tileFill(syncing?0xff295381:FLOW_CARD));
    }

    private static Drawable listCardBackground(Context context,int border,int color) {
        LayerDrawable layers=new LayerDrawable(new Drawable[]{
            outlined(context,color,10,border),fill(context,border,2)});
        layers.setLayerWidth(1,dp(context,3));
        layers.setLayerGravity(1,Gravity.START|Gravity.FILL_VERTICAL);
        layers.setLayerInset(1,0,dp(context,12),0,dp(context,12));
        return ripple(context,layers,10);
    }

    private static Drawable ripple(Context context,Drawable background,int radius) {
        int[][] states={new int[]{android.R.attr.state_pressed},new int[]{android.R.attr.state_focused},
            new int[]{android.R.attr.state_hovered},new int[]{}};
        return new RippleDrawable(new ColorStateList(states,new int[]{0xa0364151,0x80364151,0x80364151,0x50364151}),
            background,fill(context,0xffffffff,radius));
    }

    static TextView label(Context context,CharSequence text,int size,int color) {
        TextView view=new TextView(context);view.setText(text);view.setTextSize(size);view.setTextColor(color);
        return view;
    }

    static Button button(Context context,String text,boolean primary) {
        return button(context,text,primary?PRIMARY:CONTROL);
    }


    private static Button button(Context context,String text,int color) {
        Button button=new Button(context);
        // Platform themes must not tint our own backgrounds (including navigation actions).
        button.setBackgroundTintList(null);
        button.setText(text);button.setAllCaps(false);button.setTextSize(14);button.setTextColor(TEXT);
        button.setTypeface(Typeface.DEFAULT);button.setLetterSpacing(0);
        button.setGravity(Gravity.CENTER);button.setMinHeight(0);button.setMinimumHeight(dp(context,44));
        button.setMinWidth(0);button.setMinimumWidth(0);
        // Keep the touch area taller than the visible button.
        int verticalInset=dp(context,6);
        Drawable background=color==PRIMARY?hoverBackground(context,color,PRIMARY_HOVER,4):interactive(context,color,4);
        button.setBackground(new InsetDrawable(background,0,verticalInset,0,verticalInset));
        int verticalPadding=verticalInset+dp(context,6);
        button.setPaddingRelative(dp(context,14),verticalPadding,dp(context,14),verticalPadding);
        return button;
    }

    static Button filterTab(Context context,String title,int count) {
        Button tab=button(context,title+" ("+count+")",false);
        tab.setPaddingRelative(dp(context,6),0,dp(context,6),0);
        return tab;
    }

    static Button sessionTab(Context context,String title,boolean active){
        Button tab=button(context,title,false);
        tab.setSingleLine(true);
        tab.setPaddingRelative(dp(context,10),0,dp(context,10),0);
        selectFilterTab(tab,active);
        return tab;
    }

    static Button intentDetailsTab(Context context,boolean active){
        Button tab=sessionTab(context,"Intent",active);
        tab.setTooltipText(tab.getText());
        Drawable glyph=context.getDrawable(R.drawable.ic_lightbulb).mutate();
        glyph.setTint(tab.getCurrentTextColor());
        setPhaseTabIcon(tab,glyph);
        return tab;
    }

    static Button phaseTab(Context context,String title,boolean active,IntentFlow.PhaseStatus status){
        Button tab=sessionTab(context,title,active);
        String description=title+" — "+context.getString(status.label);
        tab.setTooltipText(description);
        tab.setContentDescription(description);
        if(status.icon==0)return tab;
        Drawable glyph=context.getDrawable(status.icon).mutate();
        glyph.setTint(status.color);
        if(status==IntentFlow.PhaseStatus.WORKING){
            var rotation=new android.graphics.drawable.RotateDrawable();
            rotation.setDrawable(glyph);
            var spin=spin(rotation);
            glyph=rotation;
            tab.addOnAttachStateChangeListener(new View.OnAttachStateChangeListener(){
                @Override public void onViewAttachedToWindow(View view){spin.start();}
                @Override public void onViewDetachedFromWindow(View view){spin.cancel();}
            });
        }
        setPhaseTabIcon(tab,glyph);
        return tab;
    }

    private static void setPhaseTabIcon(Button tab,Drawable glyph){
        int size=dp(tab.getContext(),16);
        glyph.setBounds(0,0,size,size);
        tab.setCompoundDrawablesRelative(glyph,null,null,null);
        tab.setCompoundDrawablePadding(dp(tab.getContext(),6));
    }

    static void selectFilterTab(Button tab,boolean active) {
        Context context=tab.getContext();
        tab.setSelected(active);
        tab.setTextColor(active?TEXT:MUTED);
        tab.setBackground(interactive(context,active?SELECTED:0,2));
        LayerDrawable stripe=null;
        if(active){
            stripe=new LayerDrawable(new Drawable[]{fill(context,BLUE,0)});
            stripe.setLayerHeight(0,dp(context,3));
            stripe.setLayerGravity(0,Gravity.BOTTOM|Gravity.FILL_HORIZONTAL);
        }
        tab.setForeground(stripe);
    }

    static void input(EditText field,String hint) {
        Context context=field.getContext();
        inputText(field,hint,15);
        android.graphics.drawable.StateListDrawable background=new android.graphics.drawable.StateListDrawable();
        background.addState(new int[]{android.R.attr.state_focused},fieldShape(context,BLUE));
        background.addState(new int[]{},fieldShape(context,LINE));
        field.setBackground(background);
        field.setPaddingRelative(dp(context,13),dp(context,11),dp(context,13),dp(context,11));
        field.setMinHeight(dp(context,44));
    }

    static EditText openCodePrompt(Context context,String hint,String value,int minLines,int maxLines) {
        EditText field=new ImagePasteEditText(context);
        field.setContentDescription(hint);
        field.setInputType(android.text.InputType.TYPE_CLASS_TEXT|android.text.InputType.TYPE_TEXT_FLAG_MULTI_LINE);
        field.setTypeface(Typeface.MONOSPACE);
        field.setGravity(Gravity.TOP|Gravity.START);
        field.setIncludeFontPadding(false);
        field.setMinLines(minLines);field.setMaxLines(maxLines);
        inputText(field,hint,14);
        LayerDrawable background=new LayerDrawable(new Drawable[]{new ColorDrawable(CELL),new ColorDrawable(BLUE)});
        background.setLayerWidth(1,dp(context,6));background.setLayerGravity(1,Gravity.START|Gravity.FILL_VERTICAL);
        field.setBackground(background);field.setBackgroundTintList(null);
        field.setPaddingRelative(dp(context,18),dp(context,11),dp(context,12),dp(context,11));
        field.setText(value);
        return field;
    }

    private static void inputText(EditText field,String hint,int size) {
        SpannableString placeholder=new SpannableString(hint);
        placeholder.setSpan(new StyleSpan(Typeface.ITALIC),0,hint.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        field.setHint(placeholder);field.setHintTextColor(HINT);field.setTextColor(TEXT);field.setTextSize(size);
    }

    private static Drawable fieldShape(Context context,int stroke) {
        GradientDrawable shape=new GradientDrawable();
        shape.setColor(INPUT);shape.setCornerRadius(dp(context,4));shape.setStroke(dp(context,1),stroke);
        return shape;
    }

    static TextView pill(Context context,String text,int color) {
        TextView view=label(context,text,12,android.graphics.Color.WHITE);
        view.setBackground(fill(context,pillFill(color),6));
        view.setPaddingRelative(dp(context,9),dp(context,4),dp(context,9),dp(context,4));
        view.setMaxLines(1);
        view.setEllipsize(android.text.TextUtils.TruncateAt.END);
        return view;
    }

    static int statusIcon(int color) {
        return color==GREEN?R.drawable.ic_check_circle:color==BLUE?R.drawable.ic_gear_six:
            color==AMBER?R.drawable.ic_clock:color==PURPLE?R.drawable.ic_question:
            color==RED?R.drawable.ic_warning_circle:R.drawable.ic_minus;
    }

    static TextView statusPill(Context context,String text,int color) {
        return statusPill(context,text,color,labeledStatusIcon(text,color));
    }

    static int labeledStatusIcon(String status,int color) {
        IntentState acceptance=IntentState.WaitingAcceptance;
        return color==PURPLE&&(acceptance.de.equals(status)||acceptance.en.equals(status))
            ?R.drawable.ic_check_circle:statusIcon(color);
    }

    static TextView intentCardStatusPill(Context context,String reference,String status,int color) {
        return statusPill(context,reference.isEmpty()?status:reference+": "+status,color,
            color==MUTED?0:labeledStatusIcon(status,color));
    }

    static void pulseWorkIcon(ImageView icon){
        if(!android.animation.ValueAnimator.areAnimatorsEnabled())return;
        var pulse=new android.view.animation.AlphaAnimation(1f,.44f);
        pulse.setDuration(700);
        pulse.setRepeatMode(android.view.animation.Animation.REVERSE);
        pulse.setRepeatCount(android.view.animation.Animation.INFINITE);
        icon.startAnimation(pulse);
    }

    private static TextView statusPill(Context context,String text,int color,int icon) {
        TextView view=new StatusPill(context);
        view.setTextSize(12);
        view.setIncludeFontPadding(false);
        view.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
        view.setPaddingRelative(dp(context,9),dp(context,4),dp(context,9),dp(context,4));
        view.setMaxLines(1);
        view.setEllipsize(android.text.TextUtils.TruncateAt.END);
        updateStatusPill(view,text,color,icon);
        return view;
    }

    static void updateStatusPill(TextView view,String text,int color) {
        updateStatusPill(view,text,color,labeledStatusIcon(text,color));
    }

    static void updatePhasePill(TextView view,String text,IntentFlow.PhaseStatus status) {
        updateStatusPill(view,text,status.color,status.icon);
    }

    private static void updateStatusPill(TextView view,String text,int color,int icon) {
        if(view instanceof StatusPill pill) {
            if(pill.spin!=null){pill.spin.cancel();pill.spin=null;}
        }
        view.setText(text);view.setTextColor(android.graphics.Color.WHITE);
        view.setBackground(fill(view.getContext(),pillFill(color),6));
        view.setTooltipText(text);
        if(icon==0){
            view.setCompoundDrawablesRelative(null,null,null,null);
            return;
        }
        Drawable glyph=view.getContext().getDrawable(icon).mutate();
        glyph.setTint(android.graphics.Color.WHITE);
        if(color==BLUE&&view instanceof StatusPill pill) {
            var rotation=new android.graphics.drawable.RotateDrawable();
            rotation.setDrawable(glyph);
            glyph=rotation;
            pill.spin=spin(rotation);
        }
        int size=dp(view.getContext(),12);
        glyph.setBounds(0,0,size,size);
        view.setCompoundDrawablesRelative(glyph,null,null,null);
        view.setCompoundDrawablePadding(dp(view.getContext(),4));
        if(view instanceof StatusPill pill)pill.updateAnimation();
    }

    private static android.animation.ObjectAnimator spin(android.graphics.drawable.RotateDrawable rotation){
        rotation.setFromDegrees(0);rotation.setToDegrees(360);
        var spin=android.animation.ObjectAnimator.ofInt(rotation,"level",0,10000);
        spin.setDuration(2400);
        spin.setRepeatCount(android.animation.ValueAnimator.INFINITE);
        spin.setInterpolator(new android.view.animation.LinearInterpolator());
        return spin;
    }

    private static final class StatusPill extends TextView {
        android.animation.ObjectAnimator spin;
        StatusPill(Context context){super(context);}
        void updateAnimation(){
            if(spin==null)return;
            if(isAttachedToWindow()&&isShown()){if(!spin.isStarted())spin.start();}
            else spin.cancel();
        }
        @Override protected void onAttachedToWindow(){super.onAttachedToWindow();updateAnimation();}
        @Override protected void onDetachedFromWindow(){if(spin!=null)spin.cancel();super.onDetachedFromWindow();}
        @Override protected void onVisibilityChanged(View view,int visibility){super.onVisibilityChanged(view,visibility);updateAnimation();}
    }

    static ImageButton intentCardAcceptAction(Context context,int resource,String label) {
        ImageButton button=new ImageButton(context);
        button.setImageResource(resource);button.setColorFilter(android.graphics.Color.WHITE);
        button.setContentDescription(label);button.setTooltipText(label);
        button.setBackground(hoverBackground(context,PURPLE,HOVER,10));
        button.setPadding(dp(context,12),dp(context,12),dp(context,12),dp(context,12));
        button.setScaleType(ImageView.ScaleType.FIT_CENTER);
        button.setMinimumHeight(dp(context,48));
        button.setLayoutParams(new LinearLayout.LayoutParams(dp(context,48),-1));
        return button;
    }

    static LinearLayout attachIntentCardAction(LinearLayout list,LinearLayout card,ImageButton action) {
        Context context=list.getContext();
        int index=list.indexOfChild(card);
        var rowParams=card.getLayoutParams();
        list.removeView(card);
        LinearLayout row=new LinearLayout(context);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setBaselineAligned(false);
        row.addView(card,new LinearLayout.LayoutParams(0,-2,1));
        var actionParams=new LinearLayout.LayoutParams(dp(context,48),-1);
        actionParams.setMarginStart(dp(context,8));
        row.addView(action,actionParams);
        list.addView(row,index,rowParams);
        return row;
    }

    static int pillFill(int color) {
        // Same opaque light card-pill fill as desktop, regardless of its surface.
        return 0xff000000 | (((color>>16&255)*45+(FLOW_CARD>>16&255)*55)/100<<16)
            | (((color>>8&255)*45+(FLOW_CARD>>8&255)*55)/100<<8)
            | ((color&255)*45+(FLOW_CARD&255)*55)/100;
    }
}
