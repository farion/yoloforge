package dev.yoloforge.mobile;

import android.content.Context;
import android.graphics.Rect;
import android.graphics.drawable.Drawable;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.GestureDetector;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowManager;
import android.widget.CheckBox;
import android.widget.LinearLayout;
import android.widget.PopupWindow;
import android.widget.RadioButton;
import android.widget.ScrollView;
import android.widget.TextView;

import java.util.function.Consumer;

import static dev.yoloforge.mobile.FactoryStyle.actionAvailability;
import static dev.yoloforge.mobile.FactoryStyle.dp;

/** The native Sessions popup style, with rows that can explain disabled actions. */
final class OverflowMenu {
    private final View anchor;
    private final Context context;
    private final LinearLayout rows;
    private final ScrollView scroll;
    private final PopupWindow popup;

    static void bind(View anchor,Consumer<OverflowMenu> populate){
        anchor.setOnClickListener(v->open(v,populate));
    }

    static void open(View anchor,Consumer<OverflowMenu> populate){
        if(!anchor.isAttachedToWindow())return;
        OverflowMenu menu=new OverflowMenu(anchor);
        populate.accept(menu);
        // A screen or inline composer can replace the anchor without closing the activity.
        View.OnAttachStateChangeListener detach=new View.OnAttachStateChangeListener(){
            @Override public void onViewAttachedToWindow(View view){}
            @Override public void onViewDetachedFromWindow(View view){menu.popup.dismiss();}
        };
        menu.popup.setOnDismissListener(()->anchor.removeOnAttachStateChangeListener(detach));
        menu.show();
        if(menu.popup.isShowing())anchor.addOnAttachStateChangeListener(detach);
    }

    private OverflowMenu(View anchor) {
        this.anchor=anchor;context=anchor.getContext();
        scroll=new ScrollView(context){
            private final GestureDetector help=FactoryStyle.disabledTooltips(context,()->this);
            @Override public boolean dispatchTouchEvent(MotionEvent event){
                help.onTouchEvent(event);
                return super.dispatchTouchEvent(event);
            }
        };
        rows=new LinearLayout(context);rows.setOrientation(LinearLayout.VERTICAL);
        scroll.addView(rows,new ScrollView.LayoutParams(-1,-2));
        popup=new PopupWindow(context,null,android.R.attr.popupMenuStyle);
        // The platform reveal clips the whole ScrollView, not just a native menu list.
        popup.setEnterTransition(null);popup.setExitTransition(null);
        popup.setWindowLayoutType(WindowManager.LayoutParams.TYPE_APPLICATION_SUB_PANEL);
        popup.setOverlapAnchor(false);
        popup.setInputMethodMode(PopupWindow.INPUT_METHOD_NOT_NEEDED);
        popup.setContentView(scroll);popup.setFocusable(true);popup.setOutsideTouchable(true);
    }

    void action(String title,Runnable run){action(title,0,null,run);}

    void action(String title,int icon,String blocked,Runnable run){
        TextView row=new TextView(context);
        if(icon!=0)row.setCompoundDrawablesRelative(drawable(icon,24),null,null,null);
        addRow(row,title,blocked);
        row.setSingleLine(true);row.setEllipsize(TextUtils.TruncateAt.END);row.setMinHeight(dp(context,48));
        row.setOnClickListener(v->{if(v.isEnabled()){popup.dismiss();run.run();}});
    }

    void toggle(String title,boolean checked,String blocked,Consumer<Boolean> change){
        CheckBox row=new CheckBox(context);row.setChecked(checked);
        addRow(row,title,blocked);
        row.setOnCheckedChangeListener((button,on)->change.accept(on));
    }

    void choice(String title,boolean selected,Runnable choose){
        choice(title,selected,0,FactoryStyle.TEXT,choose);
    }

    void choice(String title,boolean selected,int icon,int color,Runnable choose){
        RadioButton row=new RadioButton(context);row.setChecked(selected);
        if(icon!=0){
            Drawable glyph=drawable(icon,20);glyph.setTint(color);
            row.setCompoundDrawablesRelative(glyph,null,null,null);
        }
        addRow(row,title,choose==null?context.getString(R.string.phase_idle):null);
        row.setOnClickListener(v->{if(v.isEnabled()&&choose!=null){popup.dismiss();choose.run();}});
    }

