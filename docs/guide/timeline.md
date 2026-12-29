# The timeline

The timeline is where your animation happens: layers stack your artwork from front to back,
and frames lay it out in time. This chapter covers layers, frames and keyframes, playback,
onion skin and Edit Multiple Frames.

A note on keys: AniCraft uses **Ctrl** on Windows and Linux and **⌘** (Command) on macOS, and
**Alt** is **⌥** (Option) on macOS. So **Ctrl+Alt+C** is **⌥⌘C** on a Mac. Every shortcut
here is a default you can change in the shortcut editor (**Ctrl+Alt+Shift+K**); see
[Preferences, shortcuts and accessibility](preferences-shortcuts-accessibility.md).

## A tour of the timeline

The timeline sits under the stage. From left to right, its header holds:

* the **Timeline** and **Motion Editor** tabs;
* the playback buttons: First frame, Previous frame, Play / Stop, Next frame, Last frame and
  Loop playback;
* the onion skin buttons and their options menu;
* the camera button;
* the current frame number and the frame rate, which are fields (click the frame number and
  type a frame to go there, or drag it to scrub; a number past the end goes to the last
  frame), and the time at the playhead;
* the **Insert frame**, **Insert keyframe** and **Insert blank keyframe** buttons (a frame, a
  filled dot and a hollow dot, each with a plus), and a tween menu.

Under the header, the layer list is on the left and the frame grid on the right, with the frame
ruler along the top. The bar at the bottom has buttons for new layers and folders, deleting and
moving layers, and, at its right end, the frame zoom and the **Frame View** menu.

If the header doesn't fit in a small window, scroll it sideways with **Shift** and the mouse
wheel.

## Layers

### Making and removing layers

* **New layer**: click **+ Layer** under the layer list, or choose **Insert › Timeline › New
  Layer**. It goes above the active layer.
* **Delete a layer**: select it and click the delete button under the list, or choose
  **Modify › Timeline › Delete Layer**. Undo brings it back.
* **Reorder layers**: drag a layer by its name to where you want it. A line shows where it
  will land; **Esc** cancels the drag. A folder, a mask or a guide moves with everything in it.
  From the keyboard, use the up and down buttons under the list, or **Modify › Timeline › Move
  Layer Up** and **Move Layer Down**.
* **Rename a layer**: double-click its name, or right-click it and choose **Rename Layer**.

Clicking a layer's name makes it the active layer and selects its artwork, as you'd expect from
Animate. Right-click a layer for a menu with nearly everything in this section.

### Selecting several layers

* **Ctrl**-click a layer's name to add it to the selected layers, or to take it out again.
* **Shift**-click a name to select every layer from the active one to it. With the timeline
  focused, **Shift+Up** and **Shift+Down** do the same one layer at a time.
* Click a name without a key to go back to one layer.

The selected layers are highlighted. Together they can be:

* **moved**: drag any one of them by its name and they all go, landing together in the order
  they had. Drop them on a folder to put them all inside;
* **put in a new folder**: click the folder button under the list (or **Insert › Timeline › New
  Folder**). The folder appears where the top one was, with the selected layers in it;
* **deleted**: the delete button and **Modify › Timeline › Delete Layer** take them all, after
  asking once if they hold artwork.

Each of these is one undo step. The eye, the padlock and the other buttons on a row still act
on that row alone, and the up and down buttons move the active layer.

### Show, lock and outline

Each layer row has three toggles:

* the **eye** shows or hides the layer;
* the **lock** stops you from selecting or changing its artwork by accident;
* the **colour square** draws the layer as outlines in the layer's colour (**View as
  Outlines**).

Outlines are a working aid only. They show on the stage, but Test Movie and every export draw
the artwork as it really is.

The eye, the padlock and the square **above the layer names** act on every layer at once, as in
Animate: one click hides, locks or outlines them all, and the next click brings them all back.
When only some layers are hidden (or locked, or outlined), the first click makes them all alike.
The camera layer is left alone.

