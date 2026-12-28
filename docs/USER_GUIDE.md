# LaserDesk user guide

## Start it
1. Run `LaserDesk-Setup-….exe`, or unzip the folder and double-click `LaserDesk.exe`, which needs no
   installation. LaserDesk needs Windows 10 or 11.
   Windows may show "Windows protected your PC", because the program has no paid signature:
   press *More info*, then *Run anyway*.
2. Without a laser: *Laser*, *Device*, tick *Simulator*, *Save*, then *Connect*.
3. With the laser: the board needs the WinUSB driver once. Follow [DRIVER.md](DRIVER.md) step by step.

LaserDesk keeps its settings in `%APPDATA%\LaserDesk`. It was called GalvoForge before: on the first start it
copies the settings from `%APPDATA%\GalvoForge` if that folder is there, and it still opens projects saved
under the old name. The old Python version (LaserDesk 0.23) cannot open projects saved by this version.

## First test on a real laser
LaserDesk works on the developer's laser, but your board, laser and lens may differ. For the first test keep the emergency stop in reach, wear
your laser glasses, use low power on scrap material, and check in this order: Red light, a small square, Stop (F4)
during a long mark.

## The window
- **Top:** the ribbon. *File*, then *Home*, *Draw*, *Modify*, *Laser* and *View*. When you select something, its own
  tab opens by itself with all its settings: *Text*, *Shape*, *Barcode* or *Photo* (name, pen, hatch, position,
  and the settings of that kind of object). On a narrow window the arrows at the right slide a long tab.
- **Search** at the top (Alt+Q): type part of a command, the name or words of an object, or an inbox tag, then
  press Enter.
- **Left:** the tools and the list of objects. **Right:** the pens and the inbox. **Bottom:** Red light, Mark, Stop.
- **Text on the field:** choose the Text tool, click and type. Enter = done, Shift+Enter = new line, Esc = cancel.
  Double-click any text to change it in place. The text box in the *Text* tab still works.
- Every number box has small arrows that step the value up or down.
- *Hatch*, *Offset*, *Round corners*, *Array*, *Serial numbers* and *Grid snap* open small windows.
- **Pens** (right): *One parameter for everything* shows only one pen: name, colour, loop count, speed, power,
  frequency and pulse width, with *Timing* and *Wobble* folded away under their titles. Every drawing uses that
  pen. *Show all pens* brings the list, *Apply to selection*, *Use for all*, *Save*, *Load* and the material presets
  back. LaserDesk remembers how you left the panel.
- **Status bar:** pointer position, field size of the lens (click to change), laser, website, *Snap* (F9),
  line angle (*Free*, 90°, 45°, 30°, 15°; F8) and the marking time.

- **Arabic window:** *View*, tick *Arabic menus*. The parts of the window stay where they are.

## Autosave and recent projects
While you work, LaserDesk writes a safety copy of the open project every few seconds. Your own file changes only
when you save. If LaserDesk or the PC stops before you saved, the next start shows the work that was not saved:
*Open* brings it back, *Delete* throws it away, *Later* asks again at the next start.

*File, Recent projects* lists the nine projects you opened or saved last.

## Preview, pause and progress
- **Preview** (Ctrl+P, or *Laser, Preview*) plays the job on the screen in the order and at the speed of the laser.
  Drag the bar to any moment, or play it up to 500 times faster. The times are an estimate. With the rotary the
  design is shown flat.
- **Pause** (F7) while marking: the laser finishes the lines it has already received, switches off and waits. **Continue** (F7)
  goes on with the next line. **Stop (F4) ends the job at once**, also during a pause. Do not move the part during
  a pause.
- While marking, the object that is being marked has an amber frame on the field and in the list, and the time
  left stands above the progress bar.
- A short sound plays after the last mark. Switch it off in *View, Sound when a mark is finished*.

Pause was tested with the simulated board, not on a real laser yet. Try it on scrap first.

## Job history
*Laser, History* lists every finished mark: date, project, serial numbers and the values of all pens. Search for a
serial number, a project or a date.
- **Use these pen values** puts the pens of that mark into the open project. Ctrl+Z takes it back.
- **Open the project** opens its file. **Table for Excel** saves the list that is shown as a `.csv` file.

Marks made with the simulator are listed too, with a note. The list is `history.jsonl` in `%APPDATA%\LaserDesk` and
is part of the backup.

## Photos in true grey
Normally a photo is marked as dots of one power. In *Photo, Shading* choose **True grey (power)**, and the power
follows the brightness: black gets the power of the pen, white is left out.
- **Power for light grey** is the power of the lightest tone. Set it just high enough to leave a mark.
- It needs a material that shows different powers as different tones; use the test grid to find out. On bare metal
  dots often look better.
- Resolution around 254 to 500 DPI is enough. If the speed is too high for the resolution, LaserDesk says which
  speed works.
- It does not work with the rotary.

Tested with the simulated board, not on a real laser yet. Start with low power on scrap.

