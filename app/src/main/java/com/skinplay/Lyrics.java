package com.skinplay;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Locale;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Letra de una canción: primero un .lrc con el mismo nombre junto al archivo; si no, la que venga dentro
 * del archivo (ID3 SYLT/USLT en MP3, comentarios Vorbis en FLAC/OGG/Opus, ©lyr en M4A).
 * Si el texto trae marcas [mm:ss.xx] (formato LRC) queda sincronizada.
 */
public final class Lyrics {

    public static final class Line {
        public final long timeMs; // -1 si no está sincronizada
        public final String text;
        Line(long t, String s) { timeMs = t; text = s; }
    }

    public final List<Line> lines;
    public final boolean synced;

    private Lyrics(List<Line> lines, boolean synced) {
        this.lines = lines;
        this.synced = synced;
    }

    /** Índice de la línea que suena en {@code posMs}, o -1 antes de la primera. */
    public int indexAt(long posMs) {
        if (!synced) return -1;
        int lo = 0, hi = lines.size() - 1, ans = -1;
        while (lo <= hi) {
            int mid = (lo + hi) >>> 1;
            if (lines.get(mid).timeMs <= posMs) { ans = mid; lo = mid + 1; }
            else hi = mid - 1;
        }
        return ans;
    }

    // ------------------------------------------------------------------ carga

    /** Corre fuera del hilo de la pantalla. null = no tiene letra. */
    public static Lyrics load(String path) {
        if (path == null) return null;
        File f = new File(path);
        try {
            Lyrics l = fromSidecar(f);
            if (l != null) return l;
        } catch (Exception ignored) {
        }
        try (RandomAccessFile in = new RandomAccessFile(f, "r")) {
            byte[] head = new byte[12];
            if (in.read(head) < 12) return null;
            in.seek(0);
            String text = null;
            List<Line> sylt = null;
            if (head[0] == 'I' && head[1] == 'D' && head[2] == '3') {
                Id3Result r = readId3(in);
                sylt = r.sylt;
                text = r.uslt;
            } else if (head[0] == 'f' && head[1] == 'L' && head[2] == 'a' && head[3] == 'C') {
                text = readFlac(in);
            } else if (head[0] == 'O' && head[1] == 'g' && head[2] == 'g' && head[3] == 'S') {
                text = readOgg(in);
            } else if (head[4] == 'f' && head[5] == 't' && head[6] == 'y' && head[7] == 'p') {
                text = readMp4(in);
            }
            if (sylt != null && !sylt.isEmpty()) return new Lyrics(sylt, true);
            return parse(text);
        } catch (Exception e) {
            return null;
        }
    }

    private static Lyrics fromSidecar(File audio) throws IOException {
        File dir = audio.getParentFile();
        if (dir == null) return null;
        String name = audio.getName();
        int dot = name.lastIndexOf('.');
        String base = (dot > 0 ? name.substring(0, dot) : name).toLowerCase(Locale.ROOT);
        File lrc = new File(dir, (dot > 0 ? name.substring(0, dot) : name) + ".lrc");
        if (!lrc.isFile()) {
            lrc = null;
            String[] names = dir.list();
            if (names != null) for (String n : names) {
                String l = n.toLowerCase(Locale.ROOT);
                if (l.endsWith(".lrc") && l.substring(0, l.length() - 4).equals(base)) {
                    lrc = new File(dir, n);
                    break;
                }
            }
        }
        if (lrc == null || lrc.length() > 512 * 1024) return null;
        byte[] b = new byte[(int) lrc.length()];
        try (RandomAccessFile in = new RandomAccessFile(lrc, "r")) {
            in.readFully(b);
        }
        return parse(decodeGuess(b));
    }

    /** UTF-8 (con o sin BOM) / UTF-16 con BOM; si no es UTF-8 válido, Windows-1252. */
    private static String decodeGuess(byte[] b) {
        if (b.length >= 2 && (b[0] & 0xFF) == 0xFF && (b[1] & 0xFF) == 0xFE)
            return new String(b, 2, b.length - 2, StandardCharsets.UTF_16LE);
        if (b.length >= 2 && (b[0] & 0xFF) == 0xFE && (b[1] & 0xFF) == 0xFF)
            return new String(b, 2, b.length - 2, StandardCharsets.UTF_16BE);
        int off = b.length >= 3 && (b[0] & 0xFF) == 0xEF && (b[1] & 0xFF) == 0xBB && (b[2] & 0xFF) == 0xBF ? 3 : 0;
        try {
            return StandardCharsets.UTF_8.newDecoder()
                    .decode(java.nio.ByteBuffer.wrap(b, off, b.length - off)).toString();
        } catch (java.nio.charset.CharacterCodingException e) {
            return new String(b, Charset.forName("windows-1252"));
        }
    }

