LNX-xsp
=======

Start LNX-xsp.exe. It does everything: the game's folder, the shader cache, settings, keys, checks and reports.

New, to try: LNX-xsp-blood.exe, the launcher written in Blood. Set up the game's folder in LNX-xsp.exe first.
Only the new one can choose the second engine, LNX-native (experimental): Play, Engine. It needs an RTX card or a
Radeon RX 6000 or newer with 8 GB or more, and about 11 GB free. Its first start takes long.

1. Unpack the whole zip into a folder of its own first (right-click it, Extract All). Do not start it from
   inside the zip.
2. Start LNX-xsp.exe and choose the game's folder (the one with MicrosoftGame.config).
3. Choose where the shader cache goes. It grows to several GB.
4. Press Play. If the PC is short of something, you are told first. The first start builds the shaders at the
   menu, which takes about 30 minutes. Wait there.

In the game: F10 settings and keys, F9 performance, F2 frees the mouse, F6 first person.

Photos you take with the phone in the game: Help & tools, Photos. The light bar of a DualShock 4 or DualSense:
Settings, Controls, while it is connected.

Needs
-----
- Windows 10 22H2 or Windows 11, 64-bit.
- A processor with AVX2 (Intel from 2013, AMD Ryzen and newer).
- RAM in two sticks, 16 GB or more. One stick runs at half the speed.
- An NVIDIA RTX card (20 series or newer) with a current driver.
- Microsoft Edge WebView2 Runtime, for the launcher's window. Windows 11 has it, and so do most Windows 10 PCs.
  Without it the launcher says so and opens Microsoft's download page.

Warnings before you play
------------------------
Each has a level: Low, Medium, High or Extreme. Extreme (one stick of RAM) costs the most: fix it first.
Help & tools, Check this PC shows the same list.

If something is wrong
---------------------
- The game closes at once: Help & tools, Check this PC. Then Help & tools, NVIDIA setting.
- After an update: Play page, Safe start.
- To report it: Help & tools, Report a problem. You see everything before it is sent.
- The launcher itself does not start: your antivirus may have taken files away, or the zip was not fully unpacked.

Where things are
----------------
The last run's log: %APPDATA%\GimzzyLarp\logs\play.log. It opens with your PC and this build and ends with how
the run ended. It has your folder paths: send a report from the launcher instead, which takes names out.
Saves, settings and logs: %APPDATA%\GimzzyLarp. The shader cache: where you chose. The program: bin\.

To update: when there is a newer release, the launcher's Play page has an Update button. Your settings, game
folder, saves and shader cache stay; the replaced files are kept in update-backup.

By hand: unpack the new package into a new folder and start its launcher. Your saves, settings and the shader
cache's folder are found by themselves (a cache in the old package's own folder: pick that folder under Help & tools,
Shaders). Choose the game's folder again.