## Import: PLT and AI files
*Import* (and dropping a file on the window) now also opens:
- **PLT / HPGL** plotter files. Each plotter pen becomes one object with its own pen.
- **AI** files of Adobe Illustrator, the old kind (up to version 8) and the new kind (version 9 and later).
  New files must be saved with "Create PDF Compatible File" switched on, which is the standard. Each colour
  becomes one object. Text is left out unless it was turned into outlines in Illustrator (Type > Create Outlines);
  LaserDesk says so after the import. Pictures inside the file and clipping are left out too.

## Rotary: rings, cups and pipes
*Laser > Rotary* opens the machine settings with the rotary at the top.
- **Chuck or rollers.** With rollers the turn depends on the diameter of the rollers, so enter it.
- **Ring or pipe:** one diameter. **Cup:** the diameter at the left and at the right end of the marked part and
  the distance between the two places. LaserDesk then keeps the design the same size along the whole cup.
  Put the middle between the two places under the centre of the field and tilt the rotary until the top of
  the cup is level.
- The design lies with its height going around the part; left and right go along the part.
- **Design goes once all the way round** stretches the height of the design to exactly one turn.
- **Turn a quarter / Turn once round / Back to the start** turn the part without the laser. Use them first:
  if "once round" is not exactly one turn, correct "One full turn"; if it turns the wrong way, tick
  "Turn the other way".

Not tested on a real rotary yet. The command that turns the motor was taken over from LaserDesk 0.23, where
it was marked as experimental, and no public description of it exists. Try the turn buttons before the first
mark. The laser cannot fire during a turn.

## Camera positioning
*View > Camera* lays the picture of a USB camera under the design, so you can drag and turn the design
until it sits on the real part.

1. Fix the camera beside the laser head so that it sees the whole field. It may look from the side.
2. Choose the camera in the list. (*Photo...* uses a picture file instead of the live camera.)
3. Match the picture to the field, once: put a piece of card under the laser, choose a square size and press
   *Mark square*. Do not move the card. Press *Set the four corners* and click the corners of the marked square
   in the picture: top left, top right, bottom right, bottom left.
4. Tick *Show the camera picture on the field* and press *Done*. *Strength* sets how strongly the picture shows.

Do the match again whenever the camera or the lens was moved. The picture is true at the height of the card:
a thick part looks a little shifted, more so when the camera looks from the side. The setup is kept in
`%APPDATA%\LaserDesk\camera.json`.

Not tested with a real camera yet, only with test pictures. The camera is read by a small helper (a second
`LaserDesk.exe` in the task list while the camera is on), so a camera problem cannot freeze or close LaserDesk.

## Picture to outlines

A logo that you only have as a picture (PNG, JPG, BMP) can be turned into clean lines. Lines mark
much faster and sharper than a picture made of dots.

1. Import the picture and select it.
2. Press **To outlines** in the Photo tab.
3. LaserDesk finds dark and light by itself. If the wrong parts are outlined, switch that off and
   move **Dark below**, or tick **Outline the light parts instead**.
4. Press **Make outlines**. A new object with the lines lies exactly on the picture. The picture
   stays in the project but is not marked any more. Delete it if you do not need it.
5. Use **Hatch** to fill the outlines.

It works best with logos and drawings in clear colours. A photo of a face stays a picture.

## Sharp small text

A laser line has a width. Marked exactly on the edge of a letter, half of it lands outside, so small
letters become thick and their gaps close. LaserDesk therefore marks filled shapes half a line further
inside. Where a stroke is thinner than the laser line, it marks one line along its middle.

Set the width once in *Laser, Device* (F3), **Laser line width**. It starts at 0.1 mm.

1. Mark a filled small text on scrap, with the power and speed you use for the real part.
2. Letters still too thick, or their gaps closed: raise it by 0.02 to 0.05.
3. Letters too thin: lower it.

More power or less speed makes the line wider. 0 switches this off and marks on the edges, as
versions before 1.0.0-alpha.15 did. Shapes without a fill and single lines stay where they are drawn.
Codes made in LaserDesk are not changed either: they have their own setting to make the squares
smaller. **Preview** (Ctrl+P) shows the lines as they will be marked.

## Large designs in parts

A design that is bigger than the field can be marked part by part. You move the workpiece between
the parts.

1. Connect the laser and press **In parts** in the Laser tab.
2. The drawing shows the parts with their numbers. A part is as large as the lens can mark; make
   it smaller with **Part width** and **Part height** if the edges of your lens are not sharp.
3. Lay the workpiece for part 1, check with **Red light for this part**, then **Mark this part**.
4. LaserDesk then says how far to move the workpiece and which way, for example "110 mm to the
   left". Move it, switch the red light on: the red lines must end exactly where the marked lines
   end. Then mark the part.
5. After the last part the piece counts as one finished mark.

The parts only meet if the workpiece moves exactly and stays straight. Push it along a fixed rail
or use a sliding table, and try it on a scrap piece first. Marking in parts does not work together
with the rotary.

