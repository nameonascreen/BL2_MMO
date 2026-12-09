## 2026-12-09: Fork maintainer approves the audio crates and the UModel source reading

AI-assisted (Claude Code).

No code or parsing behaviour changes; this records two maintainer decisions (rule 6) in `THIRD_PARTY.md`.

- **Audio crates.** `cpal` 0.18.2, `lewton` 0.10.2 and `ww2ogg` 0.1.0, ported from upstream by lane R2-UPSTREAM
  (decision 2026-12-08-17), were approved by upstream's maintainer for upstream only. The fork's maintainer
  (nameonascreen) approved them for this fork on 2026-12-09, under the same limit: direct dependencies of `ow-host`
  only. The section's "not yet approved for this fork" line now says so.
- **UE Viewer source as a format reference.** Decision 2026-12-08-18 learned the constant-key placement (key `k` at
  frame `k * NumFrames / n`) by reading UE Viewer's MIT source locally, and left the provenance call to the maintainer.
  Approved on 2026-12-09 and recorded under "Format references (read, not copied)", in the same terms as the existing
  mesh and texture entry: nothing copied or translated.

Verified: nothing at runtime; this is a records change. The approvals were given in chat by the fork's maintainer.
