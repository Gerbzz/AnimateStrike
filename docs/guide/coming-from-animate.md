# Coming from Animate

If you already know Adobe Animate (or Flash before it), most of AnimateStrike will feel familiar. This
chapter maps what you know to where it is in AnimateStrike, lists the keys that work the same, and is
honest about what differs and what isn't there yet.

AnimateStrike is an independent, open-source project, and is not affiliated with or endorsed by Adobe.

On macOS, press ⌘ where this guide says Ctrl, and ⌥ where it says Alt.

## Panels

AnimateStrike opens with its panels docked as in Animate's Essentials: tools on the left, the stage
in the middle, Properties and the Library on the right, and the timeline at the bottom. As in
Animate, you drag a panel's tab to dock it elsewhere (the timeline above the stage, for
example), stack it with other panels or float it, and **Window › Workspace** has Essentials,
Animator and Designer, plus your own saved workspaces and Reset.

| In Animate | In AnimateStrike |
|---|---|
| Tools | The tools column on the left. A drawing tool's options show at the top of Properties while it is active. |
| Timeline | The timeline at the bottom (**Window › Timeline**). |
| Properties | Properties on the right (**Window › Properties**). |
| Library | The Library on the right (**Window › Library**). |
| Motion Editor | A tab beside the timeline (**Window › Motion Editor**). |
| Frame Picker | **Window › Frame Picker**: pictures of a graphic's frames; click one to start the instance on it, with Create keyframe, looping, keyframes only and a pin. |
| Layer effects (colour effect, blend, filters on a frame) | Properties › **Layer effects**, for the whole layer or the keyframe at the playhead. Effects in an Animate file aren't read yet. |
| Actions (**F9**) | The Actions panel, same key (**Window › Actions**). |
| Movie Explorer (**Alt+F3**) | Same key; a tab next to the Library (**Window › Movie Explorer**). |
| Output | The Output panel inside Test Movie, and **Window › Output**, which keeps the last run's lines. |
| Align | The Align panel on the right, and **Modify › Align**. |
| History | The History panel on the right. Ctrl+click steps, then Save As Command… ([saved commands](saved-commands.md)). |
| Color and Swatches | **Window › Colour** (stroke and fill, Swap, Black and White). Click the Fill or Stroke squares in the Tools panel, the Colour panel, or any colour swatch in Properties: web-safe swatches, a mixer, a hex field and an alpha. A solid fill's alpha is its own (0% is a clear fill, which is not the same as no fill). The fill's picker also sets its type (None, Solid, Linear, Radial, Bitmap) and a gradient's stops, each with its own alpha, overflow and Linear RGB, like the Color panel. **Window › Swatches** keeps the document's colours and gradients (click applies to the active stroke or fill, drag to reorder, import and export swatch files and GIMP `.gpl` palettes; not Adobe `.aco`/`.ase`/`.clr`). |
| Transform and Info | Position, scale and rotation rows in Properties, and the Free Transform tool. |
| Scene | The scene menu at the top left of the stage, **Insert › New Scene** and **Modify › Scene**. |
| Find and Replace | **Edit › Find and Replace** (**Ctrl+F**). |
| Publish Settings | **File › Publish Settings…** (**Ctrl+Shift+F12**). |

The Tools panel moves like the others: drag the dotted grip at its top. Not in AnimateStrike yet:
Components, Code Snippets and the Assets panel.
See [The workspace](workspace.md) for a tour.

## Tools and their keys

Most tools have the key you already know.