## Backup of all settings

**File, Backup** saves the machine settings, material presets, jigs, templates, your fonts, the camera
match and the window layout into one file (`.ldbackup`). **File, Restore** brings them back, on
this PC or another one. The settings that were there before are kept in a folder
`before-restore-…` next to them. The website password is never written into the backup, and
projects are not part of it: copy your project files yourself.

## If something goes wrong
LaserDesk watches itself. When it stops unexpectedly, a message appears and the folder with the file
`last-crash.txt` opens (`%APPDATA%\LaserDesk`). Please send that file. The file `trace.txt` beside it holds
the last steps of the program, which helps when LaserDesk freezes instead of closing.

If LaserDesk closes or freezes on your PC, try `LaserDesk safe graphics.bat`. It starts the same program
without the graphics card. If that works, the graphics driver is the cause.

## Keys
F1 red light, F2 mark, F4 stop, F7 pause and continue, Ctrl+P preview, F3 machine settings. Ctrl+N/O/S/I new, open, save, import. Ctrl+Z/Y undo, redo.
Ctrl+C/V/D copy, paste, duplicate. Ctrl+G/U group, ungroup. Arrow keys move 0.1 mm, with Shift 1 mm.

Tools: S select, L line, A arc, R rectangle, C circle, E ellipse, P polygon, T text, D measure, H move the view,
M move, O copy, Ctrl+R rotate, F parallel line. F5 whole field, F6 selection, F8 angle steps, F9 snapping.

**Alt+Q** or Ctrl+K opens the search with every command and its key.

## More tools
- **EZCAD files**: *Open* or *Import* a `.ezd` file. Shapes, fills, texts, pictures and the speed and power of the
  pens it uses come along. *File, Convert EZCAD files* turns many files into LaserDesk projects in one go; it
  never overwrites a project that is already there.
- **Material presets** (tab *Pens* on the right): 11 starting points for steel, aluminium, brass, plastic and more.
  Use one on a pen, or save your own. **Test grid** (tab *Laser*) makes squares with rising power and speed, each on
  its own pen, to find the right values on a scrap piece.
- **Pen files**: save one pen as a `.gfpen` file and load it on another PC.
- **Up to four fills** on one object, each with its own angle, spacing and pen.
- **Typed sizes while drawing**: click the first point, type the size, press Enter. Tab goes to the second box
  (rectangle: width and height; line: length and angle; circle: radius and diameter). Before the first click you
  can type X, Tab, Y. Sums such as `100/3`, a comma, and Arabic digits work. While drawing a line, Backspace takes
  the last piece away, C closes the shape, and Enter or Esc finishes it.
- **Angle steps** (F8): free, 90°, 45°, 30° or 15°.
- **Move, copy and turn from a base point**: select, press M (or O, or the turn tool), click the base point, then
  click or type the distance and angle. **Parallel line** (F): click the side you want it on.
- **Smart guides**: while you drag, objects line up with the edges and middles of the others and of the field.
- New tools: circle, text on a circle, move the view. Objects can be **locked** or **hidden**.
- A list in the *Text* tab inserts `{serial}`, `{date}` and the others;
  *File, Variables in text* explains them all.
- **Pictures**: real size from the file, the marking resolution, and *Use another picture file* keep the size and
  place. The defaults are in *Laser, Device, Pictures*.
- **Export**: the laser lines as SVG, or a picture of the job as PNG.
- **Laser, Device, Advanced**: second board, first-pulse and standby settings, laser and control mode, on-the-fly values.
  Leave them alone unless your machine needs them. The field size has quick buttons for common lenses.
- **Inbox**: a search box filters the tags.
- The red-light area is drawn on the field while the red light is on.

## CAD tools, templates, jig, calibration and inbox
- **CAD tools** (tab *Modify*): parallel line outside or inside, round corners,
  copies in columns and rows (with the next serial number on each copy), turn text and shapes into plain lines.
  On the left: arc through three points, and measure. Objects snap to corners, middles and centres (F9), or to a grid.
- **Templates**: design a tag with `{cert_no}` or `{field:Customer name}` in a text or code and save it as a template.
  Fill it by hand, or let your website fill it.
- **Jig**: several tags in one run, with saved layouts.
- **Calibrate**: mark a square, measure it, save. In English and Arabic. The square is not counted as a finished mark.
- **Inbox**: new tags from a folder, from your website with the LaserDesk add-on (`website_addon`, see
  [WEBSITE_SETUP.md](../WEBSITE_SETUP.md)), or from a website with a login page. The website hears which tags were really marked.
  A tag never marks by itself.


## Not there yet
- A right-to-left layout for the Arabic window.
- The command line (`mark`, `preview`, `estimate`, `convert` without a window). Convert and the picture export are
  in the window instead.
- Folding the ribbon away with a double click, and the old menu bar under ☰
  (☰ opens the search with every command).
