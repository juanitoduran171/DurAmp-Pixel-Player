package com.skinplay;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Shader;
import android.graphics.Typeface;
import android.view.MotionEvent;
import android.view.View;

/**
 * Ventana del ecualizador (eqmain.bmp, 275×116): preamp + 10 bandas, ON, AUTO, PRESETS y la curva.
 * Sin eqmain.bmp se dibuja con el estilo propio de la app.
 */
public class EqView extends View {

    public interface Host {
        void onEqClose();
        void onEqPresets();
        void onEqChanged();
    }

    static final int W = 275, H = 116;
    private static final int SLIDER_Y = 38, SLIDER_H = 63, THUMB = 11;
    private static final int PREAMP_X = 21, BAND_X = 78, BAND_STEP = 18, SLIDER_W = 14;

    private final SkinView main;
    private Skin skin = Skin.builtIn();
    private Host host;

    private final Paint px = new Paint();
    private final Paint fp = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint tp = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Rect src = new Rect();
    private final RectF dst = new RectF();

    private float scale = 1, offX;
    private int dragging = -2; // -1 = preamp, 0..9 = banda, -2 = nada
    private String pressed;

    public EqView(Context c, SkinView main) {
        super(c);
        this.main = main;
        px.setFilterBitmap(false);
        px.setAntiAlias(false);
        tp.setTypeface(Typeface.MONOSPACE);
    }

    public void setHost(Host h) { host = h; }

    public void setSkin(Skin s) {
        skin = s;
        invalidate();
    }

    @Override
    protected void onMeasure(int wSpec, int hSpec) {
        int w = MeasureSpec.getSize(wSpec);
        float s = main.pixelScale();
        if (s <= 0 || main.getWidth() == 0) s = w / (float) W;
        setMeasuredDimension(w, Math.round(H * s));
    }

    private boolean blit(Canvas c, int sx, int sy, int w, int h, float dx, float dy) {
        Bitmap b = skin.get("eqmain");
        if (b == null || sx + w > b.getWidth() || sy + h > b.getHeight()) return false;
        src.set(sx, sy, sx + w, sy + h);
        dst.set(dx, dy, dx + w, dy + h);
        c.drawBitmap(b, src, dst, px);
        return true;
    }

    /** dB → 0..1 (1 = +12 dB, arriba). */
    private static float frac(float db) {
        return Math.max(0, Math.min(1, (db + EqProcessor.MAX_DB) / (2 * EqProcessor.MAX_DB)));
    }

    @Override
    protected void onDraw(Canvas c) {
        scale = Math.min(getWidth() / (float) W, getHeight() / (float) H);
        offX = (getWidth() - W * scale) / 2f;
        c.save();
        c.translate(offX, 0);
        c.scale(scale, scale);
        boolean skinned = skin.has("eqmain", 0, 0, 275, 294);
        if (skinned) drawSkinned(c);
        else drawOwn(c);
        c.restore();
    }

    private void drawSkinned(Canvas c) {
        blit(c, 0, 0, 275, 116, 0, 0);
        blit(c, 0, 134, 275, 14, 0, 0);                                  // barra de título
        blit(c, 0, "close".equals(pressed) ? 125 : 116, 9, 9, 264, 3);   // cerrar

        boolean on = EqProcessor.enabled;
        boolean d = "on".equals(pressed);
        blit(c, on ? (d ? 187 : 69) : (d ? 128 : 10), 119, 26, 12, 14, 18);
        blit(c, "auto".equals(pressed) ? 94 : 36, 119, 32, 12, 40, 18);
        blit(c, 224, "presets".equals(pressed) ? 176 : 164, 44, 12, 217, 18);

        drawGraph(c);
        slider(c, PREAMP_X, EqProcessor.preamp, dragging == -1);
        for (int i = 0; i < 10; i++) slider(c, BAND_X + i * BAND_STEP, EqProcessor.gains[i], dragging == i);
    }

    private void slider(Canvas c, int x, float db, boolean drag) {
        float f = frac(db);
        int n = Math.round(f * 27);
        blit(c, 13 + (n % 14) * 15, 164 + (n / 14) * 65, SLIDER_W, SLIDER_H, x, SLIDER_Y);
        float ty = SLIDER_Y + (1 - f) * (SLIDER_H - THUMB);
        blit(c, 0, drag ? 176 : 164, THUMB, THUMB, x + 1, ty);
    }