    // ------------------------------------------------------------------ LRC

    private static final Pattern TIME = Pattern.compile("\\[(\\d{1,3}):(\\d{1,2})(?:[.:](\\d{1,3}))?\\]");
    private static final Pattern OFFSET = Pattern.compile("(?i)^\\s*\\[offset:\\s*([+-]?\\d+)\\s*\\]");
    private static final Pattern WORD_TIME = Pattern.compile("<\\d{1,3}:\\d{1,2}(?:[.:]\\d{1,3})?>");
    private static final Pattern TAG_LINE = Pattern.compile("^\\s*\\[[a-zA-Z#]+:.*\\]\\s*$");

    static Lyrics parse(String text) {
        if (text == null) return null;
        text = text.replace("\r\n", "\n").replace('\r', '\n').trim();
        if (text.isEmpty()) return null;
        List<Line> timed = new ArrayList<>();
        List<Line> plain = new ArrayList<>();
        long offset = 0;
        for (String raw : text.split("\n")) {
            Matcher om = OFFSET.matcher(raw);
            if (om.find()) {
                try { offset = Long.parseLong(om.group(1)); } catch (NumberFormatException ignored) { }
                continue;
            }
            Matcher m = TIME.matcher(raw);
            int pos = 0;
            List<Long> times = new ArrayList<>();
            while (m.find() && m.start() == pos) {
                long min = Long.parseLong(m.group(1)), sec = Long.parseLong(m.group(2));
                long frac = 0;
                if (m.group(3) != null) {
                    String g = m.group(3);
                    frac = Long.parseLong(g) * (g.length() == 1 ? 100 : g.length() == 2 ? 10 : 1);
                }
                times.add(min * 60000 + sec * 1000 + frac);
                pos = m.end();
            }
            String rest = WORD_TIME.matcher(raw.substring(pos)).replaceAll("").trim();
            if (!times.isEmpty()) {
                for (long t : times) timed.add(new Line(t, rest));
            } else if (!TAG_LINE.matcher(raw).matches()) {
                plain.add(new Line(-1, raw.trim()));
            }
        }
        if (!timed.isEmpty()) {
            final long off = offset;
            List<Line> out = new ArrayList<>();
            for (Line l : timed) out.add(new Line(Math.max(0, l.timeMs - off), l.text));
            Collections.sort(out, (a, b) -> Long.compare(a.timeMs, b.timeMs));
            return new Lyrics(out, true);
        }
        // Sin marcas de tiempo: se quitan líneas vacías del principio y del final
        while (!plain.isEmpty() && plain.get(0).text.isEmpty()) plain.remove(0);
        while (!plain.isEmpty() && plain.get(plain.size() - 1).text.isEmpty()) plain.remove(plain.size() - 1);
        return plain.isEmpty() ? null : new Lyrics(plain, false);
    }

    // ------------------------------------------------------------------ ID3v2 (MP3)

    private static final class Id3Result {
        String uslt;
        List<Line> sylt;
    }

    private static Id3Result readId3(RandomAccessFile in) throws IOException {
        Id3Result r = new Id3Result();
        byte[] h = new byte[10];
        in.readFully(h);
        int ver = h[3];
        int flags = h[5] & 0xFF;
        int size = syncsafe(h, 6);
        if (size <= 0 || size > 64 * 1024 * 1024) return r;
        byte[] tag = new byte[size];
        in.readFully(tag);
        if (ver <= 3 && (flags & 0x80) != 0) tag = unsync(tag, 0, tag.length);
        int p = 0;
        if ((flags & 0x40) != 0 && ver >= 3) { // cabecera extendida
            p = ver == 4 ? syncsafe(tag, 0) : be32(tag, 0) + 4;
        }
        int idLen = ver == 2 ? 3 : 4, hdr = ver == 2 ? 6 : 10;
        while (p + hdr <= tag.length) {
            if (tag[p] == 0) break; // relleno
            String id = new String(tag, p, idLen, StandardCharsets.ISO_8859_1);
            int fsize = ver == 2 ? ((tag[p + 3] & 0xFF) << 16 | (tag[p + 4] & 0xFF) << 8 | (tag[p + 5] & 0xFF))
                    : ver == 4 ? syncsafe(tag, p + 4) : be32(tag, p + 4);
            int fflags = ver >= 3 ? (tag[p + 9] & 0xFF) : 0;
            int start = p + hdr;
            if (fsize <= 0 || start + fsize > tag.length) break;
            byte[] body = java.util.Arrays.copyOfRange(tag, start, start + fsize);
            if (ver == 4 && (fflags & 0x02) != 0) body = unsync(body, 0, body.length);
            if (ver == 4 && (fflags & 0x01) != 0 && body.length > 4) // largo de datos antes del cuerpo
                body = java.util.Arrays.copyOfRange(body, 4, body.length);
            boolean compressed = ver == 3 ? (fflags & 0x80) != 0 : ver == 4 && (fflags & 0x08) != 0;
            boolean encrypted = ver == 3 ? (fflags & 0x40) != 0 : ver == 4 && (fflags & 0x04) != 0;
            if (!compressed && !encrypted && body.length > 4) {
                if ((id.equals("USLT") || id.equals("ULT")) && r.uslt == null) {
                    String t = parseUslt(body);
                    if (t != null && !t.trim().isEmpty()) r.uslt = t;
                } else if ((id.equals("SYLT") || id.equals("SLT")) && r.sylt == null) {
                    r.sylt = parseSylt(body);
                }
            }
            p = start + fsize;
        }
        return r;
    }

