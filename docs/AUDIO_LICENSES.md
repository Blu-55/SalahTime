# SalahTime — Audio Sources and Licenses

SalahTime ships one built-in sound in `src/SalahTime/Assets/Audio/`:

| File | Description | Source | License |
|---|---|---|---|
| `chime.wav` | Short three-note notification chime (C6–E6–G6, about 2.4 s) | Original audio made with AI for this project; regenerable with `scripts/generate-audio.ps1` | CC0 1.0 Universal (public domain dedication) |

No third-party recordings are bundled. The file can be regenerated at any time with:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/generate-audio.ps1
```

## Custom sounds

Custom sounds chosen by the user stay on the user's computer in `%LocalAppData%\SalahTime\audio\`.
SalahTime does not upload, share, or redistribute them, and it does not bundle any codec or file from third parties.
Playback uses the WPF `MediaPlayer` (Windows Media Foundation), so `.wav` and `.mp3` files supported by Windows can play.
