package dev.yoloforge.mobile;

import android.view.View;
import android.widget.LinearLayout;

final class HeaderNavigation {
    private static final String OVERFLOW="header-overflow";

    static void addAction(LinearLayout header,View action,boolean overflow){
        if(overflow)action.setTag(OVERFLOW);
        View menu=header.findViewWithTag(OVERFLOW);
        int index=menu==null?-1:header.indexOfChild(menu);
        header.addView(action,index,new LinearLayout.LayoutParams(
            FactoryStyle.dp(header.getContext(),46),FactoryStyle.dp(header.getContext(),46)));
    }
}
