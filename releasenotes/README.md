# Writing release notes

Add a note in the same pull request as a change users will notice.
Internal changes can skip this step.

From the repository root, run `reno new raid-alerts` to create
`releasenotes/notes/raid-alerts-<16 lowercase hex digits>.yaml`.
Use a short name that describes your change. Keep the generated suffix.
Replace the template with only the sections you need.

```yaml
fixes:
  - "Alerts now keep playing during long raids."
```

Use `features` for new capabilities, `fixes` for bug fixes, and `other` for
changes such as removals or upgrade tips.
Each section holds a list of Markdown strings. Describe the change from
the user's perspective. The workflow adds headings and bullets, so the
text itself needs neither. Check the [pull request preview](../.github/workflows/release-notes.yml)
and keep the file in Git after release. Create a new file for each later change.

The [release workflow](../.github/workflows/release.yml) uses Reno to
collect notes from the tagged commit.

- A release candidate covers changes since the previous candidate in the
  same series. The first candidate starts from the previous stable release.
- A stable release combines changes since the previous stable release.
  The `notes/rollup/` directory holds stable-only highlights from earlier
  candidates that predate this workflow. Add new files directly to `notes/`.

Keep recurring setup instructions in
[the release footer](../.github/RELEASE_FOOTER.md).
