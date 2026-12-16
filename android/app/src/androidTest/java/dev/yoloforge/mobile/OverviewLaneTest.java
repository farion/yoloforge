package dev.yoloforge.mobile;

import android.widget.Button;
import android.widget.TextView;
import androidx.test.platform.app.InstrumentationRegistry;
import org.junit.Test;

import static org.junit.Assert.*;

public final class OverviewLaneTest {
    @Test public void showsTwentyCardsBeforeOfferingToExpand() {
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            var lane=new OverviewLane(context,"Implementer",R.drawable.ic_gear_six,true,true);
            java.util.function.IntConsumer addCard=index->{
                var card=new TextView(context);
                card.setText(Integer.toString(index));
                lane.cards.addView(card);
            };
            lane.setCards(20,false,addCard,()->fail("No stack to toggle"));
            assertEquals(20,lane.cards.getChildCount());

            var expanded=new java.util.concurrent.atomic.AtomicBoolean();
            Runnable toggle=()->expanded.set(!expanded.get());
            lane.setCards(21,false,addCard,toggle);
            assertEquals(21,lane.cards.getChildCount());
            var more=(Button)lane.cards.getChildAt(20);
            assertEquals(context.getResources().getQuantityString(R.plurals.overview_more_intents,1,1),more.getText().toString());
            more.performClick();
            assertTrue(expanded.get());

            lane.setCards(21,expanded.get(),addCard,toggle);
            assertEquals(22,lane.cards.getChildCount());
            assertEquals("20",((TextView)lane.cards.getChildAt(20)).getText().toString());
            var less=(Button)lane.cards.getChildAt(21);
            assertEquals(context.getString(R.string.overview_show_less),less.getText().toString());
            less.performClick();
            assertFalse(expanded.get());
        });
    }
}