    void submenu(String title,Consumer<OverflowMenu> parent,Consumer<OverflowMenu> children){
        TextView row=new TextView(context);
        row.setCompoundDrawablesRelative(null,null,drawable(R.drawable.ic_caret_right,16),null);
        addRow(row,title,null);
        row.setOnClickListener(v->{
            rows.removeAllViews();
            TextView back=new TextView(context);
            addRow(back,"Zurück",null);
            back.setOnClickListener(b->{
                rows.removeAllViews();parent.accept(this);show();
            });
            children.accept(this);show();
        });
    }

    private void addRow(TextView row,String title,String blocked){
        row.setText(title);row.setGravity(Gravity.START|Gravity.CENTER_VERTICAL);
        row.setMinHeight(dp(context,48));row.setEllipsize(TextUtils.TruncateAt.END);row.setMaxLines(2);
        row.setPaddingRelative(dp(context,16),dp(context,6),dp(context,16),dp(context,6));
        row.setCompoundDrawablePadding(dp(context,12));
        TypedValue appearance=new TypedValue(),background=new TypedValue();
        if(context.getTheme().resolveAttribute(android.R.attr.textAppearanceLargePopupMenu,appearance,true))
            row.setTextAppearance(appearance.resourceId);
        if(context.getTheme().resolveAttribute(android.R.attr.selectableItemBackground,background,true))
            row.setBackgroundResource(background.resourceId);
        row.setFocusable(blocked==null);
        rows.addView(row,new LinearLayout.LayoutParams(-1,-2));
        actionAvailability(row,blocked,null);
        if(blocked!=null)row.setAlpha(0.5f);
    }

    private Drawable drawable(int resource,int size){
        Drawable icon=context.getDrawable(resource).mutate();
        icon.setTint(FactoryStyle.TEXT);icon.setBounds(0,0,dp(context,size),dp(context,size));
        return icon;
    }

    private void show(){
        Rect visible=new Rect(),padding=new Rect();anchor.getWindowVisibleDisplayFrame(visible);
        if(popup.getBackground()!=null)popup.getBackground().getPadding(padding);
        int maxWidth=Math.max(1,Math.min(visible.width(),Math.max(dp(context,320),visible.width()/2)));
        int widthLimit=View.MeasureSpec.makeMeasureSpec(Math.max(1,maxWidth-padding.left-padding.right),View.MeasureSpec.AT_MOST);
        int unbounded=View.MeasureSpec.makeMeasureSpec(0,View.MeasureSpec.UNSPECIFIED),contentWidth=dp(context,196);
        for(int i=0;i<rows.getChildCount();i++){
            TextView row=(TextView)rows.getChildAt(i);row.measure(widthLimit,unbounded);
            int fullTitle=(int)Math.ceil(row.getPaint().measureText(row.getText().toString()));
            contentWidth=Math.max(contentWidth,Math.max(row.getMeasuredWidth(),fullTitle+row.getCompoundPaddingLeft()+row.getCompoundPaddingRight()));
        }
        int width=Math.min(maxWidth,contentWidth+padding.left+padding.right);
        // Measure each row at the final width: a title may wrap after the initial width pass.
        int rowWidth=View.MeasureSpec.makeMeasureSpec(Math.max(1,width-padding.left-padding.right),View.MeasureSpec.EXACTLY);
        int contentHeight=0;
        for(int i=0;i<rows.getChildCount();i++){
            View row=rows.getChildAt(i);row.measure(rowWidth,unbounded);contentHeight+=row.getMeasuredHeight();
        }
        int height=Math.min(contentHeight,popup.getMaxAvailableHeight(anchor,-padding.top))+padding.top+padding.bottom;
        scroll.scrollTo(0,0);
        if(popup.isShowing())popup.update(anchor,0,-padding.top,width,height);
        else{
            popup.setWidth(width);popup.setHeight(height);
            int[] position=new int[2];anchor.getLocationOnScreen(position);
            boolean alignRight=position[0]+anchor.getWidth()/2>=visible.centerX();
            boolean rtl=anchor.getLayoutDirection()==View.LAYOUT_DIRECTION_RTL;
            int gravity=alignRight!=rtl?Gravity.END:Gravity.START;
            popup.showAsDropDown(anchor,0,-padding.top,gravity);
        }
    }

}
