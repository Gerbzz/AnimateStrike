# Exporting and Publish

Get your animation out of AniCraft: as pictures, animated images, video, a web page, Lottie, a
sprite sheet or a soundtrack. Export one format at a time from **File › Export**, or set up
several once in **Publish Settings** and write them all with one key.

On a Mac, read **⌘** wherever this chapter says **Ctrl** (so **Ctrl+Shift+F12** is
**⇧⌘F12**), and **⌥** for **Alt**.

## Every format at a glance

| Format | File › Export item | Good for |
|---|---|---|
| PNG image | **Export Frame as PNG…** | A still of the current frame |
| SVG image | **Export Frame as SVG…** | A still of the current frame as a vector drawing |
| PNG sequence | **Export PNG Sequence…** | One PNG per frame, for compositing and editing tools |
| SVG sequence | **Export SVG Sequence…** | One SVG per frame (`frame_00001.svg`, …), for programs that read vector frames |
| Animated GIF | **Export Animated GIF…** | Short loops anywhere; 256 colours |
| Animated PNG | **Export Animated PNG…** | Full colour and real transparency, for the web and chat apps |
| Animated WebP | **Export Animated WebP…** | Like animated PNG, lossless and usually smaller |
| Video | **Export Video…** | MP4, or WebM made by ffmpeg installed on your computer |
| Sprite sheet | **Export Sprite Sheet…** | Frames in a grid on one PNG plus a JSON frame map, for game engines |
| Lottie | **Export Lottie Animation…** | A JSON animation for websites and apps |
| HTML canvas | **Export HTML Canvas…** | One web page that plays the movie, buttons and scripts included |
| Audio | **Export Audio…** | The soundtrack as a WAV file |

The picture exports (PNG, sequences, GIF, animated PNG and WebP, video and sprite sheets) draw
exactly what the stage shows: tweens, masks, filters, blend modes, colour effects, text and the
camera included. SVG, Lottie and HTML canvas come very close, and say what they can't write.
Guide layers never export, and layers shown as outlines on the stage export as normal artwork.

## Exporting one format

1. Choose the item from **File › Export**.
2. Pick where to save it. For **Export PNG Sequence…** you pick a folder.
3. AniCraft exports and the status bar says where the file went, with its size.

File › Export uses the usual settings: the whole movie, every scene in order, at 100 %, and the
current frame for PNG and SVG stills. To choose frames, scale, looping or a background, use
**Publish Settings** (below): you can turn on just the one format you need.

If the file is already there, AniCraft asks before replacing it. A sprite sheet asks if either
the PNG or its frame map is there, and a PNG or SVG sequence asks if the folder already holds
exported frames of its kind.

## Notes on each format

### Stills and sequences

* **PNG image** and **PNG sequence** show the stage colour behind the artwork. Turn off
  **Stage colour as background** in Publish Settings (or pass `background: false`) for real
  transparency where the stage has nothing. Both can be scaled up to 800 %. The sequence writes
  `frame_00001.png` and on into its folder.
* **SVG image** writes one frame as a standalone vector drawing that matches the stage: shapes,
  strokes, gradients, masks (as clip paths), filters (as SVG filters) and blend modes. Bitmaps
  are embedded.

### Animated images

* **Animated GIF** has exact frame timing and loops by default. Like every GIF, it has only 256
  colours and hard edges on transparency.
* **Animated PNG** and **Animated WebP** keep full colour and soft transparency. They are
  transparent by default; turn on **Stage colour as background** if you want the stage colour
  behind. Choose **Loop forever**, or a number of plays. Frames that repeat are stored once and
  shown longer, so holds and small motions cost little. WebP is lossless.

### Video

AniCraft makes **MP4** video itself, so there is nothing else to install. **WebM** video needs
**ffmpeg**, a free program you install yourself from ffmpeg.org.

* End the file name in `.mp4` for **MP4** (H.264; the default) or `.webm` for **WebM** (VP9,
  royalty-free). From the command line, `.m4v` and `.mov` work like `.mp4`.
* The soundtrack goes in too: AAC in MP4, Opus in WebM. Turn off **Include sound** in Publish
  Settings for a silent video.