    /** Curva del EQ en el recuadro de arriba (113×19), con los colores de la columna del skin. */
    private void drawGraph(Canvas c) {
        float gx = 86, gy = 17;
        blit(c, 0, 294, 113, 19, gx, gy);
        float py = gy + Math.round((1 - frac(EqProcessor.preamp)) * 18);
        blit(c, 0, 314, 113, 1, gx, py);
        Bitmap b = skin.get("eqmain");
        if (b == null || b.getHeight() < 313 || b.getWidth() < 116) return;
        float[] v = new float[10];
        for (int i = 0; i < 10; i++) v[i] = frac(EqProcessor.gains[i]);
        int prevY = -1;
        for (int x = 0; x < 113; x++) {
            float t = x / 112f * 9;
            int i = Math.min(8, (int) t);
            float u = t - i;
            float p0 = v[Math.max(0, i - 1)], p1 = v[i], p2 = v[i + 1], p3 = v[Math.min(9, i + 2)];
            float val = 0.5f * ((2 * p1) + (-p0 + p2) * u + (2 * p0 - 5 * p1 + 4 * p2 - p3) * u * u
                    + (-p0 + 3 * p1 - 3 * p2 + p3) * u * u * u); // Catmull-Rom
            int y = Math.max(0, Math.min(18, Math.round((1 - val) * 18)));
            int a = prevY < 0 ? y : Math.min(prevY, y), z = prevY < 0 ? y : Math.max(prevY, y);
            for (int yy = a; yy <= z; yy++) {
                fp.setShader(null);
                fp.setStyle(Paint.Style.FILL);
                fp.setColor(b.getPixel(115, 294 + yy));
                c.drawRect(gx + x, gy + yy, gx + x + 1, gy + yy + 1, fp);
            }
            prevY = y;
        }
    }

    // ---- Estilo propio (skin sin eqmain.bmp) ----

    private void drawOwn(Canvas c) {
        fp.setStyle(Paint.Style.FILL);
        fp.setShader(new LinearGradient(0, 0, 0, H, 0xFF2A3147, 0xFF151A28, Shader.TileMode.CLAMP));
        c.drawRect(0, 0, W, H, fp);
        fp.setShader(new LinearGradient(0, 0, 0, 14, 0xFF3D4A73, 0xFF1C2236, Shader.TileMode.CLAMP));
        c.drawRect(0, 0, W, 14, fp);
        fp.setShader(null);
        tp.setTextSize(7f);
        tp.setFakeBoldText(true);
        tp.setColor(0xFFE6ECF8);
        String t = Tr.s("E C U A L I Z A D O R", "E Q U A L I Z E R");
        c.drawText(t, (W - tp.measureText(t)) / 2f, 9.6f, tp);
        tp.setFakeBoldText(false);
        ownButton(c, 264, 3, 9, 9, "×", false);
        ownButton(c, 14, 18, 26, 12, "ON", EqProcessor.enabled);
        ownButton(c, 217, 18, 44, 12, "PRESETS", false);

        fp.setColor(0xFF06080D);
        c.drawRoundRect(86, 17, 199, 36, 2, 2, fp);
        fp.setColor(0xFF39425C);
        c.drawRect(86, 26.5f, 199, 27, fp);
        fp.setColor(0xFF3FD46E);
        float prev = -1;
        for (int i = 0; i < 10; i++) {
            float x = 88 + i * 12.1f, y = 18 + (1 - frac(EqProcessor.gains[i])) * 17;
            c.drawCircle(x, y, 0.9f, fp);
            if (prev >= 0) {
                fp.setStrokeWidth(0.7f);
                c.drawLine(x - 12.1f, prev, x, y, fp);
            }
            prev = y;
        }
        ownSlider(c, PREAMP_X, EqProcessor.preamp, dragging == -1, "PRE");
        String[] names = {"60", "170", "310", "600", "1K", "3K", "6K", "12K", "14K", "16K"};
        for (int i = 0; i < 10; i++)
            ownSlider(c, BAND_X + i * BAND_STEP, EqProcessor.gains[i], dragging == i, names[i]);
    }

    private void ownButton(Canvas c, float x, float y, float w, float h, String label, boolean on) {
        fp.setStyle(Paint.Style.FILL);
        fp.setColor(label.equalsIgnoreCase(pressed) ? 0xFF1B2030 : 0xFF343B52);
        c.drawRoundRect(x, y, x + w, y + h, 1.5f, 1.5f, fp);
        tp.setTextSize(5.5f);
        tp.setColor(on ? 0xFF3FD46E : 0xFFB8C2D8);
        c.drawText(label, x + (w - tp.measureText(label)) / 2f, y + h / 2f + 2, tp);
    }

