# NinjaLooter release notes

For each change players will notice, add a small UTF-8 Markdown file to
`changelog.d/` in the pull request. Choose a unique, descriptive name.

| Filename | Use for |
| --- | --- |
| `<slug>.feature.md` | New player-facing features |
| `<slug>.fix.md` | Bug fixes |
| `<slug>.md` | Other changes, including removals and migration tips |

Start each bullet with `- `. A file may contain several related bullets.
Indent continuation lines by two spaces. Describe what players can do or
what changed for them. Leave out headings, release numbers, build links
and internal work that has no effect on players.

Keep fragments in Git after release. Add a new file for a later change.
The [pull request workflow](../.github/workflows/release-notes.yml) checks
the notes. The [release workflow](../.github/workflows/release.yml) uses
Towncrier to assemble them from the tagged commit.

- A release candidate includes changes since the previous candidate in
  the same version series, or since the previous stable release for the
  first candidate.
- A stable release includes all changes since the previous stable release.
- `rollup/` holds stable-only notes for changes already covered by candidates
  before this workflow was introduced. Put new changes directly in
  `changelog.d/`.

Keep recurring setup instructions in
[the release footer](../.github/RELEASE_FOOTER.md). The shared workflow
adds links to the source, build and full changelog.
