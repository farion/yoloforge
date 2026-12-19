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
    record Snapshot(Map<String, Integer> lanes, Map<String, Position> positions, Map<String, View> views,
                    Map<String, Float> opacity) {}
    private record Card(int lane, View view) {}
    private record Move(View view, Position from, Position to, Ghost ghost, float fromAlpha, float toAlpha) {}

    private final ViewGroup board;
    private final int laneCount;
    private final Map<String, Integer> lanes = new HashMap<>();
    private final Map<String, Card> cards = new LinkedHashMap<>();
    private final Map<String, Ghost> ghosts = new HashMap<>();
    private final java.util.Set<String> entering = new java.util.HashSet<>();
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
    void enter(String id) { entering.add(id); }

    void clear() {
        finish();
        lanes.clear();
        cards.clear();
        entering.clear();
    }

    Snapshot capture() {
        Map<String, View> views = new HashMap<>();
        Map<String, Float> opacity = new HashMap<>();
        cards.forEach((id, card) -> { views.put(id, card.view); opacity.put(id, card.view.getAlpha()); });
        ghosts.forEach((id, ghost) -> { views.put(id, ghost.card); opacity.put(id, ghost.alpha / 255f); });
        return new Snapshot(new HashMap<>(lanes), positions(), views, opacity);
    }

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
        ghosts.forEach((id, ghost) -> {
            Rect bounds = ghost.getBounds();
            positions.put(id, new Position(ghost.lane, bounds.left, bounds.top));
        });
        return positions;
    }

    static boolean[] changedLanes(Map<String, Integer> previous, Map<String, Integer> next, int count) {
        boolean[] changed = new boolean[count];
        next.forEach((id, to) -> {
            Integer from = previous.get(id);
            if (from != null && !from.equals(to)) changed[from] = changed[to] = true;
        });
        previous.forEach((id, from) -> { if (!next.containsKey(id)) changed[from] = true; });
        return changed;
    }

    void playFrom(Snapshot previous, View laneViewport) {
        if (!ValueAnimator.areAnimatorsEnabled()) return;
        pending = OneShotPreDrawListener.add(board, () -> {
            pending = null;
            Map<String, Position> next = positions();
            boolean[] changed = changedLanes(previous.lanes, lanes, laneCount);
            for (String id : entering) if (lanes.containsKey(id)) changed[lanes.get(id)] = true;
            int[] viewport = new int[2], origin = new int[2];
            laneViewport.getLocationInWindow(viewport);
            board.getLocationInWindow(origin);
            int top = viewport[1] - origin[1];
            List<Move> moves = new ArrayList<>();
            next.forEach((id, to) -> {
                Position from = previous.positions.get(id);
                View view = cards.get(id).view;
                boolean enter = entering.contains(id) && from == null;
                if (enter) from = new Position(to.lane, to.x + view.getWidth(), to.y);
                if (from == null || !enter && !changed[to.lane] && previous.opacity.getOrDefault(id, 1f) == 1f
                    || from.equals(to) && previous.opacity.getOrDefault(id, 1f) == 1f) return;
                Ghost ghost = null;
                if (enter || from.lane != to.lane || previous.opacity.getOrDefault(id, 1f) < 1f) {
                    // The lane or pager would clip a view translated across columns.
                    ghost = new Ghost(view, top, to.lane);
                    ghosts.put(id, ghost);
                    board.getOverlay().add(ghost);
                    view.setVisibility(View.INVISIBLE);
                }
                moves.add(new Move(view, from, to, ghost, enter ? 0f : previous.opacity.getOrDefault(id, 1f), 1f));
            });
            previous.positions.forEach((id, from) -> {
                if (next.containsKey(id) || lanes.containsKey(id)) return;
                View view = previous.views.get(id);
                if (view == null) return;
                Ghost ghost = new Ghost(view, top, from.lane);
                ghosts.put(id, ghost);
                board.getOverlay().add(ghost);
                moves.add(new Move(view, from, new Position(from.lane, from.x + view.getWidth(), from.y),
                    ghost, previous.opacity.getOrDefault(id, 1f), 0f));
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
                             if (move.toAlpha == 1f) move.view.setVisibility(View.VISIBLE);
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
                move.ghost.setAlpha(Math.round(255 * (move.fromAlpha + (move.toAlpha - move.fromAlpha) * t)));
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
        private final int lane;
        private int alpha = 255;

        Ghost(View card, int top, int lane) { this.card = card; this.top = top; this.lane = lane; }

        @Override public void draw(Canvas canvas) {
            Rect bounds = getBounds();
            int save = canvas.save();
            if (canvas.clipRect(bounds.left, Math.max(top, bounds.top), bounds.right, bounds.bottom)) {
                canvas.translate(bounds.left, bounds.top);
                int layer = canvas.saveLayerAlpha(0, 0, card.getWidth(), card.getHeight(), alpha);
                card.draw(canvas);
                canvas.restoreToCount(layer);
            }
            canvas.restoreToCount(save);
        }

        @Override public void setAlpha(int alpha) { this.alpha = alpha; invalidateSelf(); }
        @Override public void setColorFilter(ColorFilter filter) {}
        // Still abstract on Drawable; required even though Android no longer uses it.
        @SuppressWarnings("deprecation")
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }
}
