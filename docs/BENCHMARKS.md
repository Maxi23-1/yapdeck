# Measurements

Taken on 26 December 2026 on one computer: Ryzen 7 5800X, Windows 11 build 26300. Each figure adds up
**every process** of the program, including the ones of its web view.

- **Memory** is private memory, the part that no other program shares.
- **CPU** is processor time used over 8 seconds, as a share of **one** core. Divide by 16 to get what
  Task Manager shows on this computer.

| | Yapdeck 0.1.0 | Soundpad 4.0.35 | Soundux 0.2.7 |
|---|---|---|---|
| Tray, nothing playing | 0 to 0.2%, **8 MB** | 0%, 58 MB | 0%, 237 MB |
| Tray, playing an MP3 of 5:23 | **0.2%**, **9 MB** | 1.4%, 67 MB | not measured |
| Tray, changing the voice live | 0.8%, 12 MB | – | – |
| Window open, nothing playing | 0%, 210 to 220 MB | 0%, **58 MB** | 0%, 234 MB |
| Installer | 5.9 MB, and 7.6 MB in 0.4.0 | through Steam | 6.4 MB |

## What to keep in mind

- With the **window open**, Soundpad uses less memory than Yapdeck. It draws its window without a web view.
- Soundpad starts through Steam. Steam's own memory is **not** counted here.
- Voicemod is not in the table because it was not installed on this computer. No number is given for it.
- Soundux was measured in its portable version, without sounds.
- The voice test ran the *Helium* voice while listening to yourself. The heaviest voice of all, *Pale
  Ghost*, takes about 2% of a core in the engine's own benchmark.
- Version 0.2.0 added noise suppression, off by default. It still takes 7 MB in the tray. Cleaning a voice
  with the *Strong* filter took about 8% of a core and 22 MB, and *Balanced* 1.6% and 12 MB.
- The installer of 0.2.0 was 18.7 MB, because it carried the neural network of the *Strong* filter. Since
  0.3.0 that is a separate download of about 15 MB for those who choose it.
- It is one computer and one afternoon. Your numbers will differ, their order probably not.

## Do it yourself

Start one program, wait half a minute, and run this in PowerShell. Change the name for each one, and for
programs with a web view add the `msedgewebview2` processes they started.

```powershell
$name = 'yapdeck'
$before = (Get-Process $name).TotalProcessorTime.TotalMilliseconds
Start-Sleep 8
$now = Get-Process $name
'{0:n2}% of a core, {1:n0} MB' -f (($now.TotalProcessorTime.TotalMilliseconds - $before) / 80), ($now.PrivateMemorySize64 / 1MB)
```