* MP4 colour is BT.709 (limited range), and the file says so, so players show it consistently.
* Odd sizes are padded to even ones, which most video formats need.
* A frame can be at most 16,777,216 pixels (as many as 4096×4096), so 8K (7680×4320) can't be
  exported as video at all, and an MP4 side can be at most 16384 pixels. AniCraft stops and asks
  you to lower the **Scale**.
* At the automatic quality, its own encoder takes 4K (3840×2160) up to at least 120 frames a
  second. A larger or faster video, such as 4K at 240 frames a second, is more than it takes, and
  a better quality lowers the limit: AniCraft then uses your ffmpeg if it finds one; otherwise it stops before drawing any
  frame and asks you to lower the **Scale** or raise the **Quality** number. Some of the
  settings below need ffmpeg too.
* On the command line, the `ffmpeg` parameter makes an MP4 with that ffmpeg instead. Setting
  `ANICRAFT_FFMPEG` alone doesn't. The result's `encoder` says which one ran: `built-in` or
  `ffmpeg`.
* Button sounds stay out of the soundtrack.
* Video exports need permission to create a temporary file beside the target. On success they
  replace the destination entry rather than write through it. A failed or cancelled export leaves
  an existing file in place; after an interrupted export a leftover `.anicraft-video-…` file can remain.

Publish Settings also has the encoder's settings. Each is **Automatic** until you set it:

* **Quality** is constant quality: a lower number is a better picture and a bigger file. MP4
  takes 0 to 51 (14 when automatic); 0 is lossless and needs ffmpeg. WebM takes 0 to 63 (30
  when automatic).
* **Bitrate limit** is for sites and players that ask for one, in kilobits a second. It limits
  the picture; the sound comes on top. An MP4 keeps to it over a two-second buffer, so it can go
  above it for a moment (and a clip of a few seconds can average a little more); a WebM aims to
  stay under it, and hard-to-compress content can go above it. In an MP4 the limit replaces the
  quality: simple animation can then come out much bigger than automatic, because the limit is
  also what the encoder aims for. Setting both a quality and a limit needs ffmpeg, and a
  lossless video can't keep to one.
* **Keyframe every** sets the most frames from one keyframe to the next. A video player can
  only start or jump at a keyframe, and video sites often ask for one every 2 to 5 seconds. Left
  automatic, an MP4 has one at least every 2 seconds; a short WebM may have a single keyframe at
  its start.
* **Profile** (MP4 only) says which players can decode the file: Baseline for the oldest phones,
  High (automatic) for most players, High 4:2:2 and High 4:4:4 for more colour detail. The last
  two need ffmpeg.
* **Colour detail** is 4:2:0 unless you choose 4:2:2 or 4:4:4. 4:2:0 is what every player
  reads; the others keep sharper colour edges in a bigger file that fewer players open. In an
  MP4 they need ffmpeg.

For an MP4, a setting that needs ffmpeg makes AniCraft use your ffmpeg for the whole file; its
own automatic quality is 18, and it places keyframes its own way. Publish Settings says when that happens. Without an ffmpeg the
export stops before drawing any frame and says which setting to change.

If the settings don't fit the file's type (a profile with a `.webm` name, say), Publish Settings
says so in red and Publish reports it instead of making the video. Scripts and the command line
set the same things on `file.export_video`: `crf`, `max_bitrate` (kbit/s), `keyframe_interval`
(frames), `h264_profile` and `pixel_format`. The result's `encoding` says what was used.

#### Setting up ffmpeg

**Why ffmpeg is separate.** You only need it for WebM video, for
[importing video](images-and-sound.md), and for an MP4 that AniCraft's own encoder can't make:
one too large or fast for it, or with a setting it lacks (see above). The ffmpeg you install is your own copy, under its own licence, and AniCraft starts it
to do that work. WebM needs its **libvpx-vp9** encoder, plus **libopus** if your animation has
sound. Such an MP4 needs **libx264**, plus **aac** if your animation has sound. Do not
assume a given build includes these encoders; the checks below show whether yours has them.

You need an `ffmpeg` program that AniCraft can find. It uses the program named by `ANICRAFT_FFMPEG`
if that is set, and otherwise the `ffmpeg` on your path. Put ffmpeg on your path, or set
`ANICRAFT_FFMPEG` to the full path of `ffmpeg` (`ffmpeg.exe` on Windows) if it lives somewhere
else. AniCraft reads these settings when it starts, so restart it after you change them.

