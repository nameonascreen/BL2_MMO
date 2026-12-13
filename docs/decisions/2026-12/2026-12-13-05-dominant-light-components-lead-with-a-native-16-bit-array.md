## 2026-12-13: Dominant light components lead with a native 16-bit array, and cutscene sun tracks

AI-assisted (Claude Code).

**Context.** Knuckledragger's intro (Glacial `InterpData_1`) drives the sun through property tracks such as
`DominantDirectionalLightComponent0.LightColor` and `Brightness`. The definition store could not load the light's
component. Its archetype, the template `Default__DominantDirectionalLight.DominantDirectionalLightComponent0`, failed
`template_fits` (decision 2026-11-16-70: "the dominant light components carry more before their tags"), and a placed
dominant light's component does not parse from the 8-byte component prefix. `crate::lighting` already finds the
placed sun's tags with an anchored search (`prepare_level.py`'s rule) for its load-time read only.

**Evidence** (the installed packages; read with a scratch probe outside the repository, nothing of its output
tracked beyond these counts):
- In every `DominantDirectionalLightComponent` export, the first word is a count N. After 4 + 2N bytes comes the
  object's usual prefix: the 8-byte component prefix for a placed component, or the 16-byte template header for a
  class-default template (whose own name is at the template's offset 4, as decision 2026-11-16-70 records). The tag
  stream from there reaches its `None` exactly at the export's end.
- All 41 such exports in the 552 package files fit: 39 placed (N from 520 to 38 205, 8 to 18 tags each) and the 2
  class-default templates (N = 0).
- The one `DominantSpotLightComponent` export, a class-default template, fits the same way. There are no placed
  dominant spot lights.
- `DominantPointLightComponent` exports have no such array; they parse at the existing prefixes.
- Glacial's placed sun gives `TimeOfDayDiffuseColor`, `LightColor`, `Brightness`, `BloomTint` and 12 more tags.
- The array is read as a native 16-bit array, plausibly the dominant light's shadow map (the placed counts scale with
  the levels). What it holds is not read.

**Decision (BL2_MMO fork). Parsing change** in `ow-object` (`prefix::leading_bytes`,
`prefix::LEADING_U16_ARRAY_CLASSES`, used by `decode::apply_tags`) and `ow-defs` (`walk_tags`, `template_fits`).

- For an export whose class is one of the two classes above, the property prefix is read after 4 + 2 × the leading
  count.
- A negative count, or an array longer than the export, refuses the export as before.
- Every other class is unchanged (lead 0).
- This is a fit to the packages, checked by the structural oracle (the stream ends at the export's end, 41 of 41).
  It is UNVERIFIED as the game's native serializer.
- Unit test: an invented package with counts 0 and 3, another class, a negative count and an overlong array.

**Cutscene sun (host).**
- When a Matinee's property track writes to a `DominantDirectionalLight`, the world reads the component's
  `LightColor` (bytes to linear with the 2.2 power, as `crate::lighting` reads the sun at load) times `Brightness`,
  and publishes it (`cinematic::set_sun`). It is released when the op deactivates or the level changes.
- `SceneRenderer::frame_lighting` uses it only while a director camera is the view (decision 2026-12-13-02).
- Ambient light Matinees outside cutscenes stay with `crate::lighting::dynamic`'s load-time tracks. On Sanctuary the
  two readings differ: the world's ambient light op is still at position 0 while the load-time clock has advanced.
  Which matches the game is not settled here.

**Verified.**
- Knuckledragger's intro (forced) no longer reports the sun's component as not loading. Its tracks publish the sun
  at linear (3, 3, 3).
- Sanctuary_P headless has the same counts except property writes, which go from 61 939 to 69 145: its light
  Matinee's tracks now resolve on the sun's component. It has no halt and the same start.
- `cargo test`: ow-object 143, ow-defs 49, ow-host 716 passed.
- `ctest` and `tools/verify_packages.py --reader` were not run: there is no C++ build in this cloud workspace.

**Not verified / open.**
- Light-shaft and camera post-process struct tracks (`CamOverridePostProcess.*`) are still noted, not played.
- BL2's `TimeOfDay*` sun colours are written but not drawn.
- Nothing has been checked in the running game.
