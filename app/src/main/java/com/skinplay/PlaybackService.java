package com.skinplay;

import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.media.audiofx.AudioEffect;
import android.net.Uri;

import androidx.annotation.Nullable;
import androidx.media3.common.AudioAttributes;
import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.common.Player;
import androidx.media3.common.audio.AudioProcessor;
import androidx.media3.exoplayer.DefaultRenderersFactory;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.audio.AudioSink;
import androidx.media3.exoplayer.audio.DefaultAudioSink;
import androidx.media3.exoplayer.audio.TeeAudioProcessor;
import androidx.media3.session.MediaSession;
import androidx.media3.session.MediaLibraryService;



/**
 * Reproduce en segundo plano, con notificación y controles en la pantalla de bloqueo. También expone la
 * biblioteca (pestañas, búsqueda) a Android Auto y otros navegadores de medios: ver {@link AutoLibrary}.
 */
public class PlaybackService extends MediaLibraryService {
    /** Sesión de audio del reproductor, para abrir el ecualizador del sistema. */
    static volatile int audioSessionId = C.AUDIO_SESSION_ID_UNSET;

    private MediaLibrarySession session;

    /** La pista como elemento del reproductor (mediaId = uri, que es lo que usan la lista y el historial). */
    static MediaItem toItem(Track t) {
        return new MediaItem.Builder()
                .setMediaId(t.uri)
                .setUri(t.uri)
                .setMediaMetadata(new androidx.media3.common.MediaMetadata.Builder()
                        .setTitle(t.title)
                        .setArtist(t.artist)
                        .setAlbumTitle(t.album)
                        .setGenre(t.genre)
                        .setIsBrowsable(false)
                        .setIsPlayable(true)
                        .setArtworkUri(Uri.parse("content://media/external/audio/albumart/" + t.albumId))
                        .build())
                .build();
    }

    @Override
    public void onCreate() {
        super.onCreate();
        EqProcessor.load(this);
        // Salida de audio con una "derivación" que copia el PCM para el visualizador (sin micrófono)
        DefaultRenderersFactory renderers = new DefaultRenderersFactory(this) {
            @Override
            protected AudioSink buildAudioSink(Context context, boolean enableFloatOutput,
                                               boolean enableAudioTrackPlaybackParams) {
                return new DefaultAudioSink.Builder(context)
                        .setEnableFloatOutput(enableFloatOutput)
                        .setEnableAudioTrackPlaybackParams(enableAudioTrackPlaybackParams)
                        .setAudioProcessors(new AudioProcessor[]{
                                new EqProcessor(),                        // EQ, preamp y balance
                                new TeeAudioProcessor(VisTap.INSTANCE)})  // el visualizador ve el audio ya ecualizado
                        .build();
            }
        };
        ExoPlayer player = new ExoPlayer.Builder(this, renderers)
                .setAudioAttributes(new AudioAttributes.Builder()
                        .setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(), true)
                .setHandleAudioBecomingNoisy(true)
                .setWakeMode(C.WAKE_MODE_LOCAL)
                .build();
        audioSessionId = player.getAudioSessionId();
        Intent fx = new Intent(AudioEffect.ACTION_OPEN_AUDIO_EFFECT_CONTROL_SESSION)
                .putExtra(AudioEffect.EXTRA_AUDIO_SESSION, audioSessionId)
                .putExtra(AudioEffect.EXTRA_PACKAGE_NAME, getPackageName())
                .putExtra(AudioEffect.EXTRA_CONTENT_TYPE, AudioEffect.CONTENT_TYPE_MUSIC);
        sendBroadcast(fx);

        player.addListener(new Player.Listener() {
            @Override
            public void onMediaItemTransition(@Nullable MediaItem item, int reason) {
                if (item != null) Library.addHistory(PlaybackService.this, item.mediaId);
            }
        });

        PendingIntent open = PendingIntent.getActivity(this, 0,
                new Intent(this, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);

        session = new MediaLibrarySession.Builder(this, player, new AutoLibrary(this))
                .setSessionActivity(open)
                .build();
    }

    @Nullable
    @Override
    public MediaLibrarySession onGetSession(MediaSession.ControllerInfo controllerInfo) {
        return session;
    }

    @Override
    public void onTaskRemoved(@Nullable Intent rootIntent) {
        Player p = session == null ? null : session.getPlayer();
        if (p == null || !p.getPlayWhenReady() || p.getMediaItemCount() == 0
                || p.getPlaybackState() == Player.STATE_ENDED) {
            stopSelf();
        }
    }

    @Override
    public void onDestroy() {
        if (session != null) {
            Player p = session.getPlayer();
            Intent fx = new Intent(AudioEffect.ACTION_CLOSE_AUDIO_EFFECT_CONTROL_SESSION)
                    .putExtra(AudioEffect.EXTRA_AUDIO_SESSION, audioSessionId)
                    .putExtra(AudioEffect.EXTRA_PACKAGE_NAME, getPackageName());
            sendBroadcast(fx);
            p.release();
            session.release();
            session = null;
        }
        super.onDestroy();
    }
}