##### Windows

1. Open [ffmpeg.org](https://ffmpeg.org/download.html) and follow its Windows link to the gyan.dev
   builds. Download the **release essentials** build as a `.zip` (Windows 10 can't open `.7z`
   archives by itself). It needs Windows 10 or later.
2. Unzip it into a folder you will keep, such as `C:\ffmpeg`. Don't leave it in Downloads, where a
   clean-up can delete it. The archive normally unpacks into a versioned subfolder, so the program
   ends up at a path like `C:\ffmpeg\ffmpeg-<version>-essentials_build\bin\ffmpeg.exe` rather than
   directly under `C:\ffmpeg\bin` — check the actual folder name on your disk and use that.
3. Add that `bin` folder to your path: open the Start menu, search for **Edit the system
   environment variables**, choose **Environment Variables…**, select **Path** under User
   variables, choose **Edit**, then **New**, and type the `bin` folder's full path. Press OK in
   each window.
   *Or* skip the path and create a user variable named `ANICRAFT_FFMPEG` whose value is the full
   path of `ffmpeg.exe` inside that versioned subfolder.
4. Close AniCraft and open it again. Windows reads the path when a program starts, so a window
   that was already open won't see the change.
5. Check it (see [Check that it works](#check-that-it-works)).

##### macOS

* **Homebrew:** run `brew install ffmpeg` in Terminal. Homebrew puts it in `/opt/homebrew/bin` on
  Apple silicon and `/usr/local/bin` on Intel Macs.
* **A static build** from a source you trust, such as a link on the ffmpeg.org download page.
  Put it somewhere you keep, such as `~/bin/ffmpeg`, and make it executable.

An app opened from the Dock or Finder doesn't read your Terminal's path, so AniCraft often can't
find Homebrew's ffmpeg that way. Set `ANICRAFT_FFMPEG` to the full path instead. To set it for the
apps you open from now until you log out, run this in Terminal, with your own path:

    launchctl setenv ANICRAFT_FFMPEG /opt/homebrew/bin/ffmpeg

Then quit AniCraft and open it again. The setting lasts until you log out or restart your Mac, so
run the line again after that.

If macOS says a downloaded ffmpeg can't be opened because its developer can't be checked, open
**System Settings › Privacy & Security**, find the message about ffmpeg there, and choose
**Open Anyway**. Do this only for a build you downloaded from a source you trust.

Then check it (see [Check that it works](#check-that-it-works)).

##### Linux

Install ffmpeg with your distribution's package manager, so that it is on your path:

* **Debian and Ubuntu:** `sudo apt install ffmpeg`
* **Fedora:** the default `ffmpeg-free` package leaves out the patent-encumbered codecs. Add
  RPM Fusion Free (from rpmfusion.org, with its setup instructions), then run
  `sudo dnf swap ffmpeg-free ffmpeg --allowerasing`.
* **Arch Linux:** `sudo pacman -S ffmpeg`

The `.deb`, `.rpm`, AppImage and `.tar.gz` builds of AniCraft use the ffmpeg on your path.

**The Flatpak is the exception.** Using ffmpeg from the Flatpak build is still being verified: it
runs in a sandbox, which may prevent it from starting an ffmpeg installed on your computer, and no
ffmpeg binary is included inside the Flatpak itself. Do not rely on WebM
export from the Flatpak yet: use one of the other packages for it. MP4 needs no ffmpeg; save it in
Documents, Pictures or Videos, the folders the sandbox lets AniCraft write beside a file in.

Then check it (see [Check that it works](#check-that-it-works)).

##### FreeBSD

Install the package with `sudo pkg install ffmpeg`. Then check it (see
[Check that it works](#check-that-it-works)).

##### Check that it works

The commands below run the `ffmpeg` on your path. If you set `ANICRAFT_FFMPEG` instead, they would
check a different copy (or none), so run the configured executable itself: replace `ffmpeg` in both
commands with the full path you set. On macOS and Linux that is the quoted path, such as
`"/opt/homebrew/bin/ffmpeg" -version`. In PowerShell on Windows a quoted path needs the call
operator in front of it, such as `& "C:\ffmpeg\ffmpeg-<version>-essentials_build\bin\ffmpeg.exe"
-version`, with your actual folder name.

1. Open a **new** terminal window (the old one keeps the path it started with) and run:

       ffmpeg -version

   It prints the version and its build settings. That only proves an ffmpeg binary runs; it says
   nothing about which encoders the build includes, which is the next check. If it says
   `command not found`, your path doesn't include ffmpeg yet: fix the path for your system, open a
   new terminal, or set `ANICRAFT_FFMPEG` to the full path.
2. Check for the encoders each format needs. On macOS and Linux:

       ffmpeg -hide_banner -encoders | grep -E 'libvpx-vp9|libopus|libx264| aac '

   On Windows, use `ffmpeg -hide_banner -encoders | findstr "libvpx-vp9 libopus libx264 aac"`.
   WebM needs `libvpx-vp9`, plus `libopus` if your animation has sound. An MP4 made with
   ffmpeg needs `libx264`, plus `aac` if your animation has sound. A missing line means this ffmpeg lacks that
   encoder: install a build that includes it.
3. In AniCraft, choose **File › Export › Export Video…**. In the save window, name the file ending
   in `.webm`. A check passing in a terminal does not by itself guarantee
   AniCraft launched from the desktop sees the same path or the same ffmpeg; if export still can't
   find it, quit and reopen AniCraft, or set `ANICRAFT_FFMPEG` as above.

If an export fails, AniCraft shows what ffmpeg said. A message about an unknown encoder, such as
`Unknown encoder 'libvpx-vp9'`, means this ffmpeg lacks an encoder the video needs: check the
list above, export MP4 instead, or install a build that includes the missing one. The
[troubleshooting page](troubleshooting-and-faq.md#video-export-doesnt-work) lists
the other causes.

### Sprite sheet

One PNG with the frames in a grid, and a `.json` frame map beside it in the common "JSON hash"
layout, with each frame's rectangle, size and duration. In Publish Settings you can set the
**Columns** (or **Auto**), **Padding** and **Scale**. It is transparent unless you turn on the
stage colour.

### Lottie

A Lottie JSON animation for websites and apps. Shapes, placed bitmaps (embedded as PNG assets),
strokes, solid and gradient fills, colour effects, opacity and masks come across, and every frame
shows what AniCraft shows.

Tweens become Lottie keyframes with Lottie's own eases, so the file stays small and the motion
is smooth on any screen: No Ease, Classic Ease, Quad, Cubic, Back and Bounce, Bézier handles
and your custom curves come across exactly (a custom curve of several points becomes a key per
piece). Objects that move, turn or scale keep their shape and move as a whole. Where Lottie
has no matching ease (Elastic, Sine, Quart, Quint and Circ, motion along a curved guide, a
tween inside a tweening symbol), that motion is written frame by frame instead: still exact at
every frame, and the status bar says so.

Some things can't be written exactly; the status bar names them after the export:

* bitmap fills (shapes filled with a bitmap), colour effects on bitmaps (opacity is kept),
  skewed bitmaps (not every Lottie player skews layers), and
  sound;
* masks inside masks (the innermost is kept);
* symbols fading as one (each shape fades on its own);
* stretched round gradients (drawn as circles), gradient focal points (drawn centred),
  reflected or repeated gradients (drawn extended) and linear-RGB gradients.

### HTML canvas

One self-contained web page that plays in any modern browser. Open it from your disk, put it on
a server or send it as one file.

* It is interactive: movie clips play on their own timelines, buttons show Up, Over and Down and
  answer in their Hit area, and actions and frame scripts run as in Test Movie, keyboard
  included. See [Interactivity](interactivity.md).
* Sounds play, with their effects and volumes, after the viewer's first click (browsers don't
  let pages play sound sooner). Button sounds play too.
* Input text fields are real text boxes, so typing, the clipboard and on-screen keyboards work.
  Text that a script changes is drawn with the browser's fonts.
* The movie fits the browser window and stays sharp on high-density screens. In Publish
  Settings you can turn off **Scale to the browser window**, turn off **Include sounds**, and set
  the **Page title**.
* Filters (Drop Shadow, Blur, Glow, Bevel, Gradient Glow, Gradient Bevel and Adjust Color) and
  every blend mode look as they do in AniCraft. A filtered symbol that doesn't change is filtered
  once; large filtered symbols that change every frame can slow the page down, as in any
  browser movie, so keep animated filters small.
* Plug-in frame scripts are left out of the page, and 9-slice symbols are scaled as a whole. The
  status bar lists what was left out.

### Audio

The movie's soundtrack as a WAV file: every sound as it plays in the movie, with sync, loops,
effects and layer volumes. Choose a sample rate (22,050 to 96,000 Hz) and a bit depth (16-bit,
24-bit or 32-bit float) in Publish Settings. Muted layers and button sounds stay out. If no sound
plays in the frames you export, the file is silent and the status bar says so.

## Publish Settings

**File › Publish Settings…** (**Ctrl+Shift+F12**) opens a window that stays open while you
work. Your choices are saved in the document, and every change can be undone.

![The Publish Settings window, with the formats listed on the left](images/publish-settings.png)

1. On the left, tick each format you want to publish. Click a format's name to see its options.
2. On the right, set its **Output** name and options:

| Format | Options |
|---|---|
| HTML canvas | Page title, Include sounds, Scale to the browser window |
| Animated GIF | Frames, Scale, Loop |
| Animated PNG, Animated WebP | Frames, Scale, Playback (Loop forever or a number of plays), Stage colour as background |
| Video | Frames, Scale, Include sound |
| Lottie | Frames, Stage colour as background |
| Sprite sheet | Frames, Scale, Columns, Padding, Stage colour as background |
| PNG sequence | Frames, Scale, Stage colour as background |
| PNG image | Frame (or **Playhead**), Scale, Stage colour as background |
| SVG image | Frame (or **Playhead**) |
| Audio | Frames, Sample rate, Bit depth |

**Frames** is **All** (every frame of every scene, in order) or a range you set. Frame numbers
count through the whole movie, scene after scene.

### Output names

Output names are relative to the folder your document is saved in, and `{name}` stands for the
document's name. The defaults are `{name}.html`, `{name}.gif`, `{name}_animated.png`,
`{name}.webp`, `{name}.mp4`, `{name}.json`, `{name}_sheet.png`, `{name}_frames` (a folder),
`{name}.png`, `{name}.svg` and `{name}.wav`. **Default** puts a format's usual name back.

* You can put outputs in folders below the document's, for example `web/{name}.html`.
* A name can't point outside the document's folder, and two formats can't write the same file.
* A name without an extension gets the format's. `{name}` is the only placeholder.
* Each name is checked as you type, and the full path shows below it.

### Presets

Save settings you use often as a preset, and apply them to any document:

* Type a name next to **Preset** and press **Save Preset**. Saving under an existing name
  updates that preset.
* Choose a preset from the menu to apply it. **Default** turns the HTML page on and every other
  format off. Applying a preset is one undo step.
* **Delete Preset** asks once more, because deleting a preset can't be undone.

Presets live in your preferences, not in the document.

## Publish

Choose **File › Publish** (**Shift+F12**), or press **Publish** at the bottom of Publish
Settings.

1. If the document has never been saved, AniCraft asks you to save it first, since the files go
   beside it.
2. If any output is already there, AniCraft asks once before replacing it. Files that this
   session published itself are replaced without asking again.
3. The formats publish in the background, so you can keep working. A window shows each format's
   progress, with **Cancel**.
4. When it finishes, the **Publish report** lists, for each format, what it wrote, what it
   skipped and why (video in a browser, audio with no sounds), what it left out, or why it
   failed.

One failing format doesn't stop the others.

## In the web version

Exports and Publish download their files. Publish sends several files as one ZIP named after
the document. Video export isn't available in a browser yet; export a GIF,
animated PNG or WebP, a PNG sequence or an HTML page instead. A PNG or SVG sequence, like any
export of several files, downloads as one ZIP named after its folder (`frames.zip`); a single
frame downloads as the picture itself.

## From the command line

Every export and Publish also run without opening the window, for batch work and build
scripts. See [Working headless](working-headless.md).

## Not yet

* Lossy WebP.
* Reading Animate's own publish settings from an Animate file.
* Placeholders other than `{name}`, and outputs outside the document's folder.
