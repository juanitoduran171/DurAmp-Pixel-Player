package com.skinplay;

import android.graphics.Bitmap;
import android.graphics.BitmapFactory;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.Enumeration;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

/**
 * Skin clásico (.wsz = zip con main.bmp, cbuttons.bmp, ...). Lo que falta en el skin se dibuja
 * con el estilo propio de la app (ver {@link SkinView}).
 */
public final class Skin {
    private final Map<String, Bitmap> sheets = new HashMap<>();
    public String name = Tr.s("Predeterminada", "Plain");
    public boolean builtIn = true;

    // Colores de la lista (pledit.txt). Por defecto: estilo propio de la app.
    public int normal = 0xFFC8D3E6;
    public int current = 0xFF7CC7FF;
    public int normalBg = 0xFF11151F;
    public int selectedBg = 0xFF233452;

    /** Colores del visualizador (viscolor.txt, 24 colores RGB); null = los de siempre. */
    public int[] visColors;

    public static Skin builtIn() {
        return new Skin();
    }

    public static Skin load(File f) throws IOException {
        Skin s = new Skin();
        s.builtIn = false;
        String n = f.getName();
        int dot = n.lastIndexOf('.');
        s.name = dot > 0 ? n.substring(0, dot) : n;
        // Colores clásicos si el skin no trae pledit.txt
        s.normal = 0xFF00FF00;
        s.current = 0xFFFFFFFF;
        s.normalBg = 0xFF000000;
        s.selectedBg = 0xFF0000C6;
        try (ZipFile zip = new ZipFile(f)) {
            Enumeration<? extends ZipEntry> en = zip.entries();
            while (en.hasMoreElements()) {
                ZipEntry e = en.nextElement();
                if (e.isDirectory() || e.getSize() > 8_000_000) continue;
                String name = e.getName().replace('\\', '/');
                name = name.substring(name.lastIndexOf('/') + 1).toLowerCase(Locale.ROOT);
                if (name.endsWith(".bmp")) {
                    String key = name.substring(0, name.length() - 4);
                    if (s.sheets.containsKey(key)) continue;
                    byte[] data = readAll(zip.getInputStream(e));
                    BitmapFactory.Options o = new BitmapFactory.Options();
                    o.inPreferredConfig = Bitmap.Config.ARGB_8888;
                    o.inScaled = false;
                    Bitmap b = BitmapFactory.decodeByteArray(data, 0, data.length, o);
                    if (b != null) s.sheets.put(key, b);
                } else if (name.equals("viscolor.txt")) {
                    s.visColors = parseVisColors(new String(readAll(zip.getInputStream(e)), StandardCharsets.ISO_8859_1));
                } else if (name.equals("pledit.txt")) {
                    s.parsePledit(new String(readAll(zip.getInputStream(e)), StandardCharsets.ISO_8859_1));
                }
            }
        }
        if (!s.sheets.containsKey("main")) throw new IOException("El archivo no tiene main.bmp");
        return s;
    }

    private void parsePledit(String txt) {
        for (String line : txt.split("\r?\n")) {
            int eq = line.indexOf('=');
            if (eq < 0) continue;
            String k = line.substring(0, eq).trim().toLowerCase(Locale.ROOT);
            Integer col = color(line.substring(eq + 1));
            if (col == null) continue;
            switch (k) {
                case "normal": normal = col; break;
                case "current": current = col; break;
                case "normalbg": normalBg = col; break;
                case "selectedbg": selectedBg = col; break;
            }
        }
    }

    private static int[] parseVisColors(String txt) {
        int[] out = new int[24];
        int n = 0;
        java.util.regex.Pattern p = java.util.regex.Pattern.compile("(\\d+)\\s*,\\s*(\\d+)\\s*,\\s*(\\d+)");
        for (String line : txt.split("\r?\n")) {
            if (n >= 24) break;
            java.util.regex.Matcher m = p.matcher(line);
            if (!m.find()) continue;
            int r = Math.min(255, Integer.parseInt(m.group(1)));
            int g = Math.min(255, Integer.parseInt(m.group(2)));
            int b = Math.min(255, Integer.parseInt(m.group(3)));
            out[n++] = (r << 16) | (g << 8) | b;
        }
        if (n < 24) {
            if (n == 0) return null;
            for (int i = n; i < 24; i++) out[i] = Vis.DEFAULT_COLORS[i];
        }
        return out;
    }

    private static Integer color(String v) {
        v = v.trim();
        if (v.startsWith("#")) v = v.substring(1);
        if (v.length() < 6) return null;
        try {
            return 0xFF000000 | Integer.parseInt(v.substring(0, 6), 16);
        } catch (NumberFormatException e) {
            return null;
        }
    }

    private static byte[] readAll(InputStream in) throws IOException {
        try (InputStream is = in) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[16384];
            int n;
            while ((n = is.read(buf)) > 0) out.write(buf, 0, n);
            return out.toByteArray();
        }
    }

    public Bitmap get(String sheet) {
        return sheets.get(sheet);
    }

    /** ¿El skin tiene esa hoja y el recorte cabe dentro? */
    public boolean has(String sheet, int x, int y, int w, int h) {
        Bitmap b = sheets.get(sheet);
        return b != null && x + w <= b.getWidth() && y + h <= b.getHeight();
    }
}
