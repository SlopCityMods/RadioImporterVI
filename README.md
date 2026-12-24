# Radio Importer VI

This puts radio stations from GTA games you own on GTA VI's radio wheel. It contains no music: everything is read from the games on your own PC. The stations it makes are for you; don't share them.

<img width="2559" height="1378" alt="Screenshot 2026-12-24 113117" src="https://github.com/user-attachments/assets/cc72ce5d-9dc0-4644-85b4-4468f6ef2ba4" />

- This project was made with Claude.


## Use

1. Close GTA VI and run `RadioImporter.exe`. If the top line is not your GTA VI port, press **Change** and pick its folder. The folder around it is fine too.
2. If it says VISE is missing, press **Install VISE**. It downloads the newest version from [VISE's own page](https://github.com/letilav0/VISE), checks it, and runs VISE's installer.
3. Tick stations and press **Add**.
4. Start the game. The stations are at the end of the radio wheel, up to a minute after your save has loaded.

### What it puts in your port's folder

`plugins\RadioImporter.asi`, `scripts\radio-importer.luau`, a picture for each station in `scripts`, and the folder `radio-importer` with the stations. VISE is a separate program by letilav0 and only comes with the button.

### Which ports

Any Windows port that runs GTA VI build 1.0.2.1 with VISE: VODKA, VODKA-RDNA, LARP, Larp More Better, VIctory, ReVictory, Darner and others. The radio has been played on VODKA and VODKA-RDNA. On LARP, Larp More Better and VIctory only the installing was tried.

## What it can read

<img width="2558" height="1373" alt="Screenshot 2026-12-24 113008" src="https://github.com/user-attachments/assets/6eee9872-bc9a-4d1d-bffe-2ec958284f61" />

| Game | Stations | Song titles on the wheel | Logos |
|---|---|---|---|
| GTA III | 9 | station name only | the game's own, except K-JAH and Game Radio |
| GTA Vice City | 9 | station name only | the game's own |
| GTA San Andreas | 11 | station name only | the game's own |
| GTA IV with its episodes | 22 | yes, except on talk stations | the game's own |
| GTA V (only the Enhanced edition was tried) | 17, with CodeWalker (see below) | yes, except on talk stations | the game's own |
| Any folder of mp3, ogg, wav, flac or m4a files | 1 for each folder | yes, from the files' tags or names (`Artist - Title`) | a picture in the folder |

GTA V's files are locked. This program does not unlock them: it lets **CodeWalker**, a free GTA V tool, open them. If you don't have it, press **Get CodeWalker** under GTA V and download the zip from the page that opens. This program notices it in Downloads or a folder in there, unpacks it and lists the stations. (A .rar has to be unpacked by hand; then use **I have it: folder**.) The stations GTA Online added later are not read yet.

The wheel shows which game a station is from: `K-DST (GTA San Andreas)`. A folder of songs named after a GTA V station, such as `West Coast Classics`, gets `(GTA V)`.

## The PC originals are meant. The remastered "Definitive Edition" games can't be read.

## Good to know

- Made for GTA VI build 1.0.2.1. On any other build the plugin does nothing.
- About 150 MB per hour of radio. 100 stations at most.
- It works next to Custom Radio.

- The game's radio wheel can only show about 30 stations properly. With more than that, it shows the 30 around the station you are on. To get to the others, scroll on, let go and open the wheel again. (`wheel_max` in `radio-importer\radio-importer.ini` changes the 30.)
- The stations follow the game's radio and master volume, and Custom Radio's volume for game stations if you have it. To make only the imported ones louder or quieter, change `volume` in `radio-importer\radio-importer.ini`.
- While an imported station plays, the game's own radio is silent everywhere, also in other cars. It is back as soon as you change the station or turn the radio off.
- What happened: `radio-importer\radio-importer.log`.
- **Remove** takes a station out again. After the last one, the plugin and script go too.

## Building

Run `engine\build.cmd` (Visual Studio Build Tools) and `helper\build.cmd <CodeWalker folder>`, then `cargo build --release`. Tests: `cargo test`.
