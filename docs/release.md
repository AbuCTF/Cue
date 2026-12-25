# Cue (version)

A meeting HUD for Windows. Someone in the call asks a question, and a short answer from your own documents appears under your camera.

This is an early version. Try it in a test call before you rely on it.

**What leaves your PC:** the text of the files you add and the text of what is said go to DeepInfra, a company that runs the language model. The sound never leaves your PC and isn't saved. Your key is stored encrypted, on your PC.

**You need internet during the call.** Without it Cue still listens, but it can't answer.

## What it needs

- Windows 11 on a normal 64-bit PC. Windows 10 from version 2004 may work, but nobody has tried it. On older ones Cue doesn't start, because they can't keep it out of a screen share. Choosing a single app to listen to needs Windows 11.
- About 700 MB on the disk.
- A [DeepInfra](https://deepinfra.com) key. You pay DeepInfra for what you use.

## Start

1. Download the zip and choose "Extract all". Cue doesn't run from inside the zip.
2. Put the folder where you may write, for example in Downloads. Not in Program Files, and not in a folder that syncs to a cloud, as Documents and the desktop often do: Cue keeps the facts from your files next to the program.
3. Open `Cue.exe`. It isn't signed, so Windows says "Windows protected your PC". Choose "More info", then "Run anyway".
4. Paste your key, add a file or two, and press Start listening.

**If Smart App Control is on, Cue doesn't start.** Windows then blocks programs that aren't signed and that it doesn't know, with no exception for a single one. Please don't turn it off just for Cue.

## What it reads

- PDF, Word, PowerPoint, Excel, CSV, text and Markdown. A long file, such as a report of 30 pages, isn't read to the end yet. The files screen says so, and the parts that matter are better added as a file of their own.
- Charts in Word and PowerPoint. The files screen says if some couldn't be read. A chart in a PDF, and anything that is only a picture, isn't read, and Cue doesn't always say so.
- A number from Excel is taken from the cell itself, not rounded to what the cell shows. Only a long result of a calculation is shortened, by less than a thousandth.

## What to know

- Cue understands English only.
- Numbers are copied from your files. The sentence around them comes from a model and can be wrong, so look at the source.
- A true fact can still be the wrong answer. Asked "Can someone at your data centre read our stuff?", Cue has answered with the place where the data is stored, not with the encryption. Read the line before you say it.
- Cue can miss facts in a file. Press the file to see what it knows.
- Cue stays out of a screen share by a setting in Windows, for which Microsoft gives no guarantee. A phone pointed at your screen sees it. Try your own meeting app first.
- Not tried yet: Zoom, Teams and Meet themselves, two screens, and enlarged displays on a real monitor.
- Tell the others when their words are transcribed. In many places you have to.

## Update and remove

Update: close Cue, unpack the new version, and move the folder `data` over. Remove: close Cue and delete its folder.

sha256 of the zip: (from scripts/pack.sh)