To work on one layer without the others' rows in the way, click the **View only the active
layer** button beside the **Layers** heading (the one after the parenting view's): the timeline
shows the active layer's row alone (or an active folder with the layers inside it), following you
as you pick another layer (with the arrow keys or the stage). The other layers stay on the stage,
and their settings are untouched. Click the button again to see every row.

To give the frames more room, drag the line between the layer names and the frames to the left
(or to the right for long layer names). Double-click the line to put it back. AniCraft remembers
the width.

### Layer colours

Every layer has a colour, used for its outlines and its bar on the timeline. Click the thin
colour chip on the left edge of a layer row to pick another: choose a swatch, type a hex value,
or click **More…** for any colour.

### Layer height

Right-click a layer and choose **Layer Height** › **100 %**, **200 %** or **300 %** to make its
row taller. This is handy for layers you work on a lot, or for seeing sound waveforms.

### Layer Properties

Double-click a layer's icon (or right-click it and choose **Properties…**, or choose **Modify ›
Timeline › Layer Properties**) to open the Layer Properties window. Here you can set, all at
once, the layer's name, whether it shows and is locked, its type (Normal, Mask, Masked, Guide
or Guided), its outline colour, outlines, onion skin, opacity and height. **OK** applies
everything as one undo step; **Cancel** changes nothing.