| Tool | Key | Notes |
|---|---|---|
| Selection | **V** | Selects raw strokes and fills with the dot pattern; drag an edge to bend it. |
| Subselection | **A** | Points and handles, on raw drawings and drawing objects. |
| Lasso | **L** | Freehand loop selection (Polygon mode and Magic Wand aren't there yet). |
| Free Transform | **Q** | Scale, skew (drag the line between two handles), rotate and move; Shift and Alt as you'd expect. Drag the white circle to move the transformation point, double-click it to centre it; a rotated instance's box turns with it. |
| Asset Warp | **Shift+Q** | Pins that bend a shape or a bitmap. |
| Gradient Transform | **F** | Its own button (no flyouts yet). Gradient and bitmap fills, with Lock Fill. |
| Width | **U** | Variable-width strokes, with profiles in Properties. |
| Bone | **M** | Joins symbol instances into an armature, or draws bones inside a shape. |
| Bind | **Shift+M** | Chooses which points of a shape follow which bone. |
| Pen | **P** | Alt-click adds a point to a path. |
| Text | **T** | Static, dynamic and input text. |
| Pencil | **Shift+Y** | Smooth, Straighten and Ink modes. |
| Brush | **B** | Like Animate's Classic Brush: paints filled shapes, with pen pressure. |
| Paint Brush | **Y** | Draws a line in the stroke colour; its width follows pen pressure. |
| Eraser | **E** | Five erase modes and the Faucet. |
| Rectangle | **R** | With corner radius. |
| Oval | **O** | |
| PolyStar | (none) | Polygons and stars. |
| Line | **N** | Shift snaps to 45°. |
| Paint Bucket | **K** | With gap closing. |
| Ink Bottle | **S** | |
| Eyedropper | **I** | Picks fills, gradients, bitmaps and line styles. |
| Camera | **C** | Adds a camera layer. |
| Hand | **H** | Hold **Space** with any tool, too. |
| Zoom | **Z** | |
| Object Drawing | **J** | Toggles between merge drawing and drawing objects. |

Not in AnimateStrike yet: the Polygon and Magic Wand tools, the 3D tools, the Fluid Brush,
Deco and the Spray Brush. More on the tools in [Drawing](drawing.md); Asset Warp is in
[Masks, guides, camera and bones](masks-guides-camera-bones.md#asset-warp).

## Keys that work as in Animate

| Action | Key | Menu in AnimateStrike |
|---|---|---|
| Insert frame | **F5** | Insert › Timeline › Frame |
| Remove frame | **Shift+F5** | Insert › Timeline › Remove Frame |
| Insert keyframe | **F6** | Insert › Timeline › Keyframe |
| Clear keyframe | **Shift+F6** | Insert › Timeline › Clear Keyframe |
| Insert blank keyframe | **F7** | Insert › Timeline › Blank Keyframe |
| Convert to symbol | **F8** | Modify › Convert to Symbol… |
| Document Settings | **Ctrl+J** | Modify › Document Settings |
| Actions panel | **F9** | Window › Actions |
| Play and stop | **Enter** | Control › Play |
| Previous and next frame | **,** and **.** | Control |
| Previous and next keyframe of the active layer | **Alt+,** and **Alt+.** | Control |
| Test Movie | **Ctrl+Enter** | Control › Test Movie |
| Publish | **Shift+F12** | File › Publish |
| Publish Settings | **Ctrl+Shift+F12** | File › Publish Settings… |
| Import to Stage | **Ctrl+R** | File › Import › Import to Stage… |
| Edit symbols | **Ctrl+E** | Edit › Edit Symbols |
| Break apart | **Ctrl+B** | Modify › Break Apart |
| Distribute to layers | **Ctrl+Shift+D** | Modify › Timeline › Distribute to Layers |
| Distribute to keyframes | | Modify › Timeline › Distribute to Keyframes |
| Reverse frames | | Modify › Timeline › Reverse Frames. A long last hold stays at the end unless you select all of it: see [Reverse Frames](timeline.md#reverse-frames) |
| Convert to frame-by-frame animation | | Modify › Timeline › Convert to Frame-by-Frame Animation |
| Break apart a symbol to layers | | Modify › Break Apart Symbol to Layers |
| Convert layers to a symbol | | Modify › Convert Layers to Symbol |
| Split audio | | Modify › Timeline › Split Audio, or right-click the frames |
| Duplicate | **Ctrl+D** | Edit › Duplicate |
| Paste in place | **Ctrl+Shift+V** | Edit › Paste in Place |
| Deselect all | **Ctrl+Shift+A** | Edit › Deselect All |
| Redo | **Ctrl+Y** | Edit › Redo |
| Cut, copy and paste frames | **Ctrl+Alt+X**, **Ctrl+Alt+C**, **Ctrl+Alt+V** | Edit › Timeline |
| Align left to bottom | **Ctrl+Alt+1** to **Ctrl+Alt+6** | Modify › Align |
| Rotate 90° CW and CCW | **Ctrl+Shift+9**, **Ctrl+Shift+7** | Modify › Transform |
| Remove transform | **Ctrl+Shift+Z** | Modify › Transform › Remove Transform |
| Bring forward, send backward | **Ctrl+Up**, **Ctrl+Down** | Modify › Arrange |
| Bring to front, send to back | **Ctrl+Shift+Up**, **Ctrl+Shift+Down** | Modify › Arrange |
| Add shape hint | **Ctrl+Shift+H** | Modify › Shape › Add Shape Hint |
| Find and Replace, Find Next | **Ctrl+F**, **F3** | Edit › Find and Replace |
| Movie Explorer | **Alt+F3** | Window › Movie Explorer |
| Library, Timeline, Tools and Properties panels | **Ctrl+L**, **Ctrl+Alt+T**, **Ctrl+F2**, **Ctrl+F3** | Window |
| Hide and show panels | **F4** | Window › Hide Panels |
| Snap to objects | **Ctrl+Shift+/** | View › Snapping › Snap to Objects |
| Zoom in and out | **Ctrl+=**, **Ctrl+-** | View |
| Preferences (Windows and Linux) | **Ctrl+U** | Edit › Preferences… |
| Help | **F1** | Help › Help for This (the guide at the section for what you are pointing at) |
| Keyboard Shortcuts | **Ctrl+Alt+Shift+K** | Edit › Keyboard Shortcuts |

AnimateStrike also has **Home** and **End** (and **Shift+,** and **Shift+.**) for the first and last
frame, and **Shift+PageUp** and **Shift+PageDown** for the previous and next scene.

### Keys that differ

* **Ctrl+K** opens AnimateStrike's command palette, which finds any command by name. The Align panel
  has no key by default; aligning is on **Ctrl+Alt+1** to **6**.
* **Ctrl+G** and **Ctrl+Shift+G** group and ungroup, as in Animate. A drawing object that
  mixes colours, such as the result of a Union, is a group in AnimateStrike: double-click it to edit
  inside.
* **Ctrl+F8** (New Symbol): not there yet. Draw something and convert it with **F8**.
* **Ctrl+0** fits the stage in the window and **Ctrl+1** shows it at 100 %.

Any key can be changed in **Edit › Keyboard Shortcuts** (**Ctrl+Alt+Shift+K**, as in Animate), so you can bring back a habit
of your own. See [Preferences, shortcuts, accessibility and languages](preferences-shortcuts-accessibility.md)
and the full list in [the shortcut reference](reference/shortcuts.md).

## Concepts that work differently

### Raw drawings and drawing objects

As in Animate, the Rectangle, Oval, PolyStar, Line, Pen, Pencil and Brush tools draw **raw**
strokes and fills by default: they cut and join the shapes they touch on the same layer, a fill on
top replaces what it covers, and lines split where they cross. The Selection tool shows a dot
pattern on selected parts, a double-click selects connected strokes (or a fill with its outline),
and dragging an edge bends it. Points snap to points, lines and fill edges within 10 screen pixels.

Press **J** for Object Drawing to draw shapes that stay separate. Scripts and the command line
draw objects unless told otherwise.

This behaviour was rebuilt to match Animate closely, and the remaining differences are tracked in
issue 42 on [GitHub issues](https://github.com/Gerbzz/AnimateStrike/issues). Variable-width
strokes merge too: a piece cut from one keeps the widths it had there.

### Classic, motion and shape tweens

All three are there, in **Insert**: **Create Classic Tween**, **Create Motion Tween** and **Create
Shape Tween**.

* **Classic tweens** (violet spans) work between two keyframes, with easing presets and custom
  curves, and follow a classic motion guide.
* **Motion tweens** (sky-blue spans) animate one object property by property, with property
  keyframes, the Motion Editor and a motion path you can bend on the stage. Moving the object at a
  frame pins a point of the path to that frame, as in Animate.
* **Shape tweens** (amber spans) morph between shapes, with shape hints.

The one big difference: motion tweens in Animate documents don't come across yet, so a `.fla` that
uses them opens without that motion, and the import report says so. See [Tweens](tweens.md).

### Symbols

Graphic, movie clip and button symbols behave as you expect: graphics keep step with their parent
timeline, movie clips play their own, and buttons have Up, Over, Down and Hit frames. Double-click
an instance (or press **Ctrl+E**) to edit it in place. Paste an instance into another open
document and its symbols come along, renamed if a name is taken. Not yet: shared libraries and
dragging items from another document's Library. See [Symbols and the Library](symbols-and-library.md).

### ActionScript

AnimateStrike runs a subset of ActionScript 3.0 in frame scripts: timeline control (`stop()`,
`gotoAndPlay` and friends, on named instances too), mouse and keyboard listeners, `trace`,
setting and reading instance properties, variables, `if`, loops and functions. Scripts in an
Animate document are always kept with it. One that uses more than the subset doesn't run at all
(never halfway), and the Actions panel shows each problem with its line.

The Actions panel also offers a simple list of actions, so you can stop a movie or make a button
go to a frame without writing code. Not yet: arrays, objects, `switch`, string methods,
ActionScript 1.0 and 2.0, and scripts placed on instances. See [Interactivity](interactivity.md).

### Files, Test Movie and publishing

* AnimateStrike saves `.anicraft` documents, an open, documented format. It **opens** `.fla`, `.xfl`
  and XFL folders, as new documents named after the file, but can't save back to them. See
  [Opening Animate files](opening-animate-files.md).
* There is **no SWF** export. For the web, **Export HTML Canvas** writes one page that plays the
  movie, buttons and scripts in any browser. Video (with your own ffmpeg), GIF, animated PNG and
  WebP, Lottie, sprite sheets, SVG and PNG are there too, and **File › Publish** writes all the
  formats you choose at once. See [Exporting and publishing](exporting-and-publish.md).
* **Test Movie** (**Ctrl+Enter**) opens in its own window with an Output panel; **Esc** closes it.

## More that works as in Animate

| In Animate | In AnimateStrike |
|---|---|
| Several documents in tabs | A tab for each open document, below the menu bar. See [Document tabs](workspace.md#document-tabs). |
| Saved workspaces | **Window › Workspace › Save Workspace…** and **Manage Workspaces…**. See [Workspaces](workspace.md#workspaces). |
| Envelope | **Modify › Transform › Envelope**. The bent artwork is plain shapes afterwards, so there is no Delete Envelope. See [Envelope](drawing.md#envelope). |
| Brush modes, pressure and brush presets | The Brush's options in Properties: five paint modes, with Paint Selection and Paint Inside, and a pressure curve. **Window › Brush Library** keeps the built-in brushes and your own. See [The Brush](drawing.md#the-brush). |
| Bone springs and joint translation | **Properties › Bone**. One armature can mix symbol instances and shapes. See [Bone properties](masks-guides-camera-bones.md#bone-properties). |
| Styles on single characters | Select characters with the Text tool and style them. See [Styling words and characters](text.md#styling-words-and-characters). |
| Text on a path | **Modify › Text › Attach Text to Path**. See [Text on a path](text.md#text-on-a-path). |

## Not in AnimateStrike yet

Besides the tools and keys above, these are still to come:

* editing a multi-colour drawing object without opening it;
* motion tweens and bones from Animate documents;
* full screen and zoom in Test Movie;
* shared libraries;
* SWF, AIR and other runtime targets.

The project's roadmap on GitHub keeps an honest, up-to-date list. If something you rely on is
missing, tell us on [GitHub issues](https://github.com/Gerbzz/AnimateStrike/issues).
