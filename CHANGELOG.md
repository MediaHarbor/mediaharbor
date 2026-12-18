# Changelog

## [3.1.2] - 2026-12-18

### Fixed

- Fix Tidal downloads and playback failing with "Tidal segment HTTP 403" in some regions, such as Canada ([`b14eeb5`](https://github.com/MediaHarbor/mediaharbor/commit/b14eeb53bdeadd2748f1ad23aaafd54d3ef5b348)) (reported by @Lunality2000 and OP Torco)
- Respect the download dialog's quality for Tidal, Qobuz, Deezer and YT Music, ignored since 3.0.0 ([`b86ea4e`](https://github.com/MediaHarbor/mediaharbor/commit/b86ea4e64a6187b4b8b49b4f221dad8bf8ea68de))

## [3.1.1] - 2026-12-12

### Fixed

- Fix Apple Music downloads failing with "Could not find index.js URI in Apple Music homepage" ([`6543076`](https://github.com/MediaHarbor/mediaharbor/commit/65430765f0b65e30edee9b36b9a505400837a8c5))
- Update `rsa` to 0.10.0, which fixes the Marvin timing attack ([`cded36b`](https://github.com/MediaHarbor/mediaharbor/commit/cded36b5b1573cebb6ea239a28379a3928a7abfe))

## [3.1.0] - 2026-12-05

_If you are upgrading: the votify backend is gone, so Spotify downloads that used it now go through the native downloader, and Spotify no longer needs Python._

### Changed

- Get Spotify's Widevine keys from the built-in decrypter, so Spotify downloads and playback no longer need Python ([`ee23e63`](https://github.com/MediaHarbor/mediaharbor/commit/ee23e6317f4b3f0045ada51bbc2fe3b8ec41188f))
- Use aria2c for yt-dlp downloads by default on new installs, and offer it during setup where a build exists ([`4509630`](https://github.com/MediaHarbor/mediaharbor/commit/450963028a85aef30794aa6a9dc649cb7fd72f8c))
- Prefer H.264 for YouTube video on macOS, so Macs without an AV1 decoder can show it ([`71f38da`](https://github.com/MediaHarbor/mediaharbor/commit/71f38da24973b6ad124e277114460a8c388fc88a))
- Update Tauri to 2.12, and update dependencies with security fixes ([`e31d6d6`](https://github.com/MediaHarbor/mediaharbor/commit/e31d6d6510ee42f1c3f01f9b303fb975ed152ae5), [`c8b00f2`](https://github.com/MediaHarbor/mediaharbor/commit/c8b00f2ac804075aaf3e70b88c837ddf7b5a30f5))

### Added

- Add a Stable/Nightly release channel for yt-dlp ([`ba98d46`](https://github.com/MediaHarbor/mediaharbor/commit/ba98d46f63a350c106f3eb6bd4818c854db58bc0))
- Add Reset settings to default under Settings → General → Advanced ([`8c83ea9`](https://github.com/MediaHarbor/mediaharbor/commit/8c83ea97637f9e4408a8af37aaae2774a5ed622c))
- Remember the library's last source, tab and view between launches ([`cd0f0d6`](https://github.com/MediaHarbor/mediaharbor/commit/cd0f0d65cd4e31ab3375f7169aa5254d8529609f))

### Removed

- **Breaking:** remove the votify backend, whose upstream is gone; Spotify podcast, episode, audiobook, music video and artist links can't be downloaded until the native downloader supports them ([`3c6dd68`](https://github.com/MediaHarbor/mediaharbor/commit/3c6dd68e0392943f0381455b9a03bfb796bcc6ce))
- Remove the Bento4 installer, which only votify used ([`3c6dd68`](https://github.com/MediaHarbor/mediaharbor/commit/3c6dd68e0392943f0381455b9a03bfb796bcc6ce))

### Fixed

- Download every track of Qobuz playlists longer than 50 tracks ([`f24b290`](https://github.com/MediaHarbor/mediaharbor/commit/f24b2900a15225c1d703945e258c4166db6e6e79), [#48](https://github.com/MediaHarbor/mediaharbor/issues/48))
- Download every track of long Deezer playlists, Tidal artists and Apple Music albums ([`3e32baa`](https://github.com/MediaHarbor/mediaharbor/commit/3e32baa638852e840bda90964fa761b8471daebe))
- Stop Tidal and Apple Music library lists skipping every other hundred items ([`712ab61`](https://github.com/MediaHarbor/mediaharbor/commit/712ab616fe05c3fa2276c81d9eccaba10333a5b4))
- Keep Qobuz playback going into the next track when the CDN answers the end of a file with the whole file ([`3615026`](https://github.com/MediaHarbor/mediaharbor/commit/36150265fcc3fb46a2de67019f8dd1187a211389), [#47](https://github.com/MediaHarbor/mediaharbor/pull/47)) (Chevek)
- Explain why Spotify sign-in fails when the cookies file has no `sp_dc` cookie, and read cookie files with `#HttpOnly_` lines or a BOM ([`49ef6c8`](https://github.com/MediaHarbor/mediaharbor/commit/49ef6c8c0611be95fdd3c09bb88ffb6272e5bb23), [#45](https://github.com/MediaHarbor/mediaharbor/issues/45))
- Play local videos with sound, keep the picture in sync when seeking, and let videos go fullscreen on macOS ([`71f38da`](https://github.com/MediaHarbor/mediaharbor/commit/71f38da24973b6ad124e277114460a8c388fc88a))
- Embed Spotify's original-size cover (about 1500 px) for Extra large instead of 640 px ([`2819204`](https://github.com/MediaHarbor/mediaharbor/commit/2819204ce68106bd75fcb5a8a10d3d585b608983))
- Download OrpheusDL links with yt-dlp when their module isn't installed ([`c525cdc`](https://github.com/MediaHarbor/mediaharbor/commit/c525cdcb7312aef95bef0dfb04b4e6f6799480ef))
- Stop ffmpeg running on after a download is cancelled, on macOS and Linux ([`02f779d`](https://github.com/MediaHarbor/mediaharbor/commit/02f779dde7350b54ff93e22ceea44f73e1b87d1b))
- Play directory radio stations with your edits from the station editor ([`822b19f`](https://github.com/MediaHarbor/mediaharbor/commit/822b19fa234e82a0cd2dc4f2eae56a08297a3d84))
- Stop writing an Apple Music debug file to `/tmp` ([`779058c`](https://github.com/MediaHarbor/mediaharbor/commit/779058c442ca1fe0ff5d0a38ea7dc79e19510ae4))

## [3.0.0] - 2026-10-02

_If you are upgrading: settings are migrated on first launch, and the 2.x file is kept as `mh-settings.json.bak`._

### Changed

- **Breaking:** store settings in a nested, versioned layout that 2.x builds cannot read ([`a109276`](https://github.com/MediaHarbor/mediaharbor/commit/a10927626353fd46ddd595c19d2be353f344250b))
- **Breaking:** play Spotify as AAC through Widevine instead of Ogg Vorbis through PlayPlay, which needs a `.wvd` file and the Spotify dependency ([`a109276`](https://github.com/MediaHarbor/mediaharbor/commit/a10927626353fd46ddd595c19d2be353f344250b))
- Play audio through a native engine instead of the WebView, with crossfade, replay gain and output device selection ([`72d4183`](https://github.com/MediaHarbor/mediaharbor/commit/72d4183782329492cbd9edd3879973ba6f147faf))
- Index local music in SQLite instead of rescanning folders on every visit ([`fb24ac6`](https://github.com/MediaHarbor/mediaharbor/commit/fb24ac69a08cee97876e27ea1c8699ea8d0ba1ec))
- Open search results as full album, artist and playlist pages instead of a pop-up ([`fb24ac6`](https://github.com/MediaHarbor/mediaharbor/commit/fb24ac69a08cee97876e27ea1c8699ea8d0ba1ec))
- Start Apple Music playback without Python and gamdl by handling the Widevine license in Rust ([`a109276`](https://github.com/MediaHarbor/mediaharbor/commit/a10927626353fd46ddd595c19d2be353f344250b))
- Show track details in OS media controls (MPRIS, Windows, macOS) ([`72d4183`](https://github.com/MediaHarbor/mediaharbor/commit/72d4183782329492cbd9edd3879973ba6f147faf))
- Show speed, ETA, per-item progress and a summary for batch downloads ([`a109276`](https://github.com/MediaHarbor/mediaharbor/commit/a10927626353fd46ddd595c19d2be353f344250b))
- Stop editing shell profiles and the Windows user `PATH` when installing tools ([`3b8f086`](https://github.com/MediaHarbor/mediaharbor/commit/3b8f086ca0fc9d0ee18fffd61d4fae82a04e4823))
- Run every music service through shared search, download and playback providers ([`a109276`](https://github.com/MediaHarbor/mediaharbor/commit/a10927626353fd46ddd595c19d2be353f344250b))
- Replace the logo and app icons ([`183e82a`](https://github.com/MediaHarbor/mediaharbor/commit/183e82a636d7921eaadba1a9133e42f7743131cc))
- Require Node.js 24 or later to build from source ([`58b7c70`](https://github.com/MediaHarbor/mediaharbor/commit/58b7c705ef1df8a61355b22f9c51791dcbcc4ef1), [`4d6fce3`](https://github.com/MediaHarbor/mediaharbor/commit/4d6fce314e7cdaac7f3a1c44cda544ffa88dc093))

### Added

- Add native Spotify and Apple Music downloaders and use them by default; votify and gamdl remain available ([`a109276`](https://github.com/MediaHarbor/mediaharbor/commit/a10927626353fd46ddd595c19d2be353f344250b))
- Add internet radio: search Radio Browser, SomaFM and the Icecast directory, with favourites, custom lists, imports and a station editor ([`67bcba2`](https://github.com/MediaHarbor/mediaharbor/commit/67bcba20f42813d17f9e4c9c9d19cd636e1971cd))
- Add streaming-service libraries with saved albums, artists, playlists and home shelves, and write saves, follows and playlist edits back to the service ([`fb24ac6`](https://github.com/MediaHarbor/mediaharbor/commit/fb24ac69a08cee97876e27ea1c8699ea8d0ba1ec))
- Add in-app updates for AppImage, deb, rpm, NSIS, MSI and macOS builds ([`f85240c`](https://github.com/MediaHarbor/mediaharbor/commit/f85240ce826d81cdabd9156b735836b447f8867b))
- Add local playlists with M3U import and export ([`fb24ac6`](https://github.com/MediaHarbor/mediaharbor/commit/fb24ac69a08cee97876e27ea1c8699ea8d0ba1ec))
- Add a tag editor, play history and a start-radio action to the local library ([`fb24ac6`](https://github.com/MediaHarbor/mediaharbor/commit/fb24ac69a08cee97876e27ea1c8699ea8d0ba1ec))
- Add autoplay, which queues similar tracks from the same service when the queue runs out ([`72d4183`](https://github.com/MediaHarbor/mediaharbor/commit/72d4183782329492cbd9edd3879973ba6f147faf))
- Add playback of APE, Musepack, Speex and TTA files ([`72d4183`](https://github.com/MediaHarbor/mediaharbor/commit/72d4183782329492cbd9edd3879973ba6f147faf))
- Add credential health checks with a status pill on each service's settings tab ([`9e819a8`](https://github.com/MediaHarbor/mediaharbor/commit/9e819a843b33105a0c81a42b8888c2866d58a1f5))
- Add in-app sign-in for Qobuz and Tidal, and Tidal token import ([`9e819a8`](https://github.com/MediaHarbor/mediaharbor/commit/9e819a843b33105a0c81a42b8888c2866d58a1f5))
- Add a service picker to onboarding, and hide the services you don't use ([`a109276`](https://github.com/MediaHarbor/mediaharbor/commit/a10927626353fd46ddd595c19d2be353f344250b), [`3b8f086`](https://github.com/MediaHarbor/mediaharbor/commit/3b8f086ca0fc9d0ee18fffd61d4fae82a04e4823))
- Add an Audio/Video choice for pasted links, so any yt-dlp site can be saved as audio ([`a109276`](https://github.com/MediaHarbor/mediaharbor/commit/a10927626353fd46ddd595c19d2be353f344250b))
- Skip tracks already downloaded from the same service ([`a109276`](https://github.com/MediaHarbor/mediaharbor/commit/a10927626353fd46ddd595c19d2be353f344250b))
- Add installers for aria2c, Deno and N_m3u8DL-RE ([`3b8f086`](https://github.com/MediaHarbor/mediaharbor/commit/3b8f086ca0fc9d0ee18fffd61d4fae82a04e4823))
- Add action buttons to notifications, and replace repeated ones instead of stacking them ([`bff223f`](https://github.com/MediaHarbor/mediaharbor/commit/bff223f892cc777a0086be509b4bc525150b8b02))
- Sign release checksums and the RPM with GPG, and attest build provenance ([`8b4111c`](https://github.com/MediaHarbor/mediaharbor/commit/8b4111cb9288a05b05210e5bfeccfc2013816edc), [`e714448`](https://github.com/MediaHarbor/mediaharbor/commit/e714448e54a6df334c463b9f0a273c176289abd6))
- Document how to verify a release ([`5e091b8`](https://github.com/MediaHarbor/mediaharbor/commit/5e091b8961bf6fd3fa84821d44930667a487accd))

### Fixed

- Sort album tracks by disc and track number ([#41](https://github.com/MediaHarbor/mediaharbor/issues/41)) ([`fb24ac6`](https://github.com/MediaHarbor/mediaharbor/commit/fb24ac69a08cee97876e27ea1c8699ea8d0ba1ec))
- Install a native FFmpeg build on Apple Silicon Macs ([#38](https://github.com/MediaHarbor/mediaharbor/issues/38)) ([`3b8f086`](https://github.com/MediaHarbor/mediaharbor/commit/3b8f086ca0fc9d0ee18fffd61d4fae82a04e4823))
- Detect yt-dlp installed outside MediaHarbor's Python environment ([#30](https://github.com/MediaHarbor/mediaharbor/issues/30)) ([`3b8f086`](https://github.com/MediaHarbor/mediaharbor/commit/3b8f086ca0fc9d0ee18fffd61d4fae82a04e4823))
- Report the real app version on the Dependencies page and to the update check ([#44](https://github.com/MediaHarbor/mediaharbor/issues/44)) ([`a109276`](https://github.com/MediaHarbor/mediaharbor/commit/a10927626353fd46ddd595c19d2be353f344250b))
- Bundle FFmpeg and Python in the Snap, so downloads work there ([`d81d3ad`](https://github.com/MediaHarbor/mediaharbor/commit/d81d3ad7c647fad1c74daa4f3117e381b8825c35))
- Fix Copy link doing nothing on Linux ([`a109276`](https://github.com/MediaHarbor/mediaharbor/commit/a10927626353fd46ddd595c19d2be353f344250b))

## [2.2.0] - 2026-05-08

_Changes in this and earlier releases are listed on [GitHub Releases](https://github.com/MediaHarbor/mediaharbor/releases)._

[3.1.1]: https://github.com/MediaHarbor/mediaharbor/releases/tag/v3.1.1
[3.1.0]: https://github.com/MediaHarbor/mediaharbor/releases/tag/v3.1.0
[3.0.0]: https://github.com/MediaHarbor/mediaharbor/releases/tag/v3.0.0
[2.2.0]: https://github.com/MediaHarbor/mediaharbor/releases/tag/v2.2.0