With **several layers selected** (see [Selecting several layers](#selecting-several-layers))
the window is for all of them. It shows the first layer's settings and says **mixed** beside a
row where the layers differ. **OK** sets what you changed in the window on every selected
layer, and leaves the rows you didn't touch as each layer had them. A name belongs to one
layer, so the Name field is off.

### Layer opacity

**Opacity** in Layer Properties sets how strongly a layer shows, from 0 to 100 %. For the usual
values, right-click the layer and choose **Opacity** › **100 %**, **75 %**, **50 %**, **25 %**
or **0 %**. A faded layer shows its percentage beside its name.

The layer fades **as one**: its artwork is drawn together first, so where two of its shapes
overlap you don't see one through the other. A folder's opacity fades every layer in it, on
top of each layer's own. Mask and guide layers ignore it.

Layer opacity is part of your movie: you see it on the stage, in Test Movie and in every
export. (Animate's *Transparent* layer setting is only a view while you work; to see through
a layer while tracing without changing the movie, use **View as Outlines** instead.)

### Layer effects

A layer can have a **colour effect**, a **blend mode** and **filters** of its own. They apply
to everything the layer draws, together: a Glow on a layer glows around the layer's whole
picture, and a blend mode blends that picture with the layers below.

Click the layer, and in Properties open **Layer effects**. **Apply to** chooses how far the
effects reach:

* **Whole layer**: every frame of the layer.
* **This keyframe**: only the keyframe at the playhead, for as long as it lasts. With a
  classic or shape tween on it, the colour effect and the filters change smoothly into the next
  keyframe's, so a layer can fade, blur or change colour over time. The blend mode stays the
  first keyframe's.

Both can be set on the same layer: the keyframe's effects apply first and the layer's on top.
If both have a blend mode, the keyframe's is used.

The rows are the ones an instance has (see [Colour effects](drawing.md#colour-effects) and
[Filters and blend modes](drawing.md#filters-and-blend-modes)): drag filters to reorder them,
switch one off with its eye, copy and paste them, and apply presets. **Remove Effects** clears
all three.

With several layers selected, a change applies to all of them, and a row where they differ says
**mixed**.

Layer effects are part of your movie: they show on the stage, in Test Movie and in every
export. (Lottie has no filters, and its export report says so.) Folders, the camera layer, mask
layers and guide layers take no effects. Effects in an Animate file aren't read yet.

### Folders

Folders keep big timelines tidy.

1. Click the folder button under the layer list, or choose **Insert › Timeline › New Folder**.
   The folder appears above the active layer. With
   [several layers selected](#selecting-several-layers) they go straight into it.
2. Drag a layer by its name onto the folder to put it inside, or between two layers of an open
   folder. Drag it above or below a layer outside the folder to take it out again. (With the up
   and down buttons: move a layer in under the folder, and off either end to take it out.)
3. Click the folder's chevron to open or close it.

Hiding or locking a folder hides or locks everything inside it. Folders can nest, and a folder
moves with its contents. Deleting a folder deletes what's in it: AniCraft asks first, and undo
brings it all back.

### Layer parenting

Layer parenting makes one layer follow another, the way Animate's does. Parent a forearm layer
to an upper-arm layer and the forearm moves, turns and scales with the upper arm, while each
layer keeps its own keyframes and tweens. It is the quick way to rig a cut-out character: a
hand follows a forearm, the forearm follows the upper arm, a prop follows the hand. You don't
need symbols inside symbols, or bones.

**Open the parenting view.** Click the small tree button beside the **Layers** heading, or
choose **View › Parenting View**. Each layer gets a dot in its colour in a new column.

**Parent a layer.** Drag from the layer's dot to the layer it should follow. The row you can
drop on lights up, and a line then joins the two dots. A layer that follows another steps in,
so a chain reads like a tree. The layer stays exactly where it is on the stage: only what it
follows changes. **Esc** cancels the drag.

**Pick the parent from a menu.** Click a layer's dot for a menu of the layers it can follow,
with **No Parent** at the top. The same menu is under **Parent** when you right-click a layer,
whether the parenting view is open or not. From the keyboard, Tab to the dot and press
**Enter** or **Space**.

**Remove the parent.** Choose **No Parent** in that menu, or **Modify › Timeline › Remove
Parent**. The layer again stays where it is on the stage.

How it behaves:

* The layer follows the **first (bottom-most) object** on its parent layer, at every frame:
  its position, rotation, scale and skew. Keep one object on a layer that others follow.
* It does **not** take the parent's colour effect, filters, blend mode, opacity or visibility.
  Hiding the parent layer doesn't hide the layers that follow it.
* Each layer still animates on its own. Tween the upper arm's rotation and the forearm swings
  with it; tween the forearm's rotation too and the elbow bends while it swings. Draw each
  part from its joint (or give a symbol instance a transformation point there) so it turns
  about the joint.
* You keep working on the stage as usual: move, rotate or scale a layer that follows another,
  type its position in Properties, or draw on it, and it goes where you put it.
* Parenting is one undo step. If the layer already has keyframes, all of them are adjusted
  once so that the layer doesn't move at the current frame; on other frames it now goes where
  its parent takes it.
* A layer can't follow itself or a layer that follows it. Normal and mask layers can follow;
  normal, mask and armature layers can be followed. Folders, guide layers and the camera
  layer can't be either.
* Deleting a parent layer leaves the layers that followed it where they are.
* The camera, layer depth, masks and every export work as before: the movie shows what the
  stage shows.

A ready-made example for scripts, the CLI and the control port:
`file.new_sample {"which": "arm"}` opens an arm of three parented layers
(see [Working headless](working-headless.md)).

Not there yet: changing a layer's parent part-way through the timeline, and **Edit Multiple
Frames** and motion path editing on a layer that follows a turned parent (they work in the
parent's space). Parenting in Animate files doesn't come across yet.

### Special layer types

Some layers do a special job: **mask** layers, **guide** layers, the **camera** layer and
**armature** layers for bones. They are covered in
[Masks, guides, camera and bones](masks-guides-camera-bones.md).

## Frames and keyframes

A **keyframe** is a frame where the artwork changes. Ordinary frames after it hold that artwork
until the next keyframe; together they make a **frame span**. A **blank keyframe** is a keyframe
with nothing on it, so the layer is empty from there on.

| To do this | Key | Menu |
|---|---|---|
| Insert a frame (extend the span) | **F5** | **Insert › Timeline › Frame** |
| Remove a frame | **Shift+F5** | **Insert › Timeline › Remove Frame** |
| Insert a keyframe (copy of the artwork) | **F6** | **Insert › Timeline › Keyframe** |
| Insert a blank keyframe | **F7** | **Insert › Timeline › Blank Keyframe** |
| Turn a keyframe back into a plain frame | **Shift+F6** | **Insert › Timeline › Clear Keyframe** |

The **Insert frame**, **Insert keyframe** and **Insert blank keyframe** buttons in the timeline
header do the same, and so does the right-click menu on the frames.

As in Animate, the keys keep you moving along the timeline:

* **F5** moves the playhead onto the frame it adds, so holding it down walks along the timeline.
* **F6** or **F7** on a frame that is already a keyframe adds the new keyframe on the *next*
  frame and moves there, so you can draw, press **F6**, draw again, and so on. On any other
  frame they key the frame you're on.
* With no frames selected (for example after clicking the frame ruler or dragging the
  playhead), **F5** adds a frame on every layer that has frames at or after the playhead, so
  the layers stay in step. Layers that end before the playhead are left alone. When no layer
  reaches the playhead, it lengthens the layer you're on up to it. **Shift+F5** and
  **Shift+F6** act on every layer there too; **F6** and **F7** key the layer you're on.
* With a frame selected, the keys act on that frame's layer, and the selection moves with the
  playhead.
* With several frames selected, **F6** makes every one of them a keyframe of what it showed, and
  **F7** makes every one a blank keyframe, on each selected layer: select a stretch of frames
  and press **F7** to set up frame-by-frame drawing. Keyframes already in the range keep their
  drawings.

An empty frame shows a hint in **Properties › Frame**: press **F7** to start drawing there.

### Selecting frames

* Click a frame to select it and move the playhead there. The layer's artwork on that frame is
  selected on the stage too, ready to move, recolour or delete.
* **Shift**-click, or drag across frames, to select a range. A selection can span several
  layers: when you let go, the artwork at the playhead on each of them is selected. Locked and
  hidden layers, and layers that are empty there, add nothing.
* Click the frame ruler, or drag the playhead, to deselect the frames, as in Animate: the
  ruler isn't a frame of any one layer. **F5** then adds frames on every layer, until you
  click a frame of one layer again.
* **Ctrl+Alt+A** selects every frame.

The frame keys, the header buttons and the right-click menu all act on the whole selection.
Removing or clearing frames that hold artwork asks first.

### Moving keyframes and resizing spans

* **Move keyframes**: click a keyframe to select it (or select a range), then drag it left or
  right in time, or up and down onto other layers, as in Animate. Over selected keyframes the
  pointer is a hand, to show they can be dragged; an outline shows where they will land. Keys
  they land on are replaced, and the source keeps empty frames. **Alt**-drag copies a tween
  span. A drag that starts on a frame that isn't selected selects a range instead.
* **Change a span's length**: drag the end of a span. The pointer turns into a resize cursor,
  and a label shows the length in frames and seconds. Later frames move with it.

Each drag is one undo step.

### Cut, copy and paste frames

| Command | Key |
|---|---|
| **Edit › Timeline › Cut Frames** | **Ctrl+Alt+X** |
| **Edit › Timeline › Copy Frames** | **Ctrl+Alt+C** |
| **Edit › Timeline › Paste Frames** | **Ctrl+Alt+V** |

After you click in the timeline, plain **Ctrl+X**, **Ctrl+C** and **Ctrl+V** work on frames
too. Pasting inserts the frames, as in Animate. Frames copied from several layers paste onto
the layers below the one you paste into, and AniCraft creates any layers that are missing.
Symbols travel with the frames, even into another document.

### Reverse Frames

**Modify › Timeline › Reverse Frames** (also in the frames' right-click menu) plays frames
backwards. Select the frames to reverse; with no frames selected, the whole layer is reversed.

* Drawings change places and keep the time each was held. If you select only the first frame
  of a long last hold, that hold stays at the end: three drawings followed by a long pause
  become the three drawings in reverse order, followed by the same pause. Select the whole
  hold to move it to the front. This is where AniCraft differs from Animate on purpose.
* Tweens run the other way, with their eases played backwards, so the motion is the same film
  run in reverse. A selection that cuts a tween part-way grows to the keyframes at its ends.
* An ordinary motion tween is reversed inside its own span, including its curves, path and
  pinned anchors. If the range affects a motion tween with explicit path timing or exact affine
  path evaluation, the whole command is refused. To reverse its artwork, use **Convert to
  Frame-by-Frame Animation** first, or select frames that leave the tween out.
* A keyframe moves whole, with its label, sound and frame script.

### Convert to Frame-by-Frame Animation

**Modify › Timeline › Convert to Frame-by-Frame Animation** turns the tween at the playhead
(or every tween your selected frames touch) into keyframes, one per frame, each holding what
that frame showed. It works on classic, shape and motion tweens and on tweened armature poses.
Use it when you want to redraw a tween by hand. From the command line, `every` makes a
keyframe every second or third frame instead ("on twos", "on threes").

### Distribute to Keyframes

Select several objects on one keyframe and choose **Modify › Timeline › Distribute to
Keyframes** (or right-click them on the stage): each object gets a keyframe of its own, one
frame after another, the bottom object first. It is a quick way to turn drawings made side by
side, or a set of imported pictures, into an animation. Objects you didn't select stay on the
first keyframe. If the keyframe is held for fewer frames than there are objects, frames are
added and the keyframes after it move right; nothing is overwritten.

### Frame labels

Give a keyframe a name in **Properties › Frame › Label**. Labels show on the timeline, and
actions and scripts can jump to them by name, which keeps working when you move frames around.
See [Interactivity](interactivity.md).

## Playback

* Press **Enter**, click the Play button, or choose **Control › Play** to play. Press **Enter**
  again to stop.
* Turn on **Loop playback** (the loop button, or **Control › Loop Playback**) to play round and
  round.
* Click or drag on the frame ruler to scrub.
* Step with **.** (next frame) and **,** (previous frame), and jump with **Home** (first frame)
  and **End** (last frame). **Shift+,** and **Shift+.** also go to the first and last frame.

To see the movie with its buttons and scripts working, use **Control › Test Movie**
(**Ctrl+Enter**); see [Interactivity](interactivity.md).

### Frame rate

The header shows the frame rate. To change it, click it there and type a new one, or drag it
(1 to 120 fps in the header, in **Properties › Document › Frame rate** and in Document Settings;
fractional rates such as 29.97 work too). Headless, `doc.set_stage` accepts up to 240 fps, so a
document made that way can show a rate above 120 here; changing it in the window brings it back
within 1 to 120. Properties shows the same value when nothing is selected.

### Zooming the frames

Hold **Ctrl** and use the mouse wheel over the frames to zoom in and out around the pointer, or
use the frame zoom slider at the right end of the bottom bar. The **Frame View** menu beside it
picks a frame width (**Tiny**, **Small**, **Normal**, **Medium** or **Large**) and has **Short**
for thinner rows. The wheel scrolls the layers; **Shift** and the wheel scroll the frames.

## Onion skin

Onion skin shows the frames around the playhead faintly, so you can draw each pose in relation to
the last.

![The timeline with onion skin on, per-layer onion toggles and a layer shown as outlines](images/onion-skin.png)

Turn it on with the onion skin button in the timeline header, **View › Onion Skin**, or
**Alt+Shift+O**. Frames before the playhead are tinted blue, frames after it green, and each
fades the farther it is from the playhead.

### Choosing which frames show

Two brackets on the frame ruler mark the frames onion skin shows. Drag the start and end
markers to show more or fewer frames. By default you see two frames on each side.

### Onion skin options

Open the options from the arrow next to the onion buttons, a right-click on the frame ruler, or
**View › Onion Skin Options**:

| Option | What it does |
|---|---|
| **Outlines** | Draws onion frames as outlines only. |
| **Keyframes Only** | Shows only the frames where a keyframe starts. |
| **Always Show Markers** | Keeps the markers on the ruler when onion skin is off. |
| **Anchor Markers** | Keeps the markers on their frames instead of moving with the playhead. |
| **Onion 2**, **Onion 5**, **Onion All** | Quick ranges: 2 or 5 frames each side, or every frame. |
| **Tint** | Colours frames before and after the playhead; turn it off to see their own colours. |
| **Fade by Distance** | Makes farther frames fainter. |
| **Before** / **After** colour | Pick your own tints; **Reset** goes back to the theme's. |

AniCraft remembers your choices. As in Animate, locked layers are left out of onion skin.

### Onion skin per layer

Each layer row has its own onion toggle. Click it to leave that layer out (it then shows only
its playhead frame). **Alt**-click it to onion-skin that layer only; **Alt**-click again to turn
every layer back on. You can also set it in the layer's right-click menu or Layer Properties.
Folders don't have their own toggle yet.

When you edit a symbol in place, onion skin works on the symbol's own timeline, and the parent
timeline's frames show dimmed around it.

## Edit Multiple Frames

Edit Multiple Frames lets you change artwork on several keyframes at once: shift a whole walk
cycle, or line up every pose.

1. Click the **Edit Multiple Frames** button next to the onion skin button, or choose **View ›
   Edit Multiple Frames**.
2. Drag the markers on the frame ruler to cover the keyframes you want. They show at full
   strength.
3. Select artwork on all of them: click, **Shift**-click, drag a marquee, or **Ctrl+A**.
4. Change it. Each change is one undo step.

While it's on, you can:

* drag the selection, or nudge it with the arrow keys;
* use the **Free Transform** tool: one box goes round the selection on every keyframe, and
  scaling and rotating happen about one shared pivot;
* **Align** it (**Ctrl+Alt+1** to **Ctrl+Alt+6**, to the stage too), rotate it 90° or flip it;
* **Cut**, **Copy**, **Paste** (onto the current frame), **Paste in Place** (back keyframe by
  keyframe, or a one-frame copy onto every keyframe between the markers) and **Clear** it.

A motion tween's path moves with its object. Merge-drawing shapes merge again on their own
keyframe, so drawings stay connected. It also works inside a symbol you're editing in place.

Not there yet: Duplicate, Distribute, Arrange and recolouring across keyframes, scaling a motion
tween's object on several frames, and dragging the shared pivot.

## Scenes

A movie can have several scenes, each with its own timeline, played one after another.

* Add one with **Insert › New Scene**.
* Switch scenes from the scene menu at the top left of the stage, or with **Shift+Page Up** and
  **Shift+Page Down**.
* Duplicate, rename, reorder and delete them under **Modify › Scene**. Deleting a scene with
  artwork asks first, and undo brings it back.

## Dropping files on the timeline

You can drag files from your desktop straight onto a frame:

* a **sound** goes onto that frame's keyframe;
* an **image** or **SVG** drawing goes onto that layer at that frame, in a new keyframe if
  needed.

A highlight shows the cell it will land in, and the drop is one undo step. Locked layers,
folders and the camera layer won't take a drop, and AniCraft tells you why. See
[Images and sound](images-and-sound.md) for more.

## Next steps

* Make things move between keyframes: [Tweens](tweens.md).
* Masks, motion guides, the camera and bones:
  [Masks, guides, camera and bones](masks-guides-camera-bones.md).
* Every shortcut in one place: [Keyboard shortcuts](reference/shortcuts.md).