    private static String parseUslt(byte[] b) {
        int enc = b[0];
        int p = 4; // codificación + idioma
        p = skipString(b, p, enc);
        return decode(b, p, b.length, enc);
    }

    private static List<Line> parseSylt(byte[] b) {
        int enc = b[0];
        int format = b[4]; // 2 = milisegundos; 1 = cuadros MPEG (no se usa)
        if (format != 2) return null;
        int p = skipString(b, 6, enc);
        List<Line> out = new ArrayList<>();
        while (p < b.length) {
            int end = findTerm(b, p, enc);
            String text = decode(b, p, end, enc);
            p = end + (enc == 1 || enc == 2 ? 2 : 1);
            if (p + 4 > b.length) break;
            long t = be32(b, p) & 0xFFFFFFFFL;
            p += 4;
            text = text.replace("\r", "").replace("\n", " ").trim();
            out.add(new Line(t, text));
        }
        Collections.sort(out, (a, c) -> Long.compare(a.timeMs, c.timeMs));
        return out;
    }

    private static int findTerm(byte[] b, int p, int enc) {
        if (enc == 1 || enc == 2) {
            for (int i = p; i + 1 < b.length; i += 2) if (b[i] == 0 && b[i + 1] == 0) return i;
        } else {
            for (int i = p; i < b.length; i++) if (b[i] == 0) return i;
        }
        return b.length;
    }

    private static int skipString(byte[] b, int p, int enc) {
        int end = findTerm(b, p, enc);
        return Math.min(b.length, end + (enc == 1 || enc == 2 ? 2 : 1));
    }

    private static String decode(byte[] b, int from, int to, int enc) {
        if (to <= from) return "";
        // quita terminadores al final
        while (to > from && b[to - 1] == 0) to--;
        switch (enc) {
            case 1: {
                if (to - from >= 2 && (b[from] & 0xFF) == 0xFF && (b[from + 1] & 0xFF) == 0xFE)
                    return new String(b, from + 2, to - from - 2, StandardCharsets.UTF_16LE);
                if (to - from >= 2 && (b[from] & 0xFF) == 0xFE && (b[from + 1] & 0xFF) == 0xFF)
                    return new String(b, from + 2, to - from - 2, StandardCharsets.UTF_16BE);
                return new String(b, from, to - from, StandardCharsets.UTF_16LE);
            }
            case 2: return new String(b, from, to - from, StandardCharsets.UTF_16BE);
            case 3: return new String(b, from, to - from, StandardCharsets.UTF_8);
            default: return Library.fixMojibake(new String(b, from, to - from, StandardCharsets.ISO_8859_1));
        }
    }

    private static byte[] unsync(byte[] b, int from, int to) {
        ByteArrayOutputStream o = new ByteArrayOutputStream(to - from);
        for (int i = from; i < to; i++) {
            o.write(b[i]);
            if ((b[i] & 0xFF) == 0xFF && i + 1 < to && b[i + 1] == 0) i++;
        }
        return o.toByteArray();
    }

    private static int syncsafe(byte[] b, int p) {
        return (b[p] & 0x7F) << 21 | (b[p + 1] & 0x7F) << 14 | (b[p + 2] & 0x7F) << 7 | (b[p + 3] & 0x7F);
    }

    private static int be32(byte[] b, int p) {
        return (b[p] & 0xFF) << 24 | (b[p + 1] & 0xFF) << 16 | (b[p + 2] & 0xFF) << 8 | (b[p + 3] & 0xFF);
    }

    // ------------------------------------------------------------------ Vorbis (FLAC / OGG / Opus)

    private static String readFlac(RandomAccessFile in) throws IOException {
        in.seek(4);
        byte[] h = new byte[4];
        while (true) {
            in.readFully(h);
            boolean last = (h[0] & 0x80) != 0;
            int type = h[0] & 0x7F;
            int len = (h[1] & 0xFF) << 16 | (h[2] & 0xFF) << 8 | (h[3] & 0xFF);
            if (type == 4) {
                byte[] b = new byte[len];
                in.readFully(b);
                return vorbisLyrics(b, 0);
            }
            in.seek(in.getFilePointer() + len);
            if (last) return null;
        }
    }

