# Change the USB driver of the laser, step by step (Windows)

EZCAD2 and LaserDesk talk to the laser board through **different Windows drivers**. The board can only
have one driver at a time, so you switch it once for LaserDesk, and you can switch it back for EZCAD2
whenever you like. Nothing on the laser itself is changed: the driver lives on the PC only.

| Program | Driver the board needs |
|---|---|
| EZCAD2 | the original BJJCZ driver from the `Driver` folder of EZCAD2 |
| LaserDesk | **WinUSB** (installed with the free tool Zadig) |

> **Before you start**
> - You need the `Driver` folder of your EZCAD2 copy. Keep it: it is the way back.
> - Close EZCAD2. Two programs cannot use the board at once.
> - The laser can stay switched off for the driver steps. Only the control board needs power and USB.

## Step 1: find out how the board shows up

1. Plug in the USB cable and switch the machine on.
2. Right-click the Start button and open **Device Manager**.
3. Look for the board. Its place and name depend on the driver it has now: often *BJJCZ* or *USBLMCV2*, or
   *Unknown device* under *Other devices*. Unplug and plug the cable to see which entry comes and goes.
4. Double-click it, open the tab **Details**, choose **Hardware Ids**. You see one of these:

| What you see | What it means | What to do |
|---|---|---|
| `VID_9588&PID_9899` | The board is running. This is the one LaserDesk uses. | Go to **Step 3**. |
| `VID_9588&PID_9980` | The board is waiting for its firmware. The EZCAD2 driver loads it. | Do **Step 2** first. |
| `VID_9588&PID_9990` | An old V1 board. | LaserDesk does not support it. |

## Step 2 (only for `9980`): let the EZCAD2 driver load the firmware

Some boards start "empty" every time they get power, and the EZCAD2 driver sends them their firmware.
After that they change into `9588:9899`.

1. In Device Manager, right-click the `9980` device, **Update driver**.
2. **Browse my computer for drivers**, then choose the `Driver` folder inside your EZCAD2 folder. Tick
   *Include subfolders* and press **Next**.
3. If Windows warns about the publisher, choose **Install anyway**.
4. Unplug the USB cable, wait five seconds, plug it in again.
5. The board now appears as `VID_9588&PID_9899`.

**Do not install WinUSB on the `9980` device.** It must keep the EZCAD2 driver, or the board never gets
its firmware. Only the `9899` device is changed in the next step.

## Step 3: put WinUSB on the board with Zadig

1. Download **Zadig** from <https://zadig.akeo.ie> and start it (nothing is installed, it is one file).
2. Menu **Options**, tick **List All Devices**.
3. Open the list at the top and choose the laser board. Check the box **USB ID** next to it: it must
   say **`9588` `9899`**. If you are not sure, do not continue: choosing a wrong device (a mouse, a
   keyboard, a USB stick) makes that device stop working until you put its driver back.
4. In the box to the right of the green arrow, choose **WinUSB**.
5. Press **Replace Driver** (or **Install Driver**) and wait until Zadig says the driver was installed.
   This can take a minute.
6. Close Zadig.

## Step 4: connect in LaserDesk

1. Start `LaserDesk.exe`.
2. Open **Laser > Device**. Make sure **Simulator** is *not* ticked. Choose your laser type (Fiber, CO2,
   UV) and the field size of your lens, then **Save**.
3. Press **Connect**. The bottom left shows **Ready** and the serial number of the board.
4. First test, in this order, with laser glasses on and the emergency stop in reach:
   1. **Red light (F1)**: the red frame must appear where the design is.
   2. A small square at low power on scrap material.
   3. **Stop (F4)** during a long mark: the laser must stop at once.

If Connect fails, LaserDesk says why:

| Message | Cause | Fix |
|---|---|---|
| *No laser board was found (USB 9588:9899)…* | No power, no cable, or the board still has the EZCAD2 driver. | Check power and cable, then repeat Step 3. |
| *The laser board is waiting for its firmware…* | The board is in the `9980` state. | Do Step 2, then Step 3. |
| *The laser board is in use by another program* | EZCAD2 or a second LaserDesk is open. | Close it and press Connect again. |
| *This is an old V1 laser board* | Board `9588:9990`. | Not supported. |

## Going back to EZCAD2

1. Close LaserDesk.
2. Device Manager, right-click the board (`VID_9588&PID_9899`), **Update driver**.
3. **Browse my computer for drivers**, choose the `Driver` folder of EZCAD2, **Next**.
   If Windows says the best driver is already installed, use **Let me pick from a list of available
   drivers on my computer**, then **Have Disk…**, and point it to the same folder.
4. Unplug and plug in the board. EZCAD2 works again.

To use LaserDesk again later, repeat Step 3. Switching back and forth does no harm.

## Linux and macOS

- **Linux:** no driver. Give your user access to the board once:
  `sudo cp linux/99-laserdesk.rules /etc/udev/rules.d/ && sudo udevadm control --reload`, then unplug and
  plug in the board. A board in the `9980` state still needs its firmware loaded by EZCAD2 on Windows first.
- **macOS:** no driver needed. Not tested.

## Status

These steps are the standard way to use a JCZ board with libusb programs, and they were written from how
LaserDesk's connection code behaves. LaserDesk works on the developer's laser; other boards have
not been tried yet. Please report what happens on your machine.
