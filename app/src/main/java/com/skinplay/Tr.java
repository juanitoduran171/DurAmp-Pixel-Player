package com.skinplay;

import java.util.Locale;

/** Textos de la app: español si el dispositivo (o el idioma elegido para la app) está en español; si no, inglés. */
final class Tr {
    private Tr() {}

    static String s(String es, String en) {
        return "es".equals(Locale.getDefault().getLanguage()) ? es : en;
    }

    static String tracks(int n) {
        return n + (n == 1 ? s(" pista", " track") : s(" pistas", " tracks"));
    }
}
