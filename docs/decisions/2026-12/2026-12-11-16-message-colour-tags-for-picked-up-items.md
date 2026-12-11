## 2026-12-11: Message colour tags for picked-up items

AI-assisted (Claude Code).

Picking up one of Sanctuary's Echo recorders stopped `PickupSomething` at the unbound
`WillowLocalMessage.OpenFontColorTag(Color)`. The pick-up message colours the item's name with it.

**What changed.** `OpenFontColorTag(C)` answers `<font color="#RRGGBB">` from the colour's R, G and B, and
`CloseFontColorTag()` answers `</font>`. That is Flash's HTML text form, which the HUD movies render. The native was
not read, so the exact text it builds is UNVERIFIED.

**Seen (host, headless, Sanctuary).** Using the Echo recorder at (3898, 4491, 3705) runs `PickupSomething` without a
stop, and the pickup leaves the world's pickup list. The Echo's audio log does not play: the host has no dialog audio.