    private void ownSlider(Canvas c, int x, float db, boolean drag, String label) {
        float f = frac(db);
        fp.setStyle(Paint.Style.FILL);
        fp.setColor(0xFF06080D);
        c.drawRoundRect(x + 5.5f, SLIDER_Y, x + 8.5f, SLIDER_Y + SLIDER_H, 1.5f, 1.5f, fp);
        fp.setColor(0xFF3FD46E);
        float mid = SLIDER_Y + SLIDER_H / 2f, ty = SLIDER_Y + (1 - f) * (SLIDER_H - THUMB) + THUMB / 2f;
        c.drawRect(x + 5.5f, Math.min(mid, ty), x + 8.5f, Math.max(mid, ty), fp);
        fp.setShader(new LinearGradient(0, ty - 4, 0, ty + 4, drag ? 0xFFA8B8E6 : 0xFF8494C2, 0xFF4E5A80,
                Shader.TileMode.CLAMP));
        c.drawRoundRect(x + 1, ty - 4, x + 13, ty + 4, 2, 2, fp);
        fp.setShader(null);
        tp.setTextSize(5f);
        tp.setColor(0xFF8892AC);
        c.drawText(label, x + 7 - tp.measureText(label) / 2f, SLIDER_Y + SLIDER_H + 7, tp);
    }

    // ---- Toques ----

    private String hit(float x, float y) {
        if (y < 15 && x >= 258) return "close";
        if (y >= 15 && y < 33) {
            if (x >= 12 && x < 41) return "on";
            if (x >= 40 && x < 73) return "auto";
            if (x >= 214 && x < 264) return "presets";
        }
        if (y >= SLIDER_Y - 6 && y < SLIDER_Y + SLIDER_H + 6) {
            if (x >= PREAMP_X - 4 && x < PREAMP_X + SLIDER_W + 4) return "s-1";
            for (int i = 0; i < 10; i++) {
                float sx = BAND_X + i * BAND_STEP;
                if (x >= sx - 2 && x < sx + SLIDER_W + 2) return "s" + i;
            }
        }
        return null;
    }

    private float dbAt(float y) {
        float f = 1 - (y - SLIDER_Y - THUMB / 2f) / (SLIDER_H - THUMB);
        float db = (Math.max(0, Math.min(1, f)) * 2 - 1) * EqProcessor.MAX_DB;
        return Math.abs(db) < 0.8f ? 0 : Math.round(db * 2) / 2f; // se pega a 0 y va de medio en medio dB
    }

    private void setSlider(int which, float db) {
        if (which == -1) EqProcessor.preamp = db;
        else EqProcessor.gains[which] = db;
        // Como el original: lo que se ajusta aparece en el marcador de la ventana principal
        String v = (db > 0 ? "+" : "") + String.format(java.util.Locale.ROOT, "%.1f", db) + " dB";
        if (which == -1) main.showStatus("Preamp: " + v);
        else {
            int f = EqProcessor.FREQS[which];
            main.showStatus("EQ: " + (f >= 1000 ? f / 1000 + " kHz" : f + " Hz") + ": " + v);
        }
        EqProcessor.changed();
        invalidate();
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        float x = (e.getX() - offX) / scale, y = e.getY() / scale;
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                pressed = hit(x, y);
                if (pressed == null) return false;
                if (pressed.startsWith("s")) {
                    dragging = Integer.parseInt(pressed.substring(1));
                    setSlider(dragging, dbAt(y));
                }
                getParent().requestDisallowInterceptTouchEvent(true);
                invalidate();
                return true;
            case MotionEvent.ACTION_MOVE:
                if (dragging != -2) setSlider(dragging, dbAt(y));
                return true;
            case MotionEvent.ACTION_UP:
                if (dragging != -2) {
                    if (host != null) host.onEqChanged();
                } else if (pressed != null && pressed.equals(hit(x, y)) && host != null) {
                    switch (pressed) {
                        case "close": host.onEqClose(); break;
                        case "presets": host.onEqPresets(); break;
                        case "on":
                            EqProcessor.enabled = !EqProcessor.enabled;
                            EqProcessor.changed();
                            host.onEqChanged();
                            break;
                    }
                }
                // fallthrough
            case MotionEvent.ACTION_CANCEL:
                dragging = -2;
                pressed = null;
                invalidate();
                return true;
        }
        return true;
    }
}
