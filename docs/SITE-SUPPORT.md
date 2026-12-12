# Extending site support

YT Down currently accepts individual YouTube links. Start with public Dailymotion videos as a separate change. The installed [yt-dlp extractors](https://github.com/yt-dlp/yt-dlp/blob/master/supportedsites.md) already include Dailymotion, Vimeo, Twitch clips, Reddit and TikTok. Site behavior changes frequently. Verify public samples before advertising support.

## Initial checks

Metadata probes with yt-dlp 2026.12.06, without cookies or credentials, on December 12, 2026.

| Sample | Result | Implication |
| --- | --- | --- |
| [Short YouTube video](https://youtu.be/jNQXAC9IVRw) | HTTPS and HLS formats | Keep the existing direct download path working. |
| [Longer YouTube video](https://www.youtube.com/watch?v=fwqEB2HdY88) | 157 caption entries across manual and automatic sources | Keep language choices in the composer and only save the selected track with each job. |
| [Dailymotion](https://www.dailymotion.com/video/x84sh87) | Four HLS video formats and no captions | The current HTTP/HTTPS format filter would hide every resolution. |
| [Vimeo](https://vimeo.com/76979871) | The extractor requested sign-in | Try additional public samples before enabling Vimeo. Keep account access out of the initial scope. |

## Smallest useful next change

1. Add a Dailymotion URL parser alongside the YouTube parser in `src-tauri/src/media.rs`. Accept exact hosts and single-video paths. Reject playlists, live streams, credentials, unknown hosts and protected media. Limit yt-dlp to the intended [extractors](https://github.com/yt-dlp/yt-dlp#general-options) during inspection and download.
2. Keep the provider in the metadata, queue identity and output naming. Default older records to YouTube. Preserve existing filenames for retries. Allow only verified HTTPS thumbnail hosts in the Rust filter and both branches' content security policies.
3. Handle non-DRM HLS explicitly. Distinguish formats that already have audio from video-only streams. Use one combined stream when available. Show progress without a fabricated percentage if the total is unknown.
4. Use the same composer, queue and settings. Show the source next to the channel. Hide unavailable actions and keep sign-in errors actionable. Verify duration, audio, container, cancellation and retry on both platforms before adding another provider.
