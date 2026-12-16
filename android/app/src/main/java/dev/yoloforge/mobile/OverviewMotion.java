package dev.yoloforge.mobile;

import android.animation.Animator;
import android.animation.AnimatorListenerAdapter;
import android.animation.ValueAnimator;
import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.graphics.drawable.Drawable;
import android.view.View;
import android.view.ViewGroup;
import androidx.core.view.OneShotPreDrawListener;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** Animates a live board update without changing the selected pager page. */
final class OverviewMotion {
    record Position(int lane, int x, int y) {}
    record Snapshot(Map<String, Integer> lanes, Map<String, Position> positions) {}
    private record Card(int lane, View view) {}
    private record Move(View view, Position from, Position to, Ghost ghost) {}

    private final ViewGroup board;
    private final int laneCount;
    private final Map<String, Integer> lanes = new HashMap<>();
    private final Map<String, Card> cards = new LinkedHashMap<>();
    private final Map<String, Ghost> ghosts = new HashMap<>();
    private OneShotPreDrawListener pending;
    private ValueAnimator animator;

    OverviewMotion(ViewGroup board, int laneCount) {
        this.board = board;
        this.laneCount = laneCount;
        board.addOnAttachStateChangeListener(new View.OnAttachStateChangeListener() {
            @Override public void onViewAttachedToWindow(View view) {}
            @Override public void onViewDetachedFromWindow(View view) { finish(); }
        });
    }

    // Phase changes in collapsed cards can still move their visible neighbors.
    void track(String id, int lane) { lanes.put(id, lane); }

    void add(String id, int lane, View view) { cards.put(id, new Card(lane, view)); }

    void clear() {
        finish();
        lanes.clear();
        cards.clear();
    }

    Snapshot capture() { return new Snapshot(new HashMap<>(lanes), positions()); }

    private Map<String, Position> positions() {
        if (!board.isLaidOut()) return Map.of();
        Map<String, Position> positions = new LinkedHashMap<>();
        int[] origin = new int[2];
        int[] location = new int[2];
        board.getLocationInWindow(origin);
        cards.forEach((id, card) -> {
            if (!card.view.isLaidOut()) return;
            Ghost ghost = ghosts.get(id);
            if (ghost != null) {
                Rect bounds = ghost.getBounds();
                positions.put(id, new Position(card.lane, bounds.left, bounds.top));
            } else {
                card.view.getLocationInWindow(location);
                positions.put(id, new Position(card.lane, location[0] - origin[0], location[1] - origin[1]));
            }
        });
        return positions;
    }

    static boolean[] changedLanes(Map<String, Integer> previous, Map<String, Integer> next, int count) {
        boolean[] changed = new boolean[count];
        next.forEach((id, to) -> {
            Integer from = previous.get(id);
            if (from != null && !from.equals(to)) changed[from] = changed[to] = true;
        });
        return changed;
    }

    void playFrom(Snapshot previous, View laneViewport) {
        if (!ValueAnimator.areAnimatorsEnabled()) return;
        pending = OneShotPreDrawListener.add(board, () -> {
            pending = null;
            Map<String, Position> next = positions();
            boolean[] changed = changedLanes(previous.lanes, lanes, laneCount);
            int[] viewport = new int[2], origin = new int[2];
            laneViewport.getLocationInWindow(viewport);
            board.getLocationInWindow(origin);
            int top = viewport[1] - origin[1];
            List<Move> moves = new ArrayList<>();
            next.forEach((id, to) -> {
                Position from = previous.positions.get(id);
                if (!changed[to.lane] || from == null || from.equals(to)) return;
                View view = cards.get(id).view;
                Ghost ghost = null;
                if (from.lane != to.lane) {
                    // The lane or pager would clip a view translated across columns.
                    ghost = new Ghost(view, top);
                    ghosts.put(id, ghost);
                    board.getOverlay().add(ghost);
                    view.setVisibility(View.INVISIBLE);
                }
                moves.add(new Move(view, from, to, ghost));
            });
            if (moves.isEmpty()) return;
            place(moves, 0f);
            animator = ValueAnimator.ofFloat(0f, 1f);
            animator.setDuration(650);
            animator.setInterpolator(t -> t * t * (3f - 2f * t));
            animator.addUpdateListener(a -> place(moves, (float) a.getAnimatedValue()));
            animator.addListener(new AnimatorListenerAdapter() {
                @Override public void onAnimationEnd(Animator animation) {
                    for (Move move : moves) {
                        if (move.ghost != null) {
                            board.getOverlay().remove(move.ghost);
                            move.view.setVisibility(View.VISIBLE);
                        } else {
                            move.view.setTranslationX(0);
                            move.view.setTranslationY(0);
                        }
                    }
                    ghosts.clear();
                    animator = null;
                }
            });
            animator.start();
        });
    }

    private static void place(List<Move> moves, float t) {
        for (Move move : moves) {
            float dx = (move.from.x - move.to.x) * (1f - t);
            float dy = (move.from.y - move.to.y) * (1f - t);
            if (move.ghost != null) {
                int x = move.to.x + Math.round(dx), y = move.to.y + Math.round(dy);
                move.ghost.setBounds(x, y, x + move.view.getWidth(), y + move.view.getHeight());
                move.ghost.invalidateSelf();
            } else {
                move.view.setTranslationX(dx);
                move.view.setTranslationY(dy);
            }
        }
    }

    boolean isRunning() { return animator != null; }

    void finish() {
        if (pending != null) {
            pending.removeListener();
            pending = null;
        }
        if (animator != null) animator.cancel();
    }

    private static final class Ghost extends Drawable {
        private final View card;
        private final int top;

        Ghost(View card, int top) { this.card = card; this.top = top; }

        @Override public void draw(Canvas canvas) {
            Rect bounds = getBounds();
            int save = canvas.save();
            if (canvas.clipRect(bounds.left, Math.max(top, bounds.top), bounds.right, bounds.bottom)) {
                canvas.translate(bounds.left, bounds.top);
                card.draw(canvas);
            }
            canvas.restoreToCount(save);
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter filter) {}
        // Still abstract on Drawable; required even though Android no longer uses it.
        @SuppressWarnings("deprecation")
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }
}