    /** Arma los dos primeros paquetes OGG y lee los comentarios del segundo. */
    private static String readOgg(RandomAccessFile in) throws IOException {
        ByteArrayOutputStream packet = new ByteArrayOutputStream();
        int packets = 0;
        byte[] hdr = new byte[27];
        long limit = Math.min(in.length(), 8L * 1024 * 1024);
        while (in.getFilePointer() + 27 <= limit) {
            in.readFully(hdr);
            if (hdr[0] != 'O' || hdr[1] != 'g' || hdr[2] != 'g' || hdr[3] != 'S') return null;
            int nseg = hdr[26] & 0xFF;
            byte[] lace = new byte[nseg];
            in.readFully(lace);
            for (int i = 0; i < nseg; i++) {
                int l = lace[i] & 0xFF;
                byte[] seg = new byte[l];
                in.readFully(seg);
                packet.write(seg, 0, l);
                if (l < 255) { // termina el paquete
                    packets++;
                    if (packets == 2) {
                        byte[] p = packet.toByteArray();
                        int skip = p.length > 8 && p[0] == 'O' && p[1] == 'p' ? 8 : 7; // "OpusTags" / "\3vorbis"
                        return vorbisLyrics(p, skip);
                    }
                    packet.reset();
                }
            }
        }
        return null;
    }

    private static String vorbisLyrics(byte[] b, int p) {
        if (p + 4 > b.length) return null;
        int vendor = le32(b, p);
        p += 4 + vendor;
        if (p + 4 > b.length) return null;
        int n = le32(b, p);
        p += 4;
        String plain = null, synced = null;
        for (int i = 0; i < n && p + 4 <= b.length; i++) {
            int len = le32(b, p);
            p += 4;
            if (len < 0 || p + len > b.length) break;
            String c = new String(b, p, len, StandardCharsets.UTF_8);
            p += len;
            int eq = c.indexOf('=');
            if (eq <= 0) continue;
            String key = c.substring(0, eq).toUpperCase(Locale.ROOT);
            String val = c.substring(eq + 1);
            if (key.equals("SYNCEDLYRICS") || key.equals("LRC")) { if (synced == null) synced = val; }
            else if (key.equals("LYRICS") || key.equals("UNSYNCEDLYRICS") || key.equals("UNSYNCED LYRICS")) {
                if (plain == null) plain = val;
            }
        }
        return synced != null ? synced : plain;
    }

    private static int le32(byte[] b, int p) {
        return (b[p] & 0xFF) | (b[p + 1] & 0xFF) << 8 | (b[p + 2] & 0xFF) << 16 | (b[p + 3] & 0xFF) << 24;
    }

    // ------------------------------------------------------------------ MP4 / M4A

    private static String readMp4(RandomAccessFile in) throws IOException {
        long[] moov = findBox(in, 0, in.length(), "moov");
        if (moov == null) return null;
        long[] udta = findBox(in, moov[0], moov[1], "udta");
        if (udta == null) return null;
        long[] meta = findBox(in, udta[0], udta[1], "meta");
        if (meta == null) return null;
        long[] ilst = findBox(in, meta[0] + 4, meta[1], "ilst"); // meta es "full box": 4 bytes de versión
        if (ilst == null) return null;
        long[] lyr = findBox(in, ilst[0], ilst[1], "©lyr");
        if (lyr == null) return null;
        long[] data = findBox(in, lyr[0], lyr[1], "data");
        if (data == null || data[1] - data[0] <= 8 || data[1] - data[0] > 1024 * 1024) return null;
        byte[] b = new byte[(int) (data[1] - data[0] - 8)];
        in.seek(data[0] + 8); // tipo + idioma
        in.readFully(b);
        return new String(b, StandardCharsets.UTF_8);
    }

    /** Busca una caja hija; devuelve {inicio del contenido, fin}. */
    private static long[] findBox(RandomAccessFile in, long from, long to, String type) throws IOException {
        byte[] h = new byte[8];
        long p = from;
        while (p + 8 <= to) {
            in.seek(p);
            in.readFully(h);
            long size = be32(h, 0) & 0xFFFFFFFFL;
            String t = new String(h, 4, 4, StandardCharsets.ISO_8859_1);
            long hdr = 8;
            if (size == 1) {
                byte[] x = new byte[8];
                in.readFully(x);
                size = ((long) be32(x, 0) << 32) | (be32(x, 4) & 0xFFFFFFFFL);
                hdr = 16;
            } else if (size == 0) {
                size = to - p;
            }
            if (size < hdr) return null;
            if (t.equals(type)) return new long[]{p + hdr, Math.min(to, p + size)};
            p += size;
        }
        return null;
    }
}
